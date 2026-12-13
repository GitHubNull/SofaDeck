# 转交 03：v2 语音落盘 WAV、系统托盘、开机自启与设置页

> **转交日期**：2026-12-13
> **版本 / 标签**：`v0.3.0`（2026-12-14 随本轮改动提交、打 annotated tag 并发布 GitHub Release）
> **宿主环境**：Linux Mint 22.3（Cinnamon / X11 `DISPLAY=:0`），Rust `1.100.1`
> **前置基线**：[02-2026-12-13-yaml-and-keycode-audit.md](02-2026-12-13-yaml-and-keycode-audit.md)（v0.2.0）
> **本轮范围**：语音音频采集落 WAV（不做 ASR/文字输入）、系统托盘与关窗最小化、XDG 开机自启（`--minimized`）、第 4 业务页签「设置」与 `settings.yaml`、遥控器示意图 ▣ 高亮修复

---

## 1. 已完成工作与验证证据

| 事项 | 结论 / 改动 | 验证状态与证据 |
| --- | --- | --- |
| 语音音频采集 → WAV（含真机缺陷修复） | `atvv.rs` 先订阅 CTL/RX 再写 `GET_CAPS = 0a 01 00 00 03 03` 协商 **ATVV v1.0**（本机回 `0b 01 00 02 03 00 f0 01 00 1a`，16kHz / 240B 无头帧）；v1.0 按 `AUDIO_START` 复位、`AUDIO_SYNC` 帧边界校准，连续 `ImaAdpcmDecoder` 跨帧解码并在松手时冲刷尾帧；保留 v0.4 回退（`MIC_OPEN`/`MIC_CLOSE` + 6B 头逐帧独立解码 + 逐字节重同步）；落盘前经 20Hz 高通去直流，`hound` 写隐藏 `.tmp` 后原子 rename 为 `rec-YYYYMMDD-HHMMSS.wav` | **自动化已验证**：`test/tests/voice.rs` 18 项 + `atvv.rs` 8 项全绿；**待真机复验**：首轮真机因误协商 v0.4 且缺 `MIC_OPEN` 导致 WAV 为断续白噪声，已修复待回放确认 |
| 结束与空会话保护 | 松开语音键（兼容 v1.0 双字节 `0x00 02`）发 `WorkerMsg::EndOfSpeech`；600ms RX 静默看门狗兜底断连丢包；超过 `max_duration_secs`（默认 60s）自动截断保存；不足 257 样本的空会话静默丢弃；`shutdown()` 同步刷盘并 join | **自动化已验证**（`voice.rs` 覆盖松手、600ms 静默、1s 截断、空会话、写盘失败 `Discarded`） |
| 系统托盘 | 新增 `platform-linux/src/tray.rs`（`ksni 0.3.9`，`blocking` + `async-io`，零系统库依赖）；编译期生成 22/32px ARGB32 青蓝圆形图标；左键 `activate` 与菜单「显示主窗口」还原前置，「退出」停引擎与托盘；无 SNI watcher 时降级为普通窗口 | **✅ 真机验收通过**（2026-12-13：Cinnamon 托盘图标、最小化/还原、退出无残留进程） |
| 关窗最小化与 `--minimized` | `app/src/lib.rs` 注册 `window.on_window_should_close` → `DeckApp::handle_close_request`（`tray.enabled && close_to_tray && tray.is_some()` 时最小化并拦截关闭）；解析 `--minimized` 首帧最小化启动 | **✅ 真机验收通过**（2026-12-13 注销重登自启还原正常） |
| XDG 开机自启 | 新增 `platform-linux/src/autostart.rs`：`XdgAutoLaunch` 原子写 `$XDG_CONFIG_HOME/autostart/sofadec.desktop`（回退 `~/.config/autostart/`），`Exec="<current_exe>" --minimized`，特殊字符按 freedesktop 规范转义；启动时以桌面文件实际状态校正开关 | **✅ 真机验收通过**（2026-12-13：桌面文件生成、注销重登最小化自启、退出干净） |
| `settings.yaml` 与「设置」页 | 新增 `core/src/settings.rs`（`SettingsDoc`，`schema_version = 1`；默认托盘开、关窗最小化开、自启关、**语音录制关**）；新增第 4 业务页签 `pages/settings.rs`（4 个 `Switch` + 打开录音目录，「关于」移至索引 4）；新增 `app/src/runtime.rs` 管理后台服务生命周期 | **自动化已验证**：`config.rs` 3 项设置测试 + `ui.rs::settings_switches_persist_to_settings_yaml` 通过 |
| 配置热重载补齐 | `CaptureHandle::update_config` + `WorkerMsg::UpdateConfig` 支持运行期更新录音开关、输出目录与最长时长；`DeckApp::reload` 同步重读 `settings.yaml` | **自动化已验证**：`voice.rs::worker_update_config_switches_output_dir_and_max_duration` 通过 |
| 实体键按下高亮修复（Part A + 第二轮科技蓝样式） | `EngineEvent::ActionExecuted` 增加 `button: ButtonId` 字段（覆盖手势触发、Hold 开始、未绑定物理键与未绑定语音键 4 处发射点）；`DeckApp::on_engine_event` 移至 `app/src/runtime.rs` 并同步更新 `selected_button` 与 `last_action`。第二轮将示意图高亮从 `theme.primary`（浅色主题为近黑灰 `neutral-900`，被反馈“变灰”）改为科技蓝（`#2563eb` / 深色 `#60a5fa`）：蓝色描边 + 双层 `BoxShadow` 外环辉光 + 图标/文字变蓝；方向键选中时 D-pad 叠加 `remote-dpad-highlight` 90° 弧线与扇形微光，布局零偏移 | **自动化已验证**：`ui.rs::physical_action_event_selects_and_highlights_remote_key`、`remote_highlight_dpad_arc_and_zero_layout_shift` 通过；**待真机复验** |
| 示意图 ▣ 高亮修复 | `pages/buttons.rs:198` 底部 ▣ 卡片由 `ButtonId::InputSwitch` 改为 `ButtonId::Tv`（物理 ▣ 发 `KEY_TV = 377`） | **自动化已验证**：`ui.rs` 更新边界断言并新增 `remote_diagram_covers_every_physical_button`；**待真机复验** |
| 第二轮语音断续/截断/不清晰修复 | ① RX/CTL 订阅改用 `CharStream`：优先 BlueZ `AcquireNotify`（`notify_io()` 独立 socket，规避 D-Bus `PropertiesChanged` 高频丢包/合并，实测曾 1.8s 内 0 个 RX 包），失败回退 `StartNotify`；② `AUDIO_SYNC` 解析出 `seq` 并**立即**复位解码器、丢弃旧流残缺半帧；③ `EndOfSpeech` 增加 **150ms**（`TAIL_DRAIN_WINDOW`）尾包排空，避免松手时在途尾包被截断；④ 落盘前接入 `adpcm::postprocess`（20Hz 高通 + 3 抽头低通 + 10dB 增益） | **自动化已验证**：`voice.rs` 21 项 + `atvv.rs` 8 项全绿；**真机复验**：断续/截断已消除、科技蓝高亮验收通过，但用户反馈「声音还是不够清晰、不够大」 |
| 第三轮语音响度与清晰度增强 | 后处理从 `adpcm.rs` 拆至独立 `voice/dsp.rs`：① 根因定位：遥控器自带 AGC 使原始语音帧 RMS 在 -49~-29 dBFS 大幅波动，固定 +10dB 导致轻声段仅 -38.5 dBFS、大声段硬削波；且 `[0.25,0.5,0.25]` 低通把 4–6kHz 辅音压暗 6–17dB。② 改为 70Hz 高通去轰鸣 + 温和 `[0.125,0.75,0.125]` 低通 + RBJ 2.8kHz/+3.5dB 辅音存在感 EQ；③ 按 20ms 帧 P85 有效语音 RMS 自动补偿至 4200（约 -17.9dBFS，上限 +30dB），P10 噪声底以下句间向下扩张降噪，22000 以上 tanh 软限幅杜绝破音 | **真机复验**：用户反馈「差不多了」，响度与清晰度达标，仅剩喷麦噪音偏大 |
| 第四轮动态喷麦抑制（De-plosive，**已被第五轮取代**） | 首版 `suppress_plosives`：220Hz 线性相位 FIR 分频 + 低频主导/次低频突发双判据闪避低频带。真机复验暴露三重缺陷：① 检测器频段 85–220Hz 与用户基频（实测 100–115Hz）重叠，元音被误闪避（“声音不圆润”）；② 用 300–3000Hz 语音带包络做触发守卫，而真实喷麦是宽带的（爆裂声能量覆盖 1–8kHz），守卫恰好在喷麦时关闭闪避（“喷麦没减少”）；③ 只闪避低频带，喷麦的高频爆裂尾巴保留（“刺耳的突刺”） | 真机复验未通过，第五轮重写 |
| 第五轮喷麦/突刺/圆润度重写（PopSuppressor + DeEsser + 首尾淡化，**部分已被第六轮取代**） | 拆分为三个新阶段：① `voice/plosive.rs`：<65Hz 次低频检测（避开用户 100–115Hz 基频），双入口滞回状态机 + 200Hz 线性相位互补分频前视闪避（全频最低 0.22、<200Hz 最低 0.15，全频 60ms/低频 40ms 释放）；② `voice/deesser.rs`：4.2kHz 互补 FIR 动态去齿音（最低 0.40）；③ 首尾 30/100ms 淡化。新增 `SOFADEC_DEBUG_RAW=1` 原始 PCM 配对落盘与 `process_traced` 增益轨迹导出（长期保留） | 真机复验发现：削波型“喷麦”（113Hz 元音方块）与 <30ms 短喷麦仍会逃逸、底噪被响度归一放大、语音欠流畅/丰满 → 第六轮继续治理 |
| 第六轮流畅度/圆润/丰满/噪音/喷麦综合治理 | 借助 `SOFADEC_DEBUG_RAW=1` 获得的 raw 配对样本（用户 4 条新录音）逐条定位：① 3.4s 的“喷麦”实为 **113Hz 元音被遥控器 AGC/codec 压成削波方块**（无 <65Hz 特征，次低频路径正确不触发）→ PopSuppressor 新增**宽带过载路径**（`fe>12000∧fe>3×fb` 进入、`fe>9000∧fe>1.8×fb` 维持，只骑全频增益最低 0.18）；② 短促喷麦（<30ms）次低频能量弱、检测滞后 40–100ms 导致尖峰逃逸 → 过载路径的 2ms 宽带包络 + 前视一并覆盖；③ 噪音主因是**响度归一把平稳噪声放大**（015639 底噪被推到 RMS 1455）且安静段存在 ~58Hz 风扇哼声 → 新增 85Hz 四阶高通（人声基频 <2dB 损失）+ 门限改 `min(2.0×P10,0.45×P85)`/下潜 0.10 + **STFT Wiener 谱降噪**（`noise.rs`，512/hop128，P15 噪声谱，过减因子 2.6，下限 -20dB，防音乐噪声平滑，内置 radix-2 FFT 零依赖；修复 OLA 边缘除零爆炸→补零对齐）；④ 高频短尖刺（5.9s，±27364）→ 新增**前视峰值限幅**（真峰值包络，天花板 24000 刚好高于正常语音峰值）；⑤ 丰满度：低架 220Hz/+2.5dB 补回高通与 MEMS 薄响应削掉的 100–300Hz 厚度 | **自动化与 raw 配对验证**：`voice.rs` 31 项 + 全工作区 92 项全绿（clippy 0 告警）；raw 离线重放：0.1s 喷麦 ±28000→8068、3.4s 削波块 ±29000→14419、7.0s 喷麦 ±25000→9192、4 条底噪 -3.6~-6.3dB、全文件峰值 ≤24800；语音段（排除事件窗）带通相关 0.82；**待真机新录音听感复验** |

**门禁汇总（2026-12-14，第六轮修复后）**：
- `cargo fmt --all -- --check`：通过。
- `cargo clippy --workspace --all-targets`：**0 告警**。
- `CARGO_PROFILE_DEV_DEBUG=0 cargo test --workspace`：**92 passed / 0 failed**（atvv 8、autostart 7、config 9、discovery 3、executor 3、gesture 12、hotplug 3、keycodes 2、ui 14、voice 31）。
- `cargo build -p sofadec-app -p sofadec-cli`：通过。

---

## 2. 关键实现细节与踩坑记录

1. **无头 UI 测试绝不能连真实 X11**：`DeckApp::build` 中 `start_window_fallback(cx)` 必须留在 `if start_engine` 分支内。此前误移到分支外，导致 `start_engine = false` 的测试线程连上真实 X11 并从 `sofadec-ui-x11` 线程唤醒 GPUI `TestScheduler`，触发 3 个测试间歇性 panic（`Detected activity on thread ... but test scheduler is running on ...`）。
2. **`gpui-component 0.13.0` `Switch`**：无可见 `.label()` 时必须设置 `.accessibility_label(title)`（组件源码明确要求，否则无可访问名称）。`Switch` / `Button` 本身无 `.debug_selector()`，无头测试定位需外包一层 `div().debug_selector(...)`。
3. **语音键与录音并行**：`Engine` 收到 `InternalEvent::Voice` 照旧驱动 `GestureEngine`（`ButtonId::Mic`），仅在 `Released` 时额外向 worker 发 `EndOfSpeech`；音频包经 `AudioSink` → `mpsc<WorkerMsg>` 进入独立 `sofadec-voice-capture` 线程，互不阻塞。
4. **文件行数控制**：`app.rs` 449 行、`engine.rs` 473 行、`atvv.rs` 447 行、`voice/mod.rs` 407 行、`voice/dsp.rs` 184 行、`voice/adpcm.rs` 172 行（新增代码控制在 500 行硬上限内；`buttons.rs` 为历史存量大文件，本轮仅做最小高亮修改，后续新增逻辑请先拆分）。
5. **ATVV 协议踩坑（2026-12-14 真机白噪声根因）**：
   - `ab5e0002`（TX）实测 GATT Flags 仅 `write-without-response`，必须保持 `WriteOp::Command`（`bluer` 默认值）；曾误改为 `WriteOp::Request`，被 BlueZ 直接报 `Write not permitted`。
   - 本机 `18d1:9450` 原生讲 **ATVV v1.0**：请求 v1.0 后回 `0b 01 00 02 03 00 f0 01 00 1a`（9/10 字节，尾部忽略），RX 是 **240B 无帧头连续 IMA ADPCM 流**，不能用 v0.4 的 `buf[2]==0` 帧头校验去套，否则会把序号/预测器字节当帧头、且每帧错误清零导致断续白噪声。
   - v1.0 `AUDIO_STOP` 是双字节 `[0x00, reason]`（`0x02`=HTT 松开）；`0x04`（AUDIO_START）复位解码器到 `(0,0)`，`0x0a`（AUDIO_SYNC）在下一帧边界重置 `(predictor, step_index)`。
   - 只有回退到 v0.x 时才需要在 `0x08`/`0x00` 回写 `MIC_OPEN (0x0c 00 codec)` / `MIC_CLOSE (0x0d)`。
   - **`AcquireNotify` 断连 EOF 坑（2026-12-14 实测）**：BLE 断开时 BlueZ 会主动关闭 `AcquireNotify` 的 socketpair（以便重连后重新协商 MTU）。`bluer 0.17.4` 的 `CharacteristicReader::recv()` 在 socket EOF 时返回 `Ok(vec![])` 而非 `Err`，若直接 `.ok()` 会变成 `Some(vec![])` 死循环（3 分钟刷出 3300 万行空包日志、CPU 拉满）。`CharStream::next()` 必须把空包/读取错误视为 `None`（通道关闭），交由外层 2s 重连循环重新 `notify_io()`。

---

## 3. 仍属未决 / 范围外

1. **真机复验（下一步，与用户一起进行）**：
   - 实体键高亮：在「按键映射」页按遥控器任意实体键（方向、OK、▣、音量、YT/NF、语音键），示意图对应圆钮/卡片应立即亮起**科技蓝描边与周边辉光**（方向键还有对应 90° 蓝色圆弧），并更新「最近动作」。
   - 语音回放：设置页开启「按住说话录音」→ 按住语音键说 2~3 秒 → 松开 → 设备页出现「最近录音」→ 设置页点「打开录音目录」回放确认人声清晰、无断续、末尾词语完整（日志应出现 `ATVV subscribed via AcquireNotify`、`ATVV capabilities negotiated version=0x0100 frame_len=160`）。
   - 已通过的托盘还原、关窗最小化与开机自启无需重复破坏环境。
2. **发布节奏**：用户于 2026-12-14 确认提交并发布 `v0.3.0`（main + annotated tag `v0.3.0` + GitHub Release 附 Linux x86_64 安装包与 `CHANGELOG.md`）；第六轮喷麦/噪音/丰满度调优的用户听感复验转入后续版本跟进。
3. **持续观察项**：蓝牙偶发瞬断（看 `ATVV voice bridge ... lasted X.Xs` WARN 日志）；语音识别/文字输入、Windows/macOS 后端仍明确推迟，不要提前实现。

---

## 4. 常用验证命令

```bash
cargo fmt --all -- --check
cargo clippy --workspace --all-targets
CARGO_PROFILE_DEV_DEBUG=0 cargo test --workspace
CARGO_PROFILE_DEV_DEBUG=0 cargo test -p sofadec-tests --test ui --test voice --test autostart

# 真机运行（日志建议落 tmp/）
RUST_LOG=sofadec=debug ./target/debug/sofadec-app
```

上一篇：[转交 02：配置迁移 YAML、▣ 键码定论与 ATVV 断连观测](02-2026-12-13-yaml-and-keycode-audit.md) · [转交索引](README.md) · 返回：[README](../../../README.md)
