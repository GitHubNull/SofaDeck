use std::path::PathBuf;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, mpsc};
use std::thread;
use std::time::{Duration, Instant};

use sofadec_core::{AsrSettings, ButtonId, ConfigStore, SettingsDoc, VoiceMode, VoiceSlotSettings};
use sofadec_engine::{Engine, EngineEvent};
use sofadec_platform::{
    InputInjector, KeyState, MouseButton, OutKey, PlatformError, TextInjector, VoiceCaptureEvent,
};
use sofadec_platform_linux::asr::{
    AsrError, RecognizerFactory, SpeechRecognizer, spawn_asr_worker_with,
};
use sofadec_platform_linux::voice::{AudioEvent, WorkerMsg, spawn_capture_worker};

struct MockRecognizer {
    language: String,
    correction_updates: Arc<AtomicUsize>,
}

impl SpeechRecognizer for MockRecognizer {
    fn transcribe(&mut self, samples: &[i16], _sample_rate: u32) -> Result<String, AsrError> {
        if samples.iter().all(|&s| s == 0) {
            return Err(AsrError::NoSpeech);
        }
        Ok(format!("{}:{}", self.language, samples.len()))
    }

    fn set_corrections(&mut self, _corrections: &[sofadec_core::AsrCorrection]) {
        self.correction_updates.fetch_add(1, Ordering::SeqCst);
    }
}

#[derive(Default)]
struct MockFactory {
    created: Arc<AtomicUsize>,
    correction_updates: Arc<AtomicUsize>,
}

impl RecognizerFactory for MockFactory {
    fn create(&self, settings: &AsrSettings) -> Result<Box<dyn SpeechRecognizer>, AsrError> {
        self.created.fetch_add(1, Ordering::SeqCst);
        Ok(Box::new(MockRecognizer {
            language: settings.language.clone(),
            correction_updates: Arc::clone(&self.correction_updates),
        }))
    }
}

fn utterance(samples: Vec<i16>) -> sofadec_platform_linux::voice::Utterance {
    let duration_ms = samples.len() as u64 * 1000 / 16_000;
    sofadec_platform_linux::voice::Utterance {
        button: Some(ButtonId::Mic),
        samples,
        sample_rate: 16_000,
        duration_ms,
    }
}

#[test]
fn asr_worker_lazy_loads_and_recreates_on_settings_change() {
    let factory = MockFactory::default();
    let created = Arc::clone(&factory.created);
    let correction_updates = Arc::clone(&factory.correction_updates);
    let (tx, rx) = mpsc::channel();
    let mut handle = spawn_asr_worker_with(AsrSettings::default(), Box::new(factory), move |o| {
        let _ = tx.send(o);
    });

    let utt_tx = handle.utterance_sender();
    utt_tx.send(utterance(Vec::new())).unwrap();
    utt_tx.send(utterance(vec![100; 160])).unwrap();
    let first = rx.recv_timeout(Duration::from_secs(2)).unwrap();
    assert_eq!(first.result, Ok("zh:160".into()));

    utt_tx.send(utterance(vec![100; 320])).unwrap();
    let second = rx.recv_timeout(Duration::from_secs(2)).unwrap();
    assert_eq!(second.result, Ok("zh:320".into()));
    assert_eq!(
        created.load(Ordering::SeqCst),
        1,
        "recognizer must be reused"
    );

    handle.update_settings(&AsrSettings {
        corrections: vec![sofadec_core::AsrCorrection {
            from: "复制没有问题".into(),
            to: "复测没有问题".into(),
        }],
        ..AsrSettings::default()
    });
    utt_tx.send(utterance(vec![100; 240])).unwrap();
    let updated = rx.recv_timeout(Duration::from_secs(2)).unwrap();
    assert_eq!(updated.result, Ok("zh:240".into()));
    assert_eq!(
        created.load(Ordering::SeqCst),
        1,
        "correction-only change must hot-update without reloading model"
    );
    assert_eq!(correction_updates.load(Ordering::SeqCst), 1);

    handle.update_settings(&AsrSettings {
        language: "en".into(),
        ..AsrSettings::default()
    });
    utt_tx.send(utterance(vec![100; 80])).unwrap();
    let third = rx.recv_timeout(Duration::from_secs(2)).unwrap();
    assert_eq!(third.result, Ok("en:80".into()));
    assert_eq!(
        created.load(Ordering::SeqCst),
        2,
        "settings change must reload"
    );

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

#[derive(Default)]
struct RecordingTextInjector {
    typed: Arc<Mutex<Vec<String>>>,
}

impl TextInjector for RecordingTextInjector {
    fn type_text(&mut self, text: &str) -> Result<(), PlatformError> {
        self.typed.lock().unwrap().push(text.to_string());
        Ok(())
    }
}

struct FailingFactory;

impl RecognizerFactory for FailingFactory {
    fn create(&self, _: &AsrSettings) -> Result<Box<dyn SpeechRecognizer>, AsrError> {
        Err(AsrError::ModelMissing)
    }
}

fn pump_until(mut step: impl FnMut(), mut done: impl FnMut() -> bool) {
    let deadline = Instant::now() + Duration::from_secs(3);
    while !done() && Instant::now() < deadline {
        step();
        thread::sleep(Duration::from_millis(5));
    }
}

fn run_asr_session(
    engine: &mut Engine,
    worker_tx: &mpsc::Sender<WorkerMsg>,
    cap_rx: &mpsc::Receiver<VoiceCaptureEvent>,
    fill: u8,
) {
    let t0 = Instant::now();
    engine.test_button_edge(ButtonId::Mic, true, t0);
    worker_tx
        .send(WorkerMsg::BeginSession {
            button: ButtonId::Mic,
            mode: VoiceMode::Asr,
        })
        .unwrap();
    worker_tx
        .send(WorkerMsg::Audio(AudioEvent::SessionStart))
        .unwrap();
    worker_tx
        .send(WorkerMsg::Audio(AudioEvent::Packet(vec![fill; 120 * 6])))
        .unwrap();
    engine.test_button_edge(ButtonId::Mic, false, t0 + Duration::from_millis(120));
    worker_tx.send(WorkerMsg::EndOfSpeech).unwrap();
    assert_eq!(
        cap_rx.recv_timeout(Duration::from_secs(2)).unwrap(),
        VoiceCaptureEvent::Started
    );
    assert_eq!(
        cap_rx.recv_timeout(Duration::from_secs(2)).unwrap(),
        VoiceCaptureEvent::Discarded {
            reason: String::new()
        }
    );
}

#[test]
fn engine_asr_session_injects_text_and_reports_errors() {
    let dir = tempfile::tempdir().unwrap();
    let mut settings = SettingsDoc::with_current_version();
    settings.voice_capture.enabled = true;
    settings.voice_slots.insert(
        ButtonId::Mic,
        VoiceSlotSettings {
            enabled: true,
            mode: VoiceMode::Asr,
            latch: false,
        },
    );
    let store = ConfigStore::new(dir.path().join("cfg"));
    store.save_settings(&settings).unwrap();

    let (_cmd_tx, cmd_rx) = mpsc::channel();
    let (ev_tx, ev_rx) = async_channel::bounded(64);
    let mut engine = Engine::new(store, Box::new(NullInjector), cmd_rx, ev_tx);
    engine.test_update_settings(settings.clone());

    let typed = Arc::new(Mutex::new(Vec::new()));
    engine.set_text_injector(Box::new(RecordingTextInjector {
        typed: Arc::clone(&typed),
    }));
    engine.test_spawn_asr_with(Box::new(MockFactory::default()));

    let wav_dir = dir.path().join("wav");
    let (cap_tx, cap_rx) = mpsc::channel();
    let worker = spawn_capture_worker(settings.voice_capture.clone(), wav_dir.clone(), move |ev| {
        let _ = cap_tx.send(ev);
    });
    let worker_tx = worker.sender();
    engine.test_attach_voice_worker(worker);
    worker_tx
        .send(WorkerMsg::Audio(AudioEvent::Caps {
            version: 0x0100,
            codecs: 0x0001,
            frame_len: 120,
            notify_len: 0,
        }))
        .unwrap();

    run_asr_session(&mut engine, &worker_tx, &cap_rx, 0x77);
    pump_until(
        || engine.test_pump_internal(),
        || !typed.lock().unwrap().is_empty(),
    );
    let first_text = typed.lock().unwrap().first().cloned().unwrap_or_default();
    let decoded_len: usize = first_text
        .strip_prefix("zh:")
        .and_then(|n| n.parse().ok())
        .expect("ASR must receive decoded speech");
    assert!(
        decoded_len >= 1000,
        "expected ~180ms of 8kHz speech before recognizer resampling, got {decoded_len}"
    );
    assert!(!wav_dir.exists(), "ASR mode must not write WAV files");

    let updated = SettingsDoc {
        asr: AsrSettings {
            inject_text: false,
            ..settings.asr.clone()
        },
        ..settings.clone()
    };
    engine.test_update_settings(updated);
    run_asr_session(&mut engine, &worker_tx, &cap_rx, 0x77);
    pump_until(
        || engine.test_pump_internal(),
        || {
            let mut found = false;
            while let Ok(ev) = ev_rx.try_recv() {
                if matches!(ev, EngineEvent::AsrText { injected: false, ref text, .. } if text == &first_text)
                {
                    found = true;
                }
            }
            found
        },
    );
    assert_eq!(
        typed.lock().unwrap().len(),
        1,
        "inject_text=false must not type"
    );

    run_asr_session(&mut engine, &worker_tx, &cap_rx, 0x00);
    let mut saw_empty = false;
    pump_until(
        || engine.test_pump_internal(),
        || {
            while let Ok(ev) = ev_rx.try_recv() {
                if matches!(ev, EngineEvent::AsrText { ref text, injected: false, .. } if text.is_empty())
                {
                    saw_empty = true;
                }
            }
            saw_empty
        },
    );
    assert!(saw_empty, "NoSpeech must surface as empty AsrText");

    engine.test_spawn_asr_with(Box::new(FailingFactory));
    run_asr_session(&mut engine, &worker_tx, &cap_rx, 0x37);
    let mut saw_error = false;
    pump_until(
        || engine.test_pump_internal(),
        || {
            while let Ok(ev) = ev_rx.try_recv() {
                if matches!(ev, EngineEvent::Error(ref msg) if msg.contains("模型未安装")) {
                    saw_error = true;
                }
            }
            saw_error
        },
    );
    assert!(saw_error, "ModelMissing must surface as EngineEvent::Error");
}

#[test]
#[ignore = "requires downloaded SenseVoice model and SOFADEC_TEST_WAV"]
fn real_sense_voice_decodes_wav() {
    let wav = PathBuf::from(std::env::var("SOFADEC_TEST_WAV").expect("SOFADEC_TEST_WAV"));
    let mut reader = hound::WavReader::open(&wav).unwrap();
    let rate = reader.spec().sample_rate;
    let samples: Vec<i16> = reader.samples::<i16>().map(Result::unwrap).collect();
    let settings = AsrSettings::default();
    let mut recognizer = sofadec_platform_linux::asr::recognizer::create_sense_voice(&settings)
        .expect("model must be installed");
    let text = recognizer.transcribe(&samples, rate).unwrap();
    assert!(!text.is_empty());

    if let Ok(spec) = std::env::var("SOFADEC_TEST_CORRECTION") {
        let (from, to) = spec.split_once("=>").expect("from=>to");
        recognizer.set_corrections(&[sofadec_core::AsrCorrection {
            from: from.trim().into(),
            to: to.trim().into(),
        }]);
        let corrected = recognizer.transcribe(&samples, rate).unwrap();
        assert!(
            corrected.contains(to.trim()),
            "expected {corrected:?} to contain {to:?}"
        );
    }
}
