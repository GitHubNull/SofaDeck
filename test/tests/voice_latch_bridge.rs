use std::sync::mpsc;
use std::thread;
use std::time::{Duration, Instant};

use async_channel::Receiver;
use sofadec_core::{
    ButtonId, ConfigStore, KeyBindingsDoc, SettingsDoc, VoiceMode, VoiceSlotSettings,
};
use sofadec_engine::{Engine, EngineEvent, VoiceSessionState};
use sofadec_platform::{
    InputInjector, KeyState, MouseButton, OutKey, PlatformError, VoiceCaptureEvent,
};
use sofadec_platform_linux::atvv_mic::{VoiceBridgeHandle, VoiceDeviceCommand};
use sofadec_platform_linux::voice::adpcm::ImaAdpcmDecoder;
use sofadec_platform_linux::voice::{AudioEvent, WorkerMsg, spawn_capture_worker};

#[derive(Default)]
struct NullInjector;

impl InputInjector for NullInjector {
    fn key(&mut self, _: OutKey, _: KeyState) -> Result<(), PlatformError> {
        Ok(())
    }
    fn tap_combo(&mut self, _: &[OutKey]) -> Result<(), PlatformError> {
        Ok(())
    }
    fn mouse_move(&mut self, _: i32, _: i32) -> Result<(), PlatformError> {
        Ok(())
    }
    fn mouse_button(&mut self, _: MouseButton, _: KeyState) -> Result<(), PlatformError> {
        Ok(())
    }
    fn scroll(&mut self, _: i32, _: i32) -> Result<(), PlatformError> {
        Ok(())
    }
}

fn setup_engine(
    max_duration_secs: u32,
) -> (
    tempfile::TempDir,
    Engine,
    mpsc::Sender<WorkerMsg>,
    mpsc::Receiver<VoiceCaptureEvent>,
    async_channel::Receiver<VoiceDeviceCommand>,
    Receiver<EngineEvent>,
) {
    let dir = tempfile::tempdir().unwrap();
    let store = ConfigStore::new(dir.path().join("cfg"));
    store.save_key_bindings(&KeyBindingsDoc::default()).unwrap();
    let mut settings = SettingsDoc::with_current_version();
    settings.voice_capture.max_duration_secs = max_duration_secs;
    settings.voice_slots.insert(
        ButtonId::Mic,
        VoiceSlotSettings {
            enabled: true,
            mode: VoiceMode::Record,
            latch: true,
        },
    );
    settings.normalize();
    store.save_settings(&settings).unwrap();

    let (_cmd_tx, cmd_rx) = mpsc::channel();
    let (ev_tx, ev_rx) = async_channel::bounded(64);
    let mut engine = Engine::new(store, Box::new(NullInjector), cmd_rx, ev_tx);
    let (cap_tx, cap_rx) = mpsc::channel();
    let worker = spawn_capture_worker(
        settings.voice_capture.clone(),
        dir.path().join("wav"),
        move |ev| {
            let _ = cap_tx.send(ev);
        },
    );
    let worker_tx = worker.sender();
    engine.test_attach_voice_worker(worker);
    let (bridge, bridge_rx) = VoiceBridgeHandle::channel();
    engine.test_attach_voice_bridge(bridge);
    worker_tx
        .send(WorkerMsg::Audio(AudioEvent::Caps {
            version: 0x0100,
            codecs: 0x0002,
            frame_len: 160,
            notify_len: 0,
        }))
        .unwrap();
    (dir, engine, worker_tx, cap_rx, bridge_rx, ev_rx)
}

fn send_frames(tx: &mpsc::Sender<WorkerMsg>, frames: usize, seed: u32) {
    let raw: Vec<u8> = (0..frames * 160)
        .map(|i| ((i as u32).wrapping_mul(37).wrapping_add(seed) & 0xff) as u8)
        .collect();
    let mut decoder = ImaAdpcmDecoder::default();
    let mut decoded = Vec::new();
    decoder.decode_payload(&raw, &mut decoded);
    for chunk in raw.chunks(20) {
        tx.send(WorkerMsg::Audio(AudioEvent::Packet(chunk.to_vec())))
            .unwrap();
    }
}

#[test]
fn short_tap_latch_reopens_mic_and_records_until_second_tap() {
    let (_dir, mut engine, tx, cap_rx, bridge_rx, _ev_rx) = setup_engine(10);
    let t0 = Instant::now();

    engine.test_button_edge(ButtonId::Mic, true, t0);
    assert!(
        bridge_rx.try_recv().is_err(),
        "press alone relies on remote HTT"
    );
    send_frames(&tx, 1, 1);
    assert_eq!(
        cap_rx.recv_timeout(Duration::from_secs(1)).unwrap(),
        VoiceCaptureEvent::Started
    );

    engine.test_button_edge(ButtonId::Mic, false, t0 + Duration::from_millis(100));
    assert_eq!(
        engine.test_voice_session_state(),
        VoiceSessionState::Latched {
            button: ButtonId::Mic
        }
    );
    assert_eq!(
        bridge_rx.try_recv(),
        Ok(VoiceDeviceCommand::OpenMic),
        "short-press release must reopen the remote microphone"
    );

    tx.send(WorkerMsg::Audio(AudioEvent::SessionStart)).unwrap();
    send_frames(&tx, 50, 2);
    assert!(
        cap_rx.try_recv().is_err(),
        "session must stay open across the latched software stream"
    );

    engine.test_button_edge(ButtonId::Mic, true, t0 + Duration::from_secs(2));
    assert_eq!(engine.test_voice_session_state(), VoiceSessionState::Idle);
    assert_eq!(
        bridge_rx.try_recv(),
        Ok(VoiceDeviceCommand::CloseMic),
        "second tap must close the remote microphone"
    );
    engine.test_button_edge(ButtonId::Mic, false, t0 + Duration::from_millis(2050));
    assert!(
        bridge_rx.try_recv().is_err(),
        "release of the closing tap must not reopen the microphone"
    );

    match cap_rx.recv_timeout(Duration::from_secs(2)).unwrap() {
        VoiceCaptureEvent::Saved { path, duration_ms } => {
            assert!(path.is_file());
            assert!(
                duration_ms >= 1_000,
                "latched recording must include post-release audio, got {duration_ms}ms"
            );
            engine.test_capture_event(VoiceCaptureEvent::Saved { path, duration_ms });
        }
        other => panic!("expected Saved WAV, got {other:?}"),
    }
    assert_eq!(engine.test_voice_session_state(), VoiceSessionState::Idle);
}

#[test]
fn long_press_never_reopens_and_max_duration_closes_remote_mic() {
    let (_dir, mut engine, tx, cap_rx, bridge_rx, _ev_rx) = setup_engine(1);
    let t0 = Instant::now();

    engine.test_button_edge(ButtonId::Mic, true, t0);
    send_frames(&tx, 3, 3);
    assert_eq!(
        cap_rx.recv_timeout(Duration::from_secs(1)).unwrap(),
        VoiceCaptureEvent::Started
    );
    engine.test_button_edge(ButtonId::Mic, false, t0 + Duration::from_millis(600));
    let first = bridge_rx.try_recv().unwrap();
    assert_eq!(first, VoiceDeviceCommand::CloseMic);
    assert!(
        bridge_rx.try_recv().is_err(),
        "long-press release must not send OpenMic"
    );
    while let Ok(ev) = cap_rx.recv_timeout(Duration::from_millis(300)) {
        if matches!(ev, VoiceCaptureEvent::Saved { .. }) {
            engine.test_capture_event(ev);
            break;
        }
    }

    engine.test_button_edge(ButtonId::Mic, true, t0 + Duration::from_secs(2));
    engine.test_button_edge(
        ButtonId::Mic,
        false,
        t0 + Duration::from_secs(2) + Duration::from_millis(100),
    );
    assert_eq!(bridge_rx.try_recv(), Ok(VoiceDeviceCommand::OpenMic));
    send_frames(&tx, 2, 4);
    assert_eq!(
        cap_rx.recv_timeout(Duration::from_secs(1)).unwrap(),
        VoiceCaptureEvent::Started
    );
    thread::sleep(Duration::from_millis(1_100));
    send_frames(&tx, 1, 5);

    let terminal = cap_rx.recv_timeout(Duration::from_secs(2)).unwrap();
    assert!(matches!(terminal, VoiceCaptureEvent::Saved { .. }));
    engine.test_capture_event(terminal);
    assert_eq!(
        bridge_rx.try_recv(),
        Ok(VoiceDeviceCommand::CloseMic),
        "auto-finalized latched session must close the remote mic"
    );
    assert_eq!(engine.test_voice_session_state(), VoiceSessionState::Idle);
}
