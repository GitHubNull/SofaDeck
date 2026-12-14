//! ATVV (Android TV Voice over BLE) bridge.
//!
//! The Chromecast Voice Remote gates its voice button behind the vendor GATT
//! service `ab5e0001` instead of the HID report map: pressing it sends
//! `START_SEARCH (0x08)` on the control characteristic and releasing sends
//! `AUDIO_STOP (0x00)`. This module negotiates ATVV v1.0 (headerless continuous
//! ADPCM) with a v0.4 fallback (self-contained 6-byte header frames), and
//! forwards key transitions to the engine plus raw audio packets, capabilities,
//! and sync markers to the voice capture worker. Host mic commands
//! (`MIC_OPEN`/`MIC_CLOSE`/keepalive) are coordinated by [`AtvvMicController`].

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use bluer::gatt::WriteOp;
use bluer::gatt::remote::CharacteristicWriteRequest;
use bluer::{DeviceEvent, DeviceProperty, Uuid};
use futures_util::StreamExt;

use crate::atvv_mic::{AtvvMicController, VoiceBridgeHandle, VoiceDeviceCommand};
use crate::voice::AudioEvent;
use crate::voice::adpcm::{MAX_FRAME_LEN, MIN_FRAME_LEN};

const ATVV_SERVICE: Uuid = Uuid::from_u128(0xab5e0001_5a21_4f05_bc7d_af01f617b664);
const ATVV_CHAR_TX: Uuid = Uuid::from_u128(0xab5e0002_5a21_4f05_bc7d_af01f617b664);
const ATVV_CHAR_RX: Uuid = Uuid::from_u128(0xab5e0003_5a21_4f05_bc7d_af01f617b664);
const ATVV_CHAR_CTL: Uuid = Uuid::from_u128(0xab5e0004_5a21_4f05_bc7d_af01f617b664);

/// GET_CAPS: advertise ATVV v1.0, ADPCM 8/16 kHz, OnRequest | PTT | HTT.
/// Remotes that only speak v0.x answer with their own v0.x CAPS_RESP.
const GET_CAPS: [u8; 6] = [0x0a, 0x01, 0x00, 0x00, 0x03, 0x03];
const AUDIO_STOP: [u8; 1] = [0x00];

const RETRY_INTERVAL: Duration = Duration::from_secs(2);
const STOP_POLL: Duration = Duration::from_millis(500);

fn write_command() -> CharacteristicWriteRequest {
    CharacteristicWriteRequest {
        op_type: WriteOp::Command,
        ..Default::default()
    }
}

pub use crate::atvv_mic::{
    mic_close_command, mic_keepalive_command, mic_open_command, parse_audio_start,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum VoiceKeyEvent {
    Pressed,
    Released,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AtvvCaps {
    pub version: u16,
    pub codecs: u16,
    pub frame_len: u16,
    pub notify_len: u16,
}

impl AtvvCaps {
    pub fn is_v10(&self) -> bool {
        self.version >= 0x0100
    }

    /// Codec identifier used in v0.4 `MIC_OPEN` (`0x02` = 16 kHz, `0x01` = 8 kHz).
    pub fn codec_id(&self) -> u8 {
        if self.codecs & 0x0002 != 0 {
            0x02
        } else {
            0x01
        }
    }
}

/// Maps a control-channel notification to a key event.
/// `0x08` = START_SEARCH (button down); `0x00` = AUDIO_STOP (button up), with
/// an optional reason byte in v1.0 (`[0x00, 0x02]` = HTT button release).
pub fn parse_ctl_event(data: &[u8]) -> Option<VoiceKeyEvent> {
    match data {
        [0x08] => Some(VoiceKeyEvent::Pressed),
        [0x00] | [0x00, 0x00 | 0x02] => Some(VoiceKeyEvent::Released),
        _ => None,
    }
}

/// Parses `AUDIO_SYNC` (`[0x0a, codec, seq(2, BE), predictor(2, BE), step_index]`).
/// Returns `(seq, predictor, step_index)`.
pub fn parse_audio_sync(data: &[u8]) -> Option<(u16, i16, u8)> {
    if data.len() < 7 || data[0] != 0x0a || data[6] > 88 {
        return None;
    }
    Some((
        u16::from_be_bytes([data[2], data[3]]),
        i16::from_be_bytes([data[4], data[5]]),
        data[6],
    ))
}

/// Parses `GET_CAPS_RESP` for both wire layouts:
/// - v0.x: `[0x0b, ver(2), codecs(2, BE), frame_len(2, BE), notify_len(2, BE)]`
/// - v1.0: `[0x0b, ver(2), codecs(1), interaction(1), frame_len(2, BE), ...]` (trailing bytes ignored)
pub fn parse_caps_resp(data: &[u8]) -> Option<AtvvCaps> {
    if data.len() < 7 || data[0] != 0x0b {
        return None;
    }
    let version = u16::from_be_bytes([data[1], data[2]]);
    let frame_len = u16::from_be_bytes([data[5], data[6]]);
    if version >= 0x0100 {
        if !(MIN_FRAME_LEN..=MAX_FRAME_LEN).contains(&usize::from(frame_len)) {
            return None;
        }
        return Some(AtvvCaps {
            version,
            codecs: u16::from(data[3]),
            frame_len,
            notify_len: 0,
        });
    }
    if data.len() < 9 || !(MIN_FRAME_LEN..=MAX_FRAME_LEN).contains(&usize::from(frame_len)) {
        return None;
    }
    Some(AtvvCaps {
        version,
        codecs: u16::from_be_bytes([data[3], data[4]]),
        frame_len,
        notify_len: u16::from_be_bytes([data[7], data[8]]),
    })
}

pub type AudioSink = Arc<dyn Fn(AudioEvent) + Send + Sync>;

/// Notification stream preferring BlueZ `AcquireNotify` (dedicated socket, no
/// D-Bus `PropertiesChanged` coalescing under high-rate audio traffic).
enum CharStream {
    Io(bluer::gatt::CharacteristicReader),
    Notify(std::pin::Pin<Box<dyn futures_util::Stream<Item = Vec<u8>> + Send>>),
}

impl CharStream {
    async fn subscribe(
        ch: &bluer::gatt::remote::Characteristic,
        label: &str,
    ) -> Result<Self, String> {
        match ch.notify_io().await {
            Ok(reader) => {
                tracing::debug!(
                    characteristic = label,
                    mtu = reader.mtu(),
                    "ATVV subscribed via AcquireNotify"
                );
                Ok(Self::Io(reader))
            }
            Err(err) => {
                tracing::debug!(
                    characteristic = label,
                    error = %err,
                    "ATVV AcquireNotify unavailable, falling back to StartNotify"
                );
                let stream = ch
                    .notify()
                    .await
                    .map_err(|e| format!("subscribe ATVV {label} channel: {e}"))?;
                Ok(Self::Notify(Box::pin(stream)))
            }
        }
    }

    async fn next(&mut self) -> Option<Vec<u8>> {
        match self {
            Self::Io(reader) => match reader.recv().await {
                Ok(data) if !data.is_empty() => Some(data),
                // BlueZ closes the AcquireNotify socket on disconnect so the MTU
                // is renegotiated on re-attach; bluer yields `Ok(vec![])` at EOF.
                Ok(_) => {
                    tracing::debug!("ATVV AcquireNotify socket reached EOF");
                    None
                }
                Err(err) => {
                    tracing::debug!(error = %err, "ATVV AcquireNotify read failed");
                    None
                }
            },
            Self::Notify(stream) => stream.next().await.filter(|data| !data.is_empty()),
        }
    }
}

pub fn spawn_voice_bridge<F>(
    stop: Arc<AtomicBool>,
    emit: F,
    audio: Option<AudioSink>,
) -> VoiceBridgeHandle
where
    F: Fn(VoiceKeyEvent) + Send + 'static,
{
    let (handle, cmd_rx) = VoiceBridgeHandle::channel();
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
            rt.block_on(run(stop, emit, audio, cmd_rx));
        });
    if let Err(e) = spawned {
        tracing::warn!("ATVV bridge: cannot spawn thread: {e}");
    }
    handle
}

async fn run<F: Fn(VoiceKeyEvent)>(
    stop: Arc<AtomicBool>,
    emit: F,
    audio: Option<AudioSink>,
    cmd_rx: async_channel::Receiver<VoiceDeviceCommand>,
) {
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
    let mut caps: Option<AtvvCaps> = None;
    while !stop.load(Ordering::Relaxed) {
        if let Err(e) = listen_once(
            &adapter,
            &stop,
            &emit,
            audio.as_ref(),
            &cmd_rx,
            &mut sessions,
            &mut caps,
        )
        .await
        {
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
    audio: Option<&AudioSink>,
    cmd_rx: &async_channel::Receiver<VoiceDeviceCommand>,
    sessions: &mut u32,
    caps: &mut Option<AtvvCaps>,
) -> Result<(), String> {
    let device = find_atvv_device(adapter)
        .await?
        .ok_or_else(|| "no connected ATVV remote found".to_string())?;
    let services = device
        .services()
        .await
        .map_err(|e| format!("list GATT services: {e}"))?;
    let mut tx = None;
    let mut rx = None;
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
                ATVV_CHAR_RX => rx = Some(ch),
                ATVV_CHAR_CTL => ctl = Some(ch),
                _ => {}
            }
        }
    }
    let tx = tx.ok_or("ATVV TX characteristic missing")?;
    let ctl = ctl.ok_or("ATVV CTL characteristic missing")?;

    // Subscribe before GET_CAPS: the remote answers GET_CAPS immediately, and
    // the voice worker needs GET_CAPS_RESP to learn the negotiated codec/frame.
    let mut events = CharStream::subscribe(&ctl, "control").await?;
    let mut audio_events = match audio {
        Some(_) => match rx {
            Some(ch) => match CharStream::subscribe(&ch, "audio").await {
                Ok(stream) => Some(stream),
                Err(e) => {
                    tracing::warn!("ATVV bridge: subscribe RX audio channel failed: {e}");
                    None
                }
            },
            None => {
                tracing::warn!("ATVV bridge: RX audio characteristic missing");
                None
            }
        },
        None => None,
    };

    // Announce ATVV support; without the handshake some firmware revisions
    // never emit START_SEARCH on the control channel.
    if let Err(e) = tx.write_ext(&GET_CAPS, &write_command()).await {
        tracing::warn!("ATVV bridge: GET_CAPS handshake failed: {e}");
    }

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
    let mut rx_packets = 0u32;
    let mut mic_ctl = AtvvMicController::default();
    if let Some(cached) = *caps {
        mic_ctl.set_caps(cached);
    }
    let mut last_audio_at = Instant::now();
    tracing::info!("ATVV voice bridge attached (session #{session_id})");
    loop {
        if stop.load(Ordering::Relaxed) {
            return Ok(());
        }
        tokio::select! {
            item = events.next() => {
                match item {
                    Some(data) => {
                        let now = Instant::now();
                        if let Some(parsed) = parse_caps_resp(&data) {
                            tracing::info!(
                                version = format_args!("{:#06x}", parsed.version),
                                codecs = parsed.codecs,
                                frame_len = parsed.frame_len,
                                "ATVV capabilities negotiated"
                            );
                            *caps = Some(parsed);
                            mic_ctl.set_caps(parsed);
                            if let Some(sink) = audio {
                                sink(AudioEvent::Caps {
                                    version: parsed.version,
                                    codecs: parsed.codecs,
                                    frame_len: parsed.frame_len,
                                    notify_len: parsed.notify_len,
                                });
                            }
                        } else if let Some(event) = parse_ctl_event(&data) {
                            if let Some(v04) = caps.filter(|c| !c.is_v10()) {
                                let cmd: &[u8] = match event {
                                    VoiceKeyEvent::Pressed => &mic_open_command(&v04),
                                    VoiceKeyEvent::Released => &AUDIO_STOP,
                                };
                                if let Err(e) = tx.write_ext(cmd, &write_command()).await {
                                    tracing::warn!("ATVV bridge: v0.4 mic handshake write failed: {e}");
                                }
                            }
                            if let Some(cmd) = mic_ctl.on_control(&data, now) {
                                let _ = tx.write_ext(&cmd, &write_command()).await;
                            }
                            emit(event);
                        } else if parse_audio_start(&data).is_some() {
                            tracing::debug!(?data, "ATVV AUDIO_START");
                            if let Some(cmd) = mic_ctl.on_control(&data, now) {
                                let _ = tx.write_ext(&cmd, &write_command()).await;
                            }
                            if let Some(sink) = audio {
                                sink(AudioEvent::SessionStart);
                            }
                        } else if let Some((seq, predictor, step_index)) = parse_audio_sync(&data) {
                            tracing::debug!(seq, predictor, step_index, "ATVV AUDIO_SYNC");
                            if let Some(sink) = audio {
                                sink(AudioEvent::Sync { seq, predictor, step_index });
                            }
                        } else {
                            tracing::debug!(?data, "ATVV unhandled control packet");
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
            packet = async {
                match &mut audio_events {
                    Some(stream) => stream.next().await,
                    None => std::future::pending::<Option<Vec<u8>>>().await,
                }
            } => {
                match packet {
                    Some(data) => {
                        rx_packets += 1;
                        last_audio_at = Instant::now();
                        if rx_packets <= 4 {
                            tracing::debug!(
                                len = data.len(),
                                head = ?data.iter().take(8).collect::<Vec<_>>(),
                                "ATVV RX packet"
                            );
                        }
                        if let Some(sink) = audio {
                            sink(AudioEvent::Packet(data));
                        }
                    }
                    None => {
                        tracing::warn!(
                            "ATVV voice bridge audio channel closed: session #{session_id} lasted {:.1}s",
                            attached_at.elapsed().as_secs_f64()
                        );
                        return Err("audio channel closed".to_string());
                    }
                }
            }
            cmd = cmd_rx.recv() => {
                if let Ok(cmd) = cmd
                    && let Some(bytes) = mic_ctl.on_command(cmd, Instant::now())
                    && let Err(e) = tx.write_ext(&bytes, &write_command()).await
                {
                    tracing::debug!("ATVV bridge: mic command write failed: {e}");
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
            () = tokio::time::sleep(STOP_POLL) => {
                if let Some(bytes) = mic_ctl.tick(Instant::now(), last_audio_at)
                    && let Err(e) = tx.write_ext(&bytes, &write_command()).await
                {
                    tracing::debug!("ATVV bridge: keepalive write failed: {e}");
                }
            }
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
