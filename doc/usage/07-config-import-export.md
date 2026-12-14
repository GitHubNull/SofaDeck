# 07 配置导入导出与备份

SofaDeck 支持把全部配置打包成一个 YAML 文件导出，便于换机迁移、分享或版本回滚；导入前会自动备份当前配置。

## 1. 完整配置包内容

完整配置包（`kind: sofadec-config-bundle`，`bundle_version: 1`）包含四个文档：

| 字段 | 对应文件 | 内容 |
| --- | --- | --- |
| `key_bindings` | `key_bindings.yaml` | 全局按键映射（单击 / 双击 / 长按） |
| `app_profiles` | `app_profiles.yaml` | 全部按应用切换布局 |
| `keycodes` | `keycodes.yaml` | 原始 evdev 键码到逻辑按键的覆盖表 |
| `settings` | `settings.yaml` | 托盘、关窗最小化、开机自启、语音采集等通用设置 |

> 注意：开机自启开关在导入后会按 `~/.config/autostart/sofadec.desktop` 的实际状态重新校正。

## 2. 图形界面导出与导入

打开 **“设置”** 标签页，滚动到 **“配置备份与恢复”** 卡片：

1. **导出完整配置…**：选择保存路径（默认打开桌面目录），写入 YAML 备份文件。为防止覆盖运行中的配置，**不允许导出到 `~/.config/sofadec/` 目录内**。
2. **导入完整配置…**：选择 YAML 文件后会弹出确认框，提示导入将覆盖的内容与来源路径。点击 **“备份并导入”** 后：
   - 先把当前存在的四个配置文件原样复制到 `~/.config/sofadec/backups/<时间戳>-<序号>/`。
   - 再以原子写入方式替换四个配置文件，并立即通知引擎重新加载（无需重启）。
   - 卡片底部与右下角通知会显示备份目录位置。

若桌面缺少 XDG Desktop Portal 导致系统文件对话框打不开，SofaDeck 会自动降级为**手动输入文件路径**对话框。

## 3. 命令行导出与导入

```bash
# 导出完整配置包
cargo run -p sofadec-cli -- export ~/Desktop/sofadec-backup.yaml

# 导入完整配置包（自动备份当前配置）
cargo run -p sofadec-cli -- import ~/Desktop/sofadec-backup.yaml

# 导出 / 导入单个应用布局
cargo run -p sofadec-cli -- export-profile <布局id> ~/Desktop/profile.yaml
cargo run -p sofadec-cli -- import-profile ~/Desktop/profile.yaml
```

## 4. 校验与容错规则

- **顶层严格校验**：文件超过 4 MiB、缺少 `kind` / `bundle_version`、`kind` 不匹配、`bundle_version` 或内部 `schema_version` 高于当前版本时，整个导入会被拒绝，**不会修改任何本地文件，也不会产生空备份**。
- **单条绑定容错（fail-closed）**：正文中的单条动作若包含未知 `kind` 或非法参数（例如更高版本新增的动作类型），仅该条绑定降级为 `disabled`（无动作），其余合法绑定正常导入。
- **单布局校验**：`sofadec-profile` 要求 `profile.id` 与 `profile.name` 非空；导入时按 `id` 覆盖或追加，不会清空其他布局。

上一篇：[06 系统托盘与开机自启](06-tray-and-autostart.md) · 返回：[README](../../README.md)
