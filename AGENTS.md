# AGENTS.md — AI 编程代理工作指引

本文件为在 SofaDeck 仓库中工作的 AI 编程代理提供约束、导航与验收标准。开始任务前请先阅读本文件及 `doc/ai/` 下的三篇文档，并查看 `doc/ai/handover/README.md` 中的最新转交记录。

## 1. 项目目标与边界

- **目标**：用 Rust + `gpui-kit` 复刻 MoteDeck 的核心功能，将 Google Chromecast Voice Remote 变成 PC 快捷键面板。
- **当前里程碑**：v0.4.x —— 支持本机 Linux Mint（X11 会话）的 MoteDeck 功能复刻（批次 A–F 已全部落地，当前准备 v0.4.3 发布）。
- **v0.4 范围**：单击/双击/长按手势、键盘组合键与鼠标模拟、按前台应用自动切换布局、版本化原子 YAML 配置（含 `settings.yaml`）、配置导入导出与备份、单实例唤起、五页 GPUI 设置界面、ATVV 语音键触发与音频采集落 WAV、多语音槽位与短按锁存、虚拟麦克风（PipeWire/PulseAudio `module-pipe-source`）、本地离线语音识别（SenseVoice）与 X11 Unicode 上屏、系统托盘与 XDG 开机自启、BLE 电量显示（BAS `0x180F`/`0x2A19`）与 GitHub Releases 检查更新（仅提示/下载 + 强制 `SHA256SUMS` 校验）。
- **明确推迟 / 排除**：Windows 生态（Quicker/OpenMexia/Vokie/TSF/驱动管理）、UIA 元素导航、小米多遥控器、Windows/macOS 平台后端、自动替换运行中二进制。这些**不要提前实现**。
- **原则**：功能对齐即可，不照搬 MoteDeck（Python）的实现路径。已定稿 DSP 链 `voice/{dsp,noise,plosive,deesser}.rs` 禁止修改。

## 2. 硬性目录规范（用户强制要求）

1. **`src/`**：所有源码。Cargo workspace 成员必须位于 `src/<crate>` 下（`platform`、`core`、`platform-linux`、`engine`、`cli`、`app`）。
2. **`test/`**：所有测试代码。集成测试与无头 UI 测试统一放在 `test/tests/*.rs`（crate 名 `sofadec-tests`），不要在各 crate 内散落大型测试文件。所有源码/测试单文件不超过 500 行。
3. **`script/`**：辅助脚本（udev 规则、安装脚本等）。
4. **`doc/`**：文档按受众分目录、按由简入繁编号：
   - `doc/usage/`：使用文档（`01-` 至 `09-`）。
   - `doc/dev/`：面向人类的开发维护教程（`01-` 至 `10-`）。
   - `doc/ai/`：面向 AI 代理的上下文与维护流程（`01-` 至 `03-`）。
5. **`tmp/`**：截图、日志、一次性调试脚本等临时文件。`tmp/ref/MoteDeck` 是用户克隆的参考仓库，**严禁修改或删除**。
6. **根目录**：仅保留 `README.md`、`AGENTS.md`、`LICENSE`、`DISCLAIMER.md` 及 Cargo/工具链配置。

## 3. 技术栈与版本约束

- **Rust 工具链**：`1.100.1`（见 `rust-toolchain.toml`）。`gpui-pre 0.3.16` 使用了 `trim_prefix_suffix` 等新特性，低版本 Rust 无法编译。若本机默认工具链过旧，可通过 USTC 镜像安装：
  ```bash
  RUSTUP_DIST_SERVER=https://mirrors.ustc.edu.cn/rust-static rustup toolchain install 1.100.1 --profile minimal --component rustfmt,clippy
  ```
- **`gpui-kit`**：精确锁定 `=0.13.0`（默认 `gpui-pre` 后端）。升级前必须全量回归 UI。
- **关键 crate 版本**：`evdev 0.13`（注意 `KeyCode` / `EventSummary` API）、`x11rb 0.13`（含 `xtest`）、`inotify 0.11`、`async-channel 2`、`directories 6`、`serde` / `serde_yaml 0.9`（配置仅 YAML，无 JSON 兼容）、`serde_json 1`（仅用于 GitHub Releases API）、`bluer 0.17`、`tokio 1`、`thiserror 2`、`ksni 0.3.9`（无默认 features，`blocking` + `async-io`）、`hound 3.5`、`sherpa-onnx =2.0.4`（默认 `asr` feature，静态链接）、`ureq 3.6`（`default-features = false, features = ["native-tls"]`）、`sha2 0.10`。
  - **`ureq 3.6` 坑**：`TlsProvider::default()` 硬编码为 `Rustls`，仅开 `native-tls` 时必须显式设置 `.tls_config(TlsConfig::builder().provider(TlsProvider::NativeTls).build())`，否则 HTTPS 运行时 panic。

## 4. 不可破坏的设计不变量

1. **非对称键码约束**：Chromecast 遥控器部分按键的 evdev 键码 > 247，超出 X11 键码上限（255 = evdev + 8）。因此**捕获必须直接走内核 evdev 节点**，而 **uinput 注入键码必须 ≤ 247**（见 `MAX_X11_SAFE_EVDEV_CODE`）。
2. **Fail-closed 配置解析**：`Action::deserialize` 遇到未知 `kind` 或非法载荷时必须降级为 `Action::Disabled`，绝不能因单个绑定损坏导致整个 YAML 加载失败。
3. **稀疏覆盖（三态语义）**：应用布局中，槽位缺省表示“继承全局”，显式 `Action::Disabled` 表示“清除/屏蔽该键”。修改 `overlaid_with` 或 `Router` 时必须保持此语义。
4. **手势时序**：双击窗口 300ms；长按阈值 550ms；长按触发后抑制单击；无次级手势的按键类动作按下即触发、松开释放（hold）；最长保持 10s 看门狗；鼠标移动长按重复间隔 50ms。
5. **UI 线程安全**：GPUI 实体只能在 UI 线程更新。引擎通过 `async-channel` 向 UI 推送 `EngineEvent`，UI 通过 `std::sync::mpsc` 发送 `EngineCommand`；托盘命令同样经 `async-channel` 回到 UI 线程。对话框闭包中需先 `let entity = cx.entity();`，再用 `entity.update(cx, ...)`。
6. **语音采集与按键并行**：语音键按下/松开照常驱动手势，同时 ATVV RX 音频包送入独立 `CaptureWorker`；`voice_capture.enabled` 镜像是否存在已启用 `voice_slots`。录音收尾依赖 `Released` 与 600ms RX 静默超时双保险，空会话不落盘；已发 `Started` 的会话必须以 `Saved` 或静默 `Discarded` 复位锁存。
7. **语音出口降级与线程隔离**：`vmic` 实时分发必须 `try_send` 非阻塞（背压丢弃），未就绪回退 WAV；ASR worker 在处理每个语音包前必须再次排空 `ctrl_rx` 以防旧参数竞态；模型下载未经 SHA-256 校验绝不 rename 落盘。
8. **X11 Unicode 上屏还原约束**：`x11_text.rs` 每次上屏实时查询键表，借用键码须排除修饰键、按下键与本句受保护键；每批及 `Drop` 必须恢复**原始 keysym 行**，严禁缓存旧键表或将键码清零（会毁掉系统 `XF86*` 映射并导致第二句无空闲键码）。
9. **电量与更新检查约束**：BAS 电量复用 ATVV 的 `bluer::Device`，严格单字节 `0..=100`，GATT 调用带 5s 超时，断连/停止必须 `sink(None)`；更新检查先记 `last_checked_at` 再联网（每天最多一次），下载安装包前必须取得 `SHA256SUMS` 并校验通过才 rename，严禁自动替换运行中的二进制。

## 5. 常用命令

```bash
cargo build --workspace
cargo test --workspace
cargo clippy --workspace --all-targets
cargo fmt --all -- --check

# 无头 UI 测试（无需 X11，不依赖真实遥控器）
CARGO_PROFILE_DEV_DEBUG=0 cargo test -p sofadec-tests --test ui

# CLI 硬件调试
cargo run -p sofadec-cli -- scan
cargo run -p sofadec-cli -- learn
cargo run -p sofadec-cli -- watch
```

## 6. 交付前检查清单

- [ ] 所有源码改动都在 `src/` 内，测试改动都在 `test/` 内。
- [ ] `cargo test --workspace` 全部通过，`cargo clippy --workspace --all-targets` 无告警。
- [ ] 新增/修改的动作、配置字段或 CLI 命令已同步更新 `doc/usage/` 与 `doc/dev/` 对应编号文档。
- [ ] 若改动涉及 gpui API，优先查阅本地 registry 源码确认 0.13.0 签名，不要凭记忆编写 builder 方法。
- [ ] 未提交 `target/`、`tmp/` 下的临时产物或任何用户隐私配置。
