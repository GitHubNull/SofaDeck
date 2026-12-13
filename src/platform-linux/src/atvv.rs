//! ATVV (Android TV Voice over BLE) bridge.
//!
//! The Chromecast Voice Remote gates its voice button behind the vendor GATT
//! service `ab5e0001` instead of the HID report map: pressing it sends
//! `START_SEARCH (0x08)` on the control characteristic and releasing sends
//! `AUDIO_STOP (0x00)`. This module subscribes to that channel, performs the
//! `GET_CAPS` handshake, and forwards press/release to the engine so the voice
//! button can be bound like any other key. Audio itself stays out of scope.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use bluer::gatt::remote::CharacteristicWriteRequest;
use bluer::{DeviceEvent, DeviceProperty, Uuid};
use futures_util::StreamExt;

const ATVV_SERVICE: Uuid = Uuid::from_u128(0xab5e0001_5a21_4f05_bc7d_af01f617b664);
const ATVV_CHAR_TX: Uuid = Uuid::from_u128(0xab5e0002_5a21_4f05_bc7d_af01f617b664);
const ATVV_CHAR_CTL: Uuid = Uuid::from_u128(0xab5e0004_5a21_4f05_bc7d_af01f617b664);

/// GET_CAPS: protocol version 0.1, accept every codec the remote offers.
const GET_CAPS: [u8; 5] = [0x0a, 0x00, 0x01, 0x00, 0x01];

const RETRY_INTERVAL: Duration = Duration::from_secs(2);
const STOP_POLL: Duration = Duration::from_millis(500);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum VoiceKeyEvent {
    Pressed,
    Released,
}

/// Maps a control-channel notification to a key event.
/// `0x08` = START_SEARCH (button down), `0x00` = AUDIO_STOP (button up);
/// everything else (`AUDIO_START 0x04`, `GET_CAPS_RESP 0x0b…`, frame sync
/// `0x0a…`) is voice-session plumbing, not a key transition.
pub fn parse_ctl_event(data: &[u8]) -> Option<VoiceKeyEvent> {
    match data {
        [0x08] => Some(VoiceKeyEvent::Pressed),
        [0x00] => Some(VoiceKeyEvent::Released),
        _ => None,
    }
}

pub fn spawn_voice_bridge<F>(stop: Arc<AtomicBool>, emit: F)
where
    F: Fn(VoiceKeyEvent) + Send + 'static,
{
    let spawned = std::thread::Builder::new()
        .name("sofadec-atvv".into())
        .spawn(move || {
            let rt = match tokio::runtime::Builder::new_current_thread()
                .enable_all()
                .build()
            {
                Ok(rt) => rt,
                Err(e) => {
                    tracing::warn!("ATVV bridge: cannot start tokio runtime: {e}");
                    return;
                }
            };
            rt.block_on(run(stop, emit));
        });
    if let Err(e) = spawned {
        tracing::warn!("ATVV bridge: cannot spawn thread: {e}");
    }
}

async fn run<F: Fn(VoiceKeyEvent)>(stop: Arc<AtomicBool>, emit: F) {
    let session = match bluer::Session::new().await {
        Ok(s) => s,
        Err(e) => {
            tracing::warn!("ATVV bridge: BlueZ session unavailable: {e}");
            return;
        }
    };
    let adapter = match session.default_adapter().await {
        Ok(a) => a,
        Err(e) => {
            tracing::warn!("ATVV bridge: no Bluetooth adapter: {e}");
            return;
        }
    };
    let mut sessions = 0u32;
    while !stop.load(Ordering::Relaxed) {
        if let Err(e) = listen_once(&adapter, &stop, &emit, &mut sessions).await {
            if !stop.load(Ordering::Relaxed) {
                tracing::debug!("ATVV bridge: {e}; retrying");
            }
        }
        tokio::time::sleep(RETRY_INTERVAL).await;
    }
}

async fn listen_once<F: Fn(VoiceKeyEvent)>(
    adapter: &bluer::Adapter,
    stop: &AtomicBool,
    emit: &F,
    sessions: &mut u32,
) -> Result<(), String> {
    let device = find_atvv_device(adapter)
        .await?
        .ok_or_else(|| "no connected ATVV remote found".to_string())?;
    let services = device
        .services()
        .await
        .map_err(|e| format!("list GATT services: {e}"))?;
    let mut tx = None;
    let mut ctl = None;
    for service in services {
        let uuid = service.uuid().await.map_err(|e| e.to_string())?;
        if uuid != ATVV_SERVICE {
            continue;
        }
        for ch in service
            .characteristics()
            .await
            .map_err(|e| format!("list ATVV characteristics: {e}"))?
        {
            match ch.uuid().await.map_err(|e| e.to_string())? {
                ATVV_CHAR_TX => tx = Some(ch),
                ATVV_CHAR_CTL => ctl = Some(ch),
                _ => {}
            }
        }
    }
    let tx = tx.ok_or("ATVV TX characteristic missing")?;
    let ctl = ctl.ok_or("ATVV CTL characteristic missing")?;

    // Announce ATVV support; without the handshake some firmware revisions
    // never emit START_SEARCH on the control channel.
    if let Err(e) = tx
        .write_ext(&GET_CAPS, &CharacteristicWriteRequest::default())
        .await
    {
        tracing::warn!("ATVV bridge: GET_CAPS handshake failed: {e}");
    }

    let events = ctl
        .notify()
        .await
        .map_err(|e| format!("subscribe ATVV control channel: {e}"))?;
    let mut events = Box::pin(events);
    // The notify stream silently survives BLE disconnects, so watch the
    // device properties to notice the link dropping and re-handshake.
    let link = device
        .events()
        .await
        .map_err(|e| format!("watch device events: {e}"))?;
    let mut link = Box::pin(link);
    *sessions += 1;
    let session_id = *sessions;
    let attached_at = Instant::now();
    tracing::info!("ATVV voice bridge attached (session #{session_id})");
    loop {
        if stop.load(Ordering::Relaxed) {
            return Ok(());
        }
        tokio::select! {
            item = events.next() => {
                match item {
                    Some(data) => {
                        if let Some(event) = parse_ctl_event(&data) {
                            emit(event);
                        }
                    }
                    None => {
                        tracing::warn!(
                            "ATVV voice bridge control channel closed: session #{session_id} lasted {:.1}s",
                            attached_at.elapsed().as_secs_f64()
                        );
                        return Err("control channel closed".to_string());
                    }
                }
            }
            link_event = link.next() => {
                match link_event {
                    Some(DeviceEvent::PropertyChanged(DeviceProperty::Connected(false))) => {
                        tracing::warn!(
                            "ATVV voice bridge disconnected: session #{session_id} lasted {:.1}s",
                            attached_at.elapsed().as_secs_f64()
                        );
                        return Err("device disconnected".to_string());
                    }
                    Some(_) => {}
                    None => return Err("device event stream closed".to_string()),
                }
            }
            () = tokio::time::sleep(STOP_POLL) => {}
        }
    }
}

async fn find_atvv_device(adapter: &bluer::Adapter) -> Result<Option<bluer::Device>, String> {
    let addresses = adapter
        .device_addresses()
        .await
        .map_err(|e| format!("list devices: {e}"))?;
    for address in addresses {
        let device = adapter.device(address).map_err(|e| e.to_string())?;
        let connected = device.is_connected().await.unwrap_or(false);
        if !connected {
            continue;
        }
        let uuids = device.uuids().await.map_err(|e| e.to_string())?;
        if uuids.is_some_and(|set| set.contains(&ATVV_SERVICE)) {
            return Ok(Some(device));
        }
    }
    Ok(None)
}
