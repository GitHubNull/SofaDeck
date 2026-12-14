# 转交 04：v2 真机验收收尾 —— 第七轮 DSP 听感定稿、最近录音直达选中、蓝牙瞬断复验

- **日期**：2026-12-14
- **基线**：v0.3.0（`4d205ef`，tag `v0.3.0`）+ 转交 03 遗留的真机复验清单
- **本轮产出**：v0.3.1 补丁（用户已确认完整发布：commit + annotated tag `v0.3.1` + push origin/main + GitHub Release）
- **门禁**：`cargo fmt --check` 通过、`cargo clippy --workspace --all-targets` 零告警、**98 测试全绿**（voice 31 / ui 15 / opener 4 / gesture 12 / config 9 / atvv 8 / autostart 7 / discovery 3 / executor 3 / hotplug 3 / keycodes 2 / platform-linux 单元测试 1）、`cargo build -p sofadec-app -p sofadec-cli` 通过

## 1. 已完成工作与验证证据

### 1.1 按键高亮真机复核 —— 已验证

用户逐键按压确认示意图高亮全部正常（含方向键 90° 蓝色圆弧），无缺亮/错位。转交 03 的「▣ → `ButtonId::Tv`」修复维持有效。

### 1.2 蓝牙瞬断观测 —— 已验证

- 空闲掉线实测：ATVV 会话 #1 维持 **121.6s** 后断开，约 **6s** 后会话 #2 自动重附（13:30 日志），无需重启应用，按键与录音恢复。
- 另遇一次「连不上了」：根因是**蓝牙适配器 `hci0` 被断电**（`Powered: no`，rfkill 未 block），非应用缺陷。`bluetoothctl power on` + `connect 47:54:51:1D:0F:F6` 后应用自动重附会话 #1。排查时先看 `bluetoothctl show` 的 Powered 状态。

### 1.3 第七轮 DSP 调优 + 用户听感验收 —— 已验证（接受为硬件上限）

用户最终结论（原话）：「基本上这就是这个麦克风的上限了吧，音质这块估计已经到头了。虽然还是不那么完美，还有些破音。还是继续完成其他后续任务吧。」**DSP 迭代到此关闭，不要再主动调参。**

离线回放 9 组真机 raw 配对（旧链 → 新链）代表性指标：

| 指标 | 旧 → 新（最差样本） |
| --- | --- |
| 顶轨样本（>24000） | 1497 → 13（015718）、90 → 17、119 → 27、9 → 0（205619） |
| 停顿底噪 P10 | 1453 → 690（015639）、269 → 86、444 → 144 |
| 2–8kHz 齿音爆发峰值 | 14565 → 5586、14973 → 2913、11316 → 3391（−10.5dB）、8589 → 5626 |
| >4kHz 高能量帧数 | 8 → 0、23 → 4、9 → 2 |
| 语音 P85 | 仅下降 ~1–1.6dB（可接受） |

现场新录 3 段（21:20）：`212008` 9.04s max 24802 / >24k=5 / P10=83；`212013` 2.54s max 24750 / >24k=3 / P10=133；`212023` 7.64s max 24668 / >24k=12 / P10=68。205633 残余 >22k 峰值位于 1.109–1.301s / 1.541–1.573s，为正常元音波峰（RMS ~6100），非削波。

### 1.4 「最近录音」可点击 + 文件管理器选中 —— 已验证

用户两轮报障（点击无反应 → 打开目录但不选中），最终确认：「这次 Nemo 有选中高亮对应的 WAV 文件了」。实现见 §2.1。

## 2. 关键实现细节与踩坑记录

### 2.1 Cinnamon 文件管理器 D-Bus 双进程坑（本轮最大坑）

- **现象**：`org.freedesktop.FileManager1.ShowItems` 调用成功但只打开目录不选中文件。
- **根因 1**：Cinnamon 下标准名由 **`nemo-desktop`**（桌面图标进程）持有，其 `ShowItems` 是桩实现——只 spawn `nemo <file>`，不选中。**窗口进程 `org.Nemo`** 实现同一接口且真选中。`src/platform-linux/src/opener.rs::file_manager_dest` 按 `XDG_CURRENT_DESKTOP` / `XDG_SESSION_DESKTOP` / `DESKTOP_SESSION`（首个非空生效）路由：`X-Cinnamon`/`Cinnamon` → `org.Nemo`，其余 → 标准名。
- **根因 2**：`dbus-send` 的 URI 参数必须带类型前缀 **`array:string:file://...`**；裸 `file://...` 报 `Unknown type "file"` 退出码 1，静默走 `xdg-open` 回退（只开目录）。定位手段：`show_in_file_manager` 用 `.output()` 捕获 stderr 并 `tracing::debug!` 打印 status + stderr。
- 回退链：ShowItems 失败 → `xdg-open <父目录>`。整个调用在独立 `std::thread` 中执行，不阻塞 UI。
- 手动验证命令：`gdbus call --session --dest org.Nemo --object-path /org/freedesktop/FileManager1 --method org.freedesktop.FileManager1.ShowItems "['file:///path/to.wav']" ""`。

### 2.2 GPUI 链接实现坑

- `Div` 必须 `.id(...)` 成为 Stateful 才有 `on_click`；测试选择器 `last-recording-link`。
- **`theme.link` 不可用**：0.13.0 回落到 `primary`（浅色主题近黑）。用科技蓝 `rgb(0x2563eb)`（浅）/ `rgb(0x60a5fa)`（深），hover `0x1d4ed8` / `0x93c5fd` + 下划线。
- `device.rs::render` 开头先取 `muted_foreground` 结束 `cx.theme()` 借用，再进 `recording_row(app, cx)`（`cx.listener` 要 `&mut cx`），否则 E0502；match 两臂用 `.into_any_element()` 统一为 `AnyElement`。
- `RecordingOpener = Box<dyn Fn(&Path)>` 别名需 `#[doc(hidden)] pub`（`pub` 方法暴露 `pub(crate)` 别名触发 `private_interfaces`；直接内联类型触发 clippy `type_complexity`）。
- 无头测试经 `set_recording_opener` 注入捕获闭包（`ui.rs::device_recent_recording_link_reveals_saved_wav`），`start_engine=false` 时 opener 为 `None`，绝不触碰真实桌面。

### 2.3 第七轮 DSP 参数（当前代码事实，改前必读源码核对）

- `deesser.rs`：分频 **2.8kHz**（129 抽头 FIR，群延迟 64 样本/4ms；自 4.2kHz 下移以覆盖存在感 EQ 抬升的 2–4.2kHz 齿音）；`HF_FLOOR=500`、`HF_RATIO=0.40`、`TARGET_HF_RATIO=0.45`、`MIN_HF_GAIN=0.35`；hf/full 包络 1ms/50ms，增益包络 1ms 攻击/80ms 释放。
- `plosive.rs`：200Hz 互补 FIR **513 抽头 = 256 样本/16ms 前视**（覆盖 65Hz 检测群延迟）；新增 `sub_fast`（0.5ms/40ms）、`full_fast`（0.3ms/30ms）亚快包络；入口 `se>900∧se>2.2×sb`、上升沿 `se>1500∧se>1.8×sm`、亚快沿 `sf>2500∧sf>2.0×sb`；过载 `(fe>12000∧fe>3×fb) ∨ (ff>18000∧ff>4×fb)`；`MIN_FULL_GAIN=0.16`、`MIN_OV_GAIN=0.14`、`MIN_LOW_GAIN=0.15`；增益攻击 1.5ms，释放全频 60ms/低频 40ms。
- `dsp.rs::level_speech`：门限 `min(1.8×P10, 0.40×P85)`；**二次向下扩张** `makeup×(0.04+0.96×ratio²)`（最深 0.04）；向下平滑 0.65（向上 0.45 不变）。
- 新增回归测试：`dsp_suppresses_short_plosive_front_before_it_exits_lookahead`（10ms 55Hz 冲击前沿在退出前视窗口前被压 >2×）、句间宽带噪声门限（LCG 白噪 amp 25，`mid_noise < voiced×0.12`；**单频正弦噪声会被 Wiener 当语音保留，测试激励必须宽带**）。

### 2.4 离线回放调参方法（可复用）

`SOFADEC_DEBUG_RAW=1` 运行时 raw 配对落 `recordings/raw/`；写临时 replay 测试读 raw → `postprocess` → 统计指标。**注意 Cargo 集成测试 CWD = `test/`**，相对 `tmp/...` 输出会落 `test/tmp/`；用完删除 harness 与产物（本轮 `tmp_replay.rs` 与 `test/tmp/` 已清理，勿再提交）。频谱统计频段 bin 换算 `freq*n/sr`（曾误写 `2*n/sr` 得空区间）。

## 3. 仍属未决 / 范围外

- **残余轻微破音**：用户已接受为遥控器麦克风硬件上限，**不再迭代 DSP**（除非用户主动重提）。
- **v0.3.1 发布**：用户已确认，本轮执行 commit、annotated tag `v0.3.1`、push origin/main（SSH）、release 构建打包 `tmp/pkg-v0.3.1/`（tar.gz + SHA256SUMS，不入库）、`gh release create`；发布产物见 GitHub Release `v0.3.1`。
- ATVV 语音识别/文字输入、Windows/macOS 后端：仍推迟，不要提前实现。
- 收尾时停掉验收用 app 实例（本轮 PID 49496，`SOFADEC_DEBUG_RAW=1`，日志 `tmp/sofadec-accept-04.log`）；`tmp/`、`target/` 永不提交。

## 4. 常用验证命令与环境注意

```bash
cargo fmt --all -- --check
cargo clippy --workspace --all-targets
cargo test --workspace            # 98 测试
CARGO_PROFILE_DEV_DEBUG=0 cargo test -p sofadec-tests --test ui

# 真机运行（日志落 tmp/）
DISPLAY=:0 RUST_LOG=info,sofadec=debug SOFADEC_DEBUG_RAW=1 \
  ./target/debug/sofadec-app > tmp/sofadec-accept.log 2>&1 &
```

- 遥控器 MAC `47:54:51:1D:0F:F6`，适配器 `00:E0:43:61:94:07`（hci0）；「连不上」先查 `bluetoothctl show` 的 `Powered`。
- **协作节奏（用户强烈要求）**：真机验证一次只给一个步骤，当前步骤未完成前不要预告下一步。
- 桌面自动化禁区：不向真实 X11 注入 XTEST/xdotool；不动 rustdesk --server；截图用 `wmctrl -ia` + `gnome-screenshot -w` 后恢复焦点；`tmp/ref/MoteDeck` 严禁修改。

上一篇：[转交 03](03-2026-12-13-v2-voice-tray-autostart.md) · 返回：[转交索引](README.md)