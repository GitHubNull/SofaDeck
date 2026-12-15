# 09 虚拟麦克风与本地语音识别（v0.4.2）

本篇介绍批次 D（虚拟麦克风）与批次 E（本地离线 ASR + X11 文字上屏）的实现结构、线程模型与关键约束。使用方式见 [usage/08](../usage/08-virtual-mic-and-asr.md)。

## 1. 虚拟麦克风（`platform-linux/src/vmic.rs`）

```text
CaptureWorker::fanout_chunk ──mpsc::SyncSender<PcmChunk>(32)──► sofadec-vmic 线程
                                                                    │
                                              LinearResampler(8k/16k → 16k)
                                                                    │ s16le LE bytes
                                                                    ▼
                                              $XDG_RUNTIME_DIR/sofadec/mic.fifo
                                                                    │
                                              pactl module-pipe-source (PipeWire/Pulse)
```

- **模块生命周期**：`VirtualMic::start` 先 `create_fifo`（拒绝覆盖已存在的非 FIFO 文件），再经 `PactlRunner::load_pipe_source` 调用 `pactl load-module module-pipe-source source_name=<sanitized> file=<fifo> format=s16le channels=1 rate=16000 source_properties="device.description=\"SofaDeck Microphone\" device.class=microphone media.name=<sanitized> node.driver=false priority.driver=0"`。
  - **`source_properties` 语法与引号**：`libpipewire-module-pipe-tunnel` 经 PulseAudio `module_args_add_props` 解析，使用 **PulseAudio proplist 语法**（`key=value` 空格分隔），**不是 SPA JSON `{ }`**；整个值必须用双引号包裹并转义内层双引号，否则 `pactl` 会按空格拆断含空格的 description。
  - **WirePlumber 状态隔离**：`module-pipe-source` 默认硬编码 `media.name="pipe"`，WirePlumber `restore-stream` 以 `Audio/Source:media.name:pipe:*` 为键恢复共享状态（实测所有未指定 `media.name` 的管道源会被恢复为 `mute=true`、88% 音量）。指定唯一 `media.name=<source_name>` 并在加载后依次调用 `set_source_mute(name, false)` 与 `set_source_volume(name, 100)`，保证每次启动可用且状态独立。
  - **音频图时钟防抢占**：PipeWire 隧道默认 `node.driver=true priority.driver=50000`，当 Cinnamon 声音设置的电平表（peak-detect monitor）attach 时，16kHz FIFO 会抢占 48kHz 桌面音频图时钟，引发 RT `on_timeout`/重同步卡死。显式设置 `node.driver=false priority.driver=0` 后由桌面默认设备继续驱动时钟。
  - **`pactl` 超时兜底**：所有 `pactl` 调用经 `run_command_with_timeout("pactl", args, PACTL_TIMEOUT = 3s)` 执行（`try_wait` 每 20ms 轮询，超时 `kill` + `wait`），防止声音服务器卡顿时无限阻塞引擎线程。
  - **模块 ID 必须用 `u32`**：PipeWire 返回的模块号可能 ≥ 2³¹（实测 `536870915`）。
  - `Drop` / `stop` 顺序：置 `stop` 标志 → 丢弃 `tx` → `join` 写线程 → `unload_module(id)` → 删除 FIFO。
- **FIFO 打开与写入**：写线程每轮循环开头若 `writer.is_none()` 就用 `libc::open(O_WRONLY | O_NONBLOCK | O_CLOEXEC)` 尝试打开（避免无读者时永久阻塞，PipeWire 在模块加载后立即 attach 读端），打开后用 `fcntl(F_SETFL, 0)` 恢复阻塞写；写失败（读者断开）则置空等待重连。
- **非阻塞实时分发**：`voice/routing.rs::fanout_chunk` 用 `try_send` 推入容量 32 的 `SyncSender`，满/断开仅记 `debug` 丢弃，绝不阻塞 ATVV 解码线程。`mode == Vmic` 且 `has_vmic()` 时跳过 `postprocess` 落盘链，直接流式输出；`route_finished` 返回 `FinishedRoute::VmicStreamed`，发静默 `Discarded` 复位锁存、不写 WAV。
- **流式重采样（`voice/resample.rs`）**：`LinearResampler` 仅保存 `(from_rate, to_rate, out_index, total_in, prev_sample)` O(1) 状态。线性插值位置 `pos = out_index * from_rate`，每个分片暂扣最后一个输入样本，待下一包到达再插值，`flush` 时补齐末端；任意 BLE 分包切分的结果与一次性重采样逐位一致。

## 2. 本地离线 ASR（`platform-linux/src/asr/`）

默认 feature `asr` 引入 `sherpa-onnx =2.0.4`（`static`，构建脚本经 `SHERPA_ONNX_ARCHIVE_DIR` / 代理下载预编译静态库）；`--no-default-features` 时 `create_sense_voice` 返回明确错误，其余下载/管理能力仍可编译。

### 2.1 模型管理（`asr/model.rs`）

- 固定文件与哈希：`tokens.txt`（315,894 B）与 `model.int8.onnx`（239,233,841 B），内置 SHA-256 常量；`MODEL_BASE_URLS` 按 `hf-mirror.com` → `ModelScope` → `huggingface.co` 排列。
- `ModelFetcher` trait：`fetch(url, dest_part, expected_sha256, on_bytes)`。`UreqFetcher` 使用 `ureq 3.6`（`default-features = false, features = ["native-tls"]`）+ `Proxy::try_from_env()`。
  - **关键坑**：`ureq 3.6` 的 `TlsProvider::default()` 硬编码为 `Rustls`，与启用 feature 无关！仅开 `native-tls` 时必须在 `Agent::config_builder().tls_config(TlsConfig::builder().provider(TlsProvider::NativeTls).build())` 显式指定 provider，否则 HTTPS 请求运行时 panic（`provider is Rustls but feature is not enabled: rustls`）。
- `install_model`：已有文件先校验 SHA-256，匹配则跳过；否则写 `<name>.<ext>.part`，边读边算 SHA-256，校验通过才 `fs::rename` 原子落盘；任一步失败/取消都会清理 `.part` 并尝试下一源或返回 `AsrError::Cancelled`。

### 2.2 识别 worker（`asr/mod.rs` + `asr/recognizer.rs`）

- `spawn_asr_worker_with(settings, factory, on_outcome)` 启动独立 `sofadec-asr` 线程，持有两条 `std::sync::mpsc` 通道：`utt_rx`（语音包）与 `ctrl_rx`（`UpdateSettings` / `Shutdown`）。
- **后台预热与热更新**：引擎在启动及 `apply_settings` 时，若存在已启用且 `mode == Asr` 的槽位则调用 `AsrHandle::warmup()`，在 worker 线程提前执行 `factory.create`（`warmup_attempted` 防重试风暴，设置变更时重置）；未预热时首条非空 `Utterance` 才懒加载；预热失败仅记 `debug`，真实语音到达时仍会重试并向 UI 上报错误。
  - **竞态修复**：worker 阻塞在 `utt_rx.recv_timeout(100ms)` 时，若先收到 `UpdateSettings` 紧接着收到语音包，`recv_timeout` 会先返回语音包。因此在处理每个语音包前必须再次调用 `apply_controls` 排空 `ctrl_rx`，否则会用旧语言/旧参数识别。
- `SherpaRecognizer::transcribe`：空样本直接返回 `AsrError::NoSpeech`；非 16kHz 先经 `resample_to_16k` 重采样，i16 归一化到 `[-1, 1]` 后 `accept_waveform` + `decode`，空结果同样归为 `NoSpeech`。
- **低延迟路径**：`voice/mod.rs::finish_session` 在 `Asr` 且 `has_asr()` 时跳过 `postprocess`（落盘 WAV 母带链在 debug 构建下每 4 秒音频耗时约 0.57s，长句达 1.3–2.0s，且会改变 SenseVoice 所需的原始声学动态）；仅 `Record` 或 ASR 回退 WAV 时才执行 `postprocess`。

### 2.3 离线识别纠正（`asr/correct.rs`）

- **为什么不改模型 / 不用热词**：对照实验表明 int8 与 fp32（937 MB）模型对「复测 → 复制」的误识别几乎一致，根因是 SenseVoice Small 语言先验叠加蓝牙 ADPCM 高频摩擦音损失；sherpa-onnx 的热词（`modified_beam_search`）仅支持 Transducer，不支持 SenseVoice CTC。官方 `HomophoneReplacer` 虽支持 SenseVoice，但编译 `replace.fst` 依赖 Python `pynini` + OpenFst，不适合分发给终端用户。
- **纯 Rust 词库匹配**：内嵌官方 `hr-files/lexicon.txt`（`assets/asr_lexicon.txt`，66,395 个唯一词条，413 个有效音节主体，最长词 10 字，`ü` 统一记为 `v`，所有词条带 1–5 声调），`OnceLock<Lexicon>` 懒加载为 `HashMap<&'static str, &'static str>` + 音节主体 `HashSet`，运行时零 IO、零额外下载。
- **三种规则编译（`TextCorrector::new`）**：
  1. 含 CJK 的 `from`：逐字查词库得到拼音模式；若 `to` 也是纯中文且读音不同，则把 `to` 的拼音也加入 `patterns`（例如「复制没有问题 => 复测没有问题」同时匹配 `fu4zhi4...` 与 `fu4ce4...`）。若含词库未收录字则降级为字面替换。
  2. 纯 ASCII 拼音 `from`（如 `fu4ce`、`fu4 zhi4`、`lv3 xing2`）：先按声调数字切段，再用 DP 最长匹配把无声调部分拆成合法音节（`tone: None` 匹配任意声调）。
  3. 其余非中文 `from`：ASCII 规则做大小写不敏感字面替换，非 ASCII 做精确替换。
- **应用顺序与边界**：`apply` 先执行字面替换，再对文本做 CJK 连续段切分（非 CJK 字符作为匹配边界，不跨标点/空格匹配），段内按 ≤10 字最长词优先消歧多音字（如「长沙 `chang2 sha1`」「重庆 `chong2 qing4`」），逐字记录 `(byte_range, Syllable)`；规则按模式长度降序做非重叠最长匹配，命中后用原文字节区间整体替换，未命中区间原样保留。单句开销 <0.1ms。
- **热更新**：`AsrControl::UpdateSettings` 比较剔除 `corrections` 后的配置：若仅规则变化，调用 `SpeechRecognizer::set_corrections` 原地重建 `TextCorrector`，**不重载 SenseVoice 模型**；语言/线程/ITN/模型目录变化才置空识别器重新加载。

## 3. X11 Unicode 文字上屏（`platform-linux/src/x11_text.rs`）

- **键码映射**：`\n`/`\r` → `XK_Return (0xff0d)`，`\t` → `XK_Tab (0xff09)`，可打印 ASCII 直接用码点，其余 Unicode 字符映射为 `0x0100_0000 | codepoint`。
- **实时键表与安全借用（`select_scratch_keycodes`）**：
  1. 每次 `type_text` 重新调用 `get_keyboard_mapping`，不缓存旧键表（避免上一句改键污染后续规划）；`unshifted_keycode_map` 扫描第 0 列（无修饰键），已有键码直接复用（`KeyAction::Existing`），并加入 `protected` 防止被借用。
  2. 需要重映射的 Unicode 字符优先使用全零空闲键码；空闲行不足时，实时查询 `query_keymap`（排除正被物理按下的键）与 `get_modifier_mapping`（排除 Shift/Ctrl/Alt/Super 等修饰键），从高键码向低键码借用最多 4 个安全键码（`KeyAction::Remap`）。纯 ASCII 输入不依赖可借用键码。
- **合批注入与逐批原值还原**：`X11TextInjector::connect` 校验非 Wayland 且 XTEST ≥ 2.2 可用。`type_text` 将连续 `Remap` 按最多 `scratch.len()`（4 个）合批——`plan_text_with_scratch` 轮转分配保证批内键码互不相同，可先备份原 keysym 行，再连续发出整批 `change_keyboard_mapping`，仅对最后一个 `VoidCookie` 调 `.check()` 做一次同步；随后逐键发送 XTEST `fake_input`（间隔 2ms，检查错误），**每批结束立即把借用的键码恢复为原始 keysym 行**（绝不清零覆盖系统原有 `XF86*` 映射），`Drop` 也会兜底还原。**全程不读写剪贴板**。

## 4. 引擎与 UI 接线

- **引擎（`engine/src/asr.rs`）**：`Engine::start_asr_pipeline` 把 `AsrOutcome` 经 `InternalEvent::AsrCompleted` 送回主循环；`apply_settings` 调用 `reconcile_vmic()` 与 `sync_asr_settings()`。
  - 识别成功且 `settings.asr.inject_text == true` 时，懒初始化 `X11TextInjector`（失败置 `text_injector_failed` 防止每句重连报错），注入结果随 `EngineEvent::AsrText { button, text, injected }` 发出；`NoSpeech` 发空文本，其余错误走 `EngineEvent::Error`。
  - `Shutdown` 时依次释放 `vmic`、`asr`、`text_injector`（触发键码还原与 FIFO/模块清理）。
- **UI（`src/app/`）**：
  - `app.rs` 仅保留状态与配置提交；`Render` 拆至 `view.rs`；语音槽位、虚拟麦克风与 ASR 设置/模型下载动作集中在 `voice_actions.rs`。
  - 模型下载在 `sofadec-asr-download` 线程执行，经 `async_channel` 回传 `DownloadProgress` / `Done`；`asr_download_cancel: Option<Arc<AtomicBool>>` 在工作线程真正退出（收到 `Done`）后才清空，防止重复点击并发写同一 `.part`。
  - `EngineEvent::AsrText` 更新「最近识别」；未上屏时经右下角通知展示文本。虚拟声卡启动失败时自动把开关回退为 `false` 并落盘。
  - `pages/asr_corrections.rs`：ASR 卡片「识别纠正规则」摘要行与多行 `Textarea` 编辑对话框（`每行 from => to`，支持 `#` 注释与空行），保存经 `set_asr_corrections` → `sync_voice_settings` 归一化、持久化并推送 `EngineCommand::UpdateSettings`。

## 5. 测试入口

- `test/tests/vmic.rs`：源名清洗与 `pactl` 参数、重采样分包等价性、FIFO 回环与 Drop 清理、失败路径安全、`VmicStreamed` 路由、引擎级无 WAV 流式输出；`#[ignore]` 真实 PipeWire 生命周期测试。
- `test/tests/asr_model.rs`：模型状态检查、三源回退与 `.part` 清理、本地 HTTP `UreqFetcher` 哈希校验、固定哈希格式。
- `test/tests/asr_routing.rs`：worker 懒加载、仅改纠正规则热更新不重建识别器、语言变更重建与设置竞态、引擎 ASR 会话上屏/仅显示/空语音/模型缺失；`#[ignore]` 真实 SenseVoice 解码与纠正测试（`SOFADEC_TEST_WAV` + 可选 `SOFADEC_TEST_CORRECTION="from=>to"`）。
- `test/tests/asr_correct.rs`：拼音解析（带/不带声调、`ü`/`u:`）、中文规则同音变体与目标读音双匹配、多音字词组消歧、长规则优先、非 CJK 边界阻断、ASCII 大小写不敏感与字面回退。
- `test/tests/asr_latency.rs`：worker 后台预热复用与失败重试、ASR 投递逐位保持原始解码 PCM（跳过 WAV 母带处理）而 `Record` 仍正常归一化响度。
- `test/tests/x11_text.rs`：keysym 映射、空闲/借用键码筛选（排除按下键/修饰键/受保护键）、全满键表轮转规划；`#[ignore]` 真实 X11 隔离自聚焦窗口连续两句中文上屏键码序列断言与键表零残留校验。
- `test/tests/ui_voice.rs`：无头 GPUI 测试虚拟麦克风开关失败回退、ASR 卡片全控件持久化/模型删除/最近识别展示、纠正规则文本解析与对话框新增/取消持久化。
- 可视化自检：`cargo run -p sofadec-app --example settings_preview -- --scroll 2400`（隔离临时配置，不启动引擎/托盘）。

上一篇：[08 系统托盘与开机自启](08-tray-and-autostart.md) · 下一篇：[10 遥控器电量与检查更新](10-battery-and-updates.md) · 返回：[README](../../README.md)
