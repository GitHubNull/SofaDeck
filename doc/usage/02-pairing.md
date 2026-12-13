# 02 配对与连接

本文介绍如何将 **Google Chromecast Voice Remote** 通过蓝牙连接到 Linux Mint，并让 SofaDeck 识别和接管设备。

## 1. 支持的硬件

当前 v1 内置匹配以下 Google 遥控器（通过 HID VID:PID 或精确设备名识别，真机已验证）：

| 设备 | VID | PID |
| --- | --- | --- |
| Google Chromecast Voice Remote | `0x18d1` | `0x9450` |
| Google Chromecast Voice Remote（变体） | `0x18d1` | `0x9451` |

如果设备名精确为 `Chromecast Remote` 或 `Google TV Remote`，即使 VID/PID 上报不同也会被匹配。

## 2. 进入配对模式

1. 确保遥控器电池电量充足（低电量可能导致蓝牙频繁断连）。
2. 同时按住遥控器上的 **【返回键（←）】+【主页键（⌂）】**，持续约 **5 秒**。
3. 观察到遥控器顶部的 **LED 指示灯开始闪烁**，即表示已进入蓝牙配对模式。

## 3. 在 Linux Mint 上配对

### 图形界面方式（推荐）

1. 点击屏幕右下角系统托盘中的 **蓝牙图标**（Blueman / Cinnamon 蓝牙设置）。
2. 选择 **“添加设备” / “搜索设备”**。
3. 在列表中找到 **Chromecast Remote**，点击 **“配对”** 并确认 **“信任”**。
4. 配对成功后，设备会显示为已连接。

### 命令行方式（可选）

如果桌面蓝牙面板无法识别，可使用 `bluetoothctl`：

```bash
bluetoothctl
```

在交互终端中依次输入：

```text
power on
agent on
scan on
```

看到 `Device XX:XX:XX:XX:XX:XX Chromecast Remote` 后，先输入 `scan off`，再执行（将 MAC 地址替换为实际值）：

```text
pair XX:XX:XX:XX:XX:XX
trust XX:XX:XX:XX:XX:XX
connect XX:XX:XX:XX:XX:XX
exit
```

## 4. 让 SofaDeck 接管设备

配对成功后，Linux 内核会通过 BlueZ 的 HID-over-GATT 驱动生成一个 `/dev/input/event*` 节点。

1. 打开 SofaDeck 图形界面，切换到 **“设备”** 标签页。
2. 点击右上角的 **“重新扫描”**。
3. 如果一切正常，页面会显示类似：
   ```text
   Chromecast Remote (18d1:9450)
   输入节点: /dev/input/event12 · 已通过 EVIOCGRAB 独占    [已捕获]
   ```
4. 顶部状态栏的指示灯会变为绿色，显示 **“遥控器已连接（独占捕获中）”**。

## 5. 验证按键读取

在终端运行以下命令，然后按动遥控器上的方向键或 OK 键：

```bash
./target/debug/sofadec listen
```

正常输出示例：

```text
["/dev/input/event12"] code= 103 (0x067) DOWN -> Up
["/dev/input/event12"] code= 103 (0x067) UP   -> Up
["/dev/input/event12"] code=  28 (0x01c) DOWN -> Ok
["/dev/input/event12"] code=  28 (0x01c) UP   -> Ok
```

如果某个按键显示为 `Unmapped`，请使用 `./target/debug/sofadec learn` 查看原始键码，并参考 [04-app-profiles.md](04-app-profiles.md) 或 [../dev/06-keycodes.md](../dev/06-keycodes.md) 中的 `keycodes.yaml` 覆盖方法进行补充。

## 6. 休眠唤醒与热插拔

蓝牙遥控器在一段时间无操作后会自动休眠以节省电量。当您再次按下任意键唤醒它时，BlueZ 会销毁并重新创建 `/dev/input/event*` 节点。

SofaDeck 引擎内置了基于 `inotify` 的 `/dev/input` 目录监听器：

- 检测到新节点创建时，自动重新扫描并调用 `EVIOCGRAB` 接管。
- 检测到旧节点消失时，自动释放所有处于按下状态的模拟按键，防止“卡键”。

您无需在每次唤醒后手动点击“重新扫描”。

## 常见问题

- **问：为什么配对成功了，但界面仍提示“尚未检测到遥控器”？**
  答：蓝牙遥控器在 Linux 下是 `uhid` 虚拟输入设备（`/devices/virtual/misc/uhid/...`），默认节点权限为 `root:input 0660`。如果设备页或 `./target/debug/sofadec scan` 提示“发现遥控器节点但无权访问”，说明节点已识别但当前会话缺少权限：请执行 `sudo bash script/install.sh`（或 `pkexec bash "$PWD/script/install.sh"`）安装 `61-sofadeck.rules`（包含蓝牙 `ATTRS{id/vendor}` 匹配，且序号早于 `73-seat-late.rules`，可保证休眠重连后 `uaccess` 自动授权），然后注销重新登录使 `input` 用户组生效；未重登前也可按遥控器按键唤醒设备，让 `uaccess` 即时授予当前会话 ACL。
- **问：可以连接多个遥控器吗？**
  答：引擎支持同时接管多个匹配的输入节点，所有节点的按键会汇入同一个手势与路由引擎。

上一篇：[01 安装与权限](01-install.md) · 下一篇：[03 按键映射与手势](03-keybinding.md)
