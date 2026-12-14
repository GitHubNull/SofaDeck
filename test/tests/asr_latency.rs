use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, mpsc};
use std::thread;
use std::time::{Duration, Instant};

use sofadec_core::{AsrSettings, ButtonId, VoiceCaptureSettings, VoiceMode};
use sofadec_platform::VoiceCaptureEvent;
use sofadec_platform_linux::asr::{
    AsrError, RecognizerFactory, SpeechRecognizer, spawn_asr_worker_with,
};
use sofadec_platform_linux::voice::adpcm::ImaAdpcmDecoder;
use sofadec_platform_linux::voice::routing::FinishedRoute;
use sofadec_platform_linux::voice::{AudioEvent, WorkerMsg, spawn_capture_worker};

#[derive(Default)]
struct CountingFactory {
    created: Arc<AtomicUsize>,
    fail: bool,
}

impl RecognizerFactory for CountingFactory {
    fn create(&self, _settings: &AsrSettings) -> Result<Box<dyn SpeechRecognizer>, AsrError> {
        self.created.fetch_add(1, Ordering::SeqCst);
        if self.fail {
            return Err(AsrError::ModelMissing);
        }
        Ok(Box::new(StaticRecognizer))
    }
}

struct StaticRecognizer;

impl SpeechRecognizer for StaticRecognizer {
    fn transcribe(&mut self, _samples: &[i16], _sample_rate: u32) -> Result<String, AsrError> {
        Ok("warmed".to_string())
    }
}

fn wait_for(mut cond: impl FnMut() -> bool) {
    let deadline = Instant::now() + Duration::from_secs(2);
    while !cond() {
        assert!(Instant::now() < deadline, "condition timed out");
        thread::sleep(Duration::from_millis(5));
    }
}

#[test]
fn worker_warmup_preloads_model_before_first_utterance() {
    let factory = CountingFactory::default();
    let created = Arc::clone(&factory.created);
    let (tx, rx) = mpsc::channel();
    let mut handle = spawn_asr_worker_with(AsrSettings::default(), Box::new(factory), move |o| {
        let _ = tx.send(o);
    });

    assert_eq!(created.load(Ordering::SeqCst), 0);
    handle.warmup();
    wait_for(|| created.load(Ordering::SeqCst) == 1);
    assert!(rx.try_recv().is_err(), "warmup must not emit an outcome");

    handle.warmup();
    handle
        .utterance_sender()
        .send(sofadec_platform_linux::voice::Utterance {
            button: Some(ButtonId::Mic),
            samples: vec![100; 160],
            sample_rate: 16_000,
            duration_ms: 10,
        })
        .unwrap();
    let outcome = rx.recv_timeout(Duration::from_secs(2)).unwrap();
    assert_eq!(outcome.result, Ok("warmed".into()));
    assert_eq!(
        created.load(Ordering::SeqCst),
        1,
        "first utterance must reuse prewarmed recognizer"
    );

    handle.update_settings(&AsrSettings {
        language: "en".into(),
        ..AsrSettings::default()
    });
    handle.warmup();
    wait_for(|| created.load(Ordering::SeqCst) == 2);
    handle.shutdown();
}

#[test]
fn worker_warmup_failure_still_reports_error_on_real_utterance() {
    let factory = CountingFactory {
        fail: true,
        ..CountingFactory::default()
    };
    let created = Arc::clone(&factory.created);
    let (tx, rx) = mpsc::channel();
    let mut handle = spawn_asr_worker_with(AsrSettings::default(), Box::new(factory), move |o| {
        let _ = tx.send(o);
    });

    handle.warmup();
    wait_for(|| created.load(Ordering::SeqCst) == 1);
    assert!(rx.try_recv().is_err());

    handle
        .utterance_sender()
        .send(sofadec_platform_linux::voice::Utterance {
            button: Some(ButtonId::Mic),
            samples: vec![100; 160],
            sample_rate: 16_000,
            duration_ms: 10,
        })
        .unwrap();
    let outcome = rx.recv_timeout(Duration::from_secs(2)).unwrap();
    assert_eq!(outcome.result, Err(AsrError::ModelMissing));
    assert_eq!(created.load(Ordering::SeqCst), 2);
    handle.shutdown();
}

fn encode_ima(samples: &[i16]) -> Vec<u8> {
    use sofadec_platform_linux::voice::adpcm::{IMA_INDEX_TABLE, IMA_STEP_TABLE};

    let mut predictor = 0i32;
    let mut step_index = 0i32;
    let mut nibbles = Vec::with_capacity(samples.len());
    for &target in samples {
        let step = IMA_STEP_TABLE[step_index as usize];
        let diff = i32::from(target) - predictor;
        let mut rem = diff.unsigned_abs() as i32;
        let mut nibble = if diff < 0 { 0x08 } else { 0 };
        if rem >= step {
            nibble |= 0x04;
            rem -= step;
        }
        if rem >= (step >> 1) {
            nibble |= 0x02;
            rem -= step >> 1;
        }
        if rem >= (step >> 2) {
            nibble |= 0x01;
        }
        let mut delta = step >> 3;
        if nibble & 0x04 != 0 {
            delta += step;
        }
        if nibble & 0x02 != 0 {
            delta += step >> 1;
        }
        if nibble & 0x01 != 0 {
            delta += step >> 2;
        }
        predictor = if nibble & 0x08 != 0 {
            (predictor - delta).max(-32768)
        } else {
            (predictor + delta).min(32767)
        };
        step_index = (step_index + IMA_INDEX_TABLE[usize::from(nibble & 0x07)]).clamp(0, 88);
        nibbles.push(nibble);
    }
    let mut bytes = Vec::with_capacity(nibbles.len().div_ceil(2));
    for pair in nibbles.chunks(2) {
        let hi = pair[0] << 4;
        let lo = pair.get(1).copied().unwrap_or(0);
        bytes.push(hi | lo);
    }
    bytes
}

fn run_capture_session(mode: VoiceMode, pcm_16k: &[i16]) -> (FinishedRoute, Vec<i16>, Vec<i16>) {
    let dir = tempfile::tempdir().unwrap();
    let wav_dir = dir.path().join("wav");
    let (event_tx, event_rx) = mpsc::channel();
    let (utt_tx, utt_rx) = mpsc::channel();
    let worker = spawn_capture_worker(
        VoiceCaptureSettings {
            enabled: true,
            ..VoiceCaptureSettings::default()
        },
        wav_dir.clone(),
        move |ev| {
            let _ = event_tx.send(ev);
        },
    );

    let tx = worker.sender();
    tx.send(WorkerMsg::UpdateRouting(
        sofadec_platform_linux::voice::VoiceRouting::new().with_asr(utt_tx),
    ))
    .unwrap();
    tx.send(WorkerMsg::Audio(AudioEvent::Caps {
        version: 0x0100,
        codecs: 0x0001,
        frame_len: 120,
        notify_len: 0,
    }))
    .unwrap();
    tx.send(WorkerMsg::BeginSession {
        button: ButtonId::Mic,
        mode,
    })
    .unwrap();

    let adpcm = encode_ima(pcm_16k);
    let mut decoded = Vec::new();
    ImaAdpcmDecoder::default().decode_payload(&adpcm, &mut decoded);
    let raw_peak = decoded
        .iter()
        .map(|s| i32::from(s.unsigned_abs()))
        .max()
        .unwrap_or(0);
    assert!(
        raw_peak <= 320,
        "test encoder overshot quiet range: {raw_peak}"
    );

    tx.send(WorkerMsg::Audio(AudioEvent::Packet(adpcm)))
        .unwrap();
    tx.send(WorkerMsg::EndOfSpeech).unwrap();

    let event = loop {
        let ev = event_rx.recv_timeout(Duration::from_secs(2)).unwrap();
        if ev != VoiceCaptureEvent::Started {
            break ev;
        }
    };
    if let Ok(utt) = utt_rx.try_recv() {
        assert_eq!(
            event,
            VoiceCaptureEvent::Discarded {
                reason: String::new()
            }
        );
        return (FinishedRoute::AsrDelivered, utt.samples, decoded);
    }
    match event {
        VoiceCaptureEvent::Saved { path, .. } => {
            let mut reader = hound::WavReader::open(path).unwrap();
            let samples = reader.samples::<i16>().map(Result::unwrap).collect();
            (FinishedRoute::WavFallback, samples, decoded)
        }
        other => panic!("unexpected capture event: {other:?}"),
    }
}

#[test]
fn asr_delivery_skips_wav_mastering_while_record_applies_it() {
    let pcm: Vec<i16> = (0..4800)
        .map(|i| ((i as f32 * 440.0 * std::f32::consts::TAU / 16_000.0).sin() * 300.0) as i16)
        .collect();

    let (asr_route, asr_samples, raw_decoded) = run_capture_session(VoiceMode::Asr, &pcm);
    assert_eq!(asr_route, FinishedRoute::AsrDelivered);
    assert_eq!(
        asr_samples, raw_decoded,
        "ASR utterance must receive unmodified PCM without WAV mastering"
    );

    let (wav_route, wav_samples, _) = run_capture_session(VoiceMode::Record, &pcm);
    assert_eq!(wav_route, FinishedRoute::WavFallback);
    let wav_peak = wav_samples
        .iter()
        .map(|s| i32::from(s.unsigned_abs()))
        .max()
        .unwrap();
    assert!(
        wav_peak > 1_000,
        "Record mode must still apply WAV loudness mastering (peak={wav_peak})"
    );
}
