# 07 语音音频采集管线（ATVV Audio → WAV）

v1 的 ATVV 桥只转发语音键按下/松开事件；v2 在同一条 BlueZ D-Bus 会话上新增了 RX 音频通道订阅，将遥控器麦克风数据流重组、解码为 PCM 并原子落盘为 WAV。

## 1. 数据流与线程模型

```text
遥控器麦克风 ──BLE Notify(ab5e0003)──► BlueZ（优先 AcquireNotify 独立 socket，回退 StartNotify）
                                              │
                      sofadec-atvv 线程（current-thread tokio）
                      atvv.rs::listen_once（WriteOp::Command 写 TX）
                      ├─ CTL(ab5e0004): 0x08/0x00 → VoiceKeyEvent → 引擎手势
                      │               （v0.4 按住握手回写 MIC_OPEN 0x0c / AUDIO_STOP）
                      │               0x0b…       → AudioEvent::Caps → worker
                      │               0x04…       → AudioEvent::SessionStart → worker
                      │               0x0a…       → AudioEvent::Sync{seq,predictor,step_index} → worker
                      ├─ TX 命令通道: 引擎锁存/收尾 → atvv_mic.rs::AtvvMicController
                      │               → 回写 MIC_OPEN(0x0c) / MIC_CLOSE(0x0d) / 保活(0x0e)
                      └─ RX (ab5e0003): 原始包     → AudioEvent::Packet → worker
                                              │ mpsc<WorkerMsg>
                                              ▼
                      sofadec-voice 线程（CaptureWorker，std::thread）
                      VoiceDecoder:
                        v1.0: 按 frame_len 切无头帧，IMA 状态跨帧连续（0x04 复位 / 0x0a 立即复位并丢弃残缺半帧）
                        v0.4: reassemble.rs 逐字节重同步 6B 头帧，adpcm.rs 每帧独立解码
                        实时分发: routing.rs::fanout_chunk（有界 SyncSender try_send，满/断开即丢弃，绝不阻塞解码）
                        收尾: 松手后等待最多 150ms 尾包排空窗口 → dsp.rs 去直流/隆隆声 + 辅音 EQ +
                        低架 + 自动响度均衡/降噪门限/软限幅 → noise.rs STFT 谱降噪 →
                        plosive.rs 喷麦/过载抑制 → deesser.rs 去齿音 → 峰值限幅 → 首尾淡化
                        出口路由: mode=vmic 且 vmic 在线 → 实时流式输出（跳过落盘 DSP）；
                                  mode=asr 且 ASR 在线 → Utterance → sherpa-onnx → X11 上屏；
                                  否则回退 hound 原子写 WAV
                                              │ VoiceCaptureEvent（Saved / 静默 Discarded）
                                              ▼
                            Engine::handle_voice_capture_event → 复位锁存 → DeckApp 状态行
```

### 语音槽位、短按锁存与多出口路由（v0.4.1）

- **语音槽位（`SettingsDoc::voice_slots`）**：`BTreeMap<ButtonId, VoiceSlotSettings { enabled, mode: record|asr|vmic, latch }>`。`SettingsDoc::normalize()` 在 `voice_slots` 为空且旧字段 `voice_capture.enabled == true` 时迁移出 `mic` 槽位（`record` + `latch: false`），并令 `voice_capture.enabled = 任一槽位 enabled`；显式 `enabled: false` 的槽位不会被覆盖。
- **短按锁存（`core/src/voice_gesture.rs`）**：纯状态机 `Idle / Holding / Latched`，阈值 `DEFAULT_TAP_MAX = LONG_PRESS_DELAY = 550ms`（严格 `< 550ms` 且 `latch=true` 才锁存）。`Idle` 按下即 `Open`；`Holding` 短按松开为 `Latch`，长按或 `latch=false` 松开为 `Close`；`Latched` 再次按下即 `Close`（松手忽略）。
- **锁存期间的遥控器开麦保持（`platform-linux/src/atvv_mic.rs`）**：Chromecast 固件的物理按住流（HTT，`AUDIO_START [0x04, 0x03, codec, stream_id]`）会在松手（`AUDIO_STOP [0x00, 0x02]`）时立即停止推流。`Engine` 在 `Holding → Latched` 时经 `VoiceBridgeHandle` 发送 `OpenMic`，并同时向采集 worker 发送 `WorkerMsg::SetLatched(true)`；`AtvvMicController` 在无活动流且未在途请求时回写 `MIC_OPEN [0x0c, 0x00]`，遥控器随后以软件流 `AUDIO_START [0x04, 0x00, codec, 0x00]` 继续推流（解码器随 `SessionStart` 复位、PCM 拼入同一会话）。**只要 `mic_wanted == true`，收到任意原因码的 `AUDIO_STOP [0x00, reason]`（含 `0x01` 超时或 `0x02` 按键松开）都会立即清空流状态并重发 `MIC_OPEN`**，与 MoteDeck 的锁存重开行为一致。再次短按（`End`）、长按松手、超时落盘（`Saved`/`Discarded`）或断连均发送 `CloseMic` → `MIC_CLOSE [0x0d, stream_id]`（v1.0 使用完整 8 位流计数器；若在 `AUDIO_START` 前取消，迟到的软件流回包会被立即关闭）。v1.0 流每 20s（`KEEPALIVE_INTERVAL`）在音频活跃时回写 `[0x0e, stream_id]` 保活，避免超过 20s 的录音被固件强制截断。
- **锁存会话生命周期（`platform-linux/src/voice/session.rs`）**：`ActiveSession` 记录 `latched` 标志。非锁存会话在 RX 静默 600ms（`INACTIVITY_TIMEOUT`）后自动收尾；**锁存会话挂起静默收尾**（`deadline` / `is_expired` 忽略 `INACTIVITY_TIMEOUT`），仅在再次短按（`EndOfSpeech` + 150ms 尾包排空）、达到 `max_duration_secs`、关闭采集或退出时结束。这避免了 HTT→软件流重开麦间隙（实测 >600ms）或语句间自然停顿触发 `Saved`/`Discarded`，进而被 `VoiceSessionCoordinator` 误判为会话结束并关麦。解除锁存（`SetLatched(false)`）时会将 `last_packet_at` 重置为当前时间，防止历史静默立即触发超时。
- **会话协调器（`engine/src/voice_session.rs`）**：`VoiceSessionCoordinator` 强制**单所有者互斥**（一个槽位按住/锁存期间，其他语音槽位的语音边沿被忽略，普通按键映射仍并行触发）。配置热更新若移除或修改了当前 owner 的槽位，立即 `End`；`Saved` / `Discarded` / `DeviceGone` 均复位锁存。状态变化（含 `Holding → Latched`）经 `EngineEvent::VoiceSessionState` 推送给 UI。
- **出口路由（`voice/routing.rs`）**：
  - `fanout_chunk(&[i16], sample_rate)`：仅在样本非空且配置了 `vmic_tx`（`mpsc::SyncSender<PcmChunk>`）时 `try_send`；消费者滞后或断开只记 `debug` 并丢弃，绝不反压 ATVV 解码循环。
  - `route_finished(button, mode, samples, sample_rate)`：当 `mode == Asr` 且 `asr_tx` 发送成功时返回 `FinishedRoute::AsrDelivered`（不落 WAV，发静默 `Discarded` 复位锁存）；当 `mode == Vmic` 且 `vmic_tx` 在线时返回 `FinishedRoute::VmicStreamed`（实时流已在 `fanout_chunk` 推送，跳过落盘 DSP 与 WAV）；否则返回 `WavFallback` 写出 WAV。虚拟声卡与离线 ASR 详见 [09 虚拟麦克风与本地语音识别](09-virtual-mic-and-asr.md)。
  - **在途会话路由不变量**：会话进行中收到 `WorkerMsg::UpdateRouting` 会暂存到 `pending_routing`，待 `finish_session` 完成后才生效。这保证用 `voice_mode_cycle` 结束一段锁存中的 ASR 会话时，本次语音仍投递给 ASR，而不会被中途切换降级成 WAV。
- **终端事件契约**：`EndOfSpeech` 前没有任何音频包的空会话不产生任何事件；一旦发出过 `Started`，会话结束必定伴随 `Saved` 或 `Discarded`（空/短会话、被禁用中断、ASR 成功投递均为 `reason: ""` 的静默 `Discarded`，UI 不弹错误，仅用于引擎复位锁存）。
- **语音模式切换（`Action::VoiceModeCycle`）**：`Engine::cycle_voice_mode` 解析目标槽位（请求键槽位 → 当前 owner → `Mic` → 首个启用槽位），复位锁存并结束在途会话，循环 `Record → Asr → Vmic` 后原子写入 `settings.yaml`、同步 worker 配置与路由，发出 `VoiceModeChanged`（UI 右下角通知）。该动作在 `Action::validate()` 中被禁止嵌套进 `Composite`。

- **按键与音频并行**：`InternalEvent::Voice(Pressed/Released)` 与 evdev 原始按键统一进入 `Engine::handle_button_edge`，并行驱动 `VoiceSessionCoordinator` 与 `GestureEngine`；`AudioEvent` 走独立 mpsc 通道进入 `CaptureWorker`，互不阻塞。
- **高频音频订阅（`CharStream`）**：50 包/秒的 RX 音频若走 D-Bus `StartNotify`（`PropertiesChanged` 信号），在系统繁忙时会被 BlueZ/D-Bus 合并或丢弃，造成录音断续。因此 `atvv.rs` 优先调用 `ch.notify_io()`（BlueZ `AcquireNotify`，内核 ATT 直达独立 `UnixDatagram` socket，取消安全）；老版本 BlueZ 不支持时自动回退 `ch.notify()`。
- **结束双保险与尾包排空**：
  1. 引擎收到 `VoiceKeyEvent::Released` 时向 worker 发送 `WorkerMsg::EndOfSpeech`。worker 不会立即封盘，而是开启 **150ms**（`TAIL_DRAIN_WINDOW`）排空窗口，接收松手瞬间仍在蓝牙链路中飞行的尾部 RX 包，避免最后一个词被截断。
  2. 若断连导致 `Released` 丢失，非锁存会话 RX 静默超过 **600ms**（`INACTIVITY_TIMEOUT`）或任何会话超过 `max_duration_secs` 也会自动收尾保存（锁存会话不启用 600ms 静默收尾，但仍受 `max_duration_secs` 硬上限约束）。
- **空会话过滤**：按 YouTube/Netflix 等键时遥控器会补发防御性 `AUDIO_STOP`，此时没有任何音频包，worker 直接忽略；若已收到音频包但累计样本不足 257（一帧），则发静默 `Discarded { reason: "" }` 复位锁存，不产生垃圾文件。

## 2. 能力协商与采样率（ATVV v1.0 优先，v0.4 回退）

附着并订阅 CTL/RX 后，主机向 TX（`ab5e0002`，仅支持 `WriteOp::Command` 无响应写，用 `WriteOp::Request` 会被 BlueZ 以 `Write not permitted` 拒绝）写入：

```text
GET_CAPS = 0a | 01 00 (请求 v1.0) | 00 (保留) | 03 (codec 位掩码: 8k|16k) | 03 (OnRequest|PTT|HTT)
```

遥控器在 CTL 回 `GET_CAPS_RESP`，`atvv::parse_caps_resp` 按版本号分流两种布局：

- **ATVV v1.0**（本机 Chromecast `18d1:9450` 实测协商结果 `version=0x0100 codecs=2 frame_len=160`）：
  `0b | 01 00 (version) | 02 (codec: 1B) | 03 (交互模型: 1B) | 00 a0 (frame_len = 160，2B BE) | …`（至少 7 字节，尾部忽略）。
- **ATVV v0.x**（至少 9 字节）：
  `0b | 00 04 (version) | 00 02 (codec 位掩码: 2B BE) | 00 86 (frame_len = 134) | 00 14 (notify_len = 20)`。

采样率由 `codecs` 决定：`0x0001` → 8000 Hz，`0x0002` → 16000 Hz；未收到协商结果时回落 **16000 Hz** 并记录 `warn`。

### 麦克风开关握手（v0.4 按住握手 / v1.0 锁存重开）

- **v0.x**：主机必须在收到 `START_SEARCH (0x08)` 时回写 `MIC_OPEN = [0x0c, 0x00, codec_id]`（`0x02`=16kHz，`0x01`=8kHz），收到 `AUDIO_STOP (0x00)` 时回写 `MIC_CLOSE = [0x0d]`；缺少 `MIC_OPEN` 时 v0.4 固件不会输出有效音频。
- **v1.0**：物理按住说话（HTT）由遥控器主动发 `AUDIO_START`，按下时**不**回写 `MIC_OPEN`，以免打断物理流；仅在短按锁存（或锁存流被设备中断）时回写 `MIC_OPEN = [0x0c, 0x00]` 切换为软件持续流，并在会话结束时回写 `MIC_CLOSE = [0x0d, stream_id]`（详见 §1 `atvv_mic.rs`）。

## 3. 帧格式与 IMA/DVI ADPCM 解码

### ATVV v1.0：无头连续流（默认路径）

- 每个音频帧**没有帧头**，整帧 `frame_len` 字节（本机 `frame_len = 160`B = 320 样本 = 20ms @ 16kHz）全是 4-bit IMA ADPCM（每字节高半字节在前），输出不含额外 predictor 样本。
- **解码器状态跨帧连续**：`AUDIO_START (0x04)` 时复位为 `(predictor=0, step_index=0)`；`AUDIO_SYNC (0x0a, codec, seq(2 BE), predictor(2 BE), step_index)` **立即**重置解码器到 `(predictor, step_index)` 并同步帧序号 `seq`，同时清空缓冲中的残缺半帧（残缺字节属于已中断的旧流，保留会破坏半字节对齐）。
- worker 将 BLE 通知追加到字节缓冲，按 `frame_len` 切帧后喂给同一个 `ImaAdpcmDecoder`（分包/粘包不影响结果）；收尾排空后不足一帧的尾部完整字节也会解码，避免丢最后一个音节。

### ATVV v0.4：6 字节头独立帧（回退路径）

每帧固定 `frame_len = 134` 字节（`src/platform-linux/src/voice/reassemble.rs`、`adpcm.rs`）：

| 偏移 | 长度 | 字段 | 说明 |
| --- | --- | --- | --- |
| 0 | 2 | `seq` | 帧序号，u16 大端 |
| 2 | 1 | 保留 | 固定 `0x00`（重组校验位） |
| 3 | 2 | `predictor` | 初始 PCM 预测值，i16 大端 |
| 5 | 1 | `step_index` | IMA 步长表索引 `0..=88` |
| 6 | 128 | ADPCM payload | 256 个 4-bit nibble，**每字节高半字节在前** |

**每帧独立可解码**：每帧从帧头 `(predictor, step_index)` 重置状态，单帧输出 `1 + 256 = 257` 个样本。重组器在凑满 134B 后校验 `buf[2] == 0x00 && buf[5] <= 88`，不合法则逐字节弹出重同步，缓冲上限 `4 × frame_len`。

### 落盘前后处理链（`voice/dsp.rs::postprocess`）

遥控器自带麦克风 AGC 会使不同段落原始电平大幅波动（实测原始语音帧 RMS 在 -49 ~ -29 dBFS 之间），固定增益无法兼顾轻声与大声。落盘前依次执行：

1. **70 Hz 一阶高通**（`DcHighPassFilter`）：消除 ADPCM 预测器直流漂移。
2. **85 Hz 四阶 Butterworth 高通**（两级 RBJ）：实测录音中存在 ~58 Hz 风扇哼声与桌面低频隆隆（安静段频谱 0–60 Hz 占主导），此处 -15 dB 以上压制，而 100–115 Hz 人声基频损失 <2 dB。
3. **温和 3 抽头 `[0.125, 0.75, 0.125]` 低通**：仅抑制近奈奎斯特（6–8 kHz）量化嘶声，4 kHz 仅衰减 2.5 dB，避免闷音。
4. **2.8 kHz 存在感提升**（RBJ 峰值双二阶 `PresenceFilter`，+3.5 dB，Q=0.9）：增强 2–4 kHz 辅音清晰度，而不放大高频底噪。
5. **220 Hz 低架 +2.5 dB**（RBJ low-shelf，S=0.9）：补回高通与 MEMS 薄 response 削掉的 100–300 Hz 人声厚度（丰满度）。
6. **自动响度均衡 + 降噪门限 + 软限幅**（`level_speech`）：按 20 ms 帧 RMS 取 **P85** 补偿至 **4200 RMS（约 -17.9 dBFS）**，上限 +30.1 dB；句间向下扩张门限取 `min(1.8 × P10, 0.40 × P85)`，增益按**二次扩张曲线** `makeup × (0.04 + 0.96 × ratio²)` 收敛（最深 0.04，连续无停顿语音不误压），向下平滑系数 0.65 加快停顿底噪收敛；tanh 软限幅杜绝 i16 硬削波。
7. **STFT 谱降噪**（`voice/noise.rs::NoiseSuppressor`）：512 点 Hann 帧 / hop 128（75% 重叠，补零对齐使 OLA 范数恒定），按频点取全 clip 幅度 P15 作为平稳噪声谱（遥控器 AGC 抽吸的风扇哼声与宽带嘶声），Wiener 式增益 `sqrt(1 - (2.6·N/|X|)²)`、下限 0.10（-20 dB），跨帧瞬时压低/慢速恢复平滑防音乐噪声；自带 radix-2 FFT 实现，零新增依赖。
8. **喷麦/过载抑制**（`voice/plosive.rs::PopSuppressor`，线性相位子带 + 双路径状态机）：
   - **次低频路径（喷麦本体）**：两级 RBJ Butterworth（4th-order @65 Hz）提取次低频；实测用户基频约 100–115 Hz，喷麦在 <65 Hz 的能量比元音泄漏高 1–2 个数量级。慢/中/快 + **0.5 ms 亚快包络**四包络 + **双入口滞回状态机**（`se>900∧se>2.2×sb`、上升沿 `se>1500∧se>1.8×sm` 或亚快沿 `sf>2500∧sf>2.0×sb` 进入；`se>900∧se>1.8×sb` 维持）。200 Hz 互补 FIR 分频采用 **513 抽头 = 256 样本 / 16 ms 前视**（覆盖 65 Hz 检测滤波器的群延迟，保证闪避在爆破前沿出唇前生效）：全频最低 0.16、<200 Hz 最低 0.15，增益攻击 1.5 ms、全频 60 ms / 低频带 40 ms 释放。
   - **宽带过载路径（削波爆破）**：真机发现大声爆破音节会被遥控器 AGC/codec 压成 113 Hz 削波方块（无 <65 Hz 特征，次低频路径正确不触发但听感仍像喷麦）。宽带包络 `fe>12000∧fe>3×慢基线` 或 **0.3 ms 亚快包络** `ff>18000∧ff>4×慢基线` 进入、`fe>9000∧fe>1.8×基线` 维持，只骑全频增益（最低 0.14），不动低频带保住响元音的厚度。
9. **动态去齿音**（`voice/deesser.rs::DeEsser`）：**2.8 kHz** 互补 FIR 分频（129 抽头，4 ms 群延迟；分频点自 4.2 kHz 下移，覆盖被存在感 EQ 抬升的 2–4.2 kHz 齿音），高频主导（`he>500∧he>0.40×fe`）时按目标比 `0.45×fe/he` 闪避高频带（最低 0.35），1 ms 攻击 / 80 ms 释放。
10. **前视峰值限幅**（`PeakLimiter`）：真峰值包络（瞬时上升/60 ms 衰减），天花板 24000（响度归一后正常语音峰值可达 ~24 k，只拦截顶轨残余尖刺），64 样本（4 ms）前视。
11. **首尾淡化**：30 ms 余弦淡入 + 100 ms 淡出，消除按压/松手咔哒。

### 调试开关

- `SOFADEC_DEBUG_RAW=1`：`finish_session` 在落盘前把**未经后处理的原始 PCM** 同步写入 `recordings/raw/<同名>.wav` 配对保存（离线调参用，`PopSuppressor::process_traced` / `DeEsser::process_traced` / `dsp::postprocess_traced` 可导出逐样本增益轨迹）。
- `SOFADEC_NS_OFF=1`：关闭谱降噪级（A/B 对比调参）。

## 4. WAV 落盘（`voice/wav.rs`）

- 规格：`hound::WavSpec { channels: 1, sample_rate, bits_per_sample: 16, sample_format: Int }`。
- 路径：默认 `ProjectDirs::data_dir()/recordings/`（即 `~/.local/share/sofadec/recordings/`），可被 `settings.yaml` 的 `voice_capture.output_dir` 覆盖。
- 原子写：先写同目录 `.{name}.{pid}.tmp`，完成后 `fs::rename` 为 `rec-YYYYMMDD-HHMMSS.wav`（同秒冲突追加序号），避免半截文件被播放器读取。

## 5. 运行期开关与测试

- `settings.yaml` 的 `voice_slots` 控制各语音键的启停、出口模式与锁存；`voice_capture.enabled` 由 `normalize()` 自动维护。切换时 UI 发送 `EngineCommand::UpdateSettings`，引擎调用 `VoiceSessionCoordinator::update_settings`、`CaptureHandle::update_config` 与 `CaptureHandle::update_routing`（`Arc<AtomicBool>` + `WorkerMsg`，无需重启 worker 线程）。
- 在「设备」页点击「重新加载配置」时，UI 与引擎都会重新读取 `settings.yaml`，因此手动修改 `voice_capture.output_dir` / `max_duration_secs` 也会即时生效。
- 没有任何启用槽位时订阅仍保留，但 worker 入口直接丢弃 `Packet` 且不发 `Started`，开销接近零。
- 测试分布在 `test/tests/voice.rs`、`test/tests/atvv.rs`、`test/tests/voice_gesture.rs`、`test/tests/voice_routing.rs`、`test/tests/vmic.rs`、`test/tests/asr_routing.rs` 与 `test/tests/x11_text.rs`：锁存全边沿与 550ms 排他边界、双键互斥、配置迁移幂等与显式禁用保留、模式循环落盘往返、`voice_mode_cycle` fail-closed 与组合嵌套拒绝、fanout 背压丢弃、ASR/Vmic/WAV 路由与在途路由保持、空/短会话零投递、最长时长截断、引擎级锁存 + `voice_mode_cycle` 收尾全链路、虚拟声卡 FIFO 回环与真实 PipeWire 生命周期、ASR 三源下载校验/worker 热更新/引擎上屏，以及全部解码与 DSP 回归。

上一篇：[06 遥控器键码参考](06-keycodes.md) · 下一篇：[08 系统托盘与开机自启](08-tray-and-autostart.md) · 续篇：[09 虚拟麦克风与本地语音识别](09-virtual-mic-and-asr.md)
