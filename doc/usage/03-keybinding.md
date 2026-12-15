# 03 按键映射与手势

本文介绍 SofaDeck 的手势规则、内置动作类型，以及如何通过图形界面配置全局按键映射。

## 1. 三种手势

每个遥控器按键最多可绑定三种触发方式：

| 手势 | 触发规则 | 说明 |
| --- | --- | --- |
| **单击** (`single_click`) | 按下并松开 | 如果该键同时配置了双击，单击会延迟最多 **300ms** 等待可能的第二次按下；否则立即触发 |
| **双击** (`double_click`) | 300ms 内连续按两次 | 触发双击后，不再触发第一次的单击 |
| **长按** (`long_press`) | 按住超过 **550ms** | 一旦触发长按，松开时不会再触发单击 |

### 按住不放（Hold）与连发

- **无次级手势的按键类动作**：如果某个键只配置了单击（例如 `方向键 ↓` 或 `音量 +`），且没有配置双击或长按，那么**按住遥控器按键时，模拟按键会一直保持按下**，直到松开遥控器按键才释放。方向滚动、音量调节的连发由操作系统原生处理，手感与实体键盘一致。
- **有双击/长按手势的按键**：单击会在松开时以“轻点（tap）”形式发出，避免与手势判定冲突。
- **鼠标移动**：如果长按绑定了“鼠标移动”，按住超过 550ms 后会以 **50ms** 为间隔持续移动鼠标，松开即停。
- **安全看门狗**：任何保持按下的动作最长持续 **10 秒**，超时自动释放，防止因蓝牙意外断连导致按键卡死。

## 2. 默认全局映射

首次启动时，SofaDeck 会生成以下与 MoteDeck 一致的默认映射：

| 遥控器按键 | 单击默认动作 |
| --- | --- |
| 电源 (`Power`) | `Esc` |
| 方向 ↑ / ↓ / ← / → | 方向键 ↑ / ↓ / ← / → |
| 确认 (`OK`) | 回车 `Enter` |
| 返回 (`Back`) | 退格 `Backspace` |
| 音量 + / − | 系统音量 + / − |
| 静音 (`Mute`) | 系统静音 |
| 主页 (`Home`) | 显示桌面 (`Super + D`) |
| 菜单 (`Menu`) | 鼠标右键菜单 (`Menu` 键) |
| TV / 输入源 (`Tv`，实物 ▣ 键) | 切换应用 (`Alt + Tab`) |
| 播放 / 暂停 (`PlayPause`) | 播放 / 暂停 |
| YouTube / Netflix / 输入源 | 默认未绑定（可自行设置） |
| 语音（`Mic`） | 默认未绑定（可自行设置；走蓝牙语音通道触发，见下方说明） |

在“按键映射”页右上角点击 **“恢复默认映射”** 可随时还原。

> **真机键码说明**：Google Chromecast Voice Remote（`18d1:9450`）的方向盘中心 OK 键发送的是 `KEY_SELECT`（evdev 353）而非 `KEY_ENTER`；YouTube / Netflix 快捷键发送 `0x24c`（588）/ `0x24d`（589）。
>
> **语音键的触发方式**：语音键不走标准 HID 键盘通道，而是走遥控器的 ATVV 蓝牙私有语音通道。SofaDeck 引擎内置了 ATVV 桥接（连接时自动完成握手），按下语音键即发 `START_SEARCH`、松开发 `AUDIO_STOP`，因此语音键可以像其他键一样绑定单击/双击/长按动作，同时可在「设置 → 语音槽位与采集」中开启语音采集/锁存（见 [05 语音采集与语音槽位](05-voice-capture.md)）。完整协议细节见 [../dev/06-keycodes.md](../dev/06-keycodes.md)。

## 3. 在图形界面中编辑映射

1. 启动 `sofadec-app`，点击顶部 **“按键映射”** 标签页。
2. 确认左上角下拉框选择为 **“全局默认”**。
3. 页面中央显示 Chromecast 遥控器实物图，左右两侧排列按键卡片，并以曲线连接到遥控器上对应的实体按键；也可以直接点击遥控器图上的按键来选中它。
4. 在目标按键卡片上直接点击 **单击 / 双击 / 长按** 对应的手势格，弹出“设置动作”对话框。
5. 在弹出的对话框中：
   - 从下拉列表中选择一个预设动作（如 `Esc`、`回车`、`Ctrl+C 复制`、`鼠标左键单击` 等）。
   - 或选择底部的特殊项进行自定义：
     - **自定义组合键…**：在输入框中填写按键组合，用 `+` 分隔，例如 `Ctrl+Shift+S`、`Alt+F4`、`Super+L`、`F13`。
     - **启动应用…**：填写可执行文件名（如 `google-chrome`、`nemo`）或带参数的命令（如 `google-chrome --incognito`）。
     - **鼠标移动…**：分别填写水平步长 `dx` 与垂直步长 `dy`（单位：像素，负值表示向左/向上，例如 `dx=80, dy=0` 表示向右移动 80px）。
6. 点击 **“保存”**。配置会立即下发给运行中的引擎，并原子写入磁盘。

如需移除某个绑定，重新打开该手势格的对话框，在下拉列表中选择 **“无动作 / 清除”** 并保存即可。

## 4. 支持的动作一览

### 键盘与导航

- `disabled`：无动作 / 屏蔽该键。
- `key_combo`：任意组合键，支持 `A-Z`、`0-9`、`F1-F24`、方向键、修饰键（`Ctrl`、`Alt`、`Shift`、`Super`）及常用符号键。
- 快捷导航：`escape`、`return`、`arrow_up/down/left/right`、`delete_backward`、`show_desktop`、`context_menu`、`app_switcher`。

### 系统与媒体

- `system_volume_up`、`system_volume_down`、`system_volume_mute`
- `play_pause`
- `voice_mode_cycle`：循环切换语音槽位的出口模式（`本地录音 → 语音识别 → 虚拟麦克风`），立即写入 `settings.yaml` 并弹出通知；若正在采集，先用原模式完成本次收尾再切换。不允许放入 `composite` 组合动作。详见 [05 语音采集与语音槽位](05-voice-capture.md)。

### 鼠标

- 单击：`mouse_left_click`、`mouse_right_click`、`mouse_middle_click`、`mouse_x1_click`（侧键后退）、`mouse_x2_click`（侧键前进）。
- 滚轮与移动：`mouse_wheel_up`、`mouse_wheel_down`、`mouse_move`（参数 `dx`、`dy`，整数像素）。
- 按住拖拽（仅限**长按**槽位）：`mouse_left_hold`、`mouse_right_hold`、`mouse_x1_hold`、`mouse_x2_hold`。长按超过 550ms 后按下对应鼠标键，松开遥控器按键时释放，可用于拖拽窗口、框选文本或按住侧键。若误绑到单击/双击槽位，引擎会降级为一次轻点（tap）。

### 窗口与输入聚焦

- `close_application`：通过 X11 `WM_DELETE_WINDOW` 正常关闭窗口（**绝不强杀进程**）。
  - `mode: current`：关闭当前前台窗口。
  - `mode: specified` + `target: 进程名`：按 `/proc/<pid>/comm` 或 `WM_CLASS` 忽略大小写匹配，单次最多关闭 10 个窗口；无匹配时报告错误。
- `focus_input`：聚焦输入框（Linux 无 UIA 自动探测，提供两种手动方式）。
  - `mode: shortcut` + `keys: [...]`：发送聚焦快捷键（如浏览器的 `Ctrl+L`）。
  - `mode: point` + `x`、`y`：将鼠标指针移动到屏幕绝对坐标（`0..=32767`）并单击左键。

### 应用与组合

- `launch_app`：参数 `target`（启动命令）。不含空格时直接执行；含空格时通过 `sh -c` 执行，标准输入输出重定向到空设备。
- `composite`：顺序执行多个子动作，参数 `steps` 为动作数组（1～20 步，不允许嵌套 `composite`、鼠标按住类或聚焦输入框动作）。目前需直接编辑 YAML 配置使用。与 MoteDeck 一致，步间延迟为：`launch_app` 之后等待 **1.2 秒**（等待应用启动），其余步骤之间等待 **0.12 秒**。

## 5. 直接编辑 YAML 配置（进阶）

配置文件位于 `~/.config/sofadec/key_bindings.yaml`。格式示例：

```yaml
schema_version: 1
bindings:
  ok:
    kind: return
  back:
    kind: delete_backward
  mic:
    kind: key_combo
    keys:
    - left_super
    - space
  youtube:
    kind: mouse_move
    dx: 60
    dy: 0
secondary_bindings:
  ok:
    double_click:
      kind: mouse_left_click
    long_press:
      kind: launch_app
      target: google-chrome
```

> **安全容错**：如果手动填写了无法识别的 `kind`（例如未来 v2 的 `voice_hold_2`）或非法参数，SofaDeck 会将该条绑定自动降级为“无动作”，不会影响其他按键的加载。修改 YAML 后，可在“设备”页点击 **“重新加载配置”** 使其生效。

上一篇：[02 配对与连接](02-pairing.md) · 下一篇：[04 按应用切换布局](04-app-profiles.md)
