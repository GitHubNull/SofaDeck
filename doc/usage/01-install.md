# 01 安装与权限

本文介绍在 Linux Mint（X11 会话）上构建 SofaDeck、配置底层输入权限并验证安装的全过程。

## 1. 系统要求

| 项目 | 要求 |
| --- | --- |
| 操作系统 | Linux Mint 21.x / 22.x 或兼容的 Ubuntu 系发行版 |
| 桌面会话 | **X11**（如 Cinnamon 默认会话）。可在终端运行 `echo $XDG_SESSION_TYPE` 确认输出为 `x11` |
| Rust 工具链 | **1.100.1**（仓库已通过 `rust-toolchain.toml` 固定版本，进入目录后 `rustup` 会自动切换） |
| 内核功能 | 启用 `evdev` 输入子系统与 `uinput` 虚拟输入模块（主流发行版默认支持） |

> **为什么需要 Rust 1.100.1？**
> 界面库 `gpui-kit 0.13.0` 依赖的 `gpui-pre 0.3.16` 使用了较新的标准库 API。如果编译时报 `trim_prefix_suffix` 或 `drop_guard` 不稳定错误，请执行：
> ```bash
> RUSTUP_DIST_SERVER=https://mirrors.ustc.edu.cn/rust-static rustup toolchain install 1.100.1 --profile minimal --component rustfmt,clippy
> ```

## 2. 获取源码与构建

```bash
cd SofaDeck
cargo build --workspace
```

构建完成后会生成两个可执行文件：

- `target/debug/sofadec-app`：图形化设置界面。
- `target/debug/sofadec`：命令行工具（扫描、按键学习、无界面运行引擎）。

如需发布构建（体积更小、运行更快）：

```bash
cargo build --release --workspace
```

> **构建与网络提示**：默认启用本地离线语音识别（`sherpa-onnx`），首次构建需联网下载预编译静态库（若访问 GitHub 较慢，请先设置 `HTTPS_PROXY` 环境变量）。使用虚拟麦克风功能需要系统安装 `pactl`（Linux Mint 默认自带 PipeWire / PulseAudio）。「检查更新」与模型下载均使用系统原生 TLS，并自动读取启动时的 `HTTPS_PROXY` / `HTTP_PROXY` 环境变量。

## 3. 安装发布包（.deb / .tar.gz）

如果不想从源码构建，可从 GitHub 仓库的 **Releases** 页面下载正式发布的安装包，或使用本地 `bash script/build-package.sh` 生成在 `tmp/dist/` 中的安装包。

### 校验下载文件（推荐）

Release 页面提供 `.tar.gz` 绿色包、`.deb` 安装包以及 `SHA256SUMS` 校验文件。将三者下载到同一目录后，先执行：

```bash
sha256sum -c SHA256SUMS
```

两个包均显示 `OK` 后再安装。带 **Pre-release** 标记的版本（如 `v0.5.0-beta.1`）为公开测试版，仅供尝鲜与测试，不会触发应用内的正式版自动更新提示；其 `.deb` 元数据版本号采用 Debian `~` 预发布排序（如 `0.5.0~beta.1`），后续可正常被同号正式版（`0.5.0`）覆盖升级。

- **`.deb` 安装包（Linux Mint / Ubuntu 系统级安装，推荐）**：
  ```bash
  sudo apt install ./sofadec_0.4.5_amd64.deb
  ```
  会安装 `/usr/bin/sofadec-app`、`/usr/bin/sofadec`、应用菜单启动器 `/usr/share/applications/sofadec.desktop`、图标主题 `sofadec.png` 以及 `udev` / `uinput` 权限规则。
- **`.tar.gz` 绿色包（支持免 root 用户级安装）**：
  ```bash
  tar -xzf sofadec-0.4.5-linux-x86_64.tar.gz
  cd sofadec-0.4.5-linux-x86_64
  sudo bash script/install.sh        # 首次使用需配置 udev / 用户组权限（之后注销重登）
  bash script/install-app.sh         # 免 root 安装到 ~/.local/bin 与 ~/.local/share
  # 如需系统级安装：sudo bash script/install-app.sh --prefix /usr/local
  ```
  `install-app.sh` 会同时安装应用菜单图标，并在已开启开机自启时自动将 `~/.config/autostart/sofadec.desktop` 指向新安装的二进制。

## 4. 配置输入权限

SofaDeck 需要两类底层权限才能工作：

1. **读取遥控器节点（`/dev/input/event*`）**：用于直接捕获遥控器按键并独占设备，避免系统同时响应原始媒体键。
2. **写入虚拟设备（`/dev/uinput`）**：用于向系统注入模拟键盘按键与鼠标事件。

### 一键安装（推荐）

在仓库根目录执行（二选一）：

```bash
# 方式一：终端 sudo
sudo bash script/install.sh

# 方式二：图形化授权弹窗（无需在终端输入密码）
pkexec bash "$PWD/script/install.sh"
```

脚本会依次完成：

- 安装 `script/61-sofadeck.rules` 到 `/etc/udev/rules.d/61-sofadeck.rules`（并清理旧版 `99-sofadeck.rules`）：同时匹配 USB（`idVendor`/`idProduct`）与蓝牙 HID-over-GATT（`id/vendor`/`id/product`）两种总线下的 `18d1:9450` / `18d1:9451` 设备，设置 `uaccess` 与 `input` 组权限，并将 `/dev/uinput` 归属到 `uinput` 组。
  - **为什么文件名是 `61-` 而不是 `99-`？** systemd 在 `71-seat.rules` 和 `73-seat-late.rules` 中才会为带有 `uaccess` 标签的设备附加 seat 标签并执行 `uaccess` 内置命令写入 ACL。若规则排在 `99-`，首次热插拔（包括蓝牙休眠唤醒重建 `/dev/input/eventX`）执行到 `73` 时还没有 `uaccess` 标签，会导致新节点没有用户 ACL；改为 `61-` 后每次休眠重连都能即时获得权限。
- 安装 `script/uinput.conf` 到 `/etc/modules-load.d/sofadec-uinput.conf`，实现开机自动加载 `uinput` 模块。
- 创建 `uinput` 组，并将当前普通用户加入 `uinput` 和 `input` 组。
- 重新加载 `udev` 规则并触发设备重扫。

> **权限生效说明**：
> - `uaccess` 标签会为当前活跃桌面会话**即时**授予遥控器节点的读写 ACL；若遥控器在安装前已连接且未立即生效，可重新拔插/重连蓝牙，或执行 `sudo udevadm trigger --subsystem-match=input --action=add`。
> - `input` / `uinput` 用户组变更需要**注销当前桌面会话并重新登录**后才对所有新进程生效。

### 预览安装步骤（Dry Run）

如果不想立即修改系统，可先预览命令：

```bash
sudo bash script/install.sh --dry-run
```

## 5. 验证安装

重新登录后，在仓库根目录运行：

```bash
# 1. 验证 uinput 写入权限（会创建一个临时虚拟设备，轻点一次 Ctrl+Shift 并微移鼠标 10px）
./target/debug/sofadec inject-test

# 2. 查看配置目录是否初始化成功
./target/debug/sofadec config-path

# 3. 启动图形界面
./target/debug/sofadec-app
```

如果 `inject-test` 报错 `Permission denied`，请检查：

```bash
groups | grep -E "uinput|input"   # 确认当前会话已包含两个组
ls -l /dev/uinput                 # 确认属组为 uinput 且权限为 crw-rw----
```

## 6. 卸载权限规则（可选）

如需移除系统级配置，可执行：

```bash
sudo rm -f /etc/udev/rules.d/61-sofadeck.rules /etc/udev/rules.d/99-sofadeck.rules /etc/modules-load.d/sofadec-uinput.conf
sudo udevadm control --reload-rules
```

用户配置文件默认保留在 `~/.config/sofadec/`，不会自动删除。

下一步：[02 配对与连接](02-pairing.md)
