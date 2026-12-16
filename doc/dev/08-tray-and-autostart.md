# 08 系统托盘与开机自启

## 1. 系统托盘（`platform-linux/src/tray.rs`）

### 选型

- `gpui-kit 0.13.0` 未提供托盘 API。
- `tray-icon` 默认依赖系统 `libappindicator` 库，违反免装系统包约束。
- 最终采用 **`ksni 0.3.9`**（`default-features = false, features = ["blocking", "async-io"]`）：纯 Rust 实现 freedesktop / KDE **StatusNotifierItem (SNI)**，复用依赖树中已有的 `zbus 5`，无需任何额外系统动态库。

### 线程与事件集成

1. `spawn_tray_icon(on_command)` 在调用线程同步连接 session D-Bus 并注册 `org.kde.StatusNotifierWatcher`，随后由 ksni 后台线程驱动 D-Bus 服务。
   - 若当前桌面无 SNI watcher 或 D-Bus 不可用，`spawn()` 立即返回错误，映射为 `PlatformError::DisplayUnavailable`。
   - 运行期 watcher 重启（如 Shell 重启）时，`watcher_offline` 返回 `true` 等待重新注册。
2. **UI 线程安全**：托盘回调运行在 ksni 线程，只做非阻塞 `tx.try_send(TrayCommand)`；`runtime.rs` 用 `cx.spawn` 消费 `async_channel`，在 UI 线程执行 `window.activate_window()` / `cx.quit()`。
3. **关闭与隐藏到托盘**：
   - `lib.rs` 在 `open_window` 后注册 `window.on_window_should_close`，自定义标题栏关闭按钮同样走 `DeckApp::handle_close_request`。当 `settings.tray.enabled && settings.tray.close_to_tray && tray.is_some()` 时调用 `runtime::hide_window_to_tray(window)`：从 `raw-window-handle` 的 `HasWindowHandle` 提取 X11 窗口 ID（`Xcb`/`Xlib`），经 `platform-linux/src/x11_tray.rs` 向根窗口发送 EWMH ClientMessage。隐藏成功才返回 `false` 拦截关闭；若拿不到 X11 窗口句柄或隐藏失败，则**不降级为 `minimize_window()`**，直接 `shutdown_background()` 并正常退出，避免留下关不掉的窗口。
   - **不要把 `minimize_window()` 当作「隐藏到托盘」**：`gpui-pre-linux 0.3.16` 的 X11 `minimize()` 只发送 `WM_CHANGE_STATE(IconicState)`，窗口只是被 iconify 到任务栏（Cinnamon grouped-window-list 仍保留按钮），并不会从任务栏移除；而且该实现发送 `send_event` 后**没有 `xcb_flush()`**（`activate()` / `set_title()` 都有），从 `on_window_should_close` 回调触发时后面没有重绘帧顺带 flush，请求会滞留在客户端缓冲区，表现为关闭按钮无反应。
   - **EWMH 隐藏/还原（`x11_tray.rs`）**：模块持有长期 X11 连接并预先 intern 五个 atom（`_NET_WM_STATE`、`_NET_WM_STATE_SKIP_TASKBAR`、`_NET_WM_STATE_SKIP_PAGER`、`WM_CHANGE_STATE`、`_NET_ACTIVE_WINDOW`），启动时 `prewarm()` 建连（失败会被记住，后续调用直接返回错误，不在关闭回调里做阻塞往返）。`hide_to_tray(win)` 在同一条连接上一次 `flush` 依次发送 `_NET_WM_STATE` ADD（`[1, skip_taskbar, skip_pager, 1, 0]`，source=应用）与 `WM_CHANGE_STATE`（`[3, 0, 0, 0, 0]`），消息目标为根窗口、掩码 `SUBSTRUCTURE_REDIRECT | SUBSTRUCTURE_NOTIFY`、`window` 字段为目标窗口。`restore_from_tray(win)` 按同序批量发送 `_NET_WM_STATE` REMOVE 与 `_NET_ACTIVE_WINDOW`（`[1, 0, 0, 0, 0]`）后一次 `flush`，保证 WM 先解除 skip 再 de-iconify/前置（避免跨连接乱序）。纯消息构造 `hide_payloads` / `restore_payloads` 由 `test/tests/x11_tray.rs` 回归。
   - 托盘「显示主窗口」/ 单实例唤起均汇入 `runtime::activate_main_window`：先按窗口 ID 调 `restore_from_tray`，再 `window.activate_window()`、`window.request_attention()` 与 `window.refresh()` 触发重绘，并 `cx.activate(true)`。
   - 托盘「退出」或真正关窗时调用 `shutdown_background()`：先停引擎，再 `handle.shutdown().wait()` 停托盘线程（`Mutex<Option<Handle>>` 保证幂等，不会重复 shutdown）。
   - **`--minimized` 启动**：仅当托盘成功创建（`tray.is_some()`）时启用；首帧 `on_next_frame` 调一次 `hide_window_to_tray`，随后 `cx.spawn` 绑定 `150ms` 定时器重试最多 5 次，覆盖登录阶段 WM 尚未接管窗口导致 `WM_CHANGE_STATE` 丢失的竞态。托盘 Show 或单实例唤起会置位 `startup_hide_cancel` 取消剩余重试，避免用户手动还原后又被重新隐藏。

### 图标

- 托盘图标与窗口 / 启动器图标同源：`load_tray_icons()` 在启动时内嵌解码 `doc/assets/icon.png`（`image` crate），不再使用程序化生成的圆点。
- 解码后先转为 `Rgba32FImage` 并**在浮点域预乘 alpha**，再用 Lanczos3 缩放到 **22×22** 与 **32×32** 两档，避免透明黑边像素在缩放时渗入抗锯齿边缘形成黑晕。
- 输出格式严格遵循 SNI 约定的预乘 ARGB32 网络字节序 `[A, R, G, B]`，且各颜色通道钳制到 `<= A`。
- `SofadecTray` 在启动时缓存这两档 `Icon`，`icon_pixmap()` 直接克隆返回；像素格式与品牌紫色中心像素由 `test/tests/packaging.rs::tray_icons_share_brand_icon_and_premultiplied_argb_format` 回归守护。

## 2. 开机自启（`platform-linux/src/autostart.rs`）

- 实现 `sofadec_platform::AutoLaunch` trait：`is_enabled()` / `enable()` / `disable()`。
- `XdgAutoLaunch::for_current_exe()` 取 `std::env::current_exe()` 与 `--minimized` 参数，写入 `$XDG_CONFIG_HOME/autostart/sofadec.desktop`（未设置时回退 `~/.config/autostart/`）。
- 路径中的空格与双引号按 freedesktop `Exec` 规则转义；写入走 `atomic_write`（临时文件 + rename）。
- `is_enabled()` 校验文件内容与当前期望完全一致，避免二进制移动后残留旧路径。

## 3. 配置与设置页

- `src/core/src/settings.rs` 定义 `SettingsDoc`（`schema_version = 1`），由 `ConfigStore::load_settings` / `save_settings` 原子读写 `settings.yaml`。
- `src/app/src/pages/settings.rs` 为第 4 个业务页签（索引 3，「关于」移至索引 4），使用 `gpui_kit::component::switch::Switch` 滑动开关即时切换并落盘。
- 启动参数 `--minimized` 由 `src/app/src/lib.rs` 解析并在 `DeckApp::build` 中交给 `runtime::start_hidden_in_tray`（托盘可用时首帧隐藏 + 有限重试，见上节）。

上一篇：[07 语音音频采集管线](07-voice-pipeline.md) · 返回：[README](../../README.md)
