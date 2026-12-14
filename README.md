<p align="center">
  <img src="doc/assets/banner.png" alt="SofaDeck — 把蓝牙电视遥控器变成电脑的快捷键面板" width="100%" />
</p>

<h1 align="center">
  <img src="doc/assets/icon.png" alt="SofaDeck 图标" width="48" />
  SofaDeck
</h1>

把蓝牙电视遥控器变成电脑的快捷键面板。使用 **Rust + [GPUI Kit](https://github.com/longbridge/gpui-component)** 构建，功能参考 [MoteDeck](https://github.com/HZDavy/MoteDeck)。

> **当前版本**：v0.4.4
> **已支持平台**：Linux Mint / Ubuntu（X11 会话，如 Cinnamon）
> **首发适配硬件**：Google Chromecast Voice Remote（USB VID:PID `18d1:9450` / `18d1:9451`）
> **架构预留**：Windows、macOS 平台后端（`VoiceCapture`、`TrayIcon`、`AutoLaunch` 已在 Linux 落地）。

## 功能特性

- **三种按键手势**：每个遥控器按键均可独立配置 **单击**、**双击**（300ms 窗口）、**长按**（550ms 触发）。
- **丰富的动作类型**：
  - 模拟键盘组合键（如 `Ctrl+C`、`Alt+F4`、`Ctrl+Shift+T`）与常用导航键。
  - 系统音量控制（音量 + / − / 静音）、播放 / 暂停。
  - 模拟鼠标左 / 中 / 右 / 侧键 X1 / X2 单击、滚轮上下、相对位移，以及长按专属的鼠标按住拖拽。
  - 启动本地应用程序或命令；通过 X11 `WM_DELETE_WINDOW` 正常关闭前台/指定进程窗口；发送聚焦快捷键或点击绝对坐标。
  - 组合动作（顺序执行多个步骤，最多 20 步；启动应用后等待 1.2s，其余步间 0.12s）。
- **按应用自动切换布局（App Profiles）**：根据前台窗口的进程名（`/proc/<pid>/comm`）或 `WM_CLASS` 自动套用不同的按键映射；未覆盖的按键自动继承全局默认。
- **配置导入导出与备份**：完整配置包与单个应用布局均可导出为 YAML 或从 YAML 导入，导入前自动备份到 `~/.config/sofadec/backups/`；支持 CLI 与图形界面（含无 portal 路径降级）。
- **单实例运行**：同一用户仅允许一个图形实例，重复启动自动唤起已最小化的主窗口。
- **内核级独占捕获与注入**：通过 Linux `evdev`（`EVIOCGRAB`）直接读取遥控器，避免与桌面媒体键冲突；通过 `uinput` 注入虚拟键盘/鼠标事件。
- **语音键触发（ATVV 桥接）**：Chromecast 语音键不走标准 HID 通道，SofaDeck 通过 ATVV GATT 私有通道自动握手并捕获按下/松开事件，可像普通按键一样绑定任意动作。
- **多语音槽位与短按锁存（v0.4.1）**：可为「语音」或其他按键配置独立语音槽位（本地录音 / 语音识别 / 虚拟麦克风三种模式）；支持短按（<550ms）锁存继续说话、再按一次结束，长按松手即停；`voice_mode_cycle` 动作可一键循环切换出口模式并落盘。
- **语音采集与本地 DSP**：订阅 ATVV RX 通道（`ab5e0003`，优先 `AcquireNotify`），协商 ATVV v1.0（回退 v0.4）并连续解码 IMA ADPCM；经去轰鸣/辅音 EQ/低架厚度/响度均衡、STFT 谱降噪、双路径喷麦与过载抑制、去齿音与前视限幅后落盘为本地 16kHz 单声道 WAV；与按键绑定并行，默认关闭。
- **虚拟麦克风（v0.4.2）**：经 `pactl module-pipe-source` + 私有 FIFO 将遥控器麦克风变成系统音源 `sofadec_mic`（实时流式重采样至 16kHz，低延迟、不落盘 WAV），供会议软件、浏览器与 OBS 直接选用；退出自动卸载清理。
- **本地离线语音识别与文字上屏（v0.4.2）**：内置 SenseVoice int8 模型（`sherpa-onnx`，三源镜像下载 + SHA-256 校验），支持中/英/日/韩/粤语离线识别；经 X11 Unicode 键码重映射直接上屏到当前窗口（不占用剪贴板），亦可仅弹通知；内置 6.6 万词纯 Rust 拼音纠正规则，可消除固定搭配的同音误识别；模型未就绪自动回退 WAV。
- **系统托盘与开机自启（v2）**：基于纯 Rust `ksni`（StatusNotifierItem）实现托盘图标、关窗最小化与菜单退出；支持 XDG autostart 登录自启（`--minimized`）。
- **遥控器电量显示（v0.4.3）**：经蓝牙标准 Battery Service（`0x180F`/`0x2A19`）读取遥控器电量，顶栏胶囊与设备页进度条展示（≤20% 红色警示），不支持的遥控器优雅显示「不可用」，瞬时故障自动退避重试。
- **检查更新（v0.4.3）**：每日自动 + 手动检查 GitHub Releases（自动读取 `HTTPS_PROXY`/`HTTP_PROXY`），语义化版本比较；下载强制校验 `SHA256SUMS`，仅提示与下载、绝不自动替换程序。
- **蓝牙断连自动恢复**：基于 `inotify` 监听 `/dev/input`，遥控器休眠唤醒或重连后自动重新捕获。
- **原子化 YAML 配置**：配置文件带版本号，采用临时文件 + `fsync` + `rename` 原子写入；未知动作类型自动降级为“禁用”（fail-closed），不会导致整个配置损坏。
- **图形化设置界面**：设备状态、可视化遥控器按键映射、应用布局管理、通用设置（托盘/自启/录音存储/语音槽位/配置备份恢复）、关于页面，修改即时生效并落盘。

## 快速开始

### 1. 环境要求

- Linux X11 桌面会话（v1 暂不支持 Wayland 下的按应用切换布局）。
- Rust 工具链：**1.100.1**（见 `rust-toolchain.toml`，因 `gpui-pre 0.3.16` 需要较新的编译器特性）。
- 系统依赖：`evdev` / `uinput` 内核支持、X11、`pkg-config`、`libx11` / `libxkbcommon` / `libudev` 开发库（Linux Mint 通常已预装）。

### 2. 安装权限（udev + 用户组）

```bash
sudo bash script/install.sh
```

该脚本会安装 `script/61-sofadeck.rules`（序号早于 `73-seat-late.rules`，确保蓝牙休眠重连后 `uaccess` 依然生效）、加载 `uinput` 模块，并将当前用户加入 `uinput` 和 `input` 用户组。**执行后请注销并重新登录**，使组权限生效。

可先运行 `sudo bash script/install.sh --dry-run` 预览将要执行的操作。

### 3. 配对遥控器

1. 确保遥控器电量充足，同时长按 **【返回】+【主页】** 约 5 秒，直到指示灯闪烁进入配对模式。
2. 在系统蓝牙设置（如 Blueman）中扫描并配对 **Chromecast Remote**。
3. 验证设备识别：
   ```bash
   cargo run -p sofadec-cli -- scan
   ```

详细步骤见 [doc/usage/02-pairing.md](doc/usage/02-pairing.md)。

### 4. 构建与运行

```bash
# 启动图形界面
cargo run -p sofadec-app

# 或无界面运行引擎
cargo run -p sofadec-cli -- run
```

## CLI 命令速查

| 命令 | 作用 |
| --- | --- |
| `sofadec scan` | 列出匹配到的 Chromecast 遥控器输入节点 |
| `sofadec listen` | 实时打印解码后的逻辑按键 |
| `sofadec learn` | 打印原始 evdev 键码（用于核对或添加键码映射） |
| `sofadec run` | 启动完整的后台映射引擎 |
| `sofadec watch` | 打印 X11 前台窗口变化（用于排查应用布局匹配） |
| `sofadec inject-test` | 验证 `uinput` 注入权限（发送一次 Ctrl+Shift 轻点与 10px 鼠标微移） |
| `sofadec config-path` | 打印并初始化用户配置目录 |
| `sofadec export <path>` / `import <path>` | 导出 / 导入完整配置包（导入前自动备份） |
| `sofadec export-profile <id> <path>` / `import-profile <path>` | 导出 / 导入单个应用布局 |
| `sofadec model-download` | 下载并 SHA-256 校验本地 SenseVoice 离线识别模型 |
| `sofadec asr-test <wav>` | 用本地模型离线识别指定 WAV（仅打印文本，不上屏） |

## 目录结构

```text
SofaDeck/
├── src/                    # 所有 Rust 源码（Cargo workspace 成员）
│   ├── platform/           # 平台抽象 trait 与共享类型
│   ├── core/               # 纯逻辑：手势、映射、路由、原子配置
│   ├── platform-linux/     # Linux 实现：evdev、uinput、X11、inotify、ATVV 语音/音频、托盘、自启
│   ├── engine/             # 运行时引擎（事件循环、动作执行器、语音采集管线）
│   ├── cli/                # 命令行前端（sofadec）
│   └── app/                # GPUI Kit 图形界面（sofadec-app）
├── test/                   # 集成测试与无头 UI 测试（sofadec-tests）
├── script/                 # udev 规则、模块配置与安装脚本
├── doc/
│   ├── usage/              # 使用文档（由简入繁 01 → 09）
│   ├── dev/                # 面向人类的开发维护教程（01 → 10）
│   └── ai/                 # 面向 AI 编程代理的维护文档（01 → 03 + handover/ 转交记录）
└── tmp/                    # 临时文件与截图（不提交到版本库）
```

## 文档导航

- **使用文档**：
  - [01 安装与权限](doc/usage/01-install.md)
  - [02 配对与连接](doc/usage/02-pairing.md)
  - [03 按键映射与手势](doc/usage/03-keybinding.md)
  - [04 按应用切换布局](doc/usage/04-app-profiles.md)
  - [05 语音采集（按住说话）](doc/usage/05-voice-capture.md)
  - [06 系统托盘与开机自启](doc/usage/06-tray-and-autostart.md)
  - [07 配置导入导出与备份](doc/usage/07-config-import-export.md)
  - [08 虚拟麦克风与本地离线语音识别](doc/usage/08-virtual-mic-and-asr.md)
  - [09 遥控器电量与检查更新](doc/usage/09-battery-and-updates.md)
- **开发维护教程（人类）**：
  - [01 开发环境搭建](doc/dev/01-getting-started.md)
  - [02 整体架构](doc/dev/02-architecture.md)
  - [03 核心手势与映射逻辑](doc/dev/03-core-gesture.md)
  - [04 Linux 平台层](doc/dev/04-platform-linux.md)
  - [05 GPUI 界面层](doc/dev/05-ui.md)
  - [06 遥控器键码参考](doc/dev/06-keycodes.md)
  - [07 语音音频采集管线](doc/dev/07-voice-pipeline.md)
  - [08 系统托盘与开机自启](doc/dev/08-tray-and-autostart.md)
  - [09 虚拟麦克风与本地语音识别](doc/dev/09-virtual-mic-and-asr.md)
  - [10 遥控器电量与检查更新](doc/dev/10-battery-and-updates.md)
- **AI 代理维护指引**：
  - [AGENTS.md](AGENTS.md)
  - [doc/ai/01-context.md](doc/ai/01-context.md) · [02-module-map.md](doc/ai/02-module-map.md) · [03-workflows.md](doc/ai/03-workflows.md)
  - [任务转交记录索引（doc/ai/handover/）](doc/ai/handover/README.md)
- **版本历史**：[CHANGELOG.md](CHANGELOG.md)

## 测试

```bash
cargo test --workspace
cargo clippy --workspace --all-targets
```

测试覆盖手势状态机、配置原子写入与容错解析、动作执行器，以及基于 GPUI `test-support` 的无头 UI 交互测试。

## 开源协议与免责声明

- 本项目基于 **MIT License** 开源，详见 [LICENSE](LICENSE)。
- 本项目为第三方开源工具，与 Google、MoteDeck 作者无隶属关系。使用前请阅读 [DISCLAIMER.md](DISCLAIMER.md)。
