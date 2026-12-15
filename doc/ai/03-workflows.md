# AI 03 标准维护工作流

本文定义 AI 编程代理在 SofaDeck 仓库中执行常见任务的标准步骤（SOP）、验证命令与文档同步清单。

## 1. 通用开工流程

1. **读约束**：确认已读 `AGENTS.md` 与 `doc/ai/01-context.md`，并查看 `doc/ai/handover/README.md` 中最新一篇转交文档（新会话接手时必读）。
2. **查现状**：先读目标模块源码（不要凭记忆猜 API，尤其是 `gpui-kit 0.13` 与 `evdev 0.13`）。
   - 查阅 `gpui-kit` 本地源码：`$CARGO_HOME/registry/src/*/gpui-kit-0.13.0/src/` 与 `gpui-component-0.13.0/src/`。
   - 查阅参考实现：只读查看 `tmp/ref/MoteDeck`，**绝不写入**。
3. **守边界**：确认改动属于已批准的 v0.4.x 路线图（批次 A–F 已全部完成 → v0.4.3）；Windows 生态、UIA 元素导航、多遥控器、Win/mac 后端与自动替换二进制不要提前实现，已定稿 DSP 文件（`voice/{dsp,noise,plosive,deesser}.rs`）禁改。
4. **小步验证**：改纯逻辑先跑对应 `test/tests/*.rs`，改 UI 先跑无头测试再目视检查。

## 2. SOP A：新增或修改 `Action` 动作类型

1. **修改 `src/core/src/action.rs`**：
   - 在 `Action` 枚举中添加变体（`snake_case` 序列化）。
   - 在 `from_value` 中补充载荷解析与语义校验（非法载荷必须返回 `Action::Disabled`）。
   - 更新 `is_key_hold()`（若该动作支持按下保持）、`label()`、`Display`/摘要。
2. **修改 `src/engine/src/executor.rs`**：
   - 在 `execute_trigger`（以及必要的 `hold_start` / `hold_end`）中实现执行逻辑。若注入新键码，确认 `OutKey` 在 `platform` 与 `platform-linux/keycode_table.rs` 中同步添加且码值 ≤ 247。
3. **修改 `src/app/src/pages/action_presets.rs` 与 `action_params.rs`**：
   - 在 `presets()` 中添加预设项（仅长按可用的动作用 `Preset::hold`），或在 `ActionEditor` 中添加参数输入 UI。
4. **补充测试**：
   - `test/tests/config.rs`：合法载荷往返序列化 + 非法载荷降级为 `Disabled`。
   - `test/tests/executor.rs`：Mock 注入器验证调用序列。
5. **同步文档**：`doc/usage/03-keybinding.md`、`doc/dev/03-core-gesture.md`、`doc/ai/02-module-map.md`。

## 3. SOP B：修改手势时序或状态转换

1. 修改 `src/core/src/gesture.rs`（优先改 `GestureRecognizer` 纯状态机，再检查 `GestureEngine` 的 `next_deadline` 是否覆盖新定时器）。
2. 检查是否影响以下不变量：
   - 长按触发后是否仍抑制单击？
   - 从“无次级手势”切换到“有次级手势”或反向切换时，进行中的 Hold 是否会卡住？
   - 看门狗（10s）和 `reset()` 是否仍能释放所有 Hold？
3. 在 `test/tests/gesture.rs` 中用虚拟 `Instant` 补充确定性测试（禁止在测试里 `sleep`）。
4. 同步更新 `doc/usage/03-keybinding.md` 与 `doc/dev/03-core-gesture.md` 中的时间常量表。

## 4. SOP C：修改或新增配置字段

1. 修改 `src/core/src/mapping.rs`、`profile.rs` 或 `settings.rs`：
   - 新增字段必须加 `#[serde(default)]`，保证旧版本 YAML 能无缝加载。
   - 若涉及布局覆盖，检查 `overlaid_with` 是否保持三态语义（`None` 继承、`Disabled` 清除、有效值覆盖）。
2. 检查 `ConfigStore` 的版本检查逻辑：`schema_version > 1` 必须继续返回 `UnsupportedVersion`。
3. 在 `test/tests/config.rs` 中补充：旧格式 YAML 反序列化、覆盖合并优先级测试。
4. 同步更新 `doc/usage/03-keybinding.md` / `04-app-profiles.md` 中的 YAML 示例。

## 5. SOP D：修改 GPUI 界面（`src/app`）

1. **API 核对**：写 builder 方法前先 grep `gpui-component-0.13.0` 确认签名（如 `ButtonVariants`、`FontWeight`、`DialogContent`、`SelectState`）。
2. ** borrow 检查**：在 `cx.listener` / `cx.spawn` 前克隆需要的 `Entity` 和 `Theme`（`let theme = cx.theme().clone();`），避免 `E0502` / `E0382`。
3. **对话框**：使用 `let entity = cx.entity();` + `content.child(...)` 模式；不要在 `Fn` 闭包里直接捕获 `&mut DeckApp`。
4. **添加测试选择器**：为可交互元素添加 `.debug_selector(|| "stable-id".into())`。
5. **补充无头测试**：在 `test/tests/ui.rs` 中使用 `DeckApp::with_store(window, cx, Some(temp_store), false)` + `Root::new` + 双帧 `draw` 编写测试。
6. **目视验证**：在 X11 桌面上运行 `cargo run -p sofadec-app`，将窗口截图保存到 `tmp/screenshots/`（不要提交到 git）。
7. **无头测试注意**：`VisualTestContext::run_until_parked()` 只跑后台执行器，前台 `cx.spawn` 必须调 `cx.cx.run_until_parked()`（建议统一走 `pump(cx)`）；`simulate_click` 不检查滚动裁剪，视口外按钮先滚动到底再点；通知用 `Anchor::BottomRight` 避免遮挡右上角按钮。
8. **本机真机自测**：不需要外部硬件的验证由代理用 `computer-use` 运行时 + 临时探针自行完成，不要交给用户手动点。因 Qoder 每次工具调用后会自动置前主窗口，需在同一 Bash 命令内先 `wmctrl -ia <目标窗口>` 再执行注入，并以窗口标题/CLI 输出做断言。

## 6. SOP E：打包与本地安装

1. 执行 `bash script/build-package.sh`：编译 `--release`，`strip` 后输出 `tmp/dist/sofadec-<版本>-linux-x86_64.tar.gz`、`sofadec_<版本>_amd64.deb` 与 `SHA256SUMS`（产物均在 `tmp/`，严禁提交）。
2. 免 root 安装到当前用户：解压 `.tar.gz` 后运行 `bash script/install-app.sh`（安装二进制、`~/.local/share/applications/sofadec.desktop`、`hicolor/512x512/apps/sofadec.png`，补齐用户级 `hicolor/index.theme` 并执行 `gtk-update-icon-cache`，且在已启用自启时更新 `~/.config/autostart/sofadec.desktop` 的 `Exec` 路径；`.deb` 的 `postinst` 同样刷新系统 `hicolor` 缓存）。
3. 验证 `_NET_WM_ICON`（`xprop -id <win> _NET_WM_ICON`）、`WM_CLASS`（需匹配 `StartupWMClass=sofadec-app`）与托盘图标；隔离 Xephyr 验证时用 `ffmpeg -f x11grab` 抓图，不干扰宿主 `:0`。
4. **CI 自动发布（`.github/workflows/release.yml`）**：推送符合 SemVer 2.0.0 的 `v` 前缀标签（`vX.Y.Z[-pre][+build]`，如 `v0.5.0-beta.1`）即自动执行 `validate`（严格 SemVer 校验 + 7 个 `Cargo.toml` 与 `Cargo.lock` 版本一致性检查）→ `build`（§7 完整门禁 + `build-package.sh` + 产物自检）→ `release`（提取 `CHANGELOG.md` 段落并通过 `gh release create` 上传 `.tar.gz`、`.deb`、`SHA256SUMS`）。带 `-` 预发布后缀的标签必须自动标记 GitHub `prerelease: true`（`update.rs` 强制校验二者一致，且 `/releases/latest` 不返回预发布版）；`.deb` 控制文件版本将首个 `-` 转为 `~`，保证 `0.5.0~beta.1 < 0.5.0`。修改工作流或打包脚本后须同步更新 `doc/usage/01-install.md` 与 `doc/dev/01-getting-started.md`。

## 7. 交付前强制验证清单

每次交付前必须依次执行并通过：

```bash
# 1. 格式化检查
cargo fmt --all -- --check

# 2. Clippy 静态检查（必须零告警）
cargo clippy --workspace --all-targets

# 3. 全量测试（含无头 UI 测试，加速链接）
CARGO_PROFILE_DEV_DEBUG=0 cargo test --workspace

# 4. 确认 GUI 可编译
cargo build -p sofadec-app -p sofadec-cli
```

## 8. 文档同步对照表

| 改动类型 | 必须同步更新的文档 |
| --- | --- |
| 安装脚本 / 打包 / udev / 构建依赖 | `doc/usage/01-install.md`、`doc/dev/01-getting-started.md` |
| 配对流程 / 设备 VID/PID / 热插拔 | `doc/usage/02-pairing.md`、`doc/dev/04-platform-linux.md` |
| 手势 / 默认映射 / 动作类型 | `doc/usage/03-keybinding.md`、`doc/dev/03-core-gesture.md` |
| 前台窗口匹配 / 布局覆盖 | `doc/usage/04-app-profiles.md`、`doc/dev/02-architecture.md` |
| GPUI 页面 / 组件 / 测试方式 | `doc/dev/05-ui.md` |
| 键码表 / `OutKey` / 调试 CLI | `doc/dev/06-keycodes.md`、`README.md` |
| 语音采集 / ADPCM / ATVV RX | `doc/usage/05-voice-capture.md`、`doc/dev/07-voice-pipeline.md` |
| 系统托盘 / 开机自启 / 单实例 / `settings.yaml` | `doc/usage/06-tray-and-autostart.md`、`doc/dev/08-tray-and-autostart.md` |
| 配置导入导出 / 备份 | `doc/usage/07-config-import-export.md`、`doc/usage/04-app-profiles.md`、`README.md` |
| 虚拟麦克风 / 本地 ASR / X11 文字上屏 | `doc/usage/08-virtual-mic-and-asr.md`、`doc/dev/09-virtual-mic-and-asr.md`、`doc/usage/05-voice-capture.md`、`doc/dev/07-voice-pipeline.md` |
| 遥控器电量 / 检查更新 | `doc/usage/09-battery-and-updates.md`、`doc/dev/10-battery-and-updates.md`、`README.md`、`CHANGELOG.md` |
| 架构分层 / 设计不变量 / 目录规范 | `AGENTS.md`、`doc/ai/01-context.md`、`doc/ai/02-module-map.md` |

上一篇：[AI 02 模块地图与 API 索引](02-module-map.md) · 返回：[README](../../README.md)
