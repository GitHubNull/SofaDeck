# Changelog

本项目所有重要变更均记录在此文件。

格式遵循 [Keep a Changelog](https://keepachangelog.com/zh-CN/1.1.0/)，版本号遵循 [Semantic Versioning](https://semver.org/lang/zh-CN/)。

## [0.4.6] - 2026-12-16

### Added
- **GitHub Actions 自动化编译打包发布（`.github/workflows/release.yml`）**：仅在推送符合语义化版本 2.0.0 的 `v` 前缀标签（如 `v0.5.0`、`v0.5.0-beta.1`）时触发，依次执行标签与 7 个 crate 版本一致性校验、`fmt` / `clippy` / 全量测试门禁、release 编译打包与产物自检，并自动创建 GitHub Release（带 `-` 预发布后缀的标签自动标记为 Pre-release，不触发正式版应用内更新提示）；`.deb` 控制文件版本号将首个 `-` 转为 `~`，确保预发布版在 apt 中低于同号正式版。

### Fixed
- **点击关闭窗口不收缩到托盘、滞留在任务栏且关不掉**：`handle_close_request` 原先调用 `window.minimize_window()`，而 `gpui-pre-linux` 的 X11 `minimize()` 只发送 `WM_CHANGE_STATE(IconicState)`（仅 iconify 到任务栏，Cinnamon grouped-window-list 仍保留按钮）且遗漏 `xcb_flush()`，从关闭回调触发时请求还会滞留在客户端缓冲区；同时自定义标题栏 ×、Alt+F4、任务栏关闭全部被拦截成最小化并返回 `false`，没有任何退出路径。现新增 `platform-linux/src/x11_tray.rs`（`x11rb`，预建连接与 atom 缓存），关闭到托盘时经 EWMH 向根窗口同批 flush 发送 `_NET_WM_STATE_SKIP_TASKBAR` / `_NET_WM_STATE_SKIP_PAGER` 与 `WM_CHANGE_STATE`，使窗口从屏幕与任务栏彻底隐藏、仅留托盘图标；托盘「显示主窗口」/ 单实例唤起先同批发送 `_NET_WM_STATE` REMOVE 与 `_NET_ACTIVE_WINDOW` 再 `activate_window()` + `refresh()` 还原并前置。隐藏能力不可用（无托盘 / 无 X11 句柄 / 连接失败）时关闭直接退出应用，不再留下关不掉的窗口；`--minimized` 自启改为仅在托盘可用时首帧隐藏并做有限次定时重试（用户还原即取消），启动后不再出现在任务栏。

## [0.4.5] - 2026-12-15

### Changed
- **按键映射页改为实物画板布局**：中央显示白色 Chromecast 遥控器实物图（`doc/assets/remote-chromecast.png`），左右两侧排列按键卡片并通过贝塞尔曲线连接至对应实体按键；卡片内直接展示并编辑单击 / 双击 / 长按三种手势，顶部工具栏支持一键「+ 添加应用」与「移除该应用」；应用布局覆盖支持在编辑器左下角一键「恢复继承全局」。
- **设置与状态面板样式统一**：系统集成、录音存储、语音槽位与采集、本地语音识别、配置备份与恢复、设备连接页已连接设备卡片与运行状态、关于页软件信息与检查更新、应用布局页布局列表卡（生效项以强调色虚线边框与徽标区分）与当前窗口工具条等区块统一改为透明背景 + 虚线边框样式，不再使用灰色实底。

### Fixed
- **系统托盘图标与软件图标不一致**：托盘不再使用程序化生成的青蓝色圆点，改为内嵌同一份 `doc/assets/icon.png` 品牌图标，在浮点预乘后缩放输出 22×22 与 32×32 两档 ARGB32 像素，避免透明边缘黑晕。
- **Switch 开关与分段选项选中态颜色**：全仓 Switch 显式设置 `.color(theme.success)`，开启时显示绿色（浅色 `#22c55e` / 深色 `#4ade80`），关闭时保持主题灰色；识别语言、识别线程数、语音槽位出口模式等多选一按钮组统一改用 `ui.rs::option_toggle_button`，选中态使用同款实心绿底白字（带 `selected` / `toggled` 语义，悬停不变回近黑色），不再回落到 `theme.primary`。
- **虚拟麦克风在 Mint 声音设置中卡死、静音且无法调节**：`module-pipe-source` 通过 `source_properties` 设置唯一 `media.name`（隔离 WirePlumber 默认恢复的共享 `pipe` 静音/88% 音量状态）、`device.description="SofaDeck Microphone"` 与 `device.class=microphone`（让 Cinnamon 声音设置显示友好名称与麦克风图标，而非原始节点名），并显式指定 `node.driver=false priority.driver=0`，避免 16kHz FIFO 在电平表 attach 时抢占 48kHz 桌面音频图时钟导致卡死；加载后主动取消静音并设为 100% 音量，所有 `pactl` 调用增加 3s 超时强杀兜底，不再无限阻塞引擎线程。
- **语音识别模式短按锁存失效**：锁存期间向采集 worker 发送 `WorkerMsg::SetLatched(true)`，挂起 600ms RX 静默自动收尾，避免重开麦间隙或语句间自然停顿触发 `Discarded`/`Saved` 导致会话提前复位关麦；`AtvvMicController` 在锁存期间收到任意原因码的 `AUDIO_STOP [0x00, ..]`（含 `0x01` 超时）立即重发 `MIC_OPEN`。

## [0.4.4] - 2026-12-15

### Added
- **应用图标与安装打包**：窗口 / 任务栏 / Alt+Tab 接入品牌图标（`WindowOptions.icon` 内嵌 `doc/assets/icon.png` 写入 `_NET_WM_ICON`，`WindowOptions.app_id = "sofadec-app"` 补齐 `WM_CLASS` 以匹配启动器与前台窗口识别）；新增应用菜单启动器 `script/sofadec.desktop` 与安装脚本 `script/install-app.sh`（默认免 root 安装到 `~/.local`，补齐用户级 `hicolor/index.theme` 并刷新 `gtk-update-icon-cache`，自动迁移已有自启项，支持 `--prefix` 系统级安装）；发布包提供 `.tar.gz` 与 Linux Mint / Ubuntu `.deb` 两种格式（`postinst` 自动刷新图标与桌面缓存），二进制经 `strip` 精简体积。

### Changed
- **窗口标题栏左对齐与顶栏精简**：改用客户端窗口装饰（`WindowDecorations::Client` + `component::TitleBar`），窗口标题 `SofaDeck` 左对齐显示在标题栏左侧，移除页签栏左侧重复的大号软件名；自定义关闭按钮保持「最小化到托盘 / 退出」行为，无合成器环境下自动回退原生标题栏且不重复绘制。

## [0.4.3] - 2026-12-15

### Added
- **遥控器电量显示（BLE Battery Service，`platform-linux/src/battery.rs`）**：复用 ATVV 已附着的 BlueZ `Device` 订阅标准电量服务（`0x180F` / `0x2A19`），严格校验单字节 `0..=100`，GATT 调用带 5s 超时；无 BAS 的遥控器优雅降级为「不可用」，瞬时故障按 10s/20s/30s/60s/120s 退避重试，断连自动清空。顶栏新增 `电量 XX%` 胶囊（≤20% 红色警示），「设备」页运行状态新增「遥控器电量」进度条，CLI `run` 打印 `[battery]` 状态；新增 `EngineEvent::BatteryLevel(Option<u8>)`。
- **GitHub Releases 检查更新（`platform-linux/src/update.rs` + `app/src/update.rs`）**：支持启动后每日一次静默自动检查（发起前先落盘 `settings.yaml` 的 `update.last_checked_at`，含时钟回拨容错）与「关于」页手动检查；`ureq 3.6` 显式 NativeTls + 自动读取 `HTTPS_PROXY`/`HTTP_PROXY`；语义化版本比较（正式版 > 同号预发布版，忽略草稿与非法标签）；403 限流与 404 私有/无发布精确分类提示；下载前强制拉取 `SHA256SUMS` 校验，缺失或不匹配拒绝落盘并清理 `.part`，支持进度显示与取消；**仅提示与下载，绝不自动替换运行中的二进制**。

### Changed
- **文件行数治理**：将 ATVV 纯协议解析（`VoiceKeyEvent` / `AtvvCaps` / `parse_ctl_event` / `parse_audio_sync` / `parse_caps_resp`）移入 `atvv_mic.rs` 并在 `atvv` 原路径重导出，`atvv.rs` 与 `engine.rs` 均降回 ≤500 行。

## [0.4.2] - 2026-12-15

### Added
- **虚拟麦克风（`virtual_mic` / `vmic.rs`）**：开启后经 `pactl load-module module-pipe-source` 注册系统音源 `sofadec_mic`（16kHz / s16le / 单声道，模块 ID 支持 `u32`），私有 FIFO（`$XDG_RUNTIME_DIR/sofadec/mic.fifo`）由独立写线程以 `O_NONBLOCK` 打开并阻塞写入；`LinearResampler` 以 O(1) 状态将 8kHz/16kHz 实时流式重采样到 16kHz，跳过落盘 DSP 链直接输出，不写 WAV；退出/关闭时自动卸载模块并清理 FIFO。
- **本地离线语音识别（SenseVoice，`platform-linux/src/asr/`）**：默认 `asr` feature 集成 `sherpa-onnx =2.0.4`（静态链接），支持中/英/日/韩/粤语与自动检测、1/2/4 线程、逆文本正则化（ITN）；模型（约 228.2 MB int8）按 `hf-mirror.com → ModelScope → HuggingFace` 三源下载，全程流式 SHA-256 校验 + `.part` 原子重命名，支持取消与本地代理（`HTTPS_PROXY` / `HTTP_PROXY`）。
- **X11 Unicode 文字上屏（`x11_text.rs`）**：识别结果经 X11 空闲键码临时重映射（Unicode keysym `0x0100_0000 | codepoint`）+ XTEST 直接键入当前聚焦窗口，不占用剪贴板，退出自动还原键码；也可关闭上屏仅在通知与「最近识别」中查看；识别模型未就绪或虚拟麦克风未开启时自动回退保存 WAV。
- **离线识别纠正规则（`asr/correct.rs`）**：内嵌 sherpa-onnx / pypinyin 拼音词库（66,395 词，纯 Rust 实现，零额外下载与运行时依赖），支持中文短语按拼音匹配所有同音词（如「复制没有问题 => 复测没有问题」同时命中「付制/附制没有问题」）、带/不带声调的拼音规则（`fu4ce => 复测`）及 ASCII 大小写不敏感替换；仅修改规则时热更新，不重建识别模型。设置页「识别纠正规则」对话框与 `sofadec asr-test --correction "原词 => 目标词"` 均可编辑验证。
- **CLI 与设置页**：新增 `sofadec model-download`（下载/校验模型）与 `sofadec asr-test <wav>`（离线识别测试，不注入按键，自动读取 `settings.yaml` 规则）；设置页新增「虚拟麦克风」开关、「本地语音识别（SenseVoice）」卡片（模型下载/取消/校验/删除、语言/线程/ITN/上屏开关、识别纠正规则管理）及「最近识别」展示。

### Changed
- **语音识别延迟优化**：`asr` 出口在线时跳过落盘级 WAV 母带后处理链（谱降噪/响度归一/前视限幅等，debug 构建下每 4 秒音频可省约 0.57s、长句省 1.3–2.0s），原始解码 PCM 直送 SenseVoice；存在已启用的 ASR 槽位时在后台 worker 预热模型（省首次约 2.6s 懒加载）；X11 上屏将连续重映射合批发送（每 4 个空闲键码仅 1 次同步，减少 `MappingNotify` 风暴）；默认识别线程数由 2 调整为 4（4 秒音频解码约 90ms）。

### Fixed
- 修复 `ureq 3.6` 仅启用 `native-tls` 时默认 `TlsProvider` 仍为 `Rustls` 导致 HTTPS 请求运行时 panic 的问题（显式指定 `TlsProvider::NativeTls`）。
- 修复 ASR worker 在 `recv_timeout` 中先收到语音包、后处理排队的 `UpdateSettings` 时用旧语言/旧参数识别的竞态（每个语音包识别前再次排空控制通道）。
- **修复第二句起中文无法上屏（`X11 键盘映射没有空闲键码`）**：旧实现缓存首次键表并在退出时将键码清零，既污染了系统原有的 `XF86*` 多媒体键映射，又在唯一的空键码被占用后导致后续句子找不到空行。现改为每次上屏实时查询键表、按键状态与修饰键映射，优先用全零空行、不足时安全借用非修饰键且未按下的高位键码，每批输入后立即恢复原键码行，异常退出（`Drop`）亦按原值还原。
- 无空闲 X11 键码时，纯 ASCII 识别文本仍可正常上屏（仅含需重映射的 Unicode 字符时才要求可借用的键码）。

## [0.4.1] - 2026-12-14

### Added
- **多语音槽位与短按锁存**：`settings.yaml` 新增 `voice_slots`（`BTreeMap<ButtonId, { enabled, mode: record|asr|vmic, latch }>`），可为「语音」及其他遥控器按键独立配置语音采集；短按（<550ms）锁存继续说话、再按一次结束，长按（≥550ms）松手即结束；旧版 `voice_capture.enabled: true` 自动幂等迁移为 `mic` 槽位（`latch: false`），显式禁用槽位不被覆盖。
- **语音模式切换动作 `voice_mode_cycle`**：循环切换 `本地录音 → 语音识别 → 虚拟麦克风`，立即持久化并在右下角弹出通知；在途会话保持原路由收尾后再切换；禁止嵌套进 `composite`。
- **语音多出口路由（`voice/routing.rs`）**：实时 PCM 有界通道非阻塞 fanout（背压/断开自动丢弃，不阻塞 ATVV 解码）+ 会话结束 ASR `Utterance` 投递或回退 WAV；设置页新增「语音槽位与采集」卡片与会话状态提示。

### Fixed
- **修复 v1.0 短按锁存只录到 0.0 秒即回待机**：Chromecast 固件在物理按键松开时即停止 HTT 推流（`AUDIO_STOP`）；新增 `atvv_mic.rs` 主机麦克风控制状态机，短按锁存后自动向遥控器回写 `MIC_OPEN (0x0c 0x00)` 切换为软件持续推流，再次短按、长按结束或超时收尾时回写 `MIC_CLOSE (0x0d, stream_id)`（保留完整 8 位流号），并每 20 秒发送 `0x0e` 保活防止长录音被固件截断。
- 短按松开进入锁存时同步向 UI 推送 `VoiceSessionState::Latched`；任何已发出 `Started` 的会话（含短/空会话、中途禁用、ASR 投递）均以静默 `Discarded` 收尾，确保引擎锁存状态必定复位。

## [0.4.0] - 2026-12-14

### Added
- **鼠标增强动作**：新增侧键单击 `mouse_x1_click` / `mouse_x2_click`（`BTN_SIDE` / `BTN_EXTRA`）与长按专属按住动作 `mouse_left_hold` / `mouse_right_hold` / `mouse_x1_hold` / `mouse_x2_hold`（松开遥控器按键即释放，其他槽位自动降级为轻点）。
- **窗口关闭与输入聚焦**：新增 `close_application`（X11 `WM_DELETE_WINDOW` 正常关闭当前窗口或按进程名/`WM_CLASS` 匹配关闭，上限 10 个，绝不强杀）与 `focus_input`（发送聚焦快捷键，或移动指针到绝对坐标并单击左键）；动作编辑器支持参数填写。
- **配置导入导出与自动备份**：支持完整配置包（全局按键 + 应用布局 + 键码覆盖 + 通用设置）与单个应用布局的 YAML 导出/导入；导入前自动快照到 `~/.config/sofadec/backups/<时间戳>/`，先校验顶层信封与版本再原子替换，单条坏动作仍按 fail-closed 降级为 `disabled`；提供设置页/布局页入口（portal 缺失时降级路径输入）及 CLI `export` / `import` / `export-profile` / `import-profile`。
- **单实例运行**：基于 Linux abstract unix socket（`sofadec-<uid>-v1`）实现每用户单实例；重复启动向首实例发送 `show` 并退出，首实例自动唤起前置主窗口，进程退出无残留锁文件。

### Changed
- **组合动作步间延迟对齐 MoteDeck**：`launch_app` 之后等待 1.2s，其余步骤之间等待 0.12s（原为统一 5ms）。

## [0.3.1] - 2026-12-14

### Added
- **「最近录音」可点击直达**：设备页最近录音显示为蓝色链接，点击经 D-Bus `FileManager1.ShowItems` 在文件管理器中打开所在目录并**自动选中对应 WAV**；Cinnamon 下自动路由到窗口进程 `org.Nemo`（标准名由 `nemo-desktop` 桩进程持有，只开目录不选中），其他桌面走标准 `org.freedesktop.FileManager1`，失败回退 `xdg-open` 打开目录；打开动作在独立线程执行，不阻塞 UI。

### Changed
- **第七轮真机 DSP 调优（用户听感验收通过）**：去齿音分频 4.2kHz→2.8kHz（覆盖存在感 EQ 抬升的 2–4.2kHz 齿音，高频带最低增益 0.40→0.35）；喷麦抑制前视 8ms→16ms（513 抽头 FIR，覆盖 65Hz 检测群延迟），新增 0.5ms/0.3ms 亚快包络与快沿入口，全频/过载最低增益降至 0.16/0.14；句间门限改为 `min(1.8×P10, 0.40×P85)` + 二次向下扩张（最深 0.10→0.04）。9 组真机原始录音离线回放：顶轨（>24k）样本最多 1497→13、2–8kHz 齿音爆发峰值最多 −10.5dB、停顿底噪 P10 最多 1453→690。残余轻微破音确认为遥控器麦克风硬件上限，停止 DSP 迭代。

### Fixed
- 修复 Cinnamon 下点击最近录音只打开目录不选中文件的问题（两处根因：`nemo-desktop` 桩进程持有标准 FileManager1 名；`dbus-send` URI 参数缺少 `array:string:` 类型前缀导致 `Unknown type "file"` 静默失败）。

## [0.3.0] - 2026-12-14

### Added
- **语音音频采集落 WAV**：按住语音键经 ATVV RX 通道采集麦克风音频，优先协商 ATVV v1.0（`AcquireNotify` 独立 socket 订阅，失败回退 `StartNotify`；老固件回退 v0.4 并补 `MIC_OPEN`/`MIC_CLOSE` 握手），连续解码 IMA ADPCM，原子写出 16kHz / 16-bit / 单声道 WAV；与语音键手势绑定并行，默认关闭。
- **完整本地语音后处理链**：70Hz 去直流 + 85Hz 四阶高通（抑制 ~58Hz 风扇哼声）、辅音存在感 EQ（2.8kHz）、220Hz 低架补人声厚度、自动响度均衡（P85 有效语音归一 + 句间降噪扩张 + tanh 软限幅）、STFT Wiener 谱降噪、双路径喷麦/宽带过载抑制（`<65Hz` 压力冲击 + 削波爆破前视闪避）、4.2kHz 动态去齿音、24k 前视峰值限幅与首尾淡化。
- **系统托盘与关窗最小化**：基于 `ksni`（StatusNotifierItem，零系统库依赖）实现托盘图标、左键/菜单还原主窗口与菜单退出；支持无 SNI watcher 环境降级为普通窗口。
- **XDG 开机自启**：原子写入 `~/.config/autostart/sofadec.desktop`，以 `--minimized` 最小化自启；启动时按桌面文件实际状态校正开关。
- **「设置」页签与 `settings.yaml`**：新增第 4 个业务页签，提供托盘、关窗最小化、开机自启、按住说话录音四个开关及「打开录音目录」入口；支持运行期热更新录音目录与最长时长。
- **实体键按下示意图高亮**：引擎 `ActionExecuted` 携带 `ButtonId`，在按键映射页实时切换选中键并显示科技蓝描边、外环辉光（方向键附 90° 蓝色圆弧），同步刷新「最近动作」。
- **调试开关**：`SOFADEC_DEBUG_RAW=1` 配对保存未处理原始 PCM（`recordings/raw/`）并支持增益轨迹导出；`SOFADEC_NS_OFF=1` 可关闭谱降噪做 A/B 对比。

### Fixed
- 修复首轮真机误协商 v0.4 且缺少 `MIC_OPEN` 导致录音为断续白噪声的问题。
- 修复 D-Bus `StartNotify` 高频音频丢包/合并导致的断续与末尾词语截断（改为 `AcquireNotify` + 150ms 尾包排空窗口 + 600ms RX 静默兜底）。
- 修复 `AcquireNotify` 断连 EOF 返回空包造成空转死循环的问题。
- 修复底部 ▣ 卡片误绑 `ButtonId::InputSwitch` 导致物理 ▣ 键（`KEY_TV = 377`）按下时示意图不高亮的问题。

## [0.2.0] - 2026-12-13

### Changed
- **配置格式迁移为 YAML（不兼容旧 JSON）**：配置文件改为 `~/.config/sofadec/key_bindings.yaml`、`app_profiles.yaml`、`keycodes.yaml`（`serde_yaml 0.9`），保留 `schema_version`、原子写入与 fail-closed 解析。

### Added
- **ATVV 断连观测增强**：语音桥新增附着会话编号与断连维持时长 WARN 日志（`session #N lasted X.Xs`）。

### Fixed
- **Chromecast 键码实测校准**：底部 ▣ 输入源键实测发出 `KEY_TV`(377)，绑定在 **TV（`tv`）** 槽位；移除未实测的 `KEY_PROG1`(148) → `InputSwitch` 猜测映射。

## [0.1.0] - 2026-12-13

### Added
- 首个版本：Rust + GPUI Kit 复刻 MoteDeck 核心功能，支持 Linux Mint / Ubuntu（X11 会话）。
- 单击 / 双击（300ms）/ 长按（550ms）手势，键盘组合键、系统音量/媒体键、鼠标模拟、启动应用与组合动作（最多 20 步）。
- 基于 X11 前台窗口的应用布局自动切换（稀疏覆盖三态语义），`evdev` 独占捕获 + `uinput` 注入（键码 ≤247 校验）与蓝牙断连自动重抓。
- ATVV GATT 桥接捕获语音键按下/松开事件（仅按键事件），四页 GPUI 设置界面与 42 项自动化测试。

[Unreleased]: https://github.com/GitHubNull/SofaDeck/compare/v0.4.4...HEAD
[0.4.4]: https://github.com/GitHubNull/SofaDeck/compare/v0.4.3...v0.4.4
[0.4.3]: https://github.com/GitHubNull/SofaDeck/compare/v0.4.2...v0.4.3
[0.4.2]: https://github.com/GitHubNull/SofaDeck/compare/v0.4.1...v0.4.2
[0.4.1]: https://github.com/GitHubNull/SofaDeck/compare/v0.4.0...v0.4.1
[0.4.0]: https://github.com/GitHubNull/SofaDeck/compare/v0.3.1...v0.4.0
[0.3.1]: https://github.com/GitHubNull/SofaDeck/compare/v0.3.0...v0.3.1
[0.3.0]: https://github.com/GitHubNull/SofaDeck/compare/v0.2.0...v0.3.0
[0.2.0]: https://github.com/GitHubNull/SofaDeck/compare/v0.1.0...v0.2.0
[0.1.0]: https://github.com/GitHubNull/SofaDeck/releases/tag/v0.1.0
