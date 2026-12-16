# 04 Linux 平台层（`sofadec-platform-linux`）

`src/platform-linux` 封装了 Linux 特有的三个子系统：**evdev 独占捕获**、**uinput 虚拟设备注入**、**X11 前台窗口追踪**，以及 `/dev/input` 的 **inotify 热插拔监听**。

## 1. 依赖与模块划分

| 模块 | 关键类型 / 函数 | 依赖 crate |
| --- | --- | --- |
| `evdev_source.rs` | `EvdevSource`、`find_remote_nodes`、`watch_input_nodes`、`is_remote_device` | `evdev 0.13`、`inotify 0.11` |
| `uinput_sink.rs` | `UinputSink` | `evdev 0.13` (`uinput` feature) |
| `x11_window.rs` | `X11WindowTracker`、`read_active_window`、`is_wayland_session` | `x11rb 0.13` |
| `keycode_table.rs` | `KeycodeTable`、`out_key_code`、`MAX_X11_SAFE_EVDEV_CODE` | `evdev 0.13`、`sofadec-core` |
| `atvv.rs` / `atvv_mic.rs` | `spawn_voice_bridge`、`AtvvMicController`（协议解析类型定义于 `atvv_mic.rs` 并在 `atvv` 重导出；语音键与 RX 音频 GATT 桥，详见 [06 第 7 节](06-keycodes.md)） | `bluer 0.17`、`tokio`、`futures-util` |
| `battery.rs` | `probe_battery_once`、`run_battery_probe`、`BatteryRetryPolicy`、`parse_battery_level`（BLE BAS `0x180F`/`0x2A19`，详见 [10](10-battery-and-updates.md)） | `bluer 0.17`、`tokio` |
| `update.rs` | `fetch_latest_release`、`download_release_package`、`SemVersion`、`UreqUpdateFetcher`（GitHub Releases 检查与 `SHA256SUMS` 校验下载，详见 [10](10-battery-and-updates.md)） | `ureq 3.6`、`serde_json 1`、`sha2 0.10` |
| `voice/` | `spawn_capture_worker`、`CaptureHandle`、`AudioEvent`、`reassemble` / `adpcm` / `wav`（详见 [07](07-voice-pipeline.md)） | `hound 3.5` |
| `tray.rs` | `spawn_tray_icon`（StatusNotifierItem，详见 [08](08-tray-and-autostart.md)） | `ksni 0.3.9` |
| `x11_tray.rs` | `prewarm`、`hide_to_tray`、`restore_from_tray`、`hide_payloads` / `restore_payloads`（EWMH `_NET_WM_STATE_SKIP_TASKBAR/SKIP_PAGER` + `WM_CHANGE_STATE` / `_NET_ACTIVE_WINDOW` ClientMessage，关闭隐藏到托盘与还原，详见 [08](08-tray-and-autostart.md)） | `x11rb 0.13` |
| `autostart.rs` | `XdgAutoLaunch`（XDG autostart 桌面项，详见 [08](08-tray-and-autostart.md)） | `sofadec-core` |
| `opener.rs` | `file_uri`、`file_manager_dest`、`show_items_args`、`show_recording_in_folder`（D-Bus `FileManager1.ShowItems` 打开目录并选中录音；Cinnamon 路由 `org.Nemo`，失败回退 `xdg-open`） | 仅 std（外部命令 `dbus-send` / `xdg-open`） |
| `x11_actions.rs` | `X11DesktopControl`（`DesktopControl` trait）：向 `_NET_ACTIVE_WINDOW` 或按 `_NET_WM_PID`→`/proc/<pid>/comm` / `WM_CLASS` 匹配的窗口（上限 `CLOSE_WINDOWS_LIMIT = 10`）发送 `WM_DELETE_WINDOW` ClientMessage；`warp_pointer` 移动指针 | `x11rb 0.13` |
| `single_instance.rs` | `acquire_default` / `acquire`、`InstanceGuard::{Primary, AlreadyRunning}`：基于 abstract unix socket `sofadec-<uid>-v1` 的单实例锁与 `show` 转发；Drop 自动释放并唤醒 accept 线程退出 | std (`std::os::linux::net::SocketAddrExt`)、`libc`、`async-channel` |

## 2. 设备识别与 evdev 独占捕获（`evdev_source.rs`）

### 设备匹配规则（`is_remote_device`）

满足以下任一条件即认为是目标遥控器：

1. USB Vendor ID == `0x18D1`（Google）且 Product ID ∈ `{0x9450, 0x9451}`。
2. 设备名称（`EVIOCGNAME`）为 `"Chromecast Remote"` 或 `"Google TV Remote"`。

### `EvdevSource` 生命周期

```rust
let mut device = Device::open(path)?;
device.grab()?; // 发出 EVIOCGRAB
```

- **为什么必须 `grab()`？** 如果只做 `evdev::enumerate` 读取而不 `grab`，内核 evdev 仍会向 X11/Wayland 派发原始按键（例如按“返回”会同时触发 X11 的 `KEY_BACK` 和 SofaDeck 注入的 `Backspace`），造成双重输入。`EVIOCGRAB` 将设备事件流独占给当前文件描述符。
- **显式 `ungrab()`**：`EvdevSource` 内部维护 `grabbed: bool`，`Drop` 时调用 `release_grab()` → `device.ungrab()`。某些内核/驱动路径下，仅关闭 fd 不会立即解除 grab，显式 `EVIOCUNGRAB` 更可靠。
- **事件读取（`next_event`）**：循环调用阻塞式 `fetch_events()`，过滤出 `EventSummary::Key(_, key, value)`：
  - `value == 1` → `KeyState::Pressed`
  - `value == 0` → `KeyState::Released`
  - `value == 2` → `KeyState::Repeat`（内核 autorepeat）
- **断开检测**：`fetch_events()` 返回 `NotFound`、`BrokenPipe` 或原始 OS 错误码 `19`（`ENODEV`）时，映射为 `PlatformError::DeviceGone`。蓝牙遥控器休眠或超出范围时即走此路径。

### 热插拔监听（`watch_input_nodes`）

蓝牙 HID-over-GATT 设备在休眠唤醒后会销毁并重建 `/dev/input/eventX` 节点（且节点号可能变化）。`watch_input_nodes` 在独立线程中：

1. `Inotify::init()` 初始化。
2. 对 `/dev/input` 添加监听掩码：`CREATE | DELETE | ATTRIB | MOVE_SELF | MOVED_FROM | MOVED_TO`（`ATTRIB` 用于捕获 udev 修改节点权限/ACL 的时刻）。
3. 在 4096 字节缓冲区上调用 `read_events_blocking()`，每收到一批事件合并触发一次 `on_change()` 回调。
4. 引擎收到通知后重新执行 `find_remote_nodes()` 并对新节点 `EvdevSource::open()`。

> **udev 授权竞态（2026-12-13 真机实测）**：内核创建 `/dev/input/eventX` 时权限为 `0600 root:root`，`IN_CREATE` 比 `61-sofadeck.rules` 打上 `uaccess` 标签并由 `73-seat-late.rules` 写入当前用户 ACL 早约 **20ms**。若引擎在 `IN_CREATE` 时只扫描一次，会误报 `PermissionDenied` 并错过接管。因此 `sofadec-engine` 的 `retry_permission_denied` 会对 `PermissionDenied` 做最多 500ms（20 × 25ms）的短重试，同时 `IN_ATTRIB` 事件作为兜底再次唤醒扫描。契约测试见 `test/tests/hotplug.rs`。

## 3. uinput 虚拟输入注入（`uinput_sink.rs`）

### 设备创建

使用 `evdev::uinput::VirtualDevice::builder()` 创建名为 `"SofaDeck Virtual Input"` 的虚拟设备：

- **能力位图（`AttributeSet`）**：
  - 按键：遍历 `OutKey::ALL`，逐个检查 `out_key_code(key) <= MAX_X11_SAFE_EVDEV_CODE`（247）后加入。
  - 相对轴：`REL_X`、`REL_Y`、`REL_WHEEL`、`REL_HWHEEL`。
- **150ms 枚举等待**：`build()` 成功后休眠 `Duration::from_millis(150)`，让 Xorg / libinput 完成新设备的枚举与键位映射，避免启动瞬间的第一条注入事件被丢弃。
- **销毁即清理**：`VirtualDevice` 随 `UinputSink` 析构而销毁。因此 CLI 的 `inject-test` 在发送测试事件后会休眠 250ms 再退出，确保 X 服务器已读完事件队列。

### 事件发送格式

所有事件批次均以 `SYN_REPORT`（`EV_SYN`, code `0`, value `0`）结尾，X11 才会将这一帧事件视为原子输入帧处理：

- `key(key, state)`：单条 `EV_KEY` + `SYN_REPORT`。
- `tap_combo(keys)`：按顺序按下所有键，再按逆序释放所有键，最后统一跟一个 `SYN_REPORT`。
- `mouse_move(dx, dy)`：`REL_X` / `REL_Y` + `SYN_REPORT`。
- `scroll(dx, dy)`：`REL_HWHEEL` / `REL_WHEEL` + `SYN_REPORT`（正值向上/向右滚动）。
- `mouse_button(btn, state)`：`BTN_LEFT` (0x110) / `BTN_RIGHT` (0x111) / `BTN_MIDDLE` (0x112) / `BTN_SIDE` (0x113) / `BTN_EXTRA` (0x114) + `SYN_REPORT`。鼠标 `BTN_*` 属于 EV_KEY 相对/绝对指针设备按钮，不受键盘 X11 键码 ≤247 限制，但必须在 `with_keys` 中注册。

## 4.5 X11 窗口控制与单实例注意事项

- **`WM_DELETE_WINDOW`**：构造 `ClientMessageEvent::new(32, win, wm_protocols, [wm_delete, 0, 0, 0, 0])`，以 `EventMask::NO_EVENT` 发送给目标窗口。发送前必须确认目标窗口的 `WM_PROTOCOLS` 支持 `WM_DELETE_WINDOW`；绝不发送 `SIGKILL` 或销毁窗口请求。
- **隐藏到托盘（`x11_tray.rs`）**：`hide_to_tray(win)` 向根窗口（掩码 `SUBSTRUCTURE_REDIRECT | SUBSTRUCTURE_NOTIFY`，`window` 字段为目标窗口）依次发送 `_NET_WM_STATE` ADD（`[1, skip_taskbar, skip_pager, 1, 0]`）与 `WM_CHANGE_STATE`（`[3, 0, 0, 0, 0]`），并在同一条自有 X11 连接上显式 `flush`；`restore_from_tray(win)` 同批发送 `_NET_WM_STATE` REMOVE 与 `_NET_ACTIVE_WINDOW`（`[1, 0, 0, 0, 0]`）再 `flush`。连接与 atom 在启动时 `prewarm()` 预建，关闭回调内不做阻塞往返；不要用 `is_wayland_session()` 做门禁（XWayland 下同样有 Xcb 窗口句柄且 EWMH 可用）。
- **单实例竞态处理**：`bind_addr` 返回 `AddrInUse` 时连接并发送 `show\n`，收到 `ok\n` 才返回 `AlreadyRunning`；若遇到 `ConnectionRefused`（旧实例恰好在 bind 与 connect 之间退出），最多重试 3 次重新 `bind_addr`。两者都无法确认时返回错误，由上层 fail-closed 退出。

## 4. X11 前台窗口追踪（`x11_window.rs`）

### 初始化（`X11WindowTracker::connect`）

1. `RustConnection::connect(None)` 连接 `DISPLAY`。
2. 从 `conn.setup().roots[screen_num].root` 获取根窗口。
3. 预缓存 Atom：`_NET_ACTIVE_WINDOW`、`_NET_WM_PID`、`_NET_WM_NAME`、`UTF8_STRING`。
4. 调用 `change_window_attributes` 为根窗口订阅 `EventMask::PROPERTY_CHANGE`。

### 事件循环（`next_change`）

阻塞在 `conn.wait_for_event()` 上，仅当收到 `Event::PropertyNotify` 且 `ev.atom == _NET_ACTIVE_WINDOW` 时读取并返回新窗口信息。

> **`x11rb 0.13` 注意事项**：
> - 必须 `use x11rb::protocol::xproto::ConnectionExt;` 才能调用 `intern_atom` / `get_property` / `change_window_attributes`。
> - 必须 `use x11rb::connection::Connection;` 才能调用 `setup()` / `wait_for_event()`。
> - `change_window_attributes` 是 void 请求，若不调用 `.check()`，X 服务器返回的 BadWindow/BadAccess 错误会异步延迟到后续 `reply()` 才暴露。调试订阅失效时可在 cookie 上调用 `.check()` 同步排查。

### 窗口属性解析（`read_active_window_with_atoms`）

1. 读取根窗口 `_NET_ACTIVE_WINDOW`（类型 `WINDOW`）得到前台 `Window` ID；为 `0` 返回 `None`。
2. 读取 `WM_CLASS`（类型 `STRING`）：按 `\0` 分割，第一段为 `res_name`（`wm_instance`），第二段为 `res_class`（`wm_class`）。
3. 读取 `_NET_WM_PID`（类型 `CARDINAL`）得到 PID，读取 `/proc/<pid>/comm` 并 `trim()` 得到 `process`；若失败则回退为 `wm_instance`。
4. 读取 `_NET_WM_NAME`（类型 `UTF8_STRING`）得到窗口标题 `title`。

## 5. 非对称键码约束（重要安全边界）

- **捕获侧（遥控器 → PC）**：Chromecast 遥控器的 `TV` 键发送 `KEY_TV = 377`，`Mic` 键发送 `KEY_VOICECOMMAND = 582`。这些键码直接来自 evdev，**没有任何 X11 键码上限问题**。
- **注入侧（PC → X11）**：X11 键码 = evdev 键码 + 8，且 X11 键码最大为 255，因此 uinput 注入的 evdev 键码**必须 ≤ 247**（`MAX_X11_SAFE_EVDEV_CODE`）。
- 若未来需要注入 > 247 的键码（例如某些多媒体扩展键），必须先在 `xmodmap` / XKB 中注册自定义映射，不能直接把原始 evdev 码写入 uinput。

## 6. 权限问题排查与真机实证（2026-12-12）

- **USB 与蓝牙 HID 的 udev 属性名不同（已实测踩坑修复）**：
  - USB 设备：父级属性为 `ATTRS{idVendor}` / `ATTRS{idProduct}`。
  - 蓝牙 HID-over-GATT（BlueZ `uhid` + `hid-generic`）：设备路径为 `/devices/virtual/misc/uhid/0005:18D1:9450.XXXX/input/inputXX/eventXX`，父级属性为 **`ATTRS{id/vendor}` / `ATTRS{id/product}`**（小写、带斜杠）。
  - 因此 `script/61-sofadeck.rules` 必须同时写两组匹配规则，否则蓝牙连接时规则不生效。
- **udev 规则优先级必须早于 `73-seat-late.rules`（2026-12-13 实测踩坑修复）**：
  - systemd（实测 Mint 22.3 / systemd 255）在 `71-seat.rules` 检查 `TAG=="uaccess"` 并附加 `seat` 标签，在 `73-seat-late.rules` 才执行 `RUN{builtin}+="uaccess"` 写入当前活跃用户的 ACL。
  - 若自定义规则命名为 `99-sofadeck.rules`，首次热插拔执行到 `73` 时 `uaccess` 尚未打上，新节点不会写入 ACL（只有手动二次 `udevadm trigger` 借助数据库缓存的旧标签才会生效）。蓝牙遥控器每次休眠唤醒都会销毁并重建 evdev 节点，因此必须使用 `61-sofadeck.rules`（在 `60-input-id.rules` 之后、`71-seat.rules` 之前）。
- **无权限节点不再静默跳过**：`evdev::enumerate()` 内部会直接丢弃 `open()` 返回 `EACCES` 的节点。`find_remote_nodes()` 改为自行遍历 `/dev/input/event*`，先读取全局可读的 `/sys/class/input/<event>/device/id/vendor`（或 `idVendor`）与 `name`（契约测试见 `test/tests/discovery.rs`）；若确认是遥控器但打开返回 `PermissionDenied`，返回带修复指引的 `PlatformError::PermissionDenied`，GUI 设备页与 CLI `scan` 会直接显示原因。
- 创建 `UinputSink` 报 `PermissionDenied` → 检查 `/dev/uinput` 的 udev 规则及当前用户是否在 `uinput` 组（或需 `modprobe uinput`）。
- 详见 [06 键码与设备调试](06-keycodes.md)。

上一篇：[03 核心手势与映射逻辑](03-core-gesture.md) · 下一篇：[05 GPUI 界面开发](05-ui.md)
