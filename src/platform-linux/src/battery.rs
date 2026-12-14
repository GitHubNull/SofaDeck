//! Remote battery level probe over the standard BLE Battery Service (BAS).
//!
//! Shares the BlueZ `Device` already attached by the ATVV bridge (BlueZ owns a
//! single LE link per device). Remotes without `0x180F`/`0x2A19` report `None`;
//! transient GATT failures retry on a 10/20/30/60/120s backoff schedule.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use bluer::Uuid;
use bluer::gatt::remote::Characteristic;
use futures_util::StreamExt;

pub const BATTERY_SERVICE_UUID: Uuid = Uuid::from_u128(0x0000180f_0000_1000_8000_00805f9b34fb);
pub const BATTERY_LEVEL_UUID: Uuid = Uuid::from_u128(0x00002a19_0000_1000_8000_00805f9b34fb);
pub const RETRY_DELAYS_SECS: [u64; 5] = [10, 20, 30, 60, 120];

const STOP_POLL: Duration = Duration::from_millis(500);
const GATT_TIMEOUT: Duration = Duration::from_secs(5);

pub type BatterySink = Arc<dyn Fn(Option<u8>) + Send + Sync>;

/// BAS Battery Level is exactly one octet in `0..=100`; anything else is rejected.
pub fn parse_battery_level(data: &[u8]) -> Option<u8> {
    match data {
        [level] if *level <= 100 => Some(*level),
        _ => None,
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct BatteryRetryPolicy {
    attempt: usize,
}

impl BatteryRetryPolicy {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn attempt(&self) -> usize {
        self.attempt
    }

    /// Returns the delay before the next attempt (10, 20, 30, 60, 120s), then `None`.
    pub fn next_delay(&mut self) -> Option<Duration> {
        let secs = RETRY_DELAYS_SECS.get(self.attempt).copied()?;
        self.attempt += 1;
        Some(Duration::from_secs(secs))
    }
}

pub async fn find_battery_characteristic(
    device: &bluer::Device,
) -> Result<Option<Characteristic>, String> {
    let services = device
        .services()
        .await
        .map_err(|e| format!("list GATT services for BAS: {e}"))?;
    for service in services {
        let uuid = service.uuid().await.map_err(|e| e.to_string())?;
        if uuid != BATTERY_SERVICE_UUID {
            continue;
        }
        let chars = service
            .characteristics()
            .await
            .map_err(|e| format!("list BAS characteristics: {e}"))?;
        for ch in chars {
            if ch.uuid().await.map_err(|e| e.to_string())? == BATTERY_LEVEL_UUID {
                return Ok(Some(ch));
            }
        }
        return Ok(None);
    }
    Ok(None)
}

/// Returns `Ok(true)` when BAS was found and monitored until disconnect/stop,
/// `Ok(false)` when the remote does not expose BAS (permanent, no retry), or
/// `Err(_)` on a transient GATT/notify failure eligible for backoff retry.
pub async fn probe_battery_once(
    device: &bluer::Device,
    stop: &AtomicBool,
    sink: &BatterySink,
) -> Result<bool, String> {
    let ch = tokio::time::timeout(GATT_TIMEOUT, find_battery_characteristic(device))
        .await
        .map_err(|_| "locate BAS characteristic timed out".to_string())??;
    let Some(ch) = ch else {
        return Ok(false);
    };
    let mut notifications = match tokio::time::timeout(GATT_TIMEOUT, ch.notify()).await {
        Ok(Ok(stream)) => Some(Box::pin(stream)),
        Ok(Err(e)) => {
            tracing::debug!(error = %e, "BAS notify unavailable, falling back to one-shot read");
            None
        }
        Err(_) => return Err("subscribe BAS notifications timed out".to_string()),
    };
    let initial = tokio::time::timeout(GATT_TIMEOUT, ch.read())
        .await
        .map_err(|_| "read battery level timed out".to_string())?
        .map_err(|e| format!("read battery level: {e}"))?;
    if let Some(level) = parse_battery_level(&initial) {
        sink(Some(level));
    } else {
        tracing::debug!(?initial, "BAS ignored invalid initial battery value");
    }
    let Some(stream) = notifications.as_mut() else {
        return Ok(true);
    };
    loop {
        if stop.load(Ordering::Relaxed) {
            return Ok(true);
        }
        tokio::select! {
            item = stream.next() => {
                match item {
                    Some(data) => {
                        if let Some(level) = parse_battery_level(&data) {
                            sink(Some(level));
                        } else {
                            tracing::debug!(?data, "BAS ignored invalid battery notification");
                        }
                    }
                    None => return Ok(true),
                }
            }
            () = tokio::time::sleep(STOP_POLL) => {}
        }
    }
}

pub async fn run_battery_probe(device: bluer::Device, stop: Arc<AtomicBool>, sink: BatterySink) {
    sink(None);
    let mut policy = BatteryRetryPolicy::new();
    while !stop.load(Ordering::Relaxed) {
        match probe_battery_once(&device, &stop, &sink).await {
            Ok(true) => return,
            Ok(false) => {
                tracing::debug!("remote does not expose Battery Service (0x180F)");
                sink(None);
                return;
            }
            Err(err) => {
                if stop.load(Ordering::Relaxed) {
                    return;
                }
                match policy.next_delay() {
                    Some(delay) => {
                        tracing::debug!(
                            attempt = policy.attempt(),
                            retry_in_secs = delay.as_secs(),
                            "BAS probe failed: {err}"
                        );
                        sleep_or_stop(&stop, delay).await;
                    }
                    None => {
                        tracing::debug!("BAS probe exhausted retries: {err}");
                        sink(None);
                        return;
                    }
                }
            }
        }
    }
}

async fn sleep_or_stop(stop: &AtomicBool, mut remaining: Duration) {
    while remaining > Duration::ZERO && !stop.load(Ordering::Relaxed) {
        let step = remaining.min(STOP_POLL);
        tokio::time::sleep(step).await;
        remaining = remaining.saturating_sub(step);
    }
}
