# 06 键码与设备调试

本文记录 Google Chromecast Voice Remote 的 evdev 键码对照表、输出键码安全边界，以及真机调试命令与常见硬件故障排查方法。

## 1. 设备标识

| 属性 | 值 |
| --- | --- |
| 设备名称 | `Chromecast Remote` / `Google TV Remote` |
| Vendor ID | `0x18D1` (Google) |
| Product ID | `0x9450`（Chromecast Voice Remote）/ `0x9451` |
| 连接方式 | Bluetooth LE HID-over-GATT（内核 BlueZ 转换为 `/dev/input/eventX`） |
| 配对按键 | 同时长按 **返回（Back）+ 主页（Home）** 约 5 秒，直到指示灯闪烁 |

## 2. 输入键码映射表（`KeycodeTable::builtin()`）

下表为 `src/platform-linux/src/keycode_table.rs` 中内置的映射关系。多个 evdev 键码可以映射到同一个逻辑按键（如 `KEY_BACK` 与 `KEY_ESC` 都映射为 `ButtonId::Back`）。

| evdev 常量 | 十进制码 | 逻辑按键 (`ButtonId`) | 默认动作（单击） | 真机验证 |
| --- | --- | --- | --- | --- |
| `KEY_ESC` | 1 | `Back` | `Backspace` | 兼容备用码 |
| `KEY_ENTER` | 28 | `Ok` | `Return` | 兼容备用码（本机 HID 描述符未包含） |
| `KEY_UP` | 103 | `Up` | `Up` | ✅ 已在 `18d1:9450` 位图确认 |
| `KEY_LEFT` | 105 | `Left` | `Left` | ✅ 已在位图确认（浏览器无横向滚动时不产生可见效果） |
| `KEY_RIGHT` | 106 | `Right` | `Right` | ✅ 已在位图确认（同上） |
| `KEY_DOWN` | 108 | `Down` | `Down` | ✅ 已在位图确认 |
| `KEY_MUTE` | 113 | `VolumeMute` | `VolumeMute` | ✅ 已在位图确认 |
| `KEY_VOLUMEDOWN` | 114 | `VolumeDown` | `VolumeDown` | ✅ 已在位图确认 |
| `KEY_VOLUMEUP` | 115 | `VolumeUp` | `VolumeUp` | ✅ 已在位图确认 |
| `KEY_POWER` | 116 | `Power` | `Escape` | 兼容备用码 |
| `KEY_COMPOSE` | 127 | `Menu` | `MouseRightClick` | 兼容备用码 |
| `KEY_MENU` | 139 | `Menu` | `MouseRightClick` | 兼容备用码 |
| `KEY_COFFEE` | 152 | `Power` | `Escape` | ✅ **本机电源键实际键码**（固件复用了 COFFEE 码） |
| `KEY_BACK` | 158 | `Back` | `Backspace` | ✅ 已在位图确认 |
| `KEY_PLAYPAUSE` | 164 | `PlayPause` | `PlayPause` | ⚠️ 位图声明，但 2026-12-13 逐键实测**本机无物理键触发**（保留映射供其他设备/覆盖使用） |
| `KEY_HOMEPAGE` | 172 | `Home` | `Super+D`（显示桌面） | ✅ 已在位图确认 |
| `KEY_SEARCH` | 217 | `Mic` | `Disabled`（可自定义） | ⚠️ HID 侧仅位图声明（`0x0221`），固件 `0110` 实测**不上报 HID 事件**；实际触发走 ATVV 桥（见第 7 节） |
| `KEY_KBDILLUMUP` | 230 | （未映射） | — | 位图中存在，保留待用 |
| `KEY_SELECT` | 353 | `Ok` | `Return` | ✅ **本机方向盘中心 OK 实际键码** |
| `KEY_TV` | 377 | `Tv` | `Alt+Tab` | ✅ **本机底部 ▣ 输入源键实际键码**（2026-12-13 按键日志确认，界面中对应 `ButtonId::Tv`） |
| `0x24c` | 588 | `Youtube` | `Disabled`（可自定义） | ✅ 已在位图确认（YouTube 快捷键） |
| `0x24d` | 589 | `Netflix` | `Disabled`（可自定义） | ✅ 已在位图确认（Netflix 快捷键） |
| `KEY_VOICECOMMAND` | 582 | `Mic` | `Disabled`（备用码） | 兼容备用码 |

> **关于 `InputSwitch`**：`18d1:9450` 实物底部 ▣ 输入源键发出的是 `KEY_TV`（377），并非早期推测的 `KEY_PROG1`（148，已从内置表移除猜测映射）。`ButtonId::InputSwitch` 保留在枚举中仅用于配置兼容；本机绑定 ▣ 请使用 `ButtonId::Tv`。

> **注意**：
> - 本机实测读取 `/sys/.../inputXX/capabilities/key` 或 `/proc/bus/input/devices` 的 `B: KEY=` 时，**高位 64-bit 字排在最前**，解码时需将字列表倒序后再按小端位展开（契约测试见 `test/tests/keycodes.rs`）。
> - `KEY_SELECT`（353）、`KEY_TV`（377）、`KEY_SEARCH`（217）、`0x24c`（588）、`0x24d`（589）的十进制码**大于 247**。由于捕获走的是内核 evdev 节点（`EVIOCGRAB`），读取这些码没有任何问题；但**绝不能**把它们直接作为输出码写入 uinput。因此 `OutKey` 枚举中不包含这些码。

## 3. 输出键码安全边界（`MAX_X11_SAFE_EVDEV_CODE = 247`）

X11 协议规定键码范围为 `8..=255`，计算公式为 `x11_keycode = evdev_code + 8`。因此 uinput 注入的 evdev 键码上限为 `255 - 8 = 247`。

- `OutKey` 覆盖：Esc / Enter / Backspace / Tab / Space / 方向键、左右修饰键（Ctrl/Shift/Alt/Super）、`A-Z`、`0-9`、`F1-F24`、标点符号、编辑导航键（Insert/Delete/Home/End/PageUp/PageDown）、系统键（Menu/PrintScreen/ScrollLock/Pause/CapsLock/NumLock）、音量与媒体键（Mute/VolUp/VolDown/PlayPause/Next/Prev）。
- `OutKey` 中最大的 evdev 码为 `KEY_PREVIOUSSONG = 165`、`KEY_PLAYPAUSE = 164`、`KEY_NEXTSONG = 163`，全部远低于 247。
- `UinputSink::new()` 在注册能力位图时会逐一校验 `code <= 247`，`key()` / `tap_combo()` 每次发送前也会二次校验，超限直接返回 `PlatformError::Uinput`。

## 4. 自定义键码覆盖（`keycodes.yaml`）

如果换用其他型号的遥控器（或固件升级后键码变化），可以在配置目录下新建 `~/.config/sofadec/keycodes.yaml` 扩展映射，无需重新编译：

```yaml
"158": back
"377": tv
"172": home
```

- 这是一个扁平的 YAML 映射：键为十进制 evdev 码（需加引号的字符串形式，避免被解析为整数键），值为 `ButtonId` 的 `snake_case` 序列化名（如 `volume_up`、`input_switch`）。
- `ConfigStore::load_keycode_overrides()` 读取该文件（文件不存在或解析失败时返回空表），引擎启动时通过 `KeycodeTable::with_overrides(...)` 合并到内置表之上。

## 5. 真机调试工作流

### 第一步：确认蓝牙连接与节点

```bash
bluetoothctl devices Connected
cat /proc/bus/input/devices | grep -A 5 -i chromecast
cargo run -p sofadec-cli -- scan
```

`scan` 会列出所有匹配 VID/PID 或名称的 evdev 节点（格式：`/dev/input/eventX | 设备名 | 18d1:9450`）。

### 第二步：抓取原始键码（学习模式）

```bash
cargo run -p sofadec-cli -- learn
```

- 该命令通过 `EvdevSource::open` 打开设备并执行 **`EVIOCGRAB`**（防止调试时按键误触桌面），按 `Ctrl+C` 退出时自动 `release_grab()`。
- 每按下一个键，终端会打印：`[/dev/input/eventX] code= 158 (0x09e) DOWN -> Back`（包含十进制码、十六进制码、状态和映射后的逻辑按键）。
- 若某个按键没有输出，说明该按键可能走了 ATVV GATT 通道而非标准 HID 键盘描述符（例如某些固件的语音键），需要 v2 的 GATT 抓包分析。
- 若希望只监听已映射的逻辑按键而不显示未映射码，可使用 `cargo run -p sofadec-cli -- listen`。

### 第三步：验证前台窗口识别

```bash
cargo run -p sofadec-cli -- watch
```

切换不同应用窗口，确认输出的 `process`、`wm_class`、`wm_instance` 与“应用布局”中的匹配条件一致。

### 第四步：验证模拟注入

```bash
cargo run -p sofadec-cli -- inject-test
```

会创建 `"SofaDeck Virtual Input"` 虚拟设备，发送一次 `Ctrl+Shift` 组合键点按和一次 `(10, 10)` 像素的鼠标相对移动，随后休眠 250ms 等待 X 服务器消费事件再销毁设备。

### 第五步：端到端运行

```bash
RUST_LOG=sofadec=debug cargo run -p sofadec-cli -- run
```

## 6. 常见硬件故障排查

| 现象 | 可能原因 | 解决方法 |
| --- | --- | --- |
| `scan` 提示“发现遥控器节点但无权访问”（或蓝牙重连后失效） | `/dev/input/eventX` 为 `root:input 0660`，当前会话尚无 `input` 组权限且旧 `99-` 规则晚于 `73-seat-late.rules` 未写入 `uaccess` ACL | 安装最新 `script/61-sofadeck.rules`（`sudo bash script/install.sh`），注销重登使 `input` 组生效；未重登前可重新唤醒遥控器让 `uaccess` 即时授权 |
| `PermissionDenied` | 缺少 `input` / `uinput` 组权限或 udev 规则未生效 | 执行 `sudo bash script/install.sh`（或 `pkexec bash "$PWD/script/install.sh"`），组权限需**注销并重新登录** |
| 休眠唤醒后遥控器失效 | `/dev/input/eventX` 节点重建，旧 fd 失效 | 引擎内置 inotify 会自动重连；若未生效请检查 `RUST_LOG=debug` 日志 |
| 按键一次触发两次 | 设备被其他进程（如另一个 `sofadec run`）同时打开，或 `EVIOCGRAB` 失败 | `ps aux \| grep sofadec` 确认只有一个实例在运行 |
| 遥控器按键导致系统关机/锁屏 | 未 `grab` 时 `KEY_POWER` 被桌面电源守护进程接收 | 确保引擎成功 grab（设备页显示“独占捕获中”） |
| 语音键 HID 侧无任何日志（含未映射码） | 固件将该键限定在 ATVV 私有 GATT 通道，不向标准 HID 键盘报告发码（固件 `0110` 实测确认） | **正常现象**：语音键由 ATVV 桥接触发（见第 7 节），日志应出现 `voice key via ATVV: Pressed/Released`；若没有，检查蓝牙连接与日志中的 `ATVV voice bridge attached` |

## 7. ATVV 语音键桥接（`atvv.rs`）

语音键不走 HID，而是走遥控器暴露的 **ATVV（Android TV Voice over BLE）GATT 服务**。引擎启动时 `sofadec-atvv` 线程通过 BlueZ D-Bus（`bluer` crate，独立 current-thread tokio runtime）完成握手并订阅控制通道，把语音键翻译成 `ButtonId::Mic` 的按下/松开喂给手势引擎——单击/双击/长按/绑定规则与其他键完全一致。v2 起同时订阅 RX 音频通道，将音频包转发给语音采集 worker（详见 [07 语音音频采集管线](07-voice-pipeline.md)）。

### 协议要点（真机实测，固件 `0110`）

| 项 | 值 |
| --- | --- |
| 服务 | `ab5e0001-5a21-4f05-bc7d-af01f617b664` |
| TX（主机→遥控器，write-without-response / `WriteOp::Command`） | `ab5e0002`（实测 GATT Flags 仅 `write-without-response`，用 `Request` 会被拒） |
| RX（音频数据，notify） | `ab5e0003`（v2 订阅，转发给采集 worker） |
| CTL（控制事件，notify） | `ab5e0004` |
| 握手 | 先订阅 CTL/RX，再向 TX 写 `GET_CAPS = 0a 01 00 00 03 03`（协商 ATVV v1.0）；本机回 `0b 01 00 02 03 00 f0 01 00 1a`（v1.0，16kHz，无头帧长 240B）。旧固件回 v0.x CAPS_RESP（如 `0b 00 04 00 02 00 86 00 14`），此时主机须在 `0x08` 时回 `MIC_OPEN = 0c 00 02`。多数固件**未握手前不发任何语音事件** |
| 按下语音键 | CTL 收到单字节 `0x08`（START_SEARCH） |
| 松开语音键 | CTL 收到 `0x00`（v0.4）或 `0x00 02`（v1.0 HTT 松开，`AUDIO_STOP`） |
| 其他控制流量 | `0x04`（AUDIO_START）、`0x0a…`（AUDIO_SYNC）、`0x0b…`（能力响应）——**不产生按键事件**（`parse_ctl_event` 过滤） |
| 防御性 AUDIO_STOP | 按 **YouTube/Netflix 等其他键**时遥控器也会补发 `0x00`——多余 Release 对手势引擎是空操作，无害 |

### 实现注意

- BlueZ 的 `StartNotify` 会话随 D-Bus 连接断开而失效，因此桥接是**常驻线程**而非一次性调用。
- 订阅优先走 `ch.notify_io()`（BlueZ `AcquireNotify`，独立 `UnixDatagram` socket），避免 50 包/秒的 RX 音频经 D-Bus `PropertiesChanged` 时被合并/丢弃；不支持时回退 `ch.notify()`。
- `bluer` 的 notify 流在 BLE 断连后**不会自动结束**，必须同时订阅 `device.events()` 监听 `Connected(false)`，断开即退出重连循环（每 2s 重试，找到已连接且包含 ATVV 服务的设备再附着）。
- `bluer` 的 `CharacteristicWriteRequest::default()` 使用 `WriteOp::Command`（无响应写），与 `ab5e0002` 的 GATT Flags（仅 `write-without-response`）一致；切勿改成 `WriteOp::Request`。
- GET_CAPS 每次附着都重发（断连重连后必须重新握手）。
- 观测日志：每次附着输出 `ATVV voice bridge attached (session #N)` 与协商结果；检测到 `Connected(false)` 或控制通道关闭时输出 WARN 日志记录该会话维持时长（`lasted X.Xs`）；`debug` 级别记录前 4 个 RX 包头部与全部控制包。
- v1.0 音频为无帧头连续 IMA ADPCM 流（`AUDIO_START` 复位、`AUDIO_SYNC` 校准），v0.4 为 6B 头独立帧；统一在 `voice/mod.rs` 解码并落 WAV。

### 参考

- 协议逆向细节与 ADPCM 帧格式（v2 语音音频用）：[b0o/ATVVoice docs/research/report.md](https://github.com/b0o/ATVVoice/blob/main/docs/research/report.md)
- [Google Voice over BLE 规范 v1.0](https://web.archive.org/web/20260324183034/https://wangefan.github.io/linux_kernel_driver/resources/Google_Voice_over_BLE_spec_v1.0.pdf)
- [BlueZ issue #1086（Google TV 遥控器麦克风背景）](https://github.com/bluez/bluez/issues/1086)

上一篇：[05 GPUI 界面开发](05-ui.md) · 返回：[README](../../README.md)
