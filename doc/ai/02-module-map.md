# AI 02 模块地图与 API 索引

本文提供 SofaDeck 各 crate 的职责边界、关键类型、公开函数签名及修改影响面，供 AI 代理快速定位代码，避免跨层误改。

## 1. Crate 依赖图与职责

```text
sofadec-platform (无 workspace 依赖，跨平台契约)
      ▲
      │
sofadec-core (纯逻辑：手势、动作、映射、路由、配置；无 IO 阻塞、无线程)
      ▲                    ▲
      │                    │
sofadec-platform-linux   sofadec-engine (运行时组装；依赖 platform-linux)
      ▲                    ▲
      └──────────┬─────────┘
                 │
      ┌──────────┴──────────┐
      │                     │
sofadec-cli (bin: sofadec)  sofadec-app (lib + bin: sofadec-app)
                            ▲
                            │
                      sofadec-tests (test/tests/*.rs)
```

## 2. `src/platform`（`sofadec-platform`）

跨平台契约层。只含类型与 trait，零平台 API。

- `types.rs`：
  - `WindowIdentity { process, wm_class, wm_instance, title: String }`
  - `DeviceIdentity { name: String, vendor_id, product_id, version: u16, path: String }`
  - `RawKeyEvent { code: u16, state: KeyState, at: Instant }`
  - `KeyState { Pressed, Released, Repeat }`
  - `MouseButton { Left, Right, Middle, Side, Extra }`
  - `OutKey`：平台无关输出键枚举，`pub const ALL: &'static [OutKey]`，`is_modifier()` / `modifier_rank()`。
- `error.rs`：`PlatformError { PermissionDenied, DeviceGone, DisplayUnavailable, Uinput, Other }`。
- `traits.rs` / `lib.rs`：
  - `InputSource`：`device_info(&self) -> &DeviceIdentity`、`next_event(&mut self) -> Result<RawKeyEvent, PlatformError>`。
  - `InputInjector`：`key`、`tap_combo(&[OutKey])`、`mouse_move(dx, dy)`、`mouse_button(btn, state)`、`scroll(dx, dy)`。
  - `ActiveWindowTracker`：`current() -> Option<WindowIdentity>`、`next_change(&mut self) -> Option<WindowIdentity>`。
  - `DesktopControl`：`close_active_window()`、`close_windows_by_process(&str)`、`warp_pointer(x, y)`（X11 `WM_DELETE_WINDOW` 与指针移动，绝不强杀进程）。
  - `VoiceCapture`：`set_enabled(&self, bool)`、`shutdown(&self)`；事件 `VoiceCaptureEvent::{Started, Saved { path, duration_ms }, Discarded { reason }}`。
  - `TextInjector`（`lib.rs`）：`type_text(&mut self, &str) -> Result<(), PlatformError>`（X11 Unicode 临时键码上屏）。
  - `TrayIcon`：`set_tooltip(&self, &str)`、`shutdown(&self)`；命令 `TrayCommand::{ShowWindow, Quit}`。
  - `AutoLaunch`：`is_enabled(&self) -> bool`、`enable()`、`disable()`。

**修改影响面**：改动 `OutKey` 需同步更新 `platform-linux/keycode_table.rs::out_key_code` 与 `test/tests/executor.rs`。

## 3. `src/core`（`sofadec-core`）

纯逻辑核心。所有时间判断均接收外部传入的 `Instant`，禁止在状态机内调用 `Instant::now()` 或 `thread::sleep`。

- `button.rs`：
  - `ButtonId`（18 个变体，顺序固定，UI 用 `as u8` 生成 ID）：`Mic, Power, Up, Down, Left, Right, Ok, Back, VolumeUp, VolumeDown, VolumeMute, Home, Menu, Tv, Youtube, Netflix, InputSwitch, PlayPause`（新变体只能追加在末尾，避免 `binding_key_id` 的 `as u8` 判别值漂移）。
  - `ButtonTrigger { SingleClick, DoubleClick, LongPress }`。
- `action.rs`：
  - `Action`（`#[serde(tag = "kind", rename_all = "snake_case")]`）：`Disabled`、`KeyCombo { keys }`、`LaunchApp { target }`、`MouseMove { dx, dy }`、鼠标单击（含 `MouseX1Click`/`MouseX2Click`）、长按专属按住（`MouseLeftHold`/`MouseRightHold`/`MouseX1Hold`/`MouseX2Hold`）、`MouseWheelUp/Down`、`CloseApplication { mode: CloseMode, target: Option<String> }`、`FocusInput { mode: FocusMode, keys, x, y }`、`Composite { steps: Vec<Action> }`、`VoiceModeCycle`（禁止放入 `Composite`），以及便捷单键变体（`Escape`、`Return`、`ArrowUp/Down/Left/Right`、`DeleteBackward`、`ShowDesktop`、`ContextMenu`、`AppSwitcher`、`SystemVolumeUp/Down/Mute`、`PlayPause`）。
  - 自定义 `Deserialize` → `Action::from_value(Value) -> Action`（失败返回 `Disabled`）。
  - `is_configured()`、`is_key_hold()`、`is_hold_only()`、`validate()`、`label()`、`MAX_COMPOSITE_STEPS = 20`。
- `gesture.rs`：
  - 常量：`DOUBLE_CLICK_DELAY = 300ms`、`LONG_PRESS_DELAY = 550ms`、`MAX_HOLD_DURATION = 10s`、`MOUSE_REPEAT_INTERVAL = 50ms`。
  - `GestureRecognizer`：纯状态机（`press` / `release` / `poll` / `reset`）。
  - `GestureEngine`：单所有者定时外壳，`press(button, &Router, now)`、`release(button, now)`、`poll(now)`、`next_deadline()`、`reset()`，输出 `GestureEffect::{Trigger, HoldStart, HoldEnd}`。
- `mapping.rs`：
  - `SecondaryBindings { double_click: Option<Action>, long_press: Option<Action> }`。
  - `ButtonBindings { bindings: BTreeMap<ButtonId, Action>, secondary_bindings: BTreeMap<ButtonId, SecondaryBindings> }`。
  - 方法：`default_bindings()`、`action_for()`、`set()`、`has_secondary()`、`overlaid_with(&overlay)`。
- `profile.rs`：
  - `KeyBindingsDoc { schema_version, #[serde(flatten)] bindings }`。
  - `AppProfile { id, name, enabled, match_exe, match_wm_class, overrides }` + `matches(&WindowIdentity)`。
  - `AppProfilesDoc { schema_version, profiles }`。
- `router.rs`：
  - `Router::new(bindings, profiles)`、`set_window(Option<WindowIdentity>) -> bool`、`action_for(button, trigger) -> Option<Action>`、`effective_bindings() -> ButtonBindings`、`active_profile()`、`global_mut()`、`profiles_mut()`。
- `atomic.rs` / `config.rs` / `settings.rs`：
  - `atomic_write(path, bytes)`：同目录临时文件 + `sync_all` + `rename`。
  - `ConfigStore::new(root)` / `user_default()`：`~/.config/sofadec/` 下的 `key_bindings.yaml`、`app_profiles.yaml`、`keycodes.yaml`、`settings.yaml`（serde_yaml，不兼容旧 JSON）。
  - `SettingsDoc { schema_version, tray, autolaunch, voice_capture, voice_slots: BTreeMap<ButtonId, VoiceSlotSettings>, virtual_mic, asr, update }`：`VoiceMode::{Record, Asr, Vmic}`（`next()` / `label()`），`VoiceSlotSettings { enabled, mode, latch }`；`AsrSettings { language, use_itn, num_threads, model_dir, inject_text, corrections: Vec<AsrCorrection { from, to }> }`；`UpdateSettings { auto_check: bool = true, last_checked_at: Option<u64> }`；`normalize()` 迁移旧 `voice_capture.enabled=true` 为 `Mic` 槽位（显式禁用槽位不覆盖）、镜像 `voice_capture.enabled` 并清洗空白纠正规则；`active_slot(button)`、`cycle_slot_mode(button)`。
- `voice_gesture.rs`：`DEFAULT_TAP_MAX = 550ms`，`VoiceGestureLatch::{on_press, on_release, reset}` → `VoiceGestureDecision::{Open, Latch, Close, Ignore}`（`Idle / Holding / Latched`）。
- `backup.rs` / `bundle.rs`：
  - `backup_config_dir(root)`：导入前把已存在的 4 个 YAML 快照到 `backups/<unix_ms>-<seq>/`；`list_backups(root)`。
  - `ConfigBundle`（`sofadec-config-bundle`）/ `ProfileBundle`（`sofadec-profile`）：先校验信封（`kind`、`bundle_version = 1`）再解析正文；`ConfigStore::{export_bundle, import_bundle, export_profile, import_profile}`，导出禁止落入 `store.root()`，导入上限 4 MiB。

## 4. `src/platform-linux`（`sofadec-platform-linux`）

- `evdev_source.rs`：`is_remote_device`、`sysfs_remote_identity(sysfs_root, path)`（免权限读取 `/sys/class/input/*/device/id/{vendor,product}` 识别无权限节点）、`find_remote_nodes() -> Result<Vec<_>, PlatformError>`（遍历 `/dev/input/event*`，遇遥控器 `EACCES` 返回 `PermissionDenied`）、`EvdevSource::open/release_grab`（`Drop` 自动 ungrab）、`watch_input_nodes(stop, on_change)`（监听 `CREATE | DELETE | ATTRIB | MOVE_*`，每批合并回调一次）。配套 udev 规则为 `script/61-sofadeck.rules`（必须早于 `73-seat-late.rules`）。
- `atvv.rs`：语音键与音频 ATVV 桥。`spawn_voice_bridge(stop, emit, audio: Option<AudioSink>, battery: Option<BatterySink>) -> VoiceBridgeHandle`（常驻 `sofadec-atvv` 线程，current-thread tokio + `bluer`）；订阅经 `CharStream` 优先 `AcquireNotify`（EOF 空包视为断连），失败回退 `StartNotify`；附着时经 `AbortTaskOnDrop` 拉起 `run_battery_probe`，每轮会话退出 `sink(None)`。协议细节见 `doc/dev/07-voice-pipeline.md`。
- `atvv_mic.rs`：ATVV 协议解析（`VoiceKeyEvent`、`AtvvCaps`、`parse_ctl_event`、`parse_caps_resp`、`parse_audio_sync`、`parse_audio_start`）与主机麦克风控制状态机 `AtvvMicController`（`set_caps` / `on_command` / `on_control` / `tick`）、`VoiceBridgeHandle::{channel, open_mic, close_mic}`（无界 `async_channel` `try_send`）。短按锁存后向 v1.0 遥控器回写 `MIC_OPEN [0x0c, 0x00]` 重开软件流（`mic_wanted` 期间收到任意 `[0x00, reason]` `AUDIO_STOP` 立即重发 `MIC_OPEN`），收尾回写 `MIC_CLOSE [0x0d, stream_id]`（完整 8 位流号），每 20s 回写 `[0x0e, stream_id]` 保活；以上协议类型与命令构造函数均在 `atvv` 原路径重导出。
- `battery.rs`：BLE Battery Service（`0x180F` / `0x2A19`）探针。`BatterySink = Arc<dyn Fn(Option<u8>) + Send + Sync>`、`parse_battery_level`（严格单字节 `0..=100`）、`BatteryRetryPolicy`（10/20/30/60/120s）、`find_battery_characteristic`、`probe_battery_once`（GATT 调用 5s 超时；无 BAS 返回 `Ok(false)` 不重试；订阅 + 首读 + 通知循环）、`run_battery_probe`。详见 `doc/dev/10-battery-and-updates.md`。
- `update.rs`：GitHub Releases 更新检查与校验下载。`SemVersion`（语义化排序，正式版 > 预发布版）、`ReleaseInfo` / `ReleaseAsset`、`parse_latest_release`（拒草稿/矛盾预发布/非预期 URL）、`is_update_available`、`should_auto_check`（24h + 时钟回拨容错）、`UpdateError::{Network, RateLimited, NotFound, InvalidRelease, NoPackage, Cancelled, Checksum, Io}`、`UpdateFetcher` / `UreqUpdateFetcher`（显式 NativeTls + `Proxy::try_from_env`，`http_status_as_error(false)` 按 `x-ratelimit-remaining` 分类 403/429 与 404）、`expected_sha256_from_sums`、`download_release_package`（缺 `SHA256SUMS` 拒绝下载，`.part` 校验后原子 rename）。详见 `doc/dev/10-battery-and-updates.md`。
- `voice/`（`mod.rs` / `session.rs` / `routing.rs` / `resample.rs` / `reassemble.rs` / `adpcm.rs` / `dsp.rs` / `noise.rs` / `plosive.rs` / `deesser.rs` / `wav.rs`）：`spawn_capture_worker(cfg, default_output_dir, emit) -> CaptureHandle`（`sender()`、`update_config`、`update_routing`，实现 `VoiceCapture`）、`AudioEvent::{Caps, SessionStart, Sync, Packet}`、`WorkerMsg::{Audio, BeginSession { button, mode }, SetLatched(bool), EndOfSpeech, UpdateConfig, UpdateRouting, Shutdown}`。`session.rs`：`ActiveSession`（`latched` 为 `true` 时挂起 600ms `INACTIVITY_TIMEOUT` 静默收尾，仅受 `EndOfSpeech` + 150ms 尾包排空与 `max_duration` 约束）、`finish_session` / `discard_session`。`routing.rs`：`VoiceRouting::{fanout_chunk, route_finished}`（`PcmChunk` 经有界 `SyncSender` `try_send` 非阻塞分发；`Vmic` 在线时实时流式输出并返回 `FinishedRoute::VmicStreamed`，跳过落盘 DSP；`Asr` 模式且 `asr_tx` 在线时投递 `Utterance`；否则回退 WAV；在途会话收到 `UpdateRouting` 延迟到收尾后生效）。`resample.rs`：`LinearResampler`（O(1) 状态线性插值流式重采样）与 `resample_to_16k`。一旦发出 `Started`，会话结束必发 `Saved` 或静默 `Discarded { reason: "" }`。DSP 链已定稿禁改，详见 `doc/dev/07-voice-pipeline.md`。
- `vmic.rs`：`VirtualMic::{start, start_with(settings, Box<dyn PactlRunner>, fifo_path), sender, module_id, fifo_path, stop}`（`Drop` 自动卸载模块并删 FIFO）、`PactlRunner::{load_pipe_source, set_source_mute, set_source_volume, unload_module}` / `SystemPactl`（模块 ID 为 `u32`；`pipe_source_args` 带 `source_properties="device.description=\"SofaDeck Microphone\" device.class=microphone media.name=<name> node.driver=false priority.driver=0"`，加载后取消静音并设 100% 音量；所有 `pactl` 经 `run_command_with_timeout(..., PACTL_TIMEOUT = 3s)` 执行）、`create_fifo`（拒绝覆盖非 FIFO）、`sanitize_source_name`、`set_source_mute_args`、`set_source_volume_args`、`unload_module_args`。
- `asr/`（`mod.rs` / `recognizer.rs` / `model.rs` / `correct.rs`）：
  - `model.rs`：`ModelStatus::{Missing, Incomplete, Ready}`、`inspect_model`、`verify_model`、`MODEL_BASE_URLS`（hf-mirror → ModelScope → HF）与固定 SHA-256/大小、`ModelFetcher` / `UreqFetcher`（显式 `TlsProvider::NativeTls` + `Proxy::try_from_env`）、`install_model`（`.part` 流式校验 + 原子 rename + 取消清理）。
  - `mod.rs`：`AsrHandle::{update_settings, warmup, shutdown}`、`spawn_asr_worker_with(settings, factory, on_outcome)`（后台 `warmup` 预热或首句懒加载 `SpeechRecognizer`，每个语音包前 `apply_controls` 排空 `ctrl_rx`；仅 `corrections` 变化时调用 `set_corrections` 热更新，不重载模型）。
  - `recognizer.rs`：`SpeechRecognizer` trait（`transcribe` + `set_corrections`）、`RecognizerFactory`、`SherpaRecognizer`（默认 `asr` feature，`--no-default-features` 返回明确错误）、`AsrError::{NoSpeech, ModelMissing, ...}`。
  - `correct.rs`：`TextCorrector::new(&[AsrCorrection])` / `apply(&str) -> String` / `is_noop()`，内嵌 `assets/asr_lexicon.txt`（66,395 词），支持中文同音拼音匹配、带/不带声调拼音规则与 ASCII 大小写不敏感字面替换。
- `x11_text.rs`：`X11TextInjector::connect`（校验 X11 + XTEST ≥ 2.2）、实现 `TextInjector`（每次 `type_text` 实时查询键表/按键状态/修饰键，`plan_text_with_scratch` 优先复用无修饰键映射，否则用空闲行或借用最多 4 个非修饰、未按下的高位键码做 `0x0100_0000 | codepoint` 合批重映射 + XTEST `fake_input`，每批后及 `Drop` 恢复原 keysym 行；不读写剪贴板）。详见 `doc/dev/09-virtual-mic-and-asr.md`。
- `tray.rs`：`spawn_tray_icon(on_command) -> Result<Box<dyn TrayIcon>, PlatformError>`（`ksni 0.3.9` blocking SNI；无 watcher 时返回 `DisplayUnavailable`；`shutdown` 幂等 `handle.shutdown().wait()`）；`load_tray_icons()` 内嵌解码 `doc/assets/icon.png`，浮点预乘后 Lanczos3 缩放为 22×22 / 32×32 预乘 ARGB32 `[A,R,G,B]`（`#[doc(hidden)] debug_tray_icons()` 供 `packaging.rs` 测试）。
- `autostart.rs`：`XdgAutoLaunch::for_current_exe()` / `new(dir, exec, args)`，实现 `AutoLaunch`，原子写 `sofadec.desktop`（`Exec="<exe>" --minimized`）。
- `opener.rs`：`file_uri(&Path)`（RFC 8089 百分号编码 `file://` URI，相对路径按 cwd 展开）、`file_manager_dest(desktop)`（`X-Cinnamon`/`Cinnamon` → `org.Nemo`，其余 → `org.freedesktop.FileManager1`）、`show_items_args(dest, uri)`（`dbus-send` 参数向量；URI 必须带 `array:string:` 类型前缀，否则 `Unknown type "file"` 退出码 1）、`show_recording_in_folder(&Path)`（独立线程调 `FileManager1.ShowItems` 打开目录并选中文件，失败回退 `xdg-open <父目录>`，不阻塞 UI）。**Cinnamon 坑**：标准名 `org.freedesktop.FileManager1` 由 `nemo-desktop`（桌面图标进程）持有，其 `ShowItems` 只 spawn `nemo <file>` 不选中；窗口进程 `org.Nemo` 实现同一接口且真选中，故按 `XDG_CURRENT_DESKTOP`/`XDG_SESSION_DESKTOP`/`DESKTOP_SESSION` 路由。
- `uinput_sink.rs`：`UinputSink::new()`（创建设备后休眠 150ms），实现 `InputInjector`。
- `x11_window.rs`：`is_wayland_session()`、`read_active_window(conn, root)`、`X11WindowTracker::connect()`。
- `x11_actions.rs`：`X11DesktopControl::connect()`（实现 `DesktopControl`）、`process_matches`、`select_windows_to_close`（上限 `CLOSE_WINDOWS_LIMIT = 10`）、`wm_delete_message`。
- `single_instance.rs`：`acquire_default()` / `acquire(name)` → `InstanceGuard::{Primary(PrimaryInstance), AlreadyRunning}`；abstract socket `sofadec-<uid>-v1`，`PrimaryInstance::events()` 接收二次启动的 `show` 请求，Drop 释放 socket 并停止 accept 线程。
- `keycode_table.rs`：`KeycodeTable::builtin()` / `with_overrides(&BTreeMap<u16, ButtonId>)`、`out_key_code(OutKey) -> u16`、`MAX_X11_SAFE_EVDEV_CODE = 247`（经 `lib.rs` 公共导出）。内置表含真机实测码（`18d1:9450`）：方向 103/105/106/108、OK=`KEY_SELECT`(353) 与 `KEY_ENTER`(28)、播放/暂停=`KEY_PLAYPAUSE`(164)、静音 113、音量 114/115、返回 158、主页 172、TV 377、语音=`KEY_SEARCH`(217)、YouTube=`0x24c`(588)、Netflix=`0x24d`(589)。

## 5. `src/engine`（`sofadec-engine`）

- `engine.rs`：
  - `spawn_linux_engine(store: ConfigStore) -> Result<EngineHandle, PlatformError>`。
  - `EngineHandle { events: async_channel::Receiver<EngineEvent>, commands: mpsc::Sender<EngineCommand>, join }` + `shutdown(self)`。
  - `EngineCommand::{Reload, Reconnect, UpdateConfig { bindings, profiles }, UpdateSettings(SettingsDoc), Shutdown}`。
  - `EngineEvent::{DeviceConnected, DeviceLost, ProfileSwitched, WindowChanged, ActionExecuted, VoiceCapture(VoiceCaptureEvent), VoiceModeChanged { button, mode }, VoiceSessionState(VoiceSessionState), VirtualMicStatus(VirtualMicStatus), BatteryLevel(Option<u8>), AsrText { button, text, injected }, Error, Ready}`。
  - `Engine::new(store, Box<dyn InputInjector>, cmd_rx, ev_tx)`：支持注入 Mock `InputInjector` 做集成测试；`test_attach_voice_worker` / `test_attach_voice_bridge` / `test_attach_vmic` / `test_spawn_asr_with` / `test_pump_internal` / `test_button_edge` / `test_update_settings` / `test_capture_event` / `test_voice_session_state`（均 `#[doc(hidden)]`）供无硬件集成测试驱动完整链路。
- `voice_session.rs`：`VoiceSessionCoordinator`（单 owner 互斥、短按锁存、热更新失效 `End`、`cycle_mode` 目标解析）、`build_routing(settings, vmic_tx, asr_tx)`、`Engine::{handle_button_edge, apply_settings, cycle_voice_mode}`（锁存松开发送 `WorkerMsg::SetLatched(true)` 并回写 `open_mic`，结束/收尾回写 `close_mic`；`reconcile_vmic()` 与 `sync_asr_settings()` 热更新虚拟声卡与 ASR；持久化 `settings.yaml` 并发出 `VoiceModeChanged`）。
- `asr.rs`：`Engine::start_asr_pipeline` 消费 `Utterance`，识别成功且 `inject_text` 时懒初始化 `X11TextInjector` 上屏并发出 `AsrText`（`NoSpeech` 发空文本，其余错误发 `EngineEvent::Error`）；关闭时释放 `vmic`、`asr`、`text_injector`。
  - `retry_permission_denied(stop, f)`（`#[doc(hidden)]`）：热插拔扫描遇到 `PermissionDenied` 时最多重试 20 次 × 25ms，等待 udev `uaccess` 写入 ACL。
  - **主循环要点**：
    - 等待 `internal_rx` 时使用 `recv_timeout(deadline)`，无 deadline 时使用 `recv_timeout(100ms)`，确保空闲时命令不饥饿。
    - `KeyState::Repeat`（内核自动重复）直接忽略（`Vec::new()`）：无次级手势的按键已由 OS autorepeat 处理，`MouseMove` 长按由 `GestureEngine` 自己按 50ms 重复。
    - 任何配置更新 / 重载 / 设备断开 / 关闭前都先调用 `release_all()`，释放所有按下的修饰键，防止卡键。
    - `GestureEffect::Trigger`、`GestureEffect::HoldStart` 以及未绑定物理键/语音键执行成功后都会发送 `EngineEvent::ActionExecuted { button, label }`；UI（`app/src/runtime.rs::on_engine_event`）据此将 `selected_button` 切到对应实体键并在示意图上高亮，同时刷新“最近动作”。
    - `ev_tx.try_send` 非阻塞发送，UI 卡顿时丢弃事件而不是阻塞输入线程。
    - `InternalEvent::Voice(VoiceKeyEvent)`：ATVV 桥产生的语音键事件，按下/松开直接喂给 `gesture.press/release(ButtonId::Mic, ...)`，与 evdev 按键走同一手势管线；松开时同时向语音 worker 发送 `WorkerMsg::EndOfSpeech`。
- `voice.rs`：`start_voice_pipeline(store, stop, on_voice, on_capture, on_battery)` 组装 `CaptureHandle`、ATVV `AudioSink` 与 `BatterySink`，`default_recordings_dir` 解析默认录音目录（`~/.local/share/sofadec/recordings`）。
- `executor.rs` / `effects.rs`：
  - `ActionExecutor<I: InputInjector>`：`execute_trigger(&Action)`、`hold_start(&Action)`、`hold_end(&Action)`、`set_desktop_factory(...)`（懒连接 X11 `DesktopControl`）。
  - `Composite` 步骤间延迟：`launch_app` 后 `COMPOSITE_APP_DELAY = 1200ms`，其余 `COMPOSITE_STEP_DELAY = 120ms`（`composite_step_delay`）；修饰键按下按 `Ctrl→Alt→Shift→Super` 排序，释放逆序。
  - `effects.rs`：管理 `long_holds`（长按触发的鼠标按住动作在物理键 `Released` / 配置重载 / 断连时配对释放）。

## 6. `src/cli` 与 `src/app`

- `src/cli/src/main.rs` + `asr_cmd.rs`：`clap` 子命令 `Scan / Listen / Learn / Run / Watch / InjectTest / ConfigPath / Export / Import / ExportProfile / ImportProfile / ModelDownload / AsrTest { wav, dir, language, correction }`（后两者不连接 X11、不上屏；`asr-test` 默认合并 `settings.yaml` 的 ASR 参数与纠正规则，并支持 `--correction "from => to"`）。
- `src/app/src/`：
  - `lib.rs::run()`：启动前先 `single_instance::acquire_default()`（二次实例转发 `show` 后直接退出，无法确认所有权则 fail-closed 退出），再进入 `application().with_assets(AppAssets)` + `gpui_kit::open_window`（内部已包裹 `base::Root`），窗口默认 980×680，最小 760×520。`AppAssets` 直接委托 `gpui_kit::assets::Assets`；`load_window_icon()` 解码 `doc/assets/icon.png` 供窗口 `_NET_WM_ICON`；`load_remote_image()` 解码 `doc/assets/remote-chromecast.png` 并转为 BGRA `Arc<RenderImage>`（`OnceLock` 缓存）。
  - `ui.rs`：`section_card(&Theme) -> Div` 共享区块面板（透明背景 + 1px 虚线边框），用于设置页各配置区块、设备页「运行状态」与布局页空态。
  - `app.rs::DeckApp`（410 行，仅状态与配置提交）：
    - `new(window, cx)` / `new_with_options(window, cx, start_minimized)` → `build(window, cx, ConfigStore::user_default().ok(), true, start_minimized)`。
    - `with_store(window, cx, store, start_engine)`：测试传 `start_engine = false`（不启动真实托盘/自启/引擎）；`src/app/examples/settings_preview.rs` 可隔离预览设置页。
    - `commit(window, cx)`：原子保存两个 YAML + 发送 `UpdateConfig` + 刷新 scope 下拉框。
    - `set_current_window(win)`：忽略 `process == "sofadec-app"`，维护 `last_external_window` 供“用当前窗口新建”预填。
    - `LastRecording { path, duration_ms }` 存于 `last_recording`；ASR 状态 `asr_model_state: AsrModelUiState`、`last_asr_text: Option<String>`、`asr_download_cancel: Option<Arc<AtomicBool>>`（收到 `Done` 才清空，防并发写同一 `.part`）；电量 `battery_level: Option<u8>`；更新状态 `update_state: UpdateUiState`、`update_download_cancel: Option<Arc<AtomicBool>>`。
  - `update.rs`：`UpdateUiState::{Idle, Checking, UpToDate, Available, Downloading, Downloaded, Failed}` 与 `DeckApp::{maybe_auto_check_updates, check_for_updates, set_update_auto_check, download_available_update, cancel_update_download, open_update_release_page, open_downloaded_update}`；检查/下载线程经 `async_channel` 回 UI 线程，自动检查先记 `last_checked_at` 再联网，仅提示/下载不自动替换二进制。
  - `view.rs`：`Render for DeckApp`（`render_title_bar` / `render_device_status` / `render_page`；客户端装饰下由 `component::TitleBar` 左对齐显示 `SofaDeck` 并接管关闭到托盘逻辑，无合成器回退服务端装饰时不重复绘制；顶栏 `header-battery` 胶囊在 `battery_level` 为 `Some` 时显示，`<=20%` 红色）。
  - `runtime.rs`：`attach_single_instance`、`on_engine_event`（含 `VoiceSessionState`、`VoiceModeChanged` 重载设置 + 排队 `pending_toast`、`BatteryLevel` 更新与最后设备断开清零、`AsrText` 更新「最近识别」并在未上屏时弹通知）、托盘与自启开关、`persist_settings`、`shutdown_background()`（含取消模型与更新下载）、`open_last_recording()` 与 `pending_toast_for_test`。
  - `voice_actions.rs`：虚拟麦克风开关（失败自动回退 `false` 并落盘）、语音槽位增删改、ASR 语言/线程（`clamp(1,4)`）/ITN/上屏/纠正规则（`set_asr_corrections`）、模型刷新/下载（`sofadec-asr-download` 线程经 `async_channel` 回报进度）/取消/删除、`pub(crate) sync_voice_settings`。
  - `pages/about.rs`：版本/配置目录与「检查更新」卡片（`switch-update-auto-check-control`、`update-check-now`、`update-download`、`update-cancel-download`、`update-open-page`、`update-open-downloaded`）。
  - `pages/device.rs`：设备状态/遥控器电量行（`remote-battery-bar` / `remote-battery-unavailable`）/最近动作/错误提示；「最近录音」渲染为科技蓝可点击链接（`.id("last-recording-link")` + 同名 `debug_selector`，`Div` 必须 Stateful 才有 `on_click`；浅色 `#2563eb` / 深色 `#60a5fa`，勿用 `theme.link`——会回落到近黑 `primary`）。
  - `pages/settings.rs`：第 4 个业务页签（索引 3），系统集成开关、录音存储目录、「语音槽位与采集」卡片、「虚拟麦克风」、「本地语音识别（SenseVoice）」（`asr_settings.rs`）与「配置备份与恢复」卡片。
  - `pages/voice_settings.rs`：语音槽位增删/启停/模式/锁存（选择器 `voice-add-{key}`、`voice-slot-{enable|latch}-{key}-control`、`voice-slot-mode-{key}-{mode}`、`voice-slot-remove-{key}`，key 为小写 Debug 名）。
  - `pages/asr_settings.rs`：ASR 模型下载/取消/校验/删除、语言/线程/ITN/上屏控件、识别纠正规则入口与「最近识别」。
  - `pages/asr_corrections.rs`：识别纠正规则摘要行与多行 `Textarea` 管理对话框（`parse_corrections` / `format_corrections`，选择器 `asr-corrections-open`、`asr-corrections-input`、`dialog-ok`、`dialog-cancel`）。
  - `pages/buttons.rs` + `pages/buttons/{layout,card,remote}.rs`：按键映射实物画板。`binding_key_id(button, trigger) -> u64`（`(button as u8 as u64) * 4 + trigger_ix`）；`layout.rs` 提供纯几何（`BoardGeometry`、`hotspot_for`、`connector_route`，`#[doc(hidden)] pub` 供测试）；`card.rs` 解析 Global/Profile 三态并渲染手势格；`remote.rs` 渲染 PNG、15 个热区与全板 `canvas` 贝塞尔连线；工具栏支持「+ 添加应用 / 移除该应用」。
  - `pages/action_presets.rs` / `action_params.rs`：预设动作表（`visible_presets(trigger)` 过滤长按专属 hold 动作）、`parse_combo` 与动作编辑器对话框 `open_action_editor`（已覆盖槽位显示 `dialog-restore-inherit` 恢复继承全局，走普通 `Button` + `clear_override`，勿用 `DialogAction`）。
  - `pages/import_export.rs`：`start_transfer(TransferAction)` 完整配置/单布局导出导入，portal 失败降级路径输入，导入前确认框，通知使用 `Anchor::BottomRight`。
  - `pages/profiles.rs`：布局卡片列表、单布局导出/导入入口、`open_profile_dialog`（`index == Some(usize::MAX)` 表示用当前外部窗口新建）。

## 7. `test/`（`sofadec-tests`）

| 测试文件 | 覆盖范围 |
| --- | --- |
| `test/tests/gesture.rs` | 12 个手势时序测试（单击、延迟单击、双击、长按抑制、看门狗、鼠标移动重复、reset 释放） |
| `test/tests/config.rs` | 默认映射契约、fail-closed 反序列化、原子写入、schema 版本拒绝、三态覆盖合并 |
| `test/tests/discovery.rs` | 免权限 sysfs 遥控器识别（蓝牙 `id/vendor`、USB `idVendor`、非遥控器过滤） |
| `test/tests/hotplug.rs` | udev `uaccess` 授权竞态重试、重试上限与停止标志 |
| `test/tests/keycodes.rs` | `/proc/bus/input/devices` 键位图解码与内置真机键码表契约 |
| `test/tests/executor.rs` | Mock `InputInjector` 验证修饰键顺序、Hold 配对、Composite 步进 |
| `test/tests/atvv.rs` | ATVV 控制通道字节 → 语音键事件映射、GET_CAPS_RESP 大端解析与非法帧拒绝、v1.0 `MIC_OPEN`/`MIC_CLOSE`/保活命令与 `AtvvMicController` 流状态机 |
| `test/tests/voice.rs` | 31 个测试：IMA ADPCM 帧解码、20B 重组与重同步、WAV 原子落盘读回、worker 开关/动态配置/截断/空会话过滤、DSP 高通/EQ/响度归一/停顿噪声门限/软限幅/峰值限幅、谱降噪、喷麦双路径（含 16ms 前视前沿抑制）、2–8kHz 去齿音、首尾淡化 |
| `test/tests/opener.rs` | 4 个测试：`file://` URI 百分号编码（空格/中文/保留字符）、相对路径展开、Cinnamon → `org.Nemo` 路由、`dbus-send` ShowItems 参数（`array:string:` 前缀） |
| `test/tests/autostart.rs` | XDG autostart 桌面项生成、Exec 转义、启停幂等与 tempdir 隔离 |
| `test/tests/mouse_buttons.rs` / `desktop_actions.rs` | 鼠标侧键/长按按住配对与降级、composite 步间延迟常量、进程匹配、10 窗上限、`WM_DELETE` 报文与 Mock `DesktopControl` 路由 |
| `test/tests/bundle.rs` / `single_instance.rs` | 完整配置/单布局往返、备份内容、非法信封拒改盘、单绑定 fail-closed、配置目录内导出拒绝；单实例转发 `show`、Drop 重抢、8 线程竞争唯一主实例 |
| `test/tests/voice_gesture.rs` / `voice_routing.rs` | 语音锁存全边沿与 550ms 边界、迁移幂等、模式循环落盘、fail-closed；fanout 背压丢弃、ASR/WAV 路由与在途路由保持、空/短会话零投递、1s 截断、引擎级锁存 + `voice_mode_cycle` 全链路 |
| `test/tests/voice_latch_bridge.rs` | 短按锁存回写 `OpenMic` 续录完整 WAV、二次短按回写 `CloseMic`、松手不重开、长按不重开、最长时长自动回写 `CloseMic` |
| `test/tests/ui.rs` / `ui_buttons.rs` / `ui_voice.rs` | 无头 UI 测试（外部窗口预填、共享区块面板 `painted_quads` 虚线透明断言、设置页开关落盘、语音槽位增删改与模式切换通知、最近录音链接、完整配置与单布局导入导出；实物画板几何、15 热区与 54 手势格、对话框取消/保存持久化、长按 hold 预设可见性、布局覆盖恢复继承/屏蔽与全局独立持久化、工具栏增删应用；虚拟麦克风失败回退、ASR 卡片全控件持久化/模型删除/最近识别展示） |
| `test/tests/vmic.rs` / `asr_latency.rs` | 重采样分包等价性、FIFO 回环与 Drop 清理、pactl 参数与源名清洗、失败路径不留 FIFO、Vmic 引擎级无 WAV 流式输出（`#[ignore]` 真实 PipeWire 生命周期）；ASR 后台预热复用/失败重试、ASR 投递逐位跳过 WAV 母带 DSP |
| `test/tests/asr_model.rs` / `asr_routing.rs` / `asr_latency.rs` | 模型状态检查、三源回退与 `.part` 清理、`UreqFetcher` 本地 HTTP 哈希校验；worker 懒加载、仅改纠正规则热更新不重建、语言变更重建与竞态、后台预热、跳过 ASR 落盘 DSP、引擎 ASR 上屏/仅显示/空语音/缺模型；`#[ignore]` 真实 SenseVoice 解码与纠正（`SOFADEC_TEST_WAV` / `SOFADEC_TEST_CORRECTION`） |
| `test/tests/asr_correct.rs` / `x11_text.rs` | 拼音解析（带/不带声调、多音字词组、长规则优先、边界阻断、ASCII 字面回退）；Unicode keysym、空闲/借用键码筛选、全满键表规划；`#[ignore]` 隔离 X11 窗口连续中文上屏与键表零残留 |
| `test/tests/battery_policy.rs` | BAS UUID、10/20/30/60/120s 退避、单字节 `0..=100` 边界；`#[ignore]` 真机 BAS 读数与停止测试 |
| `test/tests/update_check.rs` / `ui_update.rs` | SemVer 排序、Release JSON 解析、每日配额与时钟回拨、代理构建、`SHA256SUMS` 解析、Mock 下载校验/取消、本地 HTTP 200/403/404/500 分类；`#[ignore]` live GitHub 检查；无头 GPUI 电量行/顶栏胶囊与「关于」页更新卡片测试 |

上一篇：[AI 01 项目上下文与硬性约束](01-context.md) · 下一篇：[AI 03 标准维护工作流](03-workflows.md)
