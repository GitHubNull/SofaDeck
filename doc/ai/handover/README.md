# AI 任务转交文档（Handover Index）

本目录集中存放 SofaDeck 的**跨会话 / 跨代理任务转交文档**。当一次工作告一段落（或需要交给新的 AI 编程代理继续）时，在这里新增一篇自包含转交文档，并在下表登记。

## 阅读顺序（新接手的代理）

1. 先读仓库根目录 [AGENTS.md](../../../AGENTS.md) 与 `doc/ai/01-context.md` → `02-module-map.md` → `03-workflows.md`。
2. 读本目录**最新一篇**转交文档（编号最大的文件），确认已验证基线、未决问题、环境坑与禁区。
3. 转交文档只记录**当时的事实快照**；涉及文件路径、API、键码或配置字段时，动手前必须再用 `Grep` / `Read` 核对当前代码，以当前代码为准。

## 编写规范

- **命名**：`NN-YYYY-MM-DD-主题.md`，`NN` 从 `01` 起递增，不回填、不改写历史转交文档。
- **目录唯一**：所有转交文档只放本目录，不散落到 `doc/usage/`、`doc/dev/` 或各 crate 下。
- **内容自包含**：新会话没有其他会话的聊天记录，文档必须写清「为什么做、做了什么、验证证据、没做完什么、下一步怎么验」，避免只写"已完成"三个字。
- **区分三态**：明确标注 `已验证` / `已修复待复测` / `未实现（范围外）`，不把骨架或推测写成完成。
- **同步更新**：写新转交文档后，更新本索引、并在 `doc/ai/02-module-map.md` / `03-workflows.md` 中同步受影响模块的变化。

## 转交记录索引

| 编号 | 日期 | 文档 | 基线 / 状态摘要 |
| --- | --- | --- | --- |
| 01 | 2026-12-13 | [01-2026-12-13-v1-baseline.md](01-2026-12-13-v1-baseline.md) | v0.1.0 首个版本：42 测试全绿、clippy 零告警；四页 GPUI 界面 + 对话框保存修复；语音键经 ATVV GATT 桥接触发已真机验证；待观察蓝牙偶发瞬断与 `▣` 键码 |
| 02 | 2026-12-13 | [02-2026-12-13-yaml-and-keycode-audit.md](02-2026-12-13-yaml-and-keycode-audit.md) | **v0.2.0**：配置迁移至 YAML（弃用 JSON 兼容，用户配置已转换）；实测定论 ▣=`KEY_TV`(377)→`tv` 槽位、164 无物理来源；ATVV 桥新增会话时长 WARN 日志；42 测试全绿 |
| 03 | 2026-12-13 | [03-2026-12-13-v2-voice-tray-autostart.md](03-2026-12-13-v2-voice-tray-autostart.md) | **v0.3.0**（2026-12-14 发布）：语音 RX 重组 + IMA ADPCM 解码落 WAV（含六轮真机 DSP 调优）、SNI 系统托盘与关窗最小化、XDG 开机自启（`--minimized`）、设置页与 `settings.yaml`、示意图 ▣ 映射 `ButtonId::Tv` 与科技蓝高亮；92 测试全绿、clippy 零告警 |
| 04 | 2026-12-14 | [04-2026-12-14-v2-voice-listening-acceptance.md](04-2026-12-14-v2-voice-listening-acceptance.md) | **v0.3.1**（2026-12-14 发布）：第七轮 DSP 用户听感验收定稿（残余破音=麦克风硬件上限，停止迭代）、最近录音链接经 `org.Nemo` ShowItems 打开目录并选中 WAV（Cinnamon 双进程坑 + `array:string:` 前缀）、蓝牙瞬断自动重附与适配器断电排查实证；98 测试全绿、clippy 零告警 |
| 05 | 2026-12-14 | [05-2026-12-14-v0.4.0-batch-a-b.md](05-2026-12-14-v0.4.0-batch-a-b.md) | **v0.4.0（批次 A+B，commit `7b9464d` 已发布）**：鼠标侧键/长按拖拽、`close_application`/`focus_input`、composite 步间延迟 1.2s/0.12s、完整配置与单布局导入导出（自动备份 + CLI + portal 降级）、abstract socket 单实例唤起；本机真机验收通过 |
| 06 | 2026-12-14 | [06-2026-12-14-v0.4.1-batch-c.md](06-2026-12-14-v0.4.1-batch-c.md) | **v0.4.1 已发布（批次 C）**：多语音槽位 `voice_slots`（旧配置幂等迁移）、短按锁存 `voice_gesture.rs` + `atvv_mic.rs`（v1.0 锁存回写 `MIC_OPEN`/`MIC_CLOSE`/20s 保活）、单 owner 会话协调、`voice_mode_cycle` 持久化切换、多出口路由 `voice/routing.rs`；145 测试全绿、clippy 零告警、真机短按锁存验收通过（3–4s 完整 WAV） |
| 07 | 2026-12-15 | [07-2026-12-15-v0.4.2-batch-d-e.md](07-2026-12-15-v0.4.2-batch-d-e.md) | **v0.4.2 已发布（批次 D+E）**：虚拟麦克风 `vmic.rs`（`module-pipe-source` + FIFO + `LinearResampler`）、本地离线 ASR `asr/`（SenseVoice int8 三源 SHA-256 下载、`ureq 3.6` NativeTls 修复、worker 热更新竞态修复、后台预热 + 跳过落盘 DSP 降延迟、内嵌 6.6 万词纯 Rust 拼音纠正 `correct.rs` + 规则管理对话框）、X11 Unicode 实时键表安全借用 + 逐批原值还原 `x11_text.rs`、CLI `model-download`/`asr-test`；185 测试全绿（含 3 项真机 `--ignored`）、clippy 零告警 |
| 08 | 2026-12-15 | [08-2026-12-15-v0.4.3-batch-f.md](08-2026-12-15-v0.4.3-batch-f.md) | **v0.4.3 待发布确认（批次 F）**：BLE BAS 电量 `battery.rs`（复用 ATVV `Device`，5s GATT 超时 + 10–120s 退避，真机读 100%）、GitHub Releases 检查更新 `update.rs`（每日先记账后联网 + 时钟回拨容错、403 限流/404 私有仓库分类、强制 `SHA256SUMS` 校验下载、不自动替换二进制）、「关于」页更新卡片与顶栏/设备页电量 UI；196 测试全绿、clippy 零告警、全部文件 ≤500 行 |

上一篇：[AI 03 标准维护工作流](../03-workflows.md) · 返回：[README](../../../README.md)
