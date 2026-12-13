use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use sofadec_engine::retry_permission_denied;
use sofadec_platform::PlatformError;

#[test]
fn udev_acl_race_recovers_after_transient_permission_denied() {
    let stop = AtomicBool::new(false);
    let mut calls = 0;
    let started = Instant::now();

    let result = retry_permission_denied(&stop, || {
        calls += 1;
        if calls <= 2 {
            Err(PlatformError::PermissionDenied("event23".into()))
        } else {
            Ok("captured")
        }
    });

    assert_eq!(result.unwrap(), "captured");
    assert_eq!(calls, 3);
    assert!(started.elapsed() >= Duration::from_millis(50));
}

#[test]
fn persistent_permission_denied_is_bounded_and_reported() {
    let stop = AtomicBool::new(false);
    let mut calls = 0;
    let started = Instant::now();

    let result: Result<(), _> = retry_permission_denied(&stop, || {
        calls += 1;
        Err(PlatformError::PermissionDenied("event23".into()))
    });

    assert!(matches!(result, Err(PlatformError::PermissionDenied(_))));
    assert_eq!(calls, 21);
    assert!(started.elapsed() < Duration::from_secs(2));
}

#[test]
fn stop_flag_or_non_permission_error_skips_retry() {
    let stop = AtomicBool::new(true);
    let mut calls = 0;
    let result: Result<(), _> = retry_permission_denied(&stop, || {
        calls += 1;
        Err(PlatformError::PermissionDenied("event23".into()))
    });
    assert!(result.is_err());
    assert_eq!(calls, 1);

    stop.store(false, Ordering::Relaxed);
    let result: Result<(), _> = retry_permission_denied(&stop, || {
        calls += 1;
        Err(PlatformError::DeviceGone("event23".into()))
    });
    assert!(matches!(result, Err(PlatformError::DeviceGone(_))));
    assert_eq!(calls, 2);
}
