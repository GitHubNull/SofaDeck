# 03 核心手势与映射逻辑

`sofadec-core` 是 SofaDeck 的大脑。本文详解手势状态机、动作模型、三态覆盖合并以及原子配置写入的实现细节。

## 1. 手势状态机（`gesture.rs`）

### 时间常量

```rust
pub const DOUBLE_CLICK_DELAY: Duration = Duration::from_millis(300);
pub const LONG_PRESS_DELAY: Duration = Duration::from_millis(550);
pub const MAX_HOLD_DURATION: Duration = Duration::from_secs(10);
pub const MOUSE_REPEAT_INTERVAL: Duration = Duration::from_millis(50);
```

### 双层设计

1. **`GestureRecognizer`**：纯状态机。输入 `press` / `release` / `poll(now)` 以及该按键是否启用双击/长按，输出一组 `CommandKind`（如 `ScheduleDouble`、`CancelLong`、`Trigger(SingleClick)`）。不持有定时器，不依赖系统时钟，便于确定性测试。
2. **`GestureEngine`**：单所有者（single-owner）定时外壳。由引擎主线程独占调用，内部根据 `next_deadline()` 计算下一个唤醒时间，输出 `GestureEffect`：
   - `Trigger(ButtonId, ButtonTrigger)`：触发一次动作（tap 或启动应用等）。
   - `HoldStart(ButtonId, Action)`：开始保持按下。
   - `HoldEnd(ButtonId, Action)`：释放保持按下。

### 关键状态转换

| 场景 | 行为 |
| --- | --- |
| **仅单击（无次级手势）且动作是按键类**（`action.is_key_hold() == true`） | `press` 立即发出 `HoldStart`，`release` 发出 `HoldEnd`。操作系统的键盘自动重复（autorepeat）负责方向/音量连发 |
| **仅单击（无次级手势）但动作非按键类**（如 `MouseLeftClick`、`LaunchApp`） | `press` 不动作，`release` 发出 `Trigger(SingleClick)` |
| **配置了双击或长按** | `press` 启动长按计时（550ms）；若在 550ms 内 `release`，进入双击等待（300ms） |
| **长按超时**（≥550ms 仍按住） | 取消双击等待，置 `long_press_triggered = true`，触发 `LongPress`。若为 `MouseMove`，之后每 50ms 重复一次直到松开 |
| **双击成功**（300ms 内第二次按下） | 取消第一次单击，触发 `DoubleClick` |
| **看门狗**（任何 Hold 持续 ≥10s） | 强制发出 `HoldEnd`，防止蓝牙断连导致卡键 |
| **配置热更新 / 设备断开** | 调用 `gesture.reset()`，对所有处于 Hold 状态的按键补发 `HoldEnd` |

### 注入键码顺序（`engine/executor.rs`）

- **按下（`hold_start`）**：修饰键按 `modifier_rank()` 升序排列（`Ctrl → Alt → Shift → Super`），最后按普通键，确保组合键被正确识别。
- **释放（`hold_end`）**：严格按相反顺序（`Reverse(modifier_rank)`）释放。
- **组合动作（`Composite`）**：顺序执行子步骤，步骤之间按前一步动作休眠：`launch_app` 之后 **1.2s**（`COMPOSITE_APP_DELAY`），其余步骤之间 **0.12s**（`COMPOSITE_STEP_DELAY`）。

### 语音短按锁存状态机（`voice_gesture.rs`）

独立于普通按键手势，语音槽位使用 `VoiceGestureLatch`（`DEFAULT_TAP_MAX = LONG_PRESS_DELAY = 550ms`）：

| 当前状态 | 输入 | 结果 |
| --- | --- | --- |
| `Idle` | `on_press` | → `Holding`，返回 `Open`（立即开始采集，不等待 550ms） |
| `Holding` | `on_press` / 无按下 `on_release` | `Ignore` |
| `Holding` | `on_release` 且 `latch=true` 且按住 `< 550ms` | → `Latched`，返回 `Latch`（保持采集） |
| `Holding` | `on_release` 且 `latch=false` 或按住 `≥ 550ms` | → `Idle`，返回 `Close` |
| `Latched` | `on_press` | → `Idle`，返回 `Close`（第二次按下即结束，覆盖尾包排空窗口） |
| `Latched` | `on_release` | `Ignore` |
| 任意状态 | `reset()` | → `Idle`，返回此前是否处于活跃状态 |

`engine/src/voice_session.rs::VoiceSessionCoordinator` 在其上实现单 owner 互斥、槽位热更新失效结束、终端事件复位与 `cycle_mode` 目标解析。

## 2. 动作模型与 Fail-Closed 解析（`action.rs`）

### `Action` 枚举

使用 `#[serde(tag = "kind", rename_all = "snake_case")]` 序列化，例如：

```yaml
kind: key_combo
keys:
- left_ctrl
- left_shift
- s
```

### 自定义 `Deserialize`

`Action` 没有直接使用 `#[derive(Deserialize)]`，而是先解析为 `serde_yaml::Value`，再经 `Action::from_value(value)` 转换：

1. 未知 `kind`（例如未来 v2 的 `voice_hold_2`）→ 返回 `Action::Disabled`。
2. 载荷类型错误（如 `keys` 不是数组）→ 返回 `Action::Disabled`。
3. 语义校验失败（空组合键、空启动目标、空组合动作、嵌套组合动作、超过 20 步）→ 返回 `Action::Disabled`。

**设计目的**：一个手误或新版本遗留的字段，绝不能导致整个 `key_bindings.yaml` 解析失败、丢失用户所有映射。

## 3. 绑定与三态覆盖（`mapping.rs`）

```rust
pub struct ButtonBindings {
    pub bindings: BTreeMap<ButtonId, Action>,
    pub secondary_bindings: BTreeMap<ButtonId, SecondaryBindings>,
}

pub struct SecondaryBindings {
    pub double_click: Option<Action>,
    pub long_press: Option<Action>,
}
```

### 三态语义

| 存储状态 | 含义 |
| --- | --- |
| 键不存在 / 字段为 `None` | **未设置**：在布局覆盖中表示“继承全局” |
| `Some(Action::Disabled)` | **显式禁用**：在布局覆盖中表示“清除/屏蔽全局绑定” |
| `Some(其他 Action)` | **有效绑定**：执行对应动作 |

`ButtonBindings::overlaid_with(overlay)` 合并规则：

- 遍历 `overlay.bindings`：若值为 `Disabled`，从合并结果中删除该键；否则插入覆盖。
- 遍历 `overlay.secondary_bindings`：仅处理 `Some(...)` 的子字段；若为 `Disabled` 则清除对应的次级手势，否则覆盖。
- 全局默认映射（`default_bindings`）与 MoteDeck 保持一致（电源→Esc，OK→回车，返回→退格，主页→显示桌面，菜单→右键菜单，TV→Alt+Tab，静音→系统静音，播放/暂停→播放/暂停 等）。

## 4. 路由与布局匹配（`router.rs` / `profile.rs`）

`Router` 持有全局 `KeyBindingsDoc`、布局列表 `AppProfilesDoc`、当前窗口 `Option<WindowIdentity>` 以及当前激活的布局 ID：

1. `set_window(win)` 计算新的激活布局 ID：按 `profiles` 数组顺序找到第一个 `enabled == true` 且 `matches(win)` 为真的布局。返回是否发生变化（供引擎发送 `ProfileSwitched` 事件）。
2. `AppProfile::matches(win)`：
   - `match_exe` 与 `win.process` 忽略大小写精确比较。
   - `match_wm_class` 同时与 `win.wm_class` 和 `win.wm_instance` 忽略大小写精确比较。
   - 两组条件满足其一即可。
3. `action_for(button, trigger)`：优先查激活布局的稀疏覆盖，未命中则回退到全局绑定；最后通过 `is_configured()` 过滤掉 `Disabled`。
4. `effective_bindings()`：返回合并后的完整 `ButtonBindings`，供 UI 的“按键映射”总览表展示。

## 5. 原子配置写入（`atomic.rs` / `config.rs`）

- 配置目录：由 `directories::ProjectDirs::from("io", "sofadec", "sofadec")` 定位（Linux 下为 `~/.config/sofadec/`）。
- 写入流程（`atomic_write`）：
  1. 在目标文件同目录创建唯一临时文件（`create_new(true)`，避免并发冲突）。
  2. 写入全部字节并调用 `sync_all()` 确保落盘。
  3. 通过 `rename` 原子替换目标文件（POSIX 保证同文件系统内 `rename` 原子性）。
  4. 若中途失败，清理临时文件，原配置文件保持完好。
- 版本控制：`schema_version` 当前为 `1`。若读取到 `schema_version > 1`，返回 `ConfigError::UnsupportedVersion`，拒绝静默破坏新版本配置。

## 6. 测试指引

- `test/tests/gesture.rs`：覆盖单击、延迟单击、双击、长按抑制单击、Hold 看门狗、鼠标移动重复等 12 个时序边界。
- `test/tests/voice_gesture.rs`：覆盖语音短按锁存全边沿、550ms 排他边界、`latch=false`、旧配置迁移与幂等、模式循环持久化、`voice_mode_cycle` 校验与协调器互斥/热更新/复位。
- `test/tests/config.rs`：覆盖默认映射契约、未知动作 fail-closed、组合键往返序列化、原子写入、布局覆盖合并。
- `test/tests/executor.rs`：使用 Mock `InputInjector` 验证修饰键按下/释放顺序与组合动作步进。

上一篇：[02 整体架构](02-architecture.md) · 下一篇：[04 Linux 平台层](04-platform-linux.md)
