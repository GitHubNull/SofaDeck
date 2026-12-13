# Changelog

本项目所有重要变更均记录在此文件。

格式遵循 [Keep a Changelog](https://keepachangelog.com/zh-CN/1.1.0/)，版本号遵循 [Semantic Versioning](https://semver.org/lang/zh-CN/)。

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

[0.3.0]: https://github.com/GitHubNull/SofaDeck/compare/v0.2.0...v0.3.0
[0.2.0]: https://github.com/GitHubNull/SofaDeck/compare/v0.1.0...v0.2.0
[0.1.0]: https://github.com/GitHubNull/SofaDeck/releases/tag/v0.1.0
