use std::sync::{Arc, Barrier};
use std::time::Duration;

use sofadec_platform_linux::single_instance::{InstanceGuard, acquire, socket_name};

fn unique_name(tag: &str) -> String {
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    socket_name((std::process::id() ^ (nanos as u32)).wrapping_add(tag.len() as u32))
}

fn recv_within(rx: &async_channel::Receiver<()>, dur: Duration) -> Option<()> {
    let (tx, done) = std::sync::mpsc::channel();
    let rx = rx.clone();
    std::thread::spawn(move || {
        let _ = tx.send(rx.recv_blocking());
    });
    done.recv_timeout(dur).ok().and_then(Result::ok)
}

#[test]
fn second_instance_forwards_show_to_primary() {
    let name = unique_name("forward");
    let InstanceGuard::Primary(primary) = acquire(&name).unwrap() else {
        panic!("first caller must own the socket");
    };
    let rx = primary.events();

    assert!(matches!(
        acquire(&name).unwrap(),
        InstanceGuard::AlreadyRunning
    ));
    recv_within(&rx, Duration::from_millis(500))
        .expect("primary should receive show event within timeout");
}

#[test]
fn dropping_primary_releases_abstract_socket_without_stale_lock() {
    let name = unique_name("drop");
    let InstanceGuard::Primary(primary) = acquire(&name).unwrap() else {
        panic!("first caller must own the socket");
    };
    let rx = primary.events();
    drop(primary);
    assert!(
        recv_within(&rx, Duration::from_millis(500)).is_none(),
        "drop should stop accept thread"
    );

    let InstanceGuard::Primary(reborn) = acquire(&name).unwrap() else {
        panic!("socket must be re-acquirable after drop");
    };
    drop(reborn);
}

#[test]
fn concurrent_acquire_elects_single_primary() {
    let name = Arc::new(unique_name("race"));
    let barrier = Arc::new(Barrier::new(8));
    let handles: Vec<_> = (0..8)
        .map(|_| {
            let name = name.clone();
            let barrier = barrier.clone();
            std::thread::spawn(move || {
                barrier.wait();
                acquire(&name).unwrap()
            })
        })
        .collect();

    let mut primary = None;
    let mut forwarded = 0;
    for handle in handles {
        match handle.join().unwrap() {
            InstanceGuard::Primary(p) => {
                assert!(primary.is_none(), "only one primary allowed");
                primary = Some(p);
            }
            InstanceGuard::AlreadyRunning => forwarded += 1,
        }
    }
    assert_eq!(forwarded, 7);
    let primary = primary.expect("one primary must win");
    let rx = primary.events();
    assert!(
        recv_within(&rx, Duration::from_millis(500)).is_some(),
        "at least one forwarded show must arrive"
    );
}

#[test]
fn invalid_socket_name_fails_closed() {
    let long_name = "x".repeat(200);
    assert!(acquire(&long_name).is_err());
}
