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
3. **关闭与最小化**：
   - `lib.rs` 在 `open_window` 后注册 `window.on_window_should_close`：当 `settings.tray.enabled && settings.tray.close_to_tray && tray.is_some()` 时调用 `window.minimize_window()` 并返回 `false` 拦截关闭。
   - 托盘「退出」或真正关窗时调用 `shutdown_background()`：先停引擎，再 `handle.shutdown().wait()` 停托盘线程（`Mutex<Option<Handle>>` 保证幂等，不会重复 shutdown）。
   - X11 下 `window.activate_window()` 发送 `_NET_ACTIVE_WINDOW`，Cinnamon/muffin 会自动解除 iconify 并前置窗口。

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
- 启动参数 `--minimized` 由 `src/app/src/lib.rs` 解析，首帧渲染后调用 `window.on_next_frame(|w, _| w.minimize_window())`。

上一篇：[07 语音音频采集管线](07-voice-pipeline.md) · 返回：[README](../../README.md)
