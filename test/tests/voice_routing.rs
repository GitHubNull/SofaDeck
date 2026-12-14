use std::path::PathBuf;
use std::sync::mpsc;
use std::thread;
use std::time::{Duration, Instant};

use async_channel::Receiver;
use sofadec_core::{
    Action, ButtonId, ButtonTrigger, ConfigStore, KeyBindingsDoc, SettingsDoc,
    VoiceCaptureSettings, VoiceMode, VoiceSlotSettings,
};
use sofadec_engine::{Engine, EngineEvent, VoiceSessionState, build_routing};
use sofadec_platform::{
    InputInjector, KeyState, MouseButton, OutKey, PlatformError, VoiceCapture, VoiceCaptureEvent,
};
use sofadec_platform_linux::voice::adpcm::ImaAdpcmDecoder;
use sofadec_platform_linux::voice::dsp::postprocess;
use sofadec_platform_linux::voice::routing::{FinishedRoute, PcmChunk, Utterance, VoiceRouting};
use sofadec_platform_linux::voice::{AudioEvent, CaptureHandle, WorkerMsg, spawn_capture_worker};

fn v10_payload(len: usize, seed: u32) -> Vec<u8> {
    (0..len)
        .map(|i| ((i as u32).wrapping_mul(37).wrapping_add(seed) & 0xff) as u8)
        .collect()
}

fn recv_event(rx: &mpsc::Receiver<VoiceCaptureEvent>, timeout: Duration) -> VoiceCaptureEvent {
    rx.recv_timeout(timeout)
        .expect("expected a VoiceCaptureEvent before timeout")
}

fn spawn_v10_worker(
    out_dir: PathBuf,
    max_duration_secs: u32,
) -> (CaptureHandle, mpsc::Receiver<VoiceCaptureEvent>) {
    let cfg = VoiceCaptureSettings {
        enabled: true,
        output_dir: Some(out_dir),
        max_duration_secs,
    };
    let (event_tx, event_rx) = mpsc::channel();
    let handle = spawn_capture_worker(cfg, PathBuf::new(), move |event| {
        let _ = event_tx.send(event);
    });
    handle
        .sender()
        .send(WorkerMsg::Audio(AudioEvent::Caps {
            version: 0x0100,
            codecs: 0x0002,
            frame_len: 240,
            notify_len: 0,
        }))
        .unwrap();
    (handle, event_rx)
}

fn send_v10_frames(
    tx: &mpsc::Sender<WorkerMsg>,
    frames: usize,
    frame_len: usize,
    seed: u32,
) -> Vec<i16> {
    let raw = v10_payload(frames * frame_len, seed);
    let mut decoder = ImaAdpcmDecoder::default();
    let mut decoded = Vec::new();
    decoder.decode_payload(&raw, &mut decoded);
    for chunk in raw.chunks(20) {
        tx.send(WorkerMsg::Audio(AudioEvent::Packet(chunk.to_vec())))
            .unwrap();
    }
    decoded
}

#[test]
fn fanout_chunk_is_non_blocking_and_drops_on_backpressure_or_close() {
    let empty = VoiceRouting::new();
    assert!(!empty.has_vmic());
    assert!(!empty.has_asr());
    empty.fanout_chunk(&[1, 2, 3], 16_000);

    let (tx, rx) = mpsc::sync_channel::<PcmChunk>(1);
    let routing = VoiceRouting::new().with_vmic(tx);
    assert!(routing.has_vmic());

    routing.fanout_chunk(&[], 16_000);
    assert!(rx.try_recv().is_err(), "empty chunks are not fanned out");

    routing.fanout_chunk(&[10, -20, 30], 16_000);
    routing.fanout_chunk(&[99, 99], 16_000);
    assert_eq!(
        rx.try_recv().unwrap(),
        PcmChunk {
            samples: vec![10, -20, 30],
            sample_rate: 16_000,
        }
    );
    assert!(
        rx.try_recv().is_err(),
        "full bounded channel drops newest chunk"
    );

    drop(rx);
    routing.fanout_chunk(&[1, 2, 3], 16_000);
}

#[test]
fn route_finished_delivers_asr_utterance_or_falls_back_to_wav() {
    let samples = vec![0i16; 8_000];
    let (tx, rx) = mpsc::channel::<Utterance>();
    let routing = VoiceRouting::new().with_asr(tx);

    assert_eq!(
        routing.route_finished(Some(ButtonId::Mic), VoiceMode::Record, &samples, 16_000),
        FinishedRoute::WavFallback
    );
    assert_eq!(
        routing.route_finished(Some(ButtonId::Mic), VoiceMode::Vmic, &samples, 16_000),
        FinishedRoute::WavFallback
    );
    assert!(rx.try_recv().is_err());

    assert_eq!(
        routing.route_finished(Some(ButtonId::Mic), VoiceMode::Asr, &samples, 16_000),
        FinishedRoute::AsrDelivered
    );
    let utterance = rx.try_recv().unwrap();
    assert_eq!(utterance.button, Some(ButtonId::Mic));
    assert_eq!(utterance.sample_rate, 16_000);
    assert_eq!(utterance.duration_ms, 500);
    assert_eq!(utterance.samples, samples);

    drop(rx);
    assert_eq!(
        routing.route_finished(Some(ButtonId::Mic), VoiceMode::Asr, &samples, 16_000),
        FinishedRoute::WavFallback,
        "closed ASR receiver falls back to WAV"
    );
    assert_eq!(
        VoiceRouting::new().route_finished(Some(ButtonId::Mic), VoiceMode::Asr, &samples, 16_000),
        FinishedRoute::WavFallback,
        "missing ASR sink falls back to WAV"
    );
}

#[test]
fn build_routing_attaches_sinks_only_for_enabled_matching_slots() {
    let (vmic_tx, _vmic_rx) = mpsc::sync_channel::<PcmChunk>(4);
    let (asr_tx, _asr_rx) = mpsc::channel::<Utterance>();

    let none = SettingsDoc::with_current_version();
    let routing = build_routing(&none, Some(vmic_tx.clone()), Some(asr_tx.clone()));
    assert!(!routing.has_vmic() && !routing.has_asr());

    let mut record_only = none.clone();
    record_only.voice_slots.insert(
        ButtonId::Mic,
        VoiceSlotSettings {
            enabled: true,
            mode: VoiceMode::Record,
            latch: true,
        },
    );
    let routing = build_routing(&record_only, Some(vmic_tx.clone()), Some(asr_tx.clone()));
    assert!(!routing.has_vmic() && !routing.has_asr());

    let mut disabled_asr = record_only.clone();
    disabled_asr.voice_slots.insert(
        ButtonId::Back,
        VoiceSlotSettings {
            enabled: false,
            mode: VoiceMode::Asr,
            latch: false,
        },
    );
    let routing = build_routing(&disabled_asr, Some(vmic_tx.clone()), Some(asr_tx.clone()));
    assert!(!routing.has_vmic() && !routing.has_asr());

    disabled_asr
        .voice_slots
        .get_mut(&ButtonId::Back)
        .unwrap()
        .enabled = true;
    let routing = build_routing(&disabled_asr, Some(vmic_tx.clone()), Some(asr_tx.clone()));
    assert!(routing.has_asr() && !routing.has_vmic());

    let mut vmic = none;
    vmic.voice_slots.insert(
        ButtonId::PlayPause,
        VoiceSlotSettings {
            enabled: true,
            mode: VoiceMode::Vmic,
            latch: false,
        },
    );
    let routing = build_routing(&vmic, Some(vmic_tx), Some(asr_tx));
    assert!(routing.has_vmic() && !routing.has_asr());
}

#[test]
fn worker_fans_out_identical_stream_to_vmic_and_asr_without_wav() {
    let dir = tempfile::tempdir().unwrap();
    let (handle, event_rx) = spawn_v10_worker(dir.path().to_path_buf(), 5);

    let (vmic_tx, vmic_rx) = mpsc::sync_channel::<PcmChunk>(64);
    let (asr_tx, asr_rx) = mpsc::channel::<Utterance>();
    handle.update_routing(VoiceRouting::new().with_vmic(vmic_tx).with_asr(asr_tx));

    let tx = handle.sender();
    tx.send(WorkerMsg::Audio(AudioEvent::SessionStart)).unwrap();
    tx.send(WorkerMsg::BeginSession {
        button: ButtonId::Mic,
        mode: VoiceMode::Asr,
    })
    .unwrap();

    let mut expected = send_v10_frames(&tx, 6, 240, 11);
    postprocess(&mut expected, 16_000);
    tx.send(WorkerMsg::EndOfSpeech).unwrap();

    assert_eq!(
        recv_event(&event_rx, Duration::from_secs(2)),
        VoiceCaptureEvent::Started
    );
    assert_eq!(
        recv_event(&event_rx, Duration::from_secs(2)),
        VoiceCaptureEvent::Discarded {
            reason: String::new(),
        }
    );

    let mut fanned_out = Vec::new();
    while let Ok(chunk) = vmic_rx.try_recv() {
        assert_eq!(chunk.sample_rate, 16_000);
        fanned_out.extend_from_slice(&chunk.samples);
    }
    assert_eq!(fanned_out.len(), expected.len());

    let utterance = asr_rx.recv_timeout(Duration::from_secs(1)).unwrap();
    assert_eq!(utterance.button, Some(ButtonId::Mic));
    assert_eq!(utterance.sample_rate, 16_000);
    assert_eq!(utterance.samples, expected);
    assert!(dir.path().read_dir().unwrap().next().is_none());
    handle.shutdown();
}

#[test]
fn worker_asr_mode_without_sink_falls_back_to_wav() {
    let dir = tempfile::tempdir().unwrap();
    let (handle, event_rx) = spawn_v10_worker(dir.path().to_path_buf(), 5);
    let tx = handle.sender();
    tx.send(WorkerMsg::BeginSession {
        button: ButtonId::Back,
        mode: VoiceMode::Asr,
    })
    .unwrap();
    send_v10_frames(&tx, 3, 240, 7);
    tx.send(WorkerMsg::EndOfSpeech).unwrap();

    assert_eq!(
        recv_event(&event_rx, Duration::from_secs(2)),
        VoiceCaptureEvent::Started
    );
    match recv_event(&event_rx, Duration::from_secs(2)) {
        VoiceCaptureEvent::Saved { path, .. } => assert!(path.is_file()),
        other => panic!("expected WAV fallback Saved, got {other:?}"),
    }
    handle.shutdown();
}

#[test]
fn worker_empty_or_short_session_never_delivers_utterance() {
    let dir = tempfile::tempdir().unwrap();
    let (handle, event_rx) = spawn_v10_worker(dir.path().to_path_buf(), 5);
    let (asr_tx, asr_rx) = mpsc::channel::<Utterance>();
    handle.update_routing(VoiceRouting::new().with_asr(asr_tx));
    let tx = handle.sender();

    tx.send(WorkerMsg::BeginSession {
        button: ButtonId::Mic,
        mode: VoiceMode::Asr,
    })
    .unwrap();
    tx.send(WorkerMsg::EndOfSpeech).unwrap();
    assert!(
        event_rx.recv_timeout(Duration::from_millis(300)).is_err(),
        "empty tap with no RX packets emits no events"
    );
    assert!(asr_rx.try_recv().is_err());

    tx.send(WorkerMsg::BeginSession {
        button: ButtonId::Mic,
        mode: VoiceMode::Asr,
    })
    .unwrap();
    tx.send(WorkerMsg::Audio(AudioEvent::Packet(vec![0u8; 60])))
        .unwrap();
    tx.send(WorkerMsg::EndOfSpeech).unwrap();
    assert_eq!(
        recv_event(&event_rx, Duration::from_secs(1)),
        VoiceCaptureEvent::Started
    );
    assert_eq!(
        recv_event(&event_rx, Duration::from_secs(1)),
        VoiceCaptureEvent::Discarded {
            reason: String::new(),
        }
    );
    assert!(
        asr_rx.try_recv().is_err(),
        "short session delivers no ASR utterance"
    );
    assert!(dir.path().read_dir().unwrap().next().is_none());
    handle.shutdown();
}

#[test]
fn worker_max_duration_truncates_and_delivers_utterance() {
    let dir = tempfile::tempdir().unwrap();
    let (handle, event_rx) = spawn_v10_worker(dir.path().to_path_buf(), 1);
    let (asr_tx, asr_rx) = mpsc::channel::<Utterance>();
    handle.update_routing(VoiceRouting::new().with_asr(asr_tx));
    let tx = handle.sender();
    tx.send(WorkerMsg::BeginSession {
        button: ButtonId::Mic,
        mode: VoiceMode::Asr,
    })
    .unwrap();

    send_v10_frames(&tx, 1, 240, 3);
    assert_eq!(
        recv_event(&event_rx, Duration::from_secs(1)),
        VoiceCaptureEvent::Started
    );
    let mut sent_frames = 1u64;
    let mut truncated_early = false;
    for i in 0..20u32 {
        thread::sleep(Duration::from_millis(100));
        send_v10_frames(&tx, 1, 240, i + 10);
        sent_frames += 1;
        if let Ok(ev) = event_rx.recv_timeout(Duration::from_millis(10)) {
            assert_eq!(
                ev,
                VoiceCaptureEvent::Discarded {
                    reason: String::new(),
                }
            );
            truncated_early = true;
            break;
        }
    }
    assert!(
        truncated_early,
        "1s wall-clock cap must stop capture before 2s"
    );
    let utterance = asr_rx.recv_timeout(Duration::from_secs(2)).unwrap();
    assert!(sent_frames >= 10);
    assert!((280..=330).contains(&utterance.duration_ms));
    assert!(dir.path().read_dir().unwrap().next().is_none());
    handle.shutdown();
}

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

fn drain_engine_events(rx: &Receiver<EngineEvent>) -> Vec<EngineEvent> {
    std::iter::from_fn(|| rx.try_recv().ok()).collect()
}

#[test]
fn engine_latched_asr_session_survives_packets_and_cycle_mode_persists() {
    let dir = tempfile::tempdir().unwrap();
    let store = ConfigStore::new(dir.path().join("cfg"));
    let mut bindings = KeyBindingsDoc::default();
    bindings.bindings.set(
        ButtonId::PlayPause,
        ButtonTrigger::SingleClick,
        Some(Action::VoiceModeCycle),
    );
    store.save_key_bindings(&bindings).unwrap();

    let mut settings = SettingsDoc::with_current_version();
    settings.voice_capture.output_dir = Some(dir.path().join("wav"));
    settings.voice_slots.insert(
        ButtonId::Mic,
        VoiceSlotSettings {
            enabled: true,
            mode: VoiceMode::Asr,
            latch: true,
        },
    );
    settings.normalize();
    store.save_settings(&settings).unwrap();

    let (_cmd_tx, cmd_rx) = mpsc::channel();
    let (ev_tx, ev_rx) = async_channel::bounded(64);
    let mut engine = Engine::new(store.clone(), Box::new(NullInjector), cmd_rx, ev_tx);
    let (asr_tx, asr_rx) = mpsc::channel::<Utterance>();
    engine.set_voice_sinks(None, Some(asr_tx));

    let (cap_tx, cap_rx) = mpsc::channel();
    let worker = spawn_capture_worker(
        settings.voice_capture.clone(),
        dir.path().join("fallback"),
        move |event| {
            let _ = cap_tx.send(event);
        },
    );
    let worker_tx = worker.sender();
    engine.test_attach_voice_worker(worker);
    worker_tx
        .send(WorkerMsg::Audio(AudioEvent::Caps {
            version: 0x0100,
            codecs: 0x0002,
            frame_len: 240,
            notify_len: 0,
        }))
        .unwrap();

    let t0 = Instant::now();
    engine.test_button_edge(ButtonId::Mic, true, t0);
    engine.test_button_edge(ButtonId::Mic, false, t0 + Duration::from_millis(100));
    assert_eq!(
        engine.test_voice_session_state(),
        VoiceSessionState::Latched {
            button: ButtonId::Mic
        }
    );

    send_v10_frames(&worker_tx, 4, 240, 21);
    assert_eq!(
        recv_event(&cap_rx, Duration::from_secs(1)),
        VoiceCaptureEvent::Started
    );
    engine.test_capture_event(VoiceCaptureEvent::Started);
    assert!(
        asr_rx.try_recv().is_err(),
        "latched session keeps recording across short-press release"
    );

    let events = drain_engine_events(&ev_rx);
    assert!(events.iter().any(|ev| matches!(
        ev,
        EngineEvent::VoiceSessionState(VoiceSessionState::Latched {
            button: ButtonId::Mic
        })
    )));

    engine.test_button_edge(ButtonId::PlayPause, true, t0 + Duration::from_secs(1));
    assert_eq!(engine.test_voice_session_state(), VoiceSessionState::Idle);
    let events = drain_engine_events(&ev_rx);
    assert!(
        events
            .iter()
            .any(|ev| matches!(ev, EngineEvent::VoiceSessionState(VoiceSessionState::Idle)))
    );
    assert!(events.iter().any(|ev| matches!(
        ev,
        EngineEvent::VoiceModeChanged {
            button: ButtonId::Mic,
            mode: VoiceMode::Vmic,
        }
    )));

    let persisted = store.load_settings().unwrap();
    assert_eq!(persisted.voice_slots[&ButtonId::Mic].mode, VoiceMode::Vmic);
    assert!(persisted.voice_capture.enabled);

    let utterance = asr_rx.recv_timeout(Duration::from_secs(2)).unwrap();
    assert_eq!(utterance.button, Some(ButtonId::Mic));
    assert_eq!(
        recv_event(&cap_rx, Duration::from_secs(1)),
        VoiceCaptureEvent::Discarded {
            reason: String::new(),
        }
    );
    engine.test_capture_event(VoiceCaptureEvent::Discarded {
        reason: String::new(),
    });
    assert_eq!(engine.test_voice_session_state(), VoiceSessionState::Idle);
    assert!(!dir.path().join("wav").exists());
}
