# 04 按应用切换布局

SofaDeck 可以根据当前电脑屏幕上的**前台活动窗口**，自动切换遥控器的按键映射。例如：在浏览器中按“OK”是回车，在终端中按“OK”是 `Ctrl+C`，在播放器中按“OK”是播放/暂停。

## 1. 匹配原理

SofaDeck 通过 X11 监听 `_NET_ACTIVE_WINDOW` 变化，获取前台窗口的三个属性：

| 属性 | 来源 | 说明 |
| --- | --- | --- |
| `process` | `/proc/<pid>/comm` | 进程名（由 `_NET_WM_PID` 定位进程），通常为小写可执行文件名，如 `google-chrome`、`nemo` |
| `wm_class` | X11 `WM_CLASS` 的 `res_class` | 窗口类名，如 `Google-chrome`、`Gnome-terminal`、`Nemo` |
| `wm_instance` | X11 `WM_CLASS` 的 `res_name` | 窗口实例名，部分应用（如 JVM 程序、Wine 程序）会体现在这里 |

**匹配规则**：

- 对每个应用布局，可分别填写 **匹配进程名** 和 **匹配 WM_CLASS**，均支持填写多个值（用逗号分隔）。
- 采用**忽略大小写的精确匹配**（自动去除首尾空格）。
- 同一布局内，进程名或 WM_CLASS **任意一项命中**即视为匹配；多个布局同时命中时，按列表中**排最前**的布局生效。
- 布局可通过卡片上的开关随时启用或停用。

> **平台限制**：v1 的窗口追踪仅支持 **X11**。在 Wayland 会话下无法获取其他应用的窗口信息，布局功能不会自动切换。

## 2. 快速用当前窗口新建布局

这是最推荐的创建方式，无需手动查询进程名：

1. 打开您希望单独配置的应用（例如 Google Chrome 或文件管理器 Nemo），让它处于前台停留片刻。
2. 再切换到 SofaDeck 窗口，进入 **“应用布局”** 标签页。SofaDeck 会自动忽略自身窗口，记住最近使用的外部应用窗口。
3. 点击 **“用当前窗口新建”** 按钮。
4. 在弹出的对话框中，布局名称、匹配进程名、匹配 WM_CLASS 会自动填入您刚才使用的外部应用信息（也可手动微调）。
5. 点击 **“保存”**。

## 3. 为布局配置专属按键

布局采用 **“全局默认 + 稀疏覆盖”** 的合并模型：

- 新创建的布局默认没有任何覆盖，**所有按键都继承全局默认映射**。
- 您只需要修改该应用中需要特殊处理的按键：

**操作步骤**：

1. 在“应用布局”标签页中，点击目标布局卡片上的 **“编辑按键”**。
2. 页面会自动跳转到“按键映射”标签页，并将左上角范围切换为该布局（例如 `布局: google-chrome`）。
3. 选中要修改的按键（例如 `OK`），点击 **“编辑”**，设置该应用下的专属动作（例如 `播放 / 暂停`）。
4. 保存后，该按键卡片会高亮边框，并显示 **“清除覆盖”** 按钮。
5. 未被覆盖的按键（如方向键、音量键）继续沿用全局默认，修改全局默认时也会同步生效。

### 覆盖的三态语义

| 布局中的设置 | 实际效果 |
| --- | --- |
| 从未设置过（缺省） | **继承全局**：使用全局默认映射中的动作 |
| 设置了具体动作（如 `Ctrl+C`） | **覆盖全局**：在该应用中执行新动作 |
| 显式设置为“无动作 / 清除” | **屏蔽按键**：即使全局默认有动作，在该应用中也无反应 |

在布局编辑模式下点击卡片上的 **“清除覆盖”**，会移除该槽位的覆盖记录，恢复为“继承全局”。

## 4. 手动管理布局（YAML）

布局配置保存在 `~/.config/sofadec/app_profiles.yaml`：

```yaml
schema_version: 1
profiles:
- id: profile-1734000000000
  name: 浏览器
  enabled: true
  match_exe:
  - google-chrome
  - firefox
  match_wm_class:
  - Google-chrome
  - firefox
  overrides:
    bindings:
      ok:
        kind: play_pause
      back:
        kind: disabled
    secondary_bindings:
      up:
        long_press:
          kind: mouse_wheel_up
```

- `id`：唯一标识符（界面自动生成，手动添加时请保持唯一）。
- `name`：显示名称。
- `enabled`：是否启用。
- `match_exe`：进程名列表。
- `match_wm_class`：WM_CLASS 列表。
- `overrides`：结构与 `key_bindings.yaml` 相同，仅存放差异项。

## 5. 导出与导入单个布局

在“应用布局”标签页中，可以只分享或备份某一个应用的布局（不影响其他布局）：

- **导出**：点击目标布局卡片上的 **“导出”**，选择保存位置，生成 `sofadec-profile-<id>.yaml`。
- **导入**：点击页面右上角的 **“导入布局…”**，选择之前导出的 YAML 文件，确认后导入：
  - 若本地已存在相同 `id` 的布局，会**替换**该布局；否则**追加**到列表末尾。
  - 导入前会自动把当前配置快照到 `~/.config/sofadec/backups/<时间戳>/`。
  - 若系统文件对话框不可用（缺少 XDG portal），会自动弹出路径输入框供手动填写。

命令行等价操作：

```bash
sofadec-cli export-profile <布局id> ~/Desktop/nemo.yaml
sofadec-cli import-profile ~/Desktop/nemo.yaml
```

## 6. 排查布局未生效

1. 在终端运行 `./target/debug/sofadec watch`，然后切换到目标应用，观察输出的 `process` 和 `wm_class` 是否与布局中填写的一致。
2. 检查是否处于 X11 会话（`echo $XDG_SESSION_TYPE`）。
3. 确认布局卡片右上角的开关处于打开状态，并检查是否存在排在前面的其他布局抢先匹配。

上一篇：[03 按键映射与手势](03-keybinding.md) · 下一篇：[05 语音采集（按住说话）](05-voice-capture.md) · 返回：[README](../../README.md)
