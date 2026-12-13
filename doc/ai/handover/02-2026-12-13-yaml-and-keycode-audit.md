# 转交 02：配置迁移 YAML、▣ 键码定论与 ATVV 断连观测

> **转交日期**：2026-12-13
> **版本 / 标签**：`v0.2.0`（配置格式改为 YAML，不兼容旧 JSON）
> **宿主环境**：Linux Mint 22.3（Cinnamon / X11 `DISPLAY=:0`），Rust `1.100.1`
> **前置基线**：[01-2026-12-13-v1-baseline.md](01-2026-12-13-v1-baseline.md)（v0.1.0）
> **本轮范围**：转交 01 第 3 节待办（▣ 键码捕获、播放/暂停来源确认、蓝牙瞬断观测）+ 用户新增需求「配置 JSON → YAML，完全舍弃 JSON 兼容」

---

## 1. 已完成工作与验证证据

| 事项 | 结论 / 改动 | 验证状态与证据 |
| --- | --- | --- |
| ▣ 输入源键原始码 | **实物 ▣ 键发出 `KEY_TV`（377），即 `ButtonId::Tv`**。旧内置表中猜测的 `KEY_PROG1`（148）→ `InputSwitch` 已从 `keycode_table.rs` 移除；`ButtonId::InputSwitch` 枚举保留仅为配置兼容 | **已真机验证**：2026-12-13 14:29 按 ▣ 3 次均产生 `remote key button=Tv code=377`，并触发用户绑定的 `tv: app_switcher` |
| 播放/暂停来源 | **位图声明的 `KEY_PLAYPAUSE`（164）在本机无物理按键触发**。逐键按完所有物理键均只产生上表已知码。164 映射保留（供其他设备或 `keycodes.yaml` 覆盖使用） | **已真机验证**：逐键捕获日志无 `code=164` |
| 配置 JSON → YAML | 依赖换为 `serde_yaml = "0.9"`；`ConfigStore` 读写 `key_bindings.yaml`、`app_profiles.yaml`、`keycodes.yaml`；`action.rs` fail-closed 改用 `serde_yaml::Value`；**代码不再读取任何 `.json`** | **已验证**：`sofadec config-path` 成功加载并原子回写 YAML；新版 app 真机回归 `YouTube→F5`、`▣(tv)→Alt+Tab` 正常 |
| 用户现有配置迁移 | `~/.config/sofadec/key_bindings.json` 与 `app_profiles.json` 已一次性转换为同名 `.yaml`（16 项绑定原样保留）；**旧 `.json` 文件未删除未修改**，仅作备份 | **已验证**：`config-path` 回写后 16 项绑定完整 |
| 蓝牙瞬断观测 | `atvv.rs` 增加会话计数与维持时长日志：附着时 `ATVV voice bridge attached (session #N)`，断连/控制通道关闭时输出 WARN `lasted X.Xs`；未连接时的 2s 轮询原因仍走 debug，避免刷屏 | **已验证**：启动日志出现 `session #1`；42 项测试全绿，fmt / clippy 零告警 |

---

## 2. 关键实现细节与注意点

1. **UI 中 ▣ 的标识差异**：`src/app/src/pages/buttons.rs:198` 底部 ▣ 示意图绑定的是 `ButtonId::InputSwitch`，而硬件实际发码走 `ButtonId::Tv`。因此按下物理 ▣ 时示意图 ▣ 不会高亮，需在按键映射列表的 **TV（`tv`）** 槽位配置 ▣ 动作。本轮未改 UI 组件（保持最小改动）。
2. **YAML 键码覆盖写法**：`~/.config/sofadec/keycodes.yaml` 为扁平映射，十进制码需写成带引号的字符串键：
   ```yaml
   "158": back
   "377": tv
   ```
3. **文档已全量同步**：`README.md`、`AGENTS.md`、`DISCLAIMER.md`、`doc/usage/02~04`、`doc/dev/03`、`05`、`06`、`doc/ai/01~03`。历史快照 `doc/ai/handover/01-*.md` 保持原文不改。

---

## 3. 仍属未决 / 范围外

1. **蓝牙偶发瞬断（持续观察）**：自动恢复机制不变（evdev inotify 重抓 + ATVV 2s 重连）。下次瞬断时查看 WARN 日志中的 `session #N lasted X.Xs`，结合 `busctl get-property org.bluez /org/bluez/hci0/dev_47_54_51_1D_0F_F6 org.bluez.Battery1 Percentage` 继续排查。
2. **▣ 按键高亮 / `Tv` 命名歧义**：若用户后续希望示意图 ▣ 随物理按键高亮，可在 UI 层将 ▣ 卡片映射到 `ButtonId::Tv`（或合并枚举展示），需单独确认后修改 `buttons.rs` 与 `ui.rs` 测试。
3. **语音音频流、系统托盘、开机自启、Windows/macOS**：仍属 v2+，未实现。

---

## 4. 常用验证命令

```bash
# 门禁（42 项测试）
cargo fmt --all -- --check
cargo clippy --workspace --all-targets
CARGO_PROFILE_DEV_DEBUG=0 cargo test --workspace

# 查看 ATVV 会话与断连时长
grep -E "ATVV voice bridge" tmp/sofadec-app.log
```

上一篇：[转交 01：v1 基线](01-2026-12-13-v1-baseline.md) · [转交索引](README.md) · 返回：[README](../../../README.md)
