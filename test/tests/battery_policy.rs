use std::time::Duration;

use sofadec_platform_linux::battery::{
    BATTERY_LEVEL_UUID, BATTERY_SERVICE_UUID, BatteryRetryPolicy, RETRY_DELAYS_SECS,
    parse_battery_level,
};

#[test]
fn bas_uuids_match_bluetooth_sig_spec() {
    assert_eq!(
        BATTERY_SERVICE_UUID.to_string(),
        "0000180f-0000-1000-8000-00805f9b34fb"
    );
    assert_eq!(
        BATTERY_LEVEL_UUID.to_string(),
        "00002a19-0000-1000-8000-00805f9b34fb"
    );
}

#[test]
fn retry_backoff_follows_10_20_30_60_120_schedule() {
    let mut policy = BatteryRetryPolicy::new();
    assert_eq!(policy.attempt(), 0);
    let delays: Vec<Duration> = std::iter::from_fn(|| policy.next_delay()).collect();
    assert_eq!(delays, RETRY_DELAYS_SECS.map(Duration::from_secs).to_vec());
    assert_eq!(delays.len(), 5);
    assert_eq!(policy.attempt(), 5);
    assert_eq!(policy.next_delay(), None, "must stop after 120s attempt");
}

#[test]
fn battery_level_accepts_only_single_octet_0_to_100() {
    assert_eq!(parse_battery_level(&[0]), Some(0));
    assert_eq!(parse_battery_level(&[1]), Some(1));
    assert_eq!(parse_battery_level(&[20]), Some(20));
    assert_eq!(parse_battery_level(&[100]), Some(100));

    for invalid in [
        &[][..],
        &[101][..],
        &[127][..],
        &[255][..],
        &[0, 0][..],
        &[100, 100][..],
    ] {
        assert_eq!(parse_battery_level(invalid), None, "rejected {invalid:?}");
    }
}

/// Read-only live probe against the paired Chromecast Remote's BAS characteristic.
/// Run with: `cargo test -p sofadec-tests --test battery_policy -- --ignored --nocapture`
#[test]
#[ignore = "requires a connected Chromecast Remote exposing BAS"]
fn live_remote_battery_probe_reads_valid_percentage() {
    use std::sync::atomic::AtomicBool;
    use std::sync::{Arc, Mutex};

    use sofadec_platform_linux::battery::{find_battery_characteristic, probe_battery_once};

    let rt = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap();
    rt.block_on(async {
        let session = bluer::Session::new().await.unwrap();
        let adapter = session.default_adapter().await.unwrap();
        let addresses = adapter.device_addresses().await.unwrap();
        let mut found = None;
        for addr in addresses {
            let device = adapter.device(addr).unwrap();
            if !device.is_connected().await.unwrap_or(false) {
                continue;
            }
            if let Ok(Some(_)) = find_battery_characteristic(&device).await {
                found = Some(device);
                break;
            }
        }
        let Some(device) = found else {
            eprintln!("no connected BAS remote found; skipping live assertion");
            return;
        };
        let readings = Arc::new(Mutex::new(Vec::new()));
        let captured = readings.clone();
        let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel();
        let sink: sofadec_platform_linux::battery::BatterySink = Arc::new(move |level| {
            captured.lock().unwrap().push(level);
            let _ = tx.send(level);
        });
        let stop = AtomicBool::new(false);
        let mut probe = Box::pin(probe_battery_once(&device, &stop, &sink));

        let first = tokio::select! {
            res = &mut probe => panic!("BAS probe exited before reporting a level: {res:?}"),
            level = tokio::time::timeout(std::time::Duration::from_secs(4), rx.recv()) => {
                level.expect("BAS probe timed out").expect("BAS sink closed")
            }
        };
        let pct = first.expect("expected a valid initial battery reading");
        assert!(pct <= 100);
        eprintln!("live remote battery reading: {pct}%");

        stop.store(true, std::sync::atomic::Ordering::Relaxed);
        let result = tokio::time::timeout(std::time::Duration::from_secs(2), &mut probe)
            .await
            .expect("BAS probe did not stop within 2s");
        assert!(matches!(result, Ok(true)), "BAS probe failed: {result:?}");
    });
}
