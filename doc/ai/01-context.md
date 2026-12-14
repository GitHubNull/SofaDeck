# AI 01 项目上下文与硬性约束

本文是 AI 编程代理进入 SofaDeck 仓库后的**第一份必读上下文**。开始任何编码任务前，请依次阅读 `AGENTS.md` → 本文 → `02-module-map.md` → `03-workflows.md`。

## 1. 项目使命与当前状态

- **目标**：用 Rust + `gpui-kit` 复刻 [MoteDeck](https://github.com/HZDavy/MoteDeck) 的功能，把 Google Chromecast Voice Remote 变成 PC 快捷键面板。
- **参考仓库**：用户克隆在 `tmp/ref/MoteDeck`。仅用于核对功能行为（默认映射、手势时序、动作类型），**严禁修改或删除 `tmp/ref/` 下的任何文件**。
- **实现原则**：功能对齐即可，**不照搬 Python 实现路径**。SofaDeck 采用 Rust 类型系统与 trait 抽象重新设计。
- **当前里程碑（v0.4.x）**：支持本机 **Linux Mint（Cinnamon / X11 会话）**，路线图批次 A–F 已全部落地（v0.4.3 待发布确认）。
- **已完成验证**：
  - `cargo build --workspace`、`cargo test --workspace`、`cargo clippy --workspace --all-targets` 全部通过。
  - GUI 在 Linux Mint X11 下可正常启动并追踪前台窗口；托盘基于 `ksni 0.3.9`（StatusNotifierItem）。
  - 真机硬件 Chromecast Remote（MAC `47:54:51:1D:0F:F6`，`18d1:9450`）已完成按键捕获、ATVV 语音键桥接、▣=`KEY_TV(377)` 校准、语音落 WAV（含短按锁存）、真实 PipeWire / SenseVoice 离线解码与 BAS 电量读取（100%）；最新状态见 `doc/ai/handover/`。

## 2. v0.4 范围边界

### 已交付（v0.1 – v0.4.3）

1. 单击 / 双击（300ms）/ 长按（550ms）手势。
2. 键盘组合键模拟、鼠标移动 / 点击 / 滚轮 / 侧键 / 长按按住、启动外部应用、关闭窗口与聚焦输入、组合动作（Composite）。
3. 按前台应用（X11 `_NET_ACTIVE_WINDOW`）自动切换稀疏覆盖布局。
4. 版本化 YAML 配置（`key_bindings.yaml`、`app_profiles.yaml`、`keycodes.yaml`、`settings.yaml`）+ 原子写入 + Fail-closed 动作解析 + 导入导出与自动备份 + 单实例唤起。
5. 五页 GPUI 设置界面：设备 / 按键映射 / 应用布局 / 设置 / 关于。
6. CLI 调试工具：`scan` / `listen` / `learn` / `run` / `watch` / `inject-test` / `config-path` / `export*` / `import*` / `model-download` / `asr-test`。
7. 语音键经 ATVV GATT 通道触发（`atvv.rs`）。
8. **ATVV 语音音频采集（v0.3.x）**：RX（`ab5e0003`）订阅 → 134B 帧重组与重同步 → IMA/DVI ADPCM 解码 → 定稿 DSP 链 → WAV 落盘（`src/platform-linux/src/voice/`），默认关闭。
9. **系统托盘与开机自启（v0.3.x）**：`ksni` SNI 托盘（关窗最小化/显示/退出）、`--minimized` 启动参数、XDG autostart desktop 文件（`autostart.rs`）。
10. **多语音槽位与短按锁存（v0.4.1）**：`voice_slots`、`VoiceGestureLatch`、`AtvvMicController`（`MIC_OPEN`/`MIC_CLOSE`/20s 保活）、`voice_mode_cycle`、多出口路由 `voice/routing.rs`。
11. **虚拟麦克风与本地离线 ASR（v0.4.2）**：`vmic.rs`（`module-pipe-source` + FIFO 实时流）、`asr/`（SenseVoice int8 三源 SHA-256 下载 + `sherpa-onnx` 本地识别）、`x11_text.rs`（X11 Unicode 键码上屏，不占剪贴板）。
12. **遥控器电量与检查更新（v0.4.3）**：`battery.rs`（复用 ATVV `bluer::Device` 读取 BAS `0x180F`/`0x2A19`，10–120s 退避）、`update.rs`（GitHub Releases 每日/手动检查、NativeTls + 环境代理、403/404 分类、`SHA256SUMS` 强制校验下载，仅提示不自动替换）。

### 明确推迟 / 排除（不要提前实现）

- Windows 生态（Quicker/OpenMexia/Vokie/TSF/驱动管理）、UIA 元素导航、小米多遥控器、自动替换运行中二进制。
- Windows / macOS 平台后端：仅保持 `sofadec-core` / `sofadec-platform` 跨平台纯净，**不要**创建空的 `platform-windows` 目录或引入 `#[cfg(windows)]` 死代码。
- 已定稿 DSP 文件 `voice/{dsp,noise,plosive,deesser}.rs`：禁止修改。

## 3. 硬性目录规范（用户强制要求）

| 目录 | 允许内容 | 禁止事项 |
| --- | --- | --- |
| `src/` | 所有源码 crate：`platform`、`core`、`platform-linux`、`engine`、`cli`、`app` | 禁止在仓库根目录新建 crate |
| `test/` | 所有测试：`test/tests/*.rs`（crate 名 `sofadec-tests`） | 禁止在各 crate 内散落大型集成测试文件 |
| `script/` | udev 规则、`install.sh` 等辅助脚本 | — |
| `doc/` | `usage/`（01–09）、`dev/`（01–10）、`ai/`（01–03）按由简入繁编号；跨会话转交文档集中在 `ai/handover/` | 禁止随意新增未编号文档或将转交文档散放到其他目录 |
| `tmp/` | 截图、日志、一次性调试脚本 | `tmp/ref/MoteDeck` 严禁改动；`tmp/` 产物禁止提交 |
| 根目录 | 仅 `README.md`、`AGENTS.md`、`LICENSE`、`DISCLAIMER.md` 及 Cargo/rust-toolchain/`.gitignore` 配置 | 禁止堆放临时文件 |

## 4. 工具链与依赖版本约束

- **Rust `1.100.1`**（`rust-toolchain.toml` 锁定）：
  - `gpui-pre 0.3.16` 使用 `str::trim_prefix_suffix`，`gpui-fast` 使用 `drop_guard`。
  - 本机 `CARGO_HOME=/home/wgh/dev_env/rust/cargo`（registry 镜像为清华 tuna）。安装命令：
    ```bash
    RUSTUP_DIST_SERVER=https://mirrors.ustc.edu.cn/rust-static rustup toolchain install 1.100.1 --profile minimal --component rustfmt,clippy
    ```
  - 注意：根 `Cargo.toml` 中 `[workspace.package] rust-version = "1.85"` 仅为元数据，实际编译必须使用 `1.100.1` 工具链。
- **`gpui-kit = "=0.13.0"`**：精确锁定。升级前必须全量回归无头 UI 测试与真机目视检查。
- **关键 crate**：`evdev 0.13`、`x11rb 0.13`、`inotify 0.11`、`async-channel 2`、`directories 6`、`serde 1`、`serde_json 1`（GitHub Releases JSON）、`bluer 0.17`、`tokio 1`、`thiserror 2`、`ksni 0.3.9`、`hound 3.5`、`sherpa-onnx =2.0.4`、`ureq 3.6`（须显式 `TlsProvider::NativeTls`）、`sha2 0.10`。

## 5. 五条不可破坏的设计不变量

1. **非对称键码约束**：
   - 捕获走内核 evdev（`EVIOCGRAB`），可接收任意 `u16` 键码（如 `KEY_TV = 377`、`KEY_VOICECOMMAND = 582`）。
   - uinput 注入键码**必须 ≤ 247**（`MAX_X11_SAFE_EVDEV_CODE`），因为 X11 keycode = evdev + 8 且上限 255。
2. **Fail-closed 配置解析**：
   - `Action::deserialize` 遇到未知 `kind`、类型错误或语义非法载荷时，必须降级为 `Action::Disabled`，绝不能导致整个 YAML 解析失败。
3. **稀疏覆盖（三态语义）**：
   - 缺省 / `None` = 继承全局；`Some(Action::Disabled)` = 显式屏蔽；其他 `Some(action)` = 覆盖。
   - 修改 `ButtonBindings::overlaid_with` 或 `Router` 时必须保持此语义。
4. **手势时序常量**：
   - 双击窗口 300ms；长按阈值 550ms；长按触发后抑制单击。
   - 无次级手势的按键类动作（`action.is_key_hold()`）按下即 `HoldStart`、松开 `HoldEnd`（交给 OS autorepeat）。
   - 最长保持 10s 看门狗强制释放；`MouseMove` 长按重复间隔 50ms。
5. **UI 线程安全**：
   - GPUI `Entity` 只能在 UI 线程更新。
   - 引擎 → UI：`async-channel`（容量 256，`try_send` 非阻塞）。
   - UI → 引擎：`std::sync::mpsc`（`EngineCommand`）。
   - 对话框闭包中必须先 `let entity = cx.entity();`，再 `entity.update(cx, ...)`。

## 6. 已知环境坑（宿主机实测）

- **X11 Grab 吞掉合成点击**：本机运行了 `rustdesk --server` 等远程控制进程，持有 X11 Grab（`FocusIn` mode = `NotifyWhileGrabbed`）。`xdotool click` / 桌面自动化工具的鼠标点击会被吞掉（`xev` 收不到 `ButtonPress`，但 hover 正常）。**不要杀掉用户的远程控制进程**；UI 自动化验证请使用 `gpui-kit` 的 `test-support` 无头测试。
- **链接体积**：`gpui` 默认 dev debuginfo 会使二进制超过 800MB。跑无头 UI 测试时推荐加 `CARGO_PROFILE_DEV_DEBUG=0` 加速链接。

下一篇：[AI 02 模块地图与 API 索引](02-module-map.md)
