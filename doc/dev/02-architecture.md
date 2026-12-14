# 02 整体架构

SofaDeck 采用 **“平台抽象 + 纯逻辑核心 + 运行时引擎 + 多前端”** 的分层架构，在支持 Linux X11（含 v2 语音采集、系统托盘与开机自启）的同时，为未来 Windows / macOS 预留清晰的扩展点。

## 1. 分层视图

```text
┌─────────────────────────────────────────────────────────────┐
│                        前端层 (Frontends)                    │
│   src/app (sofadec-app: GPUI Kit GUI)   src/cli (sofadec)   │
└───────────────┬─────────────────────────────┬───────────────┘
                │ EngineCommand (mpsc)        │ EngineEvent (async-channel)
                ▼                             ▼
┌─────────────────────────────────────────────────────────────┐
│                     运行时层 (Runtime)                       │
│   src/engine (sofadec-engine)                               │
│   ├── Engine: 事件循环、设备热插拔调度、手势驱动、配置热更新   │
│   └── ActionExecutor: 将 Action 转换为注入器调用 / 启动进程   │
└───────────────┬─────────────────────────────┬───────────────┘
                │ 依赖抽象 trait               │ 依赖纯逻辑类型
                ▼                             ▼
┌──────────────────────────┐   ┌──────────────────────────────┐
│   平台抽象 (Contracts)    │   │      核心逻辑 (Pure Core)     │
│   src/platform           │   │      src/core                │
│   - InputSource          │◄──│   - gesture: 手势状态机       │
│   - InputInjector        │   │   - mapping: 绑定与三态覆盖   │
│   - ActiveWindowTracker  │   │   - router: 布局路由合并      │
│   - VoiceCapture          │   │   - action: 动作模型与容错    │
│   - TrayIcon / AutoLaunch │   │   - config / atomic: 原子配置 │
└────────────▲─────────────┘   │   - settings: 通用设置文档    │
             │ 实现 trait      └──────────────────────────────┘
┌────────────┴────────────────────────────────────────────────┐
│                  平台实现层 (Platform Backends)              │
│   src/platform-linux (sofadec-platform-linux)               │
│   ├── evdev_source: 设备枚举、EVIOCGRAB、事件解码、inotify   │
│   ├── uinput_sink:  虚拟键盘/鼠标创建与事件注入              │
│   ├── x11_window:   X11 _NET_ACTIVE_WINDOW 前台窗口追踪     │
│   ├── keycode_table: evdev 键码 ↔ 逻辑按键 / 输出键码映射    │
│   ├── atvv + voice: ATVV 控制/音频 GATT 桥、ADPCM 解码、WAV  │
│   └── tray + autostart: ksni SNI 托盘与 XDG 自启桌面项       │
│   (未来) src/platform-windows / src/platform-macos          │
└─────────────────────────────────────────────────────────────┘
```

## 2. 依赖方向规则

依赖必须保持**单向向内**，严禁反向依赖或循环依赖：

1. `sofadec-platform`：最底层。只定义 trait、数据结构（`WindowIdentity`、`DeviceIdentity`、`OutKey`、`RawKeyEvent`）和错误类型 `PlatformError`，**不依赖任何其他 workspace crate**。
2. `sofadec-core`：依赖 `sofadec-platform`（仅使用其中的共享类型与 `OutKey`）。**不包含任何 Linux/Windows API，不做 IO 阻塞，不启动线程**，因此可以在任何平台上进行确定性的单元测试。
3. `sofadec-platform-linux`：依赖 `sofadec-platform` 和 `sofadec-core`（使用 `ButtonId` 做键码表映射）。封装 `evdev`、`x11rb`、`inotify`。
4. `sofadec-engine`：依赖 `core`、`platform`、`platform-linux`。负责把平台事件流、手势引擎、路由器和动作执行器组装成完整运行时。
5. `sofadec-cli` 与 `sofadec-app`：最上层。两者**共用同一个 `sofadec-engine`**，保证无界面模式与 GUI 模式行为完全一致。
6. `sofadec-tests`（`test/`）：依赖上述所有 crate，集中存放跨模块集成测试与无头 UI 测试。

## 3. 核心运行时数据流

以用户按下遥控器 **OK** 键为例：

```text
物理按键按下
  → BlueZ HID-over-GATT → 内核 evdev (/dev/input/eventX)
  → EvdevSource::next_event() 解码为 RawKeyEvent { code: 28, state: Pressed }
  → Engine 通过 KeycodeTable 查出 ButtonId::Ok
  → GestureEngine::press(Ok, &router, now)
      ├─ 无次级手势且为按键类动作 → 立即产生 HoldStart(Ok, Return)
      │     → ActionExecutor::hold_start → UinputSink 按下 KEY_ENTER
      └─ 有双击/长按手势 → 启动 300ms / 550ms 定时器
  → 物理按键松开
  → EvdevSource 解码为 Released
  → GestureEngine::release(Ok, now)
      ├─ Hold 模式 → HoldEnd → UinputSink 释放 KEY_ENTER
      └─ 手势模式 → 触发 Trigger(Ok, SingleClick) → tap_combo / tap_key
  → Engine 发送 EngineEvent::ActionExecuted { button, label } 给 UI 展示“最近动作”并高亮对应遥控器按键
```

## 4. 引擎内部并发模型

`spawn_linux_engine` 启动后包含以下执行单元：

| 执行单元 | 通信方式 | 职责 |
| --- | --- | --- |
| **引擎主线程** (`sofadec-engine`) | 接收 `internal_rx` (mpsc) 与 `cmd_rx` (mpsc) | 运行 `GestureEngine`、查询 `Router`、调用 `ActionExecutor`、发送 `EngineEvent` |
| **设备读取线程** (`sofadec-evdev-N`) | 每个打开的设备一个线程，向 `internal_tx` 发送 `Raw` / `DeviceGone` | 阻塞在 `fetch_events()` 上读取原始按键 |
| **热插拔线程** (`sofadec-hotplug`) | `inotify` 监听 `/dev/input`，向 `internal_tx` 发送 `Hotplug` | 蓝牙休眠唤醒后触发重新枚举与 `EVIOCGRAB` |
| **窗口追踪线程** (`sofadec-x11`) | 阻塞等待 X11 `PropertyNotify`，向 `internal_tx` 发送 `WindowChanged` | 更新前台窗口并触发布局切换 |
| **ATVV 桥线程** (`sofadec-atvv`) | BlueZ D-Bus GATT 通知，向 `internal_tx` 发送 `Voice` / `VoiceCapture` / `BatteryLevel` | 语音键事件转发、RX 音频包转发给采集 worker；内嵌 BAS 电量探针任务 |
| **语音采集线程** (`sofadec-voice`) | 接收 `WorkerMsg`（音频包/结束/关闭），回调 `VoiceCaptureEvent` | 20B→134B 重组、IMA ADPCM 解码、WAV 原子落盘 |
| **托盘线程** (`ksni` blocking) | 回调非阻塞推入 `async_channel<TrayCommand>`，UI 线程消费 | SNI 托盘图标、菜单与 watcher 重连 |
| **更新检查/下载线程** (`sofadec-update-*`，UI 按需拉起) | 经 `async_channel<UpdateWorkerMsg>` 回到 UI 线程 | GitHub Releases 查询与 `SHA256SUMS` 校验下载（详见 [10](10-battery-and-updates.md)） |

**为什么命令通道需要 100ms 超时轮询？**
引擎主循环在等待 `internal_rx` 时使用 `recv_timeout(100ms)`（无手势 deadline 时）。这样即使设备空闲、没有任何按键或窗口事件，`EngineCommand::UpdateConfig` / `UpdateSettings` / `Reconnect` / `Shutdown` 也能在最多 100ms 内被处理，保证 UI 修改即时生效。

## 5. 跨平台扩展指南（Windows / macOS）

要支持新平台，无需改动 `sofadec-core` 和 `sofadec-engine` 的手势与路由逻辑：

1. 新建 `src/platform-windows`（或 `src/platform-macos`），实现 `InputSource`、`InputInjector`、`ActiveWindowTracker`。
2. 注意 Windows/macOS 的注入键码限制与 Linux 不同，可在各平台后端内部做键码转换，`OutKey` 已是平台无关枚举。
3. 在 `sofadec-engine` 中将平台特定的 `spawn_linux_engine` 抽象为按 `cfg(target_os)` 分派的构造函数。
4. `sofadec-app` 目前仅使用跨平台 API + 一个 Linux 特有的 `start_window_fallback` 回退线程，后续可将该回退逻辑收敛到引擎内部。

## 6. v2 能力边界

- **ATVV 语音采集（已实现）**：见 [07 语音音频采集管线](07-voice-pipeline.md)；多语音槽位、虚拟麦克风与本地离线 ASR 见 [09 虚拟麦克风与本地语音识别](09-virtual-mic-and-asr.md)。
- **系统托盘与自启（已实现）**：见 [08 系统托盘与开机自启](08-tray-and-autostart.md)。
- **遥控器电量与检查更新（已实现）**：见 [10 遥控器电量与检查更新](10-battery-and-updates.md)。

上一篇：[01 开发环境搭建](01-getting-started.md) · 下一篇：[03 核心手势与映射逻辑](03-core-gesture.md)
