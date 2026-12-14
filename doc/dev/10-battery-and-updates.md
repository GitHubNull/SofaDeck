# 10 遥控器电量与检查更新（v0.4.3）

本篇介绍批次 F（BLE Battery Service 电量 + GitHub Releases 更新检查）的实现结构、线程模型与关键约束。使用方式见 [usage/09](../usage/09-battery-and-updates.md)。

## 1. 遥控器电量（`platform-linux/src/battery.rs`）

### 为什么挂在 ATVV 会话里

BlueZ 对同一台 BLE 设备只维护一条 LE 链路，且只有完成服务发现（`ServicesResolved`）后才能访问 GATT 特征。ATVV 语音桥（`atvv.rs`）已经常驻扫描并附着到带 `ab5e0001` 服务的遥控器，因此电量探针直接复用 ATVV 找到的同一个 `bluer::Device`，避免重复扫描与竞争连接。

```text
atvv::listen_once
    └── tokio::spawn(run_battery_probe(device, stop, sink))
            │  由 AbortTaskOnDrop 守卫：ATVV 会话结束/断连即 abort
            ▼
    sink(None) ──► find_battery_characteristic(0x180F / 0x2A19)
            │  不存在 → Ok(false)，sink(None)，永久不再重试
            │  存在   → ch.notify()（失败回退单次 read）→ ch.read() 首发
            ▼
    loop { select! { stream.next(), sleep(500ms) 检查 stop } }
            │  Err(_) → BatteryRetryPolicy: 10s / 20s / 30s / 60s / 120s
            ▼
    BatterySink(Option<u8>) → InternalEvent::BatteryLevel
            → EngineEvent::BatteryLevel → DeckApp::battery_level
```

### 关键约束

- **严格单字节解码**：`parse_battery_level` 只接受 `[level] if level <= 100`，空切片、多字节、`101..=255` 一律返回 `None`（记 `debug` 丢弃），不把脏数据送进 UI。
- **GATT 调用 5s 超时**：`find_battery_characteristic`、`ch.notify()`、`ch.read()` 均包裹 `tokio::time::timeout(GATT_TIMEOUT = 5s)`。遥控器休眠不应答时会进入退避重试，而不是无限挂在 D-Bus 调用上。
- **无 BAS 不重试 vs 瞬时错误退避**：`Ok(false)` 表示对端没有 `0x180F` 服务（永久性），直接结束；`Err(_)` 表示订阅/读取超时或链路抖动，按 `RETRY_DELAYS_SECS = [10, 20, 30, 60, 120]` 退避，最多 5 次，耗尽后 `sink(None)`。
- **断连清零**：ATVV 每轮 `listen_once` 退出（含正常停止与断连重连）都会调用 `sink(None)`；引擎收到 `InternalEvent::DeviceGone` 时也会补发 `EngineEvent::BatteryLevel(None)`，防止顶栏残留旧电量。
- **UI 展示**：顶栏 `header-battery` 仅在 `Some(pct)` 时渲染（`<= 20%` 用 `theme.danger` 红色）；设备页 `remote-battery-bar` 用 `gpui_kit::component::progress::Progress` 展示，`None` 时渲染 `remote-battery-unavailable`。

## 2. GitHub Releases 更新检查（`platform-linux/src/update.rs`）

### 版本与发布解析

- **`SemVersion`**：手写语义化版本解析（容忍 `v`/`V` 前缀，忽略 `+build` 元数据），拒绝前导零（`01.2.3`）、缺段（`1.2`）、空预发布标识（`1.2.3-`）与非法字符。
  - `Ord` 规则：先比 `(major, minor, patch)`；无预发布标识 > 有预发布标识；预发布逐段比较，`Num < Alpha`，数字按数值比，字母按字典序比，前缀相同则段数多者大。
- **`parse_latest_release`**：反序列化 GitHub Release JSON（`tag_name` / `name` / `body` / `html_url` / `draft` / `prerelease` / `assets`）。
  - 拒绝 `draft == true`、版本号带预发布后缀但 `prerelease == false` 的自相矛盾条目，以及非 `https://github.com/GitHubNull/SofaDeck/releases/` 前缀的 `html_url`。
  - 从 `assets` 中提取 `sofadec-*-linux-x86_64.tar.gz`（`package`）与 `SHA256SUMS`（`sums`），资产 URL 必须是 `https://`。

### 每日自动检查配额（`should_auto_check`）

```rust
auto_check && last_checked_at.is_none_or(|last| now_unix < last || now_unix - last >= 86_400)
```

- **先记账再联网**：`DeckApp::maybe_auto_check_updates` 判定通过后立即写入 `last_checked_at = Some(now)` 并 `persist_settings`，再启动后台线程。这样即使启动时断网，同一天内也不会每次启动都重试。
- **时钟回拨容错**：用 `now_unix < last` 显式处理系统时间被 NTP 回拨的情况，避免 `saturating_sub` 把负差值钳为 0 而整天不再检查。
- 自动检查失败静默回 `Idle`；手动检查（`check_for_updates`）不修改 `last_checked_at`，失败显示具体原因。

### HTTP 客户端与错误分类（`UreqUpdateFetcher`）

- 复用 v0.4.2 的 `ureq 3.6` 约束：**必须显式 `.tls_config(TlsConfig::builder().provider(TlsProvider::NativeTls).build())`**，并 `.proxy(ureq::Proxy::try_from_env())` 尊重 `HTTPS_PROXY` / `HTTP_PROXY`。
- 请求头携带 `Accept: application/vnd.github+json`、`X-GitHub-Api-Version: 2022-11-28`、`User-Agent: SofaDeck-Updater/<version>`；连接超时 10s，全局超时 30s。
- **`.http_status_as_error(false)`**：让 4xx/5xx 返回 `Ok(resp)`，以便读取响应头 `x-ratelimit-remaining` 做精确分类：
  - `429` 或 `403` 且 `x-ratelimit-remaining == "0"` → `UpdateError::RateLimited`（共享代理出口耗尽 60 次/小时匿名配额）。
  - `404` → `UpdateError::NotFound`（仓库私有或尚无 Release；GitHub 对私有仓库匿名请求统一返回 404）。
  - 其他非 2xx / I/O / TLS 错误 → `UpdateError::Network`。
- JSON 响应体经 `.with_config().limit(MAX_RELEASE_JSON_BYTES = 1 MiB)` 截断保护。

### 下载与 SHA-256 原子落盘（`download_release_package`）

1. **Fail-closed 校验前提**：`release.sums` 缺失时直接返回 `UpdateError::Checksum`，拒绝下载任何没有 `SHA256SUMS` 的安装包。
2. 拉取 `SHA256SUMS`（上限 64 KiB），`expected_sha256_from_sums` 支持标准 `sha256sum` 的两空格文本模式与 ` *filename` 二进制模式。
3. 若 `<base>/<version>/<pkg>` 已存在且哈希匹配，直接复用；否则下载到 `<pkg>.part`，通过 `UpdateFetcher::download` 每读 128 KiB 回调一次进度（UI 线程用 `try_send` 投递，背压丢帧不阻塞下载）。
4. 完成后计算 `.part` 的 SHA-256：不一致或已取消则删除 `.part` 并返回错误；一致才 `fs::rename` 为正式文件。

## 3. UI 接线（`src/app/src/update.rs` 与 `pages/about.rs`）

- **状态机 `UpdateUiState`**：`Idle / Checking / UpToDate / Available / Downloading / Downloaded / Failed`。`is_busy()` 拦截并发检查；`update_download_cancel: Option<Arc<AtomicBool>>` 在收到 `Downloaded` 消息后才清空，防止取消后立刻重下导致两个线程写同一 `.part`。
- **跨线程通信**：检查与下载均在独立命名线程（`sofadec-update-check` / `sofadec-update-download`）执行，经 `async_channel` 回传 `UpdateWorkerMsg`，再由 `cx.spawn` 回到 UI 线程 `this.update(cx, ...)` 更新实体（遵守 GPUI 单线程不变量）。
- **外部跳转白名单**：`open_update_release_page` 只允许 `https://github.com/GitHubNull/SofaDeck/releases/` 前缀，调用 `xdg-open`；`open_downloaded_update` 复用 `opener::show_recording_in_folder`（Cinnamon 下走 `org.Nemo` 选中文件）。
- **关闭清理**：`shutdown_background()` 会置位 `update_download_cancel`，避免退出后后台线程继续写盘。

## 4. 测试入口

- `test/tests/battery_policy.rs`：BAS UUID 契约、10/20/30/60/120s 退避序列、单字节 `0..=100` 边界；`#[ignore]` 真机 BAS 探针测试（等待首个有效读数 → 断言 `<= 100` → 置 `stop` 验证 2s 内正常退出）。
- `test/tests/update_check.rs`：SemVer 解析与预发布排序、真实 GitHub JSON 字段解析、每日配额与时钟回拨、旧版 `settings.yaml` 兼容、代理构建、`SHA256SUMS` 解析、Mock fetcher 校验/取消/缺 `SHA256SUMS` 拒绝、本地 `TcpListener` HTTP 200/403 限流/404/500 分类；`#[ignore]` live GitHub 检查（仓库公开时校验 tarball + `SHA256SUMS`，私有/限流时验证错误分类不 panic）。
- `test/tests/ui_update.rs`：无头 GPUI 测试设备页电量行/顶栏胶囊（含低电量红色）、「关于」页开关持久化与各更新状态渲染。
- 可视化自检：隔离 Xephyr `:98` + `unshare -Ur` + 临时 `XDG_*` 启动 `sofadec-app`，点击「关于 → 立即检查」核对真实网络错误提示与 `settings.yaml` 落盘。

上一篇：[09 虚拟麦克风与本地语音识别](09-virtual-mic-and-asr.md) · 返回：[README](../../README.md)
