use std::fs;
use std::io::Read;
use std::os::unix::fs::FileTypeExt;
use std::path::Path;
use std::sync::{Arc, Mutex, mpsc};
use std::thread;
use std::time::{Duration, Instant};

use sofadec_core::{ButtonId, ConfigStore, SettingsDoc, VoiceMode, VoiceSlotSettings};
use sofadec_engine::Engine;
use sofadec_platform::{InputInjector, KeyState, MouseButton, OutKey, PlatformError};
use sofadec_platform_linux::vmic::{
    PactlRunner, VirtualMic, pipe_source_args, run_command_with_timeout, sanitize_source_name,
    set_source_mute_args, set_source_volume_args, unload_module_args,
};
use sofadec_platform_linux::voice::adpcm::ImaAdpcmDecoder;
use sofadec_platform_linux::voice::resample::{LinearResampler, resample_to_16k};
use sofadec_platform_linux::voice::routing::{FinishedRoute, VoiceRouting};
use sofadec_platform_linux::voice::{AudioEvent, WorkerMsg, spawn_capture_worker};

#[derive(Debug, Default, Clone)]
struct MockPactl {
    calls: Arc<Mutex<Vec<Vec<String>>>>,
    fail_load: bool,
}

impl PactlRunner for MockPactl {
    fn load_pipe_source(&mut self, args: &[String]) -> Result<u32, PlatformError> {
        self.calls.lock().unwrap().push(args.to_vec());
        if self.fail_load {
            return Err(PlatformError::Other("mock pactl failure".into()));
        }
        Ok(536_870_915)
    }

    fn set_source_mute(&mut self, source_name: &str, muted: bool) -> Result<(), PlatformError> {
        self.calls
            .lock()
            .unwrap()
            .push(set_source_mute_args(source_name, muted));
        Ok(())
    }

    fn set_source_volume(&mut self, source_name: &str, percent: u8) -> Result<(), PlatformError> {
        self.calls
            .lock()
            .unwrap()
            .push(set_source_volume_args(source_name, percent));
        Ok(())
    }

    fn unload_module(&mut self, module_id: u32) -> Result<(), PlatformError> {
        self.calls
            .lock()
            .unwrap()
            .push(unload_module_args(module_id));
        Ok(())
    }
}

#[test]
fn sanitize_source_name_and_pactl_args() {
    assert_eq!(sanitize_source_name("sofadec_mic"), "sofadec_mic");
    assert_eq!(sanitize_source_name("my mic; rm -rf /"), "mymicrmrf");
    assert_eq!(sanitize_source_name("!!!"), "sofadec_mic");
    assert_eq!(sanitize_source_name(""), "sofadec_mic");
    assert_eq!(sanitize_source_name(&"a".repeat(80)).len(), 32);

    let args = pipe_source_args("test_mic", Path::new("/run/user/1000/sofadec/mic.fifo"));
    assert_eq!(
        args,
        vec![
            "load-module",
            "module-pipe-source",
            "source_name=test_mic",
            "file=/run/user/1000/sofadec/mic.fifo",
            "format=s16le",
            "channels=1",
            "rate=16000",
            "source_properties=\"device.description=\\\"SofaDeck Microphone\\\" device.class=microphone media.name=test_mic node.driver=false priority.driver=0\"",
        ]
    );
    assert_eq!(
        set_source_mute_args("test_mic", false),
        vec!["set-source-mute", "test_mic", "0"]
    );
    assert_eq!(
        set_source_volume_args("test_mic", 100),
        vec!["set-source-volume", "test_mic", "100%"]
    );
    assert_eq!(
        unload_module_args(536_870_915),
        vec!["unload-module", "536870915"]
    );
}

#[test]
fn pactl_timeout_kills_stuck_child_instead_of_blocking_engine() {
    let start = Instant::now();
    let err = run_command_with_timeout("sleep", &["5".to_string()], Duration::from_millis(80))
        .expect_err("stuck pactl must time out");
    assert!(err.to_string().contains("超时"), "got {err}");
    assert!(start.elapsed() < Duration::from_secs(1));
}

#[test]
fn resampler_passthrough_and_chunk_boundary_equivalence() {
    let input: Vec<i16> = (0..800)
        .map(|i| ((i as f32 * 0.17).sin() * 12_000.0) as i16)
        .collect();

    let passthrough = resample_to_16k(&input, 16_000);
    assert_eq!(passthrough, input);

    let whole = resample_to_16k(&input, 8_000);
    let mut chunked_resampler = LinearResampler::new(8_000, 16_000);
    let mut chunked = Vec::new();
    for piece in input.chunks(7) {
        chunked_resampler.push(piece, &mut chunked);
    }
    chunked_resampler.flush(&mut chunked);
    assert_eq!(whole, chunked, "chunked resampling must match one-shot");
    assert!((whole.len() as i64 - 1600).abs() <= 1);

    let single_resampler = LinearResampler::new(8_000, 16_000);
    let mut single = Vec::new();
    let mut sr = single_resampler;
    for &sample in &input {
        sr.push(&[sample], &mut single);
    }
    sr.flush(&mut single);
    assert_eq!(whole, single, "one-sample packets must match one-shot");

    let ramp = resample_to_16k(&[0, 1000], 8_000);
    assert_eq!(ramp, vec![0, 500, 1000]);
}

#[test]
fn virtual_mic_fifo_loopback_resamples_and_cleans_up_on_drop() {
    let dir = tempfile::tempdir().unwrap();
    let fifo = dir.path().join("runtime/mic.fifo");
    let mock = MockPactl::default();
    let calls = Arc::clone(&mock.calls);

    let vmic = VirtualMic::start_with(
        &sofadec_core::VirtualMicSettings {
            enabled: true,
            source_name: "loopback_mic".into(),
        },
        Box::new(mock),
        fifo.clone(),
    )
    .unwrap();
    assert_eq!(vmic.module_id(), 536_870_915);
    assert!(fs::symlink_metadata(&fifo).unwrap().file_type().is_fifo());

    let (ready_tx, ready_rx) = mpsc::channel();
    let reader_fifo = fifo.clone();
    let reader = thread::spawn(move || {
        let mut file = fs::File::open(&reader_fifo).unwrap();
        ready_tx.send(()).unwrap();
        let mut buf = Vec::new();
        let mut chunk = [0u8; 4096];
        // Streaming resampler holds back the final sample until the next packet.
        while buf.len() < 3196 {
            match file.read(&mut chunk) {
                Ok(0) => break,
                Ok(n) => buf.extend_from_slice(&chunk[..n]),
                Err(_) => break,
            }
        }
        buf
    });
    ready_rx.recv_timeout(Duration::from_secs(1)).unwrap();
    thread::sleep(Duration::from_millis(50));

    let tx = vmic.sender();
    let samples_8k: Vec<i16> = (0..800).map(|i| i as i16 * 10).collect();
    tx.send(sofadec_platform_linux::voice::PcmChunk {
        samples: samples_8k.clone(),
        sample_rate: 8_000,
    })
    .unwrap();

    let raw = reader.join().unwrap();
    let received: Vec<i16> = raw
        .chunks_exact(2)
        .map(|b| i16::from_le_bytes([b[0], b[1]]))
        .collect();
    let expected = resample_to_16k(&samples_8k, 8_000);
    assert!(received.len() >= expected.len() - 1);
    assert_eq!(
        &received[..expected.len() - 1],
        &expected[..expected.len() - 1]
    );

    drop(tx);
    drop(vmic);
    assert!(!fifo.exists(), "drop must remove FIFO");

    let recorded = calls.lock().unwrap();
    assert_eq!(recorded.len(), 4);
    assert_eq!(recorded[0][0], "load-module");
    assert_eq!(recorded[1], set_source_mute_args("loopback_mic", false));
    assert_eq!(recorded[2], set_source_volume_args("loopback_mic", 100));
    assert_eq!(recorded[3], vec!["unload-module", "536870915"]);
}

#[test]
fn virtual_mic_failure_paths_leave_no_fifo_or_unload() {
    let dir = tempfile::tempdir().unwrap();
    let fifo = dir.path().join("mic.fifo");
    let mock = MockPactl {
        fail_load: true,
        ..MockPactl::default()
    };
    let calls = Arc::clone(&mock.calls);
    let result = VirtualMic::start_with(
        &sofadec_core::VirtualMicSettings::default(),
        Box::new(mock),
        fifo.clone(),
    );
    assert!(result.is_err());
    assert!(!fifo.exists(), "failed load must remove created FIFO");
    assert_eq!(
        calls.lock().unwrap().len(),
        1,
        "must not unload on failed load"
    );

    let regular_file = dir.path().join("occupied");
    fs::write(&regular_file, b"keep me").unwrap();
    let result = VirtualMic::start_with(
        &sofadec_core::VirtualMicSettings::default(),
        Box::new(MockPactl::default()),
        regular_file.clone(),
    );
    assert!(result.is_err());
    assert_eq!(fs::read(&regular_file).unwrap(), b"keep me");
}

#[test]
fn route_finished_vmic_streamed_vs_wav_fallback() {
    let samples = vec![0i16; 1600];
    let (vmic_tx, _vmic_rx) = mpsc::sync_channel(4);
    let routing = VoiceRouting::new().with_vmic(vmic_tx);
    assert_eq!(
        routing.route_finished(Some(ButtonId::Mic), VoiceMode::Vmic, &samples, 16_000),
        FinishedRoute::VmicStreamed
    );
    assert_eq!(
        routing.route_finished(Some(ButtonId::Mic), VoiceMode::Record, &samples, 16_000),
        FinishedRoute::WavFallback
    );
    assert_eq!(
        VoiceRouting::new().route_finished(Some(ButtonId::Mic), VoiceMode::Vmic, &samples, 16_000),
        FinishedRoute::WavFallback
    );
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

#[test]
fn engine_vmic_slot_streams_to_fifo_without_saving_wav() {
    let dir = tempfile::tempdir().unwrap();
    let fifo = dir.path().join("mic.fifo");
    let wav_dir = dir.path().join("wav");
    let mut settings = SettingsDoc::with_current_version();
    settings.voice_capture.enabled = true;
    settings.voice_capture.output_dir = Some(wav_dir.clone());
    settings.virtual_mic.enabled = true;
    settings.voice_slots.insert(
        ButtonId::Mic,
        VoiceSlotSettings {
            enabled: true,
            mode: VoiceMode::Vmic,
            latch: false,
        },
    );
    let store = ConfigStore::new(dir.path().join("cfg"));
    store.save_settings(&settings).unwrap();

    let vmic = VirtualMic::start_with(
        &settings.virtual_mic,
        Box::new(MockPactl::default()),
        fifo.clone(),
    )
    .unwrap();

    let (ready_tx, ready_rx) = mpsc::channel();
    let reader_fifo = fifo.clone();
    let reader = thread::spawn(move || {
        let mut file = fs::File::open(&reader_fifo).unwrap();
        ready_tx.send(()).unwrap();
        let mut buf = Vec::new();
        let mut chunk = [0u8; 4096];
        while buf.len() < 5756 {
            match file.read(&mut chunk) {
                Ok(0) => break,
                Ok(n) => buf.extend_from_slice(&chunk[..n]),
                Err(_) => break,
            }
        }
        buf
    });
    ready_rx.recv_timeout(Duration::from_secs(1)).unwrap();
    thread::sleep(Duration::from_millis(50));

    let (_cmd_tx, cmd_rx) = mpsc::channel();
    let (ev_tx, _ev_rx) = async_channel::bounded(64);
    let mut engine = Engine::new(store, Box::new(NullInjector), cmd_rx, ev_tx);
    engine.test_update_settings(settings.clone());
    engine.test_attach_vmic(vmic);

    let (cap_tx, cap_rx) = mpsc::channel();
    let worker = spawn_capture_worker(
        settings.voice_capture.clone(),
        wav_dir.clone(),
        move |event| {
            let _ = cap_tx.send(event);
        },
    );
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

    let t0 = Instant::now();
    engine.test_button_edge(ButtonId::Mic, true, t0);
    worker_tx
        .send(WorkerMsg::BeginSession {
            button: ButtonId::Mic,
            mode: VoiceMode::Vmic,
        })
        .unwrap();
    worker_tx
        .send(WorkerMsg::Audio(AudioEvent::SessionStart))
        .unwrap();

    let raw = vec![0x37u8; 120 * 6];
    let mut decoder = ImaAdpcmDecoder::default();
    let mut decoded = Vec::new();
    decoder.decode_payload(&raw, &mut decoded);
    for part in raw.chunks(40) {
        worker_tx
            .send(WorkerMsg::Audio(AudioEvent::Packet(part.to_vec())))
            .unwrap();
    }
    engine.test_button_edge(ButtonId::Mic, false, t0 + Duration::from_millis(120));
    worker_tx.send(WorkerMsg::EndOfSpeech).unwrap();

    assert_eq!(
        cap_rx.recv_timeout(Duration::from_secs(2)).unwrap(),
        sofadec_platform::VoiceCaptureEvent::Started
    );
    assert_eq!(
        cap_rx.recv_timeout(Duration::from_secs(2)).unwrap(),
        sofadec_platform::VoiceCaptureEvent::Discarded {
            reason: String::new()
        }
    );
    let received = reader.join().unwrap();
    assert!(received.len() >= 5756, "got {} bytes", received.len());
    let received_samples: Vec<i16> = received
        .chunks_exact(2)
        .map(|b| i16::from_le_bytes([b[0], b[1]]))
        .collect();
    let expected = resample_to_16k(&decoded, 8_000);
    assert_eq!(
        &received_samples[..expected.len() - 1],
        &expected[..expected.len() - 1]
    );
    assert!(!wav_dir.exists(), "vmic mode must not write WAV files");
}

#[test]
#[ignore = "requires a live PulseAudio/PipeWire session"]
fn system_pactl_creates_and_unloads_real_pipe_source() {
    let listed = || {
        let out = std::process::Command::new("pactl")
            .args(["list", "sources", "short"])
            .output()
            .unwrap();
        String::from_utf8_lossy(&out.stdout).into_owned()
    };
    let vmic = VirtualMic::start(&sofadec_core::VirtualMicSettings {
        enabled: true,
        source_name: "sofadec_itest_mic".into(),
    })
    .expect("pactl load-module must succeed");
    assert!(listed().contains("sofadec_itest_mic"));

    let fifo = vmic.fifo_path().to_path_buf();
    let reader = thread::spawn(move || {
        let mut file = fs::File::open(&fifo).unwrap();
        let mut buf = [0u8; 512];
        file.read(&mut buf).unwrap()
    });
    thread::sleep(Duration::from_millis(50));
    let tx = vmic.sender();
    tx.send(sofadec_platform_linux::voice::PcmChunk {
        samples: vec![1000i16; 400],
        sample_rate: 16_000,
    })
    .unwrap();
    assert!(reader.join().unwrap() > 0);

    drop(tx);
    drop(vmic);
    assert!(!listed().contains("sofadec_itest_mic"));
}
