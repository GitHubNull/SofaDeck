# 01 开发环境搭建

本教程面向准备参与 SofaDeck 开发或维护的工程师，介绍如何从零搭建可编译、可测试、可调试的开发环境。

## 1. 前置依赖

在 Linux Mint 上，除了 Rust 工具链外，编译 `gpui-kit` 与 `evdev` / `x11rb` 通常需要以下系统库（大多数桌面系统已自带，若编译报 `pkg-config` 找不到库可补齐）：

```bash
sudo apt update
sudo apt install -y build-essential pkg-config libudev-dev libx11-dev libxcb1-dev libxkbcommon-dev libxkbcommon-x11-dev libssl-dev libdbus-1-dev libfontconfig1-dev libfreetype-dev
```

> **离线 ASR 静态库（v0.4.2 起）**：默认 `asr` feature 依赖 `sherpa-onnx =2.0.4`，首次构建会经 `build.rs` 从 GitHub Releases 下载预编译静态库（遵循 `HTTPS_PROXY`；也可用 `SHERPA_ONNX_ARCHIVE_DIR` 指向本地缓存包或 `SHERPA_ONNX_LIB_DIR` 指向预编译库目录）。不需要 ASR 时可加 `--no-default-features` 构建 `sofadec-platform-linux` / `sofadec-cli`（GUI 与引擎默认开启 `asr`）。虚拟麦克风运行时需要系统提供 `pactl`（PipeWire / PulseAudio，Linux Mint 默认自带）。

## 2. 安装 Rust 1.100.1

仓库根目录包含 `rust-toolchain.toml`：

```toml
[toolchain]
channel = "1.100.1"
components = ["rustfmt", "clippy"]
```

只要安装了 `rustup`，在项目目录下执行任何 `cargo` 命令都会自动下载并切换到 **1.100.1**。

如果身处国内网络，官方源下载超时，可使用 USTC 镜像手动安装：

```bash
RUSTUP_DIST_SERVER=https://mirrors.ustc.edu.cn/rust-static \
  rustup toolchain install 1.100.1 --profile minimal --component rustfmt,clippy
```

> **为什么不能降低 Rust 版本？**
> `gpui-kit = "=0.13.0"` 默认启用 `gpui-pre 0.3.16` 后端，其中使用了 `str::trim_prefix_suffix` 等较新标准库 API；依赖树中的 `gpui-fast` 也使用了 `drop_guard` 特性。低于 1.100 的编译器会直接报错。

## 3. 首次构建与运行

```bash
# 检查整个工作区（最快，适合日常改代码时验证类型）
cargo check --workspace

# 构建 CLI 与 GUI
cargo build -p sofadec-cli -p sofadec-app

# 运行单元/集成/无头 UI 测试
cargo test --workspace

# 静态检查
cargo clippy --workspace --all-targets
```

> **加速调试构建**：`gpui` 的完整调试符号会使二进制超过 800MB，链接较慢。如果不需要单步调试依赖库内部，可在命令前加环境变量关闭 debuginfo（保留 `debug_assertions`，不影响 `debug_selector` 无头测试）：
> ```bash
> CARGO_PROFILE_DEV_DEBUG=0 cargo test -p sofadec-tests --test ui
> ```

## 4. 配置硬件调试权限

如果需要在真机上调试遥控器捕获与模拟注入，请执行：

```bash
sudo bash script/install.sh
# 注销并重新登录，使 input / uinput 用户组生效
```

详细说明见 [../usage/01-install.md](../usage/01-install.md)。

## 5. 常用开发工作流

### 场景 A：修改纯逻辑（手势、动作、配置）

只改动 `src/core` 或 `src/engine` 时，无需连接遥控器或打开 GUI，直接运行：

```bash
cargo test -p sofadec-tests --test gesture --test config --test executor
```

### 场景 B：修改 GPUI 界面

1. 优先在 `test/tests/ui.rs` 中补充或更新无头 UI 测试（基于 `gpui_kit::TestAppContext`，不依赖 X11 显示服务器）。
2. 在 Linux Mint X11 桌面上运行 `cargo run -p sofadec-app` 进行目视检查。
3. 如需排查布局命中区域，可给组件添加 `.debug_selector(|| "my-id".into())`，在测试中通过 `cx.debug_bounds("my-id")` 获取坐标。

> **关于桌面自动化点击**：如果宿主机运行了 RustDesk 等远程控制软件并持有 X11 Grab，`xdotool click` 等合成点击可能无法送达窗口。此时无头 UI 测试是最可靠的自动化回归手段；目视验证可使用 `gnome-screenshot -w` 截图。

### 场景 C：调试真实遥控器键码或前台窗口

```bash
# 查看原始 evdev 键码（按 Ctrl+C 退出）
cargo run -p sofadec-cli -- learn

# 实时查看前台窗口的 process / wm_class / wm_instance / title
cargo run -p sofadec-cli -- watch

# 以 debug 日志级别运行无头引擎
RUST_LOG=sofadec=debug cargo run -p sofadec-cli -- run
```

### 场景 D：打包与本地安装

```bash
# 编译 release 并生成 tmp/dist/sofadec-<版本>-linux-x86_64.tar.gz、.deb 与 SHA256SUMS
bash script/build-package.sh

# 免 root 用户级安装（~/.local/bin、~/.local/share/applications、图标与自启项迁移）
tar -xzf tmp/dist/sofadec-*-linux-x86_64.tar.gz -C tmp/dist/
bash tmp/dist/sofadec-*-linux-x86_64/script/install-app.sh
```

### 场景 E：发布版本（GitHub Actions）

仓库通过 `.github/workflows/release.yml` 实现标签驱动的自动构建与发布。**仅当推送的标签符合带 `v` 前缀的语义化版本 2.0.0（如 `v0.5.0`、`v0.5.0-beta.1`、`v0.5.0-rc.1`）时才会触发发布流程**，普通分支推送与不符合规范的标签不会触发编译打包。

发布前检查清单：

1. 同步修改全部 7 个 crate 的 `Cargo.toml`（`src/{core,platform,platform-linux,engine,cli,app}/Cargo.toml` 与 `test/Cargo.toml`）中的 `version`，使其与目标标签去掉 `v` 后完全一致（例如标签 `v0.5.0-beta.1` 对应 `version = "0.5.0-beta.1"`）。
2. 执行 `cargo check --workspace` 刷新 `Cargo.lock`，并将 `CHANGELOG.md` 的 `[Unreleased]` 内容归档到 `## [0.5.0-beta.1] - YYYY-MM-DD` 段落（缺失该段落时 CI 仅告警并回退使用 GitHub 自动生成的发布说明）。
3. 提交发版提交后，创建并推送附注标签：
   ```bash
   git tag -a v0.5.0-beta.1 -m "SofaDeck v0.5.0-beta.1"
   git push origin main v0.5.0-beta.1
   ```

工作流分为三个阶段：

- **`validate`**：用严格 SemVer 2.0.0 规则校验标签（拒绝前导零、空预发布段、缺少 `v` 前缀等），核对 7 个 `Cargo.toml` 与 `Cargo.lock` 版本一致；根据 `-` 后缀自动判定是否为预发布版（`+build` 元数据不影响判定）。
- **`build`**：在干净的 `ubuntu-24.04`（x86_64）环境安装系统依赖与 Rust 1.100.1，依次执行 `cargo fmt --all -- --check`、`cargo clippy --workspace --all-targets --locked -- -D warnings`、`CARGO_PROFILE_DEV_DEBUG=0 cargo test --workspace --locked`；全部通过后运行 `bash script/build-package.sh`，并对 `.tar.gz`、`.deb`、`SHA256SUMS` 做哈希、CLI 版本与包元数据自检。
- **`release`**：下载构建产物并复核哈希，提取 `CHANGELOG.md` 对应版本段落生成发布说明，调用 `gh release create` 发布三个资产。带 `-` 预发布后缀的标签会自动加上 `--prerelease`（不会成为 `/releases/latest`，因此不会打扰正式版应用内更新）；发布后会回读 GitHub API 与重新下载资产校验，确保与应用内更新器契约一致。

如需在不推送新标签的情况下验证流水线，可在 GitHub **Actions → release → Run workflow** 中手动指定已有标签并勾选 **dry_run**（只构建与校验，不创建 Release）。

## 6. 目录与提交约定

- 所有新 crate 必须放在 `src/` 下，并在根 `Cargo.toml` 的 `[workspace] members` 中登记。
- 测试代码统一放在 `test/tests/`。
- 临时脚本、截图放在 `tmp/`（已加入 `.gitignore` 的 `tmp/screenshots/` 等路径请勿提交）。
- 修改公开行为后，同步更新 `doc/usage/` 和 `doc/dev/` 中的相关文档。

下一篇：[02 整体架构](02-architecture.md)
