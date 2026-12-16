# 06 系统托盘与开机自启

从 v2 起，SofaDeck 支持 Linux 系统托盘（StatusNotifierItem）与 XDG 开机自启，适合作为后台常驻的遥控器快捷键面板使用。

## 1. 系统托盘

在「设置」页的「系统集成」卡片中可管理两项开关：

- **系统托盘**（默认开启）：在桌面顶栏/底栏托盘中显示与窗口、应用菜单一致的品牌紫色图标。
  - **左键点击图标**或选择菜单 **「显示主窗口」**：还原并前置主窗口。
  - **选择菜单「退出」**：停止引擎、释放虚拟输入设备并完全退出进程。
  - 开关即时生效，无需重启。
- **关窗最小化到托盘**（默认开启）：
  - 开启时，点击主窗口右上角的 **关闭（×）**（或 Alt+F4、任务栏窗口菜单的「关闭」）会把窗口彻底隐藏到系统托盘：窗口从屏幕和底部任务栏同时消失，只保留托盘图标，后台引擎继续工作。
  - 隐藏后，左键点击托盘图标、选择托盘菜单 **「显示主窗口」**，或再次执行 `sofadec-app`（单实例唤起），窗口会重新出现在任务栏并前置。
  - 关闭时，点击 **关闭（×）** 会直接停止后台引擎并退出应用。
  - 若当前桌面没有可用的系统托盘，或无法通过 X11 隐藏窗口，关闭操作会直接退出应用，不会留下关不掉的窗口。

> **桌面环境兼容性**：托盘基于 freedesktop / KDE **StatusNotifierItem (SNI)** 实现（纯 Rust `ksni`，不依赖 `libappindicator` 系统库）。Linux Mint Cinnamon / KDE Plasma / XFCE 原生支持；若桌面缺少 SNI watcher，SofaDeck 会自动降级为普通窗口应用（关窗即退出），不影响按键映射功能。隐藏到托盘依赖 EWMH/ICCCM（`_NET_WM_STATE_SKIP_TASKBAR` / `_NET_WM_STATE_SKIP_PAGER` + `WM_CHANGE_STATE`），适用于 X11 及 XWayland 会话。

## 2. 开机自启

在「设置」页打开 **「开机自启」** 开关：

- SofaDeck 会在 `~/.config/autostart/sofadec.desktop` 写入标准桌面自启项，登录桌面后自动以 **`--minimized`（启动即隐藏到托盘）** 启动，不出现在任务栏。
- 再次关闭开关会删除该自启文件。
- 启动时会以自启文件的实际存在与内容为准自动校正开关状态；若手动删除过文件，开关会显示为关闭。

自启文件内容如下（`Exec` 指向当前运行的可执行文件绝对路径）：

```ini
[Desktop Entry]
Type=Application
Version=1.0
Name=SofaDeck
Comment=Chromecast Voice Remote shortcut panel
Exec="/path/to/sofadec-app" --minimized
Terminal=false
NoDisplay=false
X-GNOME-Autostart-enabled=true
```

> **提示**：如果你移动或重新编译了二进制位置（例如从 `target/debug/` 换成安装目录），请重新拨动一次「开机自启」开关以刷新路径。生产环境建议配合 `cargo build --release` 使用 `target/release/sofadec-app`。

## 3. 命令行最小化启动

无需修改配置，也可以在启动时直接隐藏到托盘（仅在系统托盘可用时生效，否则窗口保持可见）：

```bash
./target/release/sofadec-app --minimized
```

## 4. 单实例运行

SofaDeck 在同一用户会话中只允许运行一个图形实例（避免重复独占遥控器 evdev 与蓝牙通道）：

- 首次启动时，进程会在 Linux abstract unix socket（`sofadec-<uid>-v1`）上监听；进程退出或崩溃后由内核自动回收，不会留下过期锁文件。
- 当窗口已隐藏到托盘时，再次点击应用图标或执行 `sofadec-app`，新进程会向已有实例发送 `show` 请求并立即退出，已有实例收到后自动唤起并前置主窗口。
- 若无法确认单实例所有权（例如 socket 权限异常），程序会报错退出，绝不冒险启动第二个引擎争抢硬件。

上一篇：[05 语音采集（按住说话）](05-voice-capture.md) · 下一篇：[07 配置导入导出与备份](07-config-import-export.md) · 返回：[README](../../README.md)
