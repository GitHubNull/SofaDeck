use std::fs;
use std::path::{Path, PathBuf};
use std::sync::mpsc;
use std::thread;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use sofadec_core::VoiceCaptureSettings;
use sofadec_platform::{VoiceCapture, VoiceCaptureEvent};
use sofadec_platform_linux::voice::adpcm::{
    DEFAULT_FRAME_LEN, FrameError, IMA_STEP_TABLE, ImaAdpcmDecoder, MAX_STEP_INDEX,
    SAMPLES_PER_DEFAULT_FRAME, parse_frame,
};
use sofadec_platform_linux::voice::deesser::DeEsser;
use sofadec_platform_linux::voice::dsp::{DcHighPassFilter, postprocess};
use sofadec_platform_linux::voice::plosive::PopSuppressor;
use sofadec_platform_linux::voice::reassemble::{FrameReassembler, sanitize_frame_len};
use sofadec_platform_linux::voice::wav::{
    DEFAULT_SAMPLE_RATE, sample_rate_from_codecs, write_wav, write_wav_at,
};
use sofadec_platform_linux::voice::{
    AudioEvent, INACTIVITY_TIMEOUT, TAIL_DRAIN_WINDOW, WorkerMsg, spawn_capture_worker,
};

fn build_frame(seq: u16, predictor: i16, step_index: u8, payload: &[u8]) -> Vec<u8> {
    build_frame_with_len(DEFAULT_FRAME_LEN, seq, predictor, step_index, payload)
}

fn build_frame_with_len(
    frame_len: usize,
    seq: u16,
    predictor: i16,
    step_index: u8,
    payload: &[u8],
) -> Vec<u8> {
    assert!(frame_len >= 7);
    let mut frame = Vec::with_capacity(frame_len);
    frame.extend_from_slice(&seq.to_be_bytes());
    frame.push(0x00);
    frame.extend_from_slice(&predictor.to_be_bytes());
    frame.push(step_index);
    for idx in 0..frame_len - 6 {
        frame.push(payload.get(idx).copied().unwrap_or(0));
    }
    frame
}

fn varied_payload() -> Vec<u8> {
    (0..128u32)
        .map(|i| ((i.wrapping_mul(73).wrapping_add(41)) & 0xff) as u8)
        .collect()
}

fn silence_packet(seq: u16) -> Vec<u8> {
    build_frame(seq, 0, 0, &[0u8; 128])
}

fn recv_event(rx: &mpsc::Receiver<VoiceCaptureEvent>, timeout: Duration) -> VoiceCaptureEvent {
    rx.recv_timeout(timeout)
        .expect("expected a VoiceCaptureEvent before timeout")
}

fn wav_files(dir: &Path) -> Vec<PathBuf> {
    let mut files: Vec<PathBuf> = fs::read_dir(dir)
        .map(|entries| {
            entries
                .filter_map(|entry| entry.ok().map(|e| e.path()))
                .filter(|path| path.extension().is_some_and(|ext| ext == "wav"))
                .collect()
        })
        .unwrap_or_default();
    files.sort();
    files
}

#[test]
fn silence_frame_decodes_to_257_zero_samples() {
    let frame = silence_packet(7);
    assert_eq!(frame.len(), 134);

    let decoded = parse_frame(&frame).expect("valid silence frame");
    assert_eq!(decoded.header.seq_id, 7);
    assert_eq!(decoded.header.predictor, 0);
    assert_eq!(decoded.header.step_index, 0);
    assert_eq!(decoded.samples.len(), SAMPLES_PER_DEFAULT_FRAME);
    assert!(decoded.samples.iter().all(|&s| s == 0));
    assert_eq!(decoded.final_predictor, 0);
    assert_eq!(decoded.final_step_index, 0);
}

#[test]
fn known_frame_decodes_expected_samples_and_stays_bounded() {
    // Hand-verified prefix: predictor=-158, step_index=35 (step=209), first byte 0x70.
    // nibble 7: diff = 26 + 52 + 104 + 209 = 391 -> -158 + 391 = 233, index -> 43.
    // nibble 0: step(43) = 449, diff = 56 -> 233 + 56 = 289, index -> 42.
    let mut payload = varied_payload();
    payload[0] = 0x70;
    let frame = build_frame(42, -158, 35, &payload);

    let decoded = parse_frame(&frame).expect("valid numeric frame");
    assert_eq!(decoded.samples.len(), SAMPLES_PER_DEFAULT_FRAME);
    assert_eq!(&decoded.samples[..3], &[-158, 233, 289]);
    assert_eq!(decoded.header.seq_id, 42);
    assert!(decoded.final_step_index <= MAX_STEP_INDEX);

    // Extreme all-positive and all-negative nibble streams must clamp cleanly.
    for (byte, expected_extreme) in [(0x77u8, i16::MAX), (0xffu8, i16::MIN)] {
        let extreme = build_frame(1, 0, MAX_STEP_INDEX, &[byte; 128]);
        let decoded = parse_frame(&extreme).expect("valid extreme frame");
        assert_eq!(decoded.samples.len(), SAMPLES_PER_DEFAULT_FRAME);
        assert!(decoded.final_step_index <= MAX_STEP_INDEX);
        assert!(decoded.samples.contains(&expected_extreme));
        assert!(decoded.samples.windows(2).all(|w| {
            if expected_extreme == i16::MAX {
                w[0] <= w[1]
            } else {
                w[0] >= w[1]
            }
        }));
    }

    // Negative nibble step check: predictor=100, step_index=10 (step=19), byte 0x80.
    let neg = build_frame(2, 100, 10, &[0x80]);
    let decoded = parse_frame(&neg).expect("valid negative frame");
    assert_eq!(&decoded.samples[..3], &[100, 98, 100]);
}

#[test]
fn parse_frame_rejects_invalid_headers_and_short_slices() {
    let valid = silence_packet(1);

    for bad_marker in [0x01, 0x80, 0xff] {
        let mut frame = valid.clone();
        frame[2] = bad_marker;
        assert_eq!(
            parse_frame(&frame),
            Err(FrameError::InvalidMarker(bad_marker))
        );
    }

    for bad_index in [MAX_STEP_INDEX + 1, 100, 255] {
        let mut frame = valid.clone();
        frame[5] = bad_index;
        assert_eq!(
            parse_frame(&frame),
            Err(FrameError::InvalidStepIndex(bad_index))
        );
    }

    for len in [0usize, 1, 2, 5, 6] {
        assert_eq!(
            parse_frame(&valid[..len]),
            Err(FrameError::TooShort(len)),
            "length {len} must be rejected"
        );
    }

    // Minimum valid frame (6-byte header + 1 payload byte) yields 3 samples.
    let minimal = parse_frame(&valid[..7]).expect("7-byte frame is valid");
    assert_eq!(minimal.samples.len(), 3);
    assert!(IMA_STEP_TABLE[88] == 32767 && IMA_STEP_TABLE[0] == 7);
}

#[test]
fn reassemble_seven_unequal_ble_fragments_into_one_frame() {
    let payload = varied_payload();
    let frame = build_frame(0x1234, -158, 35, &payload);
    let mut reassembler = FrameReassembler::default();

    let fragment_sizes = [20usize, 20, 20, 20, 20, 20, 14];
    assert_eq!(fragment_sizes.iter().sum::<usize>(), DEFAULT_FRAME_LEN);

    let mut offset = 0;
    let mut recovered = Vec::new();
    for (idx, size) in fragment_sizes.iter().enumerate() {
        let chunk = &frame[offset..offset + size];
        offset += size;
        let frames = reassembler.push(chunk);
        if idx + 1 < fragment_sizes.len() {
            assert!(
                frames.is_empty(),
                "fragment {idx} must not complete a frame"
            );
        } else {
            recovered = frames;
        }
    }

    assert_eq!(recovered.len(), 1);
    assert_eq!(recovered[0], frame);
    assert_eq!(reassembler.buffered_len(), 0);

    let decoded = parse_frame(&recovered[0]).expect("reassembled frame decodes");
    assert_eq!(decoded, parse_frame(&frame).unwrap());
    assert_eq!(decoded.samples.len(), SAMPLES_PER_DEFAULT_FRAME);
}

#[test]
fn reassemble_resyncs_after_garbage_and_enforces_buffer_cap() {
    // Because header validation is byte2 == 0x00 && byte5 <= 88, choose SeqIDs/predictors
    // whose MSBs are non-zero / > 88 so no misaligned window at the garbage boundary
    // accidentally satisfies the header rule.
    let frame_a = build_frame(0x010a, -158, 12, &varied_payload());
    let frame_b = build_frame(0x010b, 0, 0, &[0u8; 128]);
    // Decoy has byte2 == 0x00 but step_index = 89; surrounding bytes have no stray 0x00.
    let garbage = [
        0xff, 0x13, 0x7f, 0x99, 0x57, 0xe1, 0x42, 0x55, 0x66, 0x00, 0x12, 0x34, 89, 0xff, 0xff,
        0xff, 0xff,
    ];

    let mut reassembler = FrameReassembler::default();
    let mut stream = garbage.to_vec();
    stream.extend_from_slice(&frame_a);
    stream.extend_from_slice(&garbage);
    stream.extend_from_slice(&frame_b);

    let mut recovered = Vec::new();
    for chunk in stream.chunks(17) {
        recovered.extend(reassembler.push(chunk));
    }
    assert_eq!(recovered, vec![frame_a.clone(), frame_b.clone()]);
    assert!(reassembler.dropped_bytes() > 0);

    // Pull-based extend() must cap retained bytes even when fed megabytes of junk.
    let junk = vec![0xffu8; 256 * 1024];
    reassembler.extend(&junk);
    assert!(reassembler.buffered_len() <= reassembler.max_buffer_len());
    assert!(reassembler.next_frame().is_none());
    assert!(reassembler.buffered_len() < reassembler.frame_len());

    // Push-based path also survives oversized garbage followed by valid frames.
    let mut big = junk;
    big.extend_from_slice(&frame_a);
    let frames = reassembler.push(&big);
    assert_eq!(frames, vec![frame_a]);
    assert!(reassembler.buffered_len() < reassembler.frame_len());

    // Frame length sanitization and reconfiguration.
    for invalid in [0usize, 1, 6, 1025, 65535] {
        assert_eq!(sanitize_frame_len(invalid), DEFAULT_FRAME_LEN);
    }
    assert_eq!(sanitize_frame_len(120), 120);
    reassembler.extend(&[0u8; 40]);
    reassembler.set_frame_len(120);
    assert_eq!(reassembler.frame_len(), 120);
    assert_eq!(reassembler.buffered_len(), 0);
    reassembler.set_frame_len(5000);
    assert_eq!(reassembler.frame_len(), DEFAULT_FRAME_LEN);
}

#[test]
fn wav_roundtrip_and_same_second_collision_do_not_overwrite() {
    let dir = tempfile::tempdir().expect("tempdir");
    let samples: Vec<i16> = (0..2000)
        .map(|i| ((i * 37 % 65536) - 32768) as i16)
        .collect();
    // Fixed timestamp guarantees both writes land in the exact same second.
    let timestamp = UNIX_EPOCH + Duration::from_secs(1_760_000_000);

    let first = write_wav_at(dir.path(), 16_000, &samples, timestamp).expect("first wav write");
    let second = write_wav_at(dir.path(), 16_000, &samples, timestamp).expect("second wav write");
    assert_ne!(first, second);
    assert!(first.exists() && second.exists());
    assert_ne!(first.file_name(), second.file_name());

    for path in [&first, &second] {
        let mut reader = hound::WavReader::open(path).expect("open wav");
        let spec = reader.spec();
        assert_eq!(spec.channels, 1);
        assert_eq!(spec.sample_rate, 16_000);
        assert_eq!(spec.bits_per_sample, 16);
        assert_eq!(spec.sample_format, hound::SampleFormat::Int);
        let read_back: Vec<i16> = reader
            .samples::<i16>()
            .collect::<Result<Vec<_>, _>>()
            .expect("decode wav samples");
        assert_eq!(read_back, samples);
    }

    // 8 kHz spec via the wall-clock entry point and no leftover temp files.
    let eight_k = write_wav(dir.path(), 8_000, &[0, 1, -1, 32767, -32768]).expect("8k wav");
    let reader = hound::WavReader::open(eight_k).expect("open 8k wav");
    assert_eq!(reader.spec().sample_rate, 8_000);
    assert_eq!(wav_files(dir.path()).len(), 3);
    let all_entries = fs::read_dir(dir.path()).expect("read dir").count();
    assert_eq!(all_entries, 3, "temporary files must be renamed away");

    assert_eq!(sample_rate_from_codecs(Some(0x0001)), 8_000);
    assert_eq!(sample_rate_from_codecs(Some(0x0002)), 16_000);
    assert_eq!(sample_rate_from_codecs(Some(0x0003)), 16_000);
    assert_eq!(sample_rate_from_codecs(Some(0x0000)), DEFAULT_SAMPLE_RATE);
    assert_eq!(sample_rate_from_codecs(Some(0x8000)), DEFAULT_SAMPLE_RATE);
    assert_eq!(sample_rate_from_codecs(None), DEFAULT_SAMPLE_RATE);
}

#[test]
fn worker_end_to_end_saves_decoded_wav_on_end_of_speech() {
    let dir = tempfile::tempdir().expect("tempdir");
    let fallback = tempfile::tempdir().expect("fallback tempdir");
    let cfg = VoiceCaptureSettings {
        enabled: true,
        output_dir: Some(dir.path().to_path_buf()),
        max_duration_secs: 5,
    };
    let (event_tx, event_rx) = mpsc::channel();
    let handle = spawn_capture_worker(cfg, fallback.path().to_path_buf(), move |event| {
        let _ = event_tx.send(event);
    });
    let tx = handle.sender();

    tx.send(WorkerMsg::Audio(AudioEvent::Caps {
        version: 0x0004,
        codecs: 0x0002,
        frame_len: 134,
        notify_len: 20,
    }))
    .unwrap();

    let payload = varied_payload();
    let mut expected_samples = Vec::new();
    for seq in 0..10u16 {
        let frame = build_frame(seq, -158 + i16::try_from(seq).unwrap() * 10, 35, &payload);
        expected_samples.extend_from_slice(&parse_frame(&frame).unwrap().samples);
        // Deliver each frame as real-world 20B BLE notifications.
        for chunk in frame.chunks(20) {
            tx.send(WorkerMsg::Audio(AudioEvent::Packet(chunk.to_vec())))
                .unwrap();
        }
    }
    postprocess(&mut expected_samples, 16_000);
    tx.send(WorkerMsg::EndOfSpeech).unwrap();

    assert_eq!(
        recv_event(&event_rx, Duration::from_secs(2)),
        VoiceCaptureEvent::Started
    );
    let saved = recv_event(&event_rx, Duration::from_secs(2));
    let VoiceCaptureEvent::Saved { path, duration_ms } = saved else {
        panic!("expected Saved, got {saved:?}");
    };
    assert!(path.exists());
    assert!(path.starts_with(dir.path()));
    assert!(duration_ms > 0);
    assert_eq!(duration_ms, 160); // 2570 samples / 16000 Hz = 160.625 ms

    let mut reader = hound::WavReader::open(&path).expect("open saved wav");
    assert_eq!(reader.spec().sample_rate, 16_000);
    let recorded: Vec<i16> = reader.samples::<i16>().collect::<Result<_, _>>().unwrap();
    assert_eq!(recorded, expected_samples);
    assert!(fallback.path().read_dir().unwrap().next().is_none());

    handle.shutdown();
}

#[test]
fn worker_disabled_drops_packets_then_set_enabled_takes_effect() {
    let dir = tempfile::tempdir().expect("tempdir");
    let cfg = VoiceCaptureSettings {
        enabled: false,
        output_dir: Some(dir.path().to_path_buf()),
        max_duration_secs: 5,
    };
    let (event_tx, event_rx) = mpsc::channel();
    let handle = spawn_capture_worker(cfg, PathBuf::new(), move |event| {
        let _ = event_tx.send(event);
    });
    let tx = handle.sender();

    for seq in 0..4 {
        tx.send(WorkerMsg::Audio(AudioEvent::Packet(silence_packet(seq))))
            .unwrap();
    }
    tx.send(WorkerMsg::EndOfSpeech).unwrap();

    assert_eq!(
        event_rx.recv_timeout(Duration::from_millis(100)),
        Err(mpsc::RecvTimeoutError::Timeout),
        "disabled worker must not emit Started/Saved"
    );
    assert!(wav_files(dir.path()).is_empty());

    handle.set_enabled(true);
    for seq in 10..14 {
        tx.send(WorkerMsg::Audio(AudioEvent::Packet(silence_packet(seq))))
            .unwrap();
    }
    tx.send(WorkerMsg::EndOfSpeech).unwrap();

    assert_eq!(
        recv_event(&event_rx, Duration::from_secs(2)),
        VoiceCaptureEvent::Started
    );
    match recv_event(&event_rx, Duration::from_secs(2)) {
        VoiceCaptureEvent::Saved { path, duration_ms } => {
            assert!(path.exists());
            assert!(duration_ms > 0);
        }
        other => panic!("expected Saved after enabling, got {other:?}"),
    }
    assert_eq!(wav_files(dir.path()).len(), 1);

    // Disabling mid-session also prevents the in-flight recording from being saved.
    handle.set_enabled(true);
    tx.send(WorkerMsg::Audio(AudioEvent::Packet(silence_packet(20))))
        .unwrap();
    assert_eq!(
        recv_event(&event_rx, Duration::from_secs(1)),
        VoiceCaptureEvent::Started
    );
    handle.set_enabled(false);
    tx.send(WorkerMsg::EndOfSpeech).unwrap();
    assert_eq!(
        recv_event(&event_rx, Duration::from_secs(1)),
        VoiceCaptureEvent::Discarded {
            reason: String::new(),
        }
    );
    assert_eq!(wav_files(dir.path()).len(), 1);

    handle.shutdown();
}

#[test]
fn worker_empty_session_is_silently_discarded() {
    let dir = tempfile::tempdir().expect("tempdir");
    let cfg = VoiceCaptureSettings {
        enabled: true,
        output_dir: Some(dir.path().to_path_buf()),
        max_duration_secs: 5,
    };
    let (event_tx, event_rx) = mpsc::channel();
    let handle = spawn_capture_worker(cfg, PathBuf::new(), move |event| {
        let _ = event_tx.send(event);
    });
    let tx = handle.sender();

    // Defensive AUDIO_STOP with no preceding audio packets.
    tx.send(WorkerMsg::EndOfSpeech).unwrap();
    assert_eq!(
        event_rx.recv_timeout(Duration::from_millis(100)),
        Err(mpsc::RecvTimeoutError::Timeout)
    );

    // Incomplete fragment (< 1 decoded frame) followed by EndOfSpeech.
    tx.send(WorkerMsg::Audio(AudioEvent::Packet(vec![0u8; 20])))
        .unwrap();
    assert_eq!(
        recv_event(&event_rx, Duration::from_secs(1)),
        VoiceCaptureEvent::Started
    );
    tx.send(WorkerMsg::EndOfSpeech).unwrap();
    assert_eq!(
        recv_event(&event_rx, Duration::from_secs(1)),
        VoiceCaptureEvent::Discarded {
            reason: String::new(),
        },
        "short session emits silent terminal Discarded (no WAV, no error reason)"
    );
    assert!(wav_files(dir.path()).is_empty());

    handle.shutdown();
}

#[test]
fn worker_max_duration_cutoff_saves_without_end_of_speech() {
    let dir = tempfile::tempdir().expect("tempdir");
    let cfg = VoiceCaptureSettings {
        enabled: true,
        output_dir: Some(dir.path().to_path_buf()),
        max_duration_secs: 1,
    };
    let (event_tx, event_rx) = mpsc::channel();
    let handle = spawn_capture_worker(cfg, PathBuf::new(), move |event| {
        let _ = event_tx.send(event);
    });
    let tx = handle.sender();

    let producer = thread::spawn(move || {
        // Stream frames faster than real-time for ~1.3s so the 1s cap triggers.
        for seq in 0..120u16 {
            if tx
                .send(WorkerMsg::Audio(AudioEvent::Packet(silence_packet(seq))))
                .is_err()
            {
                break;
            }
            thread::sleep(Duration::from_millis(10));
        }
        // Keep `tx` alive until after the cutoff so Disconnected doesn't end it early.
        thread::sleep(Duration::from_millis(300));
    });

    assert_eq!(
        recv_event(&event_rx, Duration::from_millis(500)),
        VoiceCaptureEvent::Started
    );
    match recv_event(&event_rx, Duration::from_millis(1500)) {
        VoiceCaptureEvent::Saved { path, duration_ms } => {
            assert!(path.exists());
            assert!(
                duration_ms >= 250,
                "expected substantial audio, got {duration_ms}ms"
            );
            let reader = hound::WavReader::open(path).expect("open cutoff wav");
            assert!(reader.len() > 0);
        }
        other => panic!("expected automatic Saved at 1s cutoff, got {other:?}"),
    }

    producer.join().unwrap();
    handle.shutdown();
}

#[test]
fn worker_inactivity_timeout_finalizes_session() {
    let dir = tempfile::tempdir().expect("tempdir");
    let cfg = VoiceCaptureSettings {
        enabled: true,
        output_dir: Some(dir.path().to_path_buf()),
        max_duration_secs: 5,
    };
    let (event_tx, event_rx) = mpsc::channel();
    let handle = spawn_capture_worker(cfg, PathBuf::new(), move |event| {
        let _ = event_tx.send(event);
    });
    let tx = handle.sender();

    for seq in 0..3 {
        tx.send(WorkerMsg::Audio(AudioEvent::Packet(silence_packet(seq))))
            .unwrap();
    }
    assert_eq!(
        recv_event(&event_rx, Duration::from_secs(1)),
        VoiceCaptureEvent::Started
    );
    // No EndOfSpeech: the 600ms idle watchdog must finalize on its own.
    match recv_event(&event_rx, INACTIVITY_TIMEOUT + Duration::from_millis(600)) {
        VoiceCaptureEvent::Saved { path, duration_ms } => {
            assert!(path.exists());
            assert_eq!(duration_ms, 48); // 771 samples / 16000 Hz = 48.1875 ms
        }
        other => panic!("expected Saved after inactivity timeout, got {other:?}"),
    }

    handle.shutdown();
}

#[test]
fn worker_custom_frame_len_and_invalid_caps_fallback() {
    let dir = tempfile::tempdir().expect("tempdir");
    let cfg = VoiceCaptureSettings {
        enabled: true,
        output_dir: Some(dir.path().to_path_buf()),
        max_duration_secs: 5,
    };
    let (event_tx, event_rx) = mpsc::channel();
    let handle = spawn_capture_worker(cfg, PathBuf::new(), move |event| {
        let _ = event_tx.send(event);
    });
    let tx = handle.sender();

    // 8 kHz + 120-byte frames (114 payload bytes -> 229 samples per frame).
    tx.send(WorkerMsg::Audio(AudioEvent::Caps {
        version: 0x0004,
        codecs: 0x0001,
        frame_len: 120,
        notify_len: 20,
    }))
    .unwrap();
    for seq in 0..2 {
        let frame = build_frame_with_len(120, seq, 0, 0, &[0u8; 114]);
        tx.send(WorkerMsg::Audio(AudioEvent::Packet(frame)))
            .unwrap();
    }
    tx.send(WorkerMsg::EndOfSpeech).unwrap();

    assert_eq!(
        recv_event(&event_rx, Duration::from_secs(1)),
        VoiceCaptureEvent::Started
    );
    match recv_event(&event_rx, Duration::from_secs(1)) {
        VoiceCaptureEvent::Saved { path, duration_ms } => {
            assert_eq!(duration_ms, 57); // 458 samples / 8000 Hz = 57.25 ms
            let mut reader = hound::WavReader::open(path).unwrap();
            assert_eq!(reader.spec().sample_rate, 8_000);
            assert_eq!(reader.samples::<i16>().count(), 458);
        }
        other => panic!("expected Saved for 120-byte frames, got {other:?}"),
    }

    // Out-of-range Caps frame_len falls back to 134 bytes.
    tx.send(WorkerMsg::Audio(AudioEvent::Caps {
        version: 0x0004,
        codecs: 0x0002,
        frame_len: 4096,
        notify_len: 20,
    }))
    .unwrap();
    tx.send(WorkerMsg::Audio(AudioEvent::Packet(silence_packet(9))))
        .unwrap();
    tx.send(WorkerMsg::EndOfSpeech).unwrap();

    assert_eq!(
        recv_event(&event_rx, Duration::from_secs(1)),
        VoiceCaptureEvent::Started
    );
    match recv_event(&event_rx, Duration::from_secs(1)) {
        VoiceCaptureEvent::Saved { path, duration_ms } => {
            assert_eq!(duration_ms, 16);
            let mut reader = hound::WavReader::open(path).unwrap();
            assert_eq!(reader.spec().sample_rate, 16_000);
            assert_eq!(reader.samples::<i16>().count(), SAMPLES_PER_DEFAULT_FRAME);
        }
        other => panic!("expected Saved after Caps fallback, got {other:?}"),
    }

    handle.shutdown();
}

#[test]
fn worker_write_failure_emits_discarded() {
    let dir = tempfile::tempdir().expect("tempdir");
    let blocker = dir.path().join("not_a_directory");
    fs::write(&blocker, b"block directory creation").unwrap();

    let cfg = VoiceCaptureSettings {
        enabled: true,
        output_dir: Some(blocker),
        max_duration_secs: 5,
    };
    let (event_tx, event_rx) = mpsc::channel();
    let handle = spawn_capture_worker(cfg, PathBuf::new(), move |event| {
        let _ = event_tx.send(event);
    });
    let tx = handle.sender();

    for seq in 0..2 {
        tx.send(WorkerMsg::Audio(AudioEvent::Packet(silence_packet(seq))))
            .unwrap();
    }
    tx.send(WorkerMsg::EndOfSpeech).unwrap();

    assert_eq!(
        recv_event(&event_rx, Duration::from_secs(1)),
        VoiceCaptureEvent::Started
    );
    match recv_event(&event_rx, Duration::from_secs(1)) {
        VoiceCaptureEvent::Discarded { reason } => assert!(!reason.is_empty()),
        other => panic!("expected Discarded on write failure, got {other:?}"),
    }

    handle.shutdown();
}

#[test]
fn worker_update_config_switches_output_dir_and_max_duration() {
    let first_dir = tempfile::tempdir().expect("first tempdir");
    let second_dir = tempfile::tempdir().expect("second tempdir");
    let fallback = tempfile::tempdir().expect("fallback tempdir");
    let cfg = VoiceCaptureSettings {
        enabled: true,
        output_dir: Some(first_dir.path().to_path_buf()),
        max_duration_secs: 60,
    };
    let (event_tx, event_rx) = mpsc::channel();
    let handle = spawn_capture_worker(cfg, fallback.path().to_path_buf(), move |event| {
        let _ = event_tx.send(event);
    });
    let tx = handle.sender();

    for seq in 0..2 {
        tx.send(WorkerMsg::Audio(AudioEvent::Packet(silence_packet(seq))))
            .unwrap();
    }
    tx.send(WorkerMsg::EndOfSpeech).unwrap();
    assert_eq!(
        recv_event(&event_rx, Duration::from_secs(1)),
        VoiceCaptureEvent::Started
    );
    match recv_event(&event_rx, Duration::from_secs(1)) {
        VoiceCaptureEvent::Saved { path, .. } => assert!(path.starts_with(first_dir.path())),
        other => panic!("expected Saved in first dir, got {other:?}"),
    }

    handle.update_config(&VoiceCaptureSettings {
        enabled: true,
        output_dir: Some(second_dir.path().to_path_buf()),
        max_duration_secs: 1,
    });

    let producer = thread::spawn(move || {
        for seq in 10..140u16 {
            if tx
                .send(WorkerMsg::Audio(AudioEvent::Packet(silence_packet(seq))))
                .is_err()
            {
                break;
            }
            thread::sleep(Duration::from_millis(10));
        }
        thread::sleep(Duration::from_millis(300));
    });

    assert_eq!(
        recv_event(&event_rx, Duration::from_millis(500)),
        VoiceCaptureEvent::Started
    );
    match recv_event(&event_rx, Duration::from_millis(1500)) {
        VoiceCaptureEvent::Saved { path, .. } => assert!(path.starts_with(second_dir.path())),
        other => panic!("expected Saved in second dir after update_config, got {other:?}"),
    }

    producer.join().unwrap();
    assert_eq!(wav_files(first_dir.path()).len(), 1);
    assert_eq!(wav_files(second_dir.path()).len(), 1);
    handle.shutdown();
}

#[test]
fn worker_uses_default_output_dir_and_system_time_format() {
    let fallback = tempfile::tempdir().expect("fallback tempdir");
    let cfg = VoiceCaptureSettings {
        enabled: true,
        output_dir: None,
        max_duration_secs: 5,
    };
    let (event_tx, event_rx) = mpsc::channel();
    let handle = spawn_capture_worker(cfg, fallback.path().to_path_buf(), move |event| {
        let _ = event_tx.send(event);
    });
    let tx = handle.sender();

    for seq in 0..2 {
        tx.send(WorkerMsg::Audio(AudioEvent::Packet(silence_packet(seq))))
            .unwrap();
    }
    tx.send(WorkerMsg::EndOfSpeech).unwrap();

    assert_eq!(
        recv_event(&event_rx, Duration::from_secs(1)),
        VoiceCaptureEvent::Started
    );
    match recv_event(&event_rx, Duration::from_secs(1)) {
        VoiceCaptureEvent::Saved { path, .. } => {
            assert!(path.starts_with(fallback.path()));
            let name = path.file_name().unwrap().to_str().unwrap();
            assert!(name.starts_with("rec-") && name.ends_with(".wav"));
            assert_eq!(name.len(), "rec-YYYYMMDD-HHMMSS.wav".len());
        }
        other => panic!("expected Saved, got {other:?}"),
    }

    // Sanity check on the timestamp base used by filename formatting.
    let now_secs = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_secs();
    assert!(now_secs > 1_700_000_000);
    handle.shutdown();
}

fn v10_payload(len: usize, seed: u32) -> Vec<u8> {
    (0..len)
        .map(|i| ((i as u32).wrapping_mul(37).wrapping_add(seed) & 0xff) as u8)
        .collect()
}

#[test]
fn worker_v10_decodes_headerless_continuous_stream_across_arbitrary_ble_chunks() {
    let dir = tempfile::tempdir().unwrap();
    let cfg = VoiceCaptureSettings {
        enabled: true,
        output_dir: Some(dir.path().to_path_buf()),
        max_duration_secs: 5,
    };
    let (event_tx, event_rx) = mpsc::channel();
    let handle = spawn_capture_worker(cfg, PathBuf::new(), move |event| {
        let _ = event_tx.send(event);
    });
    let tx = handle.sender();

    tx.send(WorkerMsg::Audio(AudioEvent::Caps {
        version: 0x0100,
        codecs: 0x0002,
        frame_len: 240,
        notify_len: 0,
    }))
    .unwrap();
    tx.send(WorkerMsg::Audio(AudioEvent::SessionStart)).unwrap();

    let raw = v10_payload(240 * 6, 11);
    let mut encoder = ImaAdpcmDecoder::default();
    let mut expected = Vec::new();
    encoder.decode_payload(&raw, &mut expected);
    postprocess(&mut expected, 16_000);

    // Fragment across arbitrary BLE notification sizes, none aligned to 240B frames.
    let mut offset = 0;
    let mut step = 0;
    while offset < raw.len() {
        let len = (step * 37 % 53 + 1).min(raw.len() - offset);
        tx.send(WorkerMsg::Audio(AudioEvent::Packet(
            raw[offset..offset + len].to_vec(),
        )))
        .unwrap();
        offset += len;
        step += 1;
    }
    tx.send(WorkerMsg::EndOfSpeech).unwrap();

    assert_eq!(
        recv_event(&event_rx, Duration::from_secs(1)),
        VoiceCaptureEvent::Started
    );
    match recv_event(&event_rx, Duration::from_secs(1)) {
        VoiceCaptureEvent::Saved { path, duration_ms } => {
            assert_eq!(duration_ms, 180); // 2880 samples / 16000 Hz
            let mut reader = hound::WavReader::open(path).unwrap();
            assert_eq!(reader.spec().sample_rate, 16_000);
            let recorded: Vec<i16> = reader.samples::<i16>().collect::<Result<_, _>>().unwrap();
            assert_eq!(recorded, expected);
        }
        other => panic!("expected Saved for v1.0 continuous stream, got {other:?}"),
    }
    handle.shutdown();
}

#[test]
fn worker_v10_honors_session_start_and_audio_sync_boundaries() {
    let dir = tempfile::tempdir().unwrap();
    let cfg = VoiceCaptureSettings {
        enabled: true,
        output_dir: Some(dir.path().to_path_buf()),
        max_duration_secs: 5,
    };
    let (event_tx, event_rx) = mpsc::channel();
    let handle = spawn_capture_worker(cfg, PathBuf::new(), move |event| {
        let _ = event_tx.send(event);
    });
    let tx = handle.sender();

    tx.send(WorkerMsg::Audio(AudioEvent::Caps {
        version: 0x0100,
        codecs: 0x0002,
        frame_len: 240,
        notify_len: 0,
    }))
    .unwrap();

    let seg1_raw = v10_payload(480, 3);
    tx.send(WorkerMsg::Audio(AudioEvent::SessionStart)).unwrap();
    let mut expected = Vec::new();
    ImaAdpcmDecoder::default().decode_payload(&seg1_raw, &mut expected);
    tx.send(WorkerMsg::Audio(AudioEvent::Packet(seg1_raw)))
        .unwrap();

    let seg2_raw = v10_payload(480, 91);
    tx.send(WorkerMsg::Audio(AudioEvent::Sync {
        seq: 2,
        predictor: 1200,
        step_index: 30,
    }))
    .unwrap();
    ImaAdpcmDecoder::new(1200, 30)
        .unwrap()
        .decode_payload(&seg2_raw, &mut expected);
    // Split the sync'd frame across two notifications: sync applies at frame start.
    tx.send(WorkerMsg::Audio(AudioEvent::Packet(
        seg2_raw[..20].to_vec(),
    )))
    .unwrap();
    tx.send(WorkerMsg::Audio(AudioEvent::Packet(
        seg2_raw[20..].to_vec(),
    )))
    .unwrap();

    let seg3_raw = v10_payload(480, 200);
    tx.send(WorkerMsg::Audio(AudioEvent::SessionStart)).unwrap();
    ImaAdpcmDecoder::default().decode_payload(&seg3_raw, &mut expected);
    tx.send(WorkerMsg::Audio(AudioEvent::Packet(seg3_raw)))
        .unwrap();

    postprocess(&mut expected, 16_000);
    tx.send(WorkerMsg::EndOfSpeech).unwrap();

    assert_eq!(
        recv_event(&event_rx, Duration::from_secs(1)),
        VoiceCaptureEvent::Started
    );
    match recv_event(&event_rx, Duration::from_secs(1)) {
        VoiceCaptureEvent::Saved { path, .. } => {
            let mut reader = hound::WavReader::open(path).unwrap();
            let recorded: Vec<i16> = reader.samples::<i16>().collect::<Result<_, _>>().unwrap();
            assert_eq!(recorded, expected);
        }
        other => panic!("expected Saved for v1.0 sync session, got {other:?}"),
    }
    handle.shutdown();
}

#[test]
fn worker_v10_flushes_partial_tail_frame_on_end_of_speech() {
    let dir = tempfile::tempdir().unwrap();
    let cfg = VoiceCaptureSettings {
        enabled: true,
        output_dir: Some(dir.path().to_path_buf()),
        max_duration_secs: 5,
    };
    let (event_tx, event_rx) = mpsc::channel();
    let handle = spawn_capture_worker(cfg, PathBuf::new(), move |event| {
        let _ = event_tx.send(event);
    });
    let tx = handle.sender();

    tx.send(WorkerMsg::Audio(AudioEvent::Caps {
        version: 0x0100,
        codecs: 0x0001,
        frame_len: 20,
        notify_len: 20,
    }))
    .unwrap();
    tx.send(WorkerMsg::Audio(AudioEvent::SessionStart)).unwrap();

    // 8 full 20B frames (320 samples) + 12 tail bytes (24 samples) = 344 samples @ 8 kHz.
    let raw = v10_payload(160 + 12, 55);
    let mut expected = Vec::new();
    ImaAdpcmDecoder::default().decode_payload(&raw, &mut expected);
    postprocess(&mut expected, 8_000);
    tx.send(WorkerMsg::Audio(AudioEvent::Packet(raw))).unwrap();
    tx.send(WorkerMsg::EndOfSpeech).unwrap();

    assert_eq!(
        recv_event(&event_rx, Duration::from_secs(1)),
        VoiceCaptureEvent::Started
    );
    match recv_event(&event_rx, Duration::from_secs(1)) {
        VoiceCaptureEvent::Saved { path, duration_ms } => {
            assert_eq!(duration_ms, 43); // 344 / 8000 Hz
            let mut reader = hound::WavReader::open(path).unwrap();
            assert_eq!(reader.spec().sample_rate, 8_000);
            let recorded: Vec<i16> = reader.samples::<i16>().collect::<Result<_, _>>().unwrap();
            assert_eq!(recorded, expected);
        }
        other => panic!("expected Saved for v1.0 tail flush, got {other:?}"),
    }
    handle.shutdown();
}

#[test]
fn worker_drains_trailing_packets_after_end_of_speech() {
    let dir = tempfile::tempdir().unwrap();
    let cfg = VoiceCaptureSettings {
        enabled: true,
        output_dir: Some(dir.path().to_path_buf()),
        max_duration_secs: 5,
    };
    let (event_tx, event_rx) = mpsc::channel();
    let handle = spawn_capture_worker(cfg, PathBuf::new(), move |event| {
        let _ = event_tx.send(event);
    });
    let tx = handle.sender();

    tx.send(WorkerMsg::Audio(AudioEvent::Caps {
        version: 0x0100,
        codecs: 0x0002,
        frame_len: 160,
        notify_len: 0,
    }))
    .unwrap();
    tx.send(WorkerMsg::Audio(AudioEvent::SessionStart)).unwrap();

    let head = v10_payload(160 * 4, 21);
    let tail = v10_payload(160 * 2 + 20, 87);
    let mut expected = Vec::new();
    let mut decoder = ImaAdpcmDecoder::default();
    decoder.decode_payload(&head, &mut expected);
    decoder.decode_payload(&tail, &mut expected);
    postprocess(&mut expected, 16_000);

    tx.send(WorkerMsg::Audio(AudioEvent::Packet(head))).unwrap();
    assert_eq!(
        recv_event(&event_rx, Duration::from_secs(1)),
        VoiceCaptureEvent::Started
    );
    tx.send(WorkerMsg::EndOfSpeech).unwrap();
    thread::sleep(Duration::from_millis(30));
    assert!(
        event_rx.try_recv().is_err(),
        "EndOfSpeech must wait for in-flight trailing audio"
    );
    tx.send(WorkerMsg::Audio(AudioEvent::Packet(tail))).unwrap();

    match recv_event(&event_rx, Duration::from_secs(1)) {
        VoiceCaptureEvent::Saved { path, duration_ms } => {
            assert!(TAIL_DRAIN_WINDOW >= Duration::from_millis(30));
            assert_eq!(duration_ms, 122); // 1960 samples / 16000 Hz
            let mut reader = hound::WavReader::open(path).unwrap();
            let recorded: Vec<i16> = reader.samples::<i16>().collect::<Result<_, _>>().unwrap();
            assert_eq!(recorded, expected);
        }
        other => panic!("expected Saved after tail drain, got {other:?}"),
    }
    handle.shutdown();
}

#[test]
fn worker_v10_sync_drops_stale_partial_frame() {
    let dir = tempfile::tempdir().unwrap();
    let cfg = VoiceCaptureSettings {
        enabled: true,
        output_dir: Some(dir.path().to_path_buf()),
        max_duration_secs: 5,
    };
    let (event_tx, event_rx) = mpsc::channel();
    let handle = spawn_capture_worker(cfg, PathBuf::new(), move |event| {
        let _ = event_tx.send(event);
    });
    let tx = handle.sender();

    tx.send(WorkerMsg::Audio(AudioEvent::Caps {
        version: 0x0100,
        codecs: 0x0002,
        frame_len: 160,
        notify_len: 0,
    }))
    .unwrap();
    tx.send(WorkerMsg::Audio(AudioEvent::SessionStart)).unwrap();

    let first = v10_payload(160, 5);
    let mut first_with_stale = first.clone();
    first_with_stale.extend_from_slice(&v10_payload(40, 99));
    tx.send(WorkerMsg::Audio(AudioEvent::Packet(first_with_stale)))
        .unwrap();

    tx.send(WorkerMsg::Audio(AudioEvent::Sync {
        seq: 1,
        predictor: -700,
        step_index: 25,
    }))
    .unwrap();
    let synced = v10_payload(160, 42);
    tx.send(WorkerMsg::Audio(AudioEvent::Packet(synced.clone())))
        .unwrap();
    tx.send(WorkerMsg::EndOfSpeech).unwrap();

    let mut expected = Vec::new();
    ImaAdpcmDecoder::default().decode_payload(&first, &mut expected);
    ImaAdpcmDecoder::new(-700, 25)
        .unwrap()
        .decode_payload(&synced, &mut expected);
    postprocess(&mut expected, 16_000);

    assert_eq!(
        recv_event(&event_rx, Duration::from_secs(1)),
        VoiceCaptureEvent::Started
    );
    match recv_event(&event_rx, Duration::from_secs(1)) {
        VoiceCaptureEvent::Saved { path, .. } => {
            let mut reader = hound::WavReader::open(path).unwrap();
            let recorded: Vec<i16> = reader.samples::<i16>().collect::<Result<_, _>>().unwrap();
            assert_eq!(recorded, expected);
        }
        other => panic!("expected Saved after sync, got {other:?}"),
    }
    handle.shutdown();
}

fn sine_wave(freq_hz: f64, amplitude: f64, sample_rate: u32, samples: usize) -> Vec<i16> {
    (0..samples)
        .map(|i| {
            let t = i as f64 / f64::from(sample_rate);
            ((2.0 * std::f64::consts::PI * freq_hz * t).sin() * amplitude) as i16
        })
        .collect()
}

fn rms(samples: &[i16]) -> f64 {
    let sum: f64 = samples.iter().map(|&s| f64::from(s).powi(2)).sum();
    (sum / samples.len().max(1) as f64).sqrt()
}

#[test]
fn dsp_removes_dc_and_low_frequency_rumble() {
    let mut dc = vec![1000i16; 3200];
    DcHighPassFilter::new(16_000, 70.0).process(&mut dc);
    assert_eq!(dc[0], 0);
    assert!(dc[3199].abs() < 5, "DC bias must decay to zero");

    let mut rumble = sine_wave(30.0, 5000.0, 16_000, 16_000);
    let mut voice_band = sine_wave(200.0, 5000.0, 16_000, 16_000);
    DcHighPassFilter::new(16_000, 70.0).process(&mut rumble);
    DcHighPassFilter::new(16_000, 70.0).process(&mut voice_band);
    let rumble_rms = rms(&rumble[8000..]);
    let voice_rms = rms(&voice_band[8000..]);
    assert!(
        rumble_rms < voice_rms * 0.5,
        "30 Hz rumble must be attenuated >6 dB below 200 Hz voice: {rumble_rms} vs {voice_rms}"
    );
}

#[test]
fn dsp_boosts_consonant_presence_and_tames_nyquist_hiss() {
    let mut low_mid = sine_wave(500.0, 100.0, 16_000, 16_000);
    let mut presence = sine_wave(2800.0, 100.0, 16_000, 16_000);
    let mut near_nyquist = sine_wave(7200.0, 100.0, 16_000, 16_000);
    postprocess(&mut low_mid, 16_000);
    postprocess(&mut presence, 16_000);
    postprocess(&mut near_nyquist, 16_000);

    let low_rms = rms(&low_mid[4000..]);
    let presence_rms = rms(&presence[4000..]);
    let nyquist_rms = rms(&near_nyquist[4000..]);
    assert!(
        presence_rms > low_rms * 1.15,
        "2.8 kHz consonant band should be boosted over 500 Hz: {presence_rms} vs {low_rms}"
    );
    assert!(
        nyquist_rms < presence_rms * 0.8,
        "7.2 kHz hiss should be gentler than 2.8 kHz consonants: {nyquist_rms} vs {presence_rms}"
    );
}

#[test]
fn dsp_levels_quiet_speech_to_target_and_gates_pauses() {
    let sr = 16_000usize;
    let mut clip = sine_wave(440.0, 4.0, sr as u32, sr / 2);
    clip.extend(sine_wave(440.0, 180.0, sr as u32, sr * 3 / 2));
    clip.extend(sine_wave(440.0, 4.0, sr as u32, sr / 2));
    postprocess(&mut clip, sr as u32);

    let speech_rms = rms(&clip[sr..sr * 2]);
    let leading_pause_rms = rms(&clip[..sr / 4]);
    assert!(
        (3000.0..5000.0).contains(&speech_rms),
        "quiet speech should be leveled near -18 dBFS RMS: {speech_rms}"
    );
    assert!(
        leading_pause_rms * 25.0 < speech_rms,
        "pause noise should be expanded down relative to speech: {leading_pause_rms} vs {speech_rms}"
    );

    let mut inter_syllable = sine_wave(440.0, 180.0, sr as u32, sr);
    let mut lcg = 0x9e37_79b9u32;
    inter_syllable.extend((0..sr * 3 / 5).map(|_| {
        lcg = lcg.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        (((lcg >> 8) as f64 / 8_388_608.0 - 1.0) * 25.0).round() as i16
    }));
    inter_syllable.extend(sine_wave(440.0, 180.0, sr as u32, sr));
    postprocess(&mut inter_syllable, sr as u32);
    let mid_noise = rms(&inter_syllable[sr + 1_600..sr + 8_000]);
    let voiced = rms(&inter_syllable[sr / 2..sr]);
    assert!(
        mid_noise < voiced * 0.12,
        "inter-syllable noise must not pump up toward speech loudness: noise={mid_noise} speech={voiced}"
    );
}

#[test]
fn dsp_soft_limits_loud_onsets_without_flat_clipping() {
    let sr = 16_000u32;
    let mut clip = sine_wave(300.0, 150.0, sr, sr as usize * 5 / 2);
    clip.extend(sine_wave(300.0, 18_000.0, sr, sr as usize * 2 / 5));
    postprocess(&mut clip, sr);

    let loud = &clip[sr as usize * 5 / 2 + 3200..];
    let peak = loud.iter().map(|&s| s.abs()).max().unwrap_or(0);
    assert!(
        (12_000..=26_000).contains(&peak),
        "loud onset should be tamed below the rail: {peak}"
    );
    assert!(
        !clip.contains(&i16::MAX) && !clip.contains(&i16::MIN),
        "limiters must never hit hard i16 rails"
    );
}

#[test]
fn dsp_peak_limiter_caps_spikes_and_passes_normal_peaks() {
    use sofadec_platform_linux::voice::dsp::PeakLimiter;
    let sr = 16_000u32;
    let n = sr as usize;
    // Normal speech-like peaks at 9000 plus two outlier spikes at the rail.
    let mut clip = sine_wave(500.0, 9_000.0, sr, n);
    clip[n / 4] = 31_000;
    clip[n / 4 + 3] = -31_000;
    clip[3 * n / 4] = 28_000;
    let before = clip.clone();
    PeakLimiter::new(sr).process(&mut clip);

    for &idx in &[n / 4, 3 * n / 4] {
        let window = &clip[idx - 80..idx + 80];
        let peak = window.iter().map(|&s| s.abs()).max().unwrap_or(0);
        assert!(
            peak <= 26_000,
            "spike near sample {idx} should be capped near the ceiling: {peak}"
        );
    }
    // Away from spikes the delay-shifted output matches the input.
    let quiet = n / 2 - 800..n / 2 + 800;
    let in_rms = rms(&before[quiet.clone()]);
    let out_rms = rms(&clip[quiet]);
    assert!(
        (out_rms - in_rms).abs() < in_rms * 0.03,
        "normal peaks must pass the limiter untouched: in={in_rms} out={out_rms}"
    );
}

fn tone_amplitude(samples: &[i16], sample_rate: u32, freq_hz: f64) -> f64 {
    let n = samples.len().max(2) as f64;
    let (mut re, mut im) = (0.0, 0.0);
    for (i, &s) in samples.iter().enumerate() {
        let window = 0.5 * (1.0 - (2.0 * std::f64::consts::PI * i as f64 / (n - 1.0)).cos());
        let phase = 2.0 * std::f64::consts::PI * freq_hz * i as f64 / f64::from(sample_rate);
        re += f64::from(s) * window * phase.cos();
        im += f64::from(s) * window * phase.sin();
    }
    4.0 * (re * re + im * im).sqrt() / n
}

#[test]
fn dsp_suppresses_plosive_thump_and_air_burst() {
    let sr = 16_000u32;
    let n = sr as usize * 2;
    // Deep male-vowel background: 110 Hz fundamental + harmonics.
    let mut clip: Vec<i16> = (0..n)
        .map(|i| {
            let t = i as f64 / f64::from(sr);
            let pi = std::f64::consts::PI;
            let v = (2.0 * pi * 110.0 * t).sin() * 300.0
                + (2.0 * pi * 220.0 * t).sin() * 150.0
                + (2.0 * pi * 440.0 * t).sin() * 120.0
                + (2.0 * pi * 1210.0 * t).sin() * 60.0;
            v.round() as i16
        })
        .collect();
    // Plosive at 1.0-1.15 s: damped 50 Hz thump + 12 ms 6 kHz air-burst click.
    for (offset, sample) in clip.iter_mut().skip(sr as usize).take(2_400).enumerate() {
        let pop_t = offset as f64 / f64::from(sr);
        let pi = std::f64::consts::PI;
        let thump = (2.0 * pi * 50.0 * pop_t).sin() * (-pop_t / 0.030).exp() * 9_000.0;
        let air = if pop_t < 0.012 {
            (2.0 * pi * 6_000.0 * pop_t).sin() * 6_000.0
        } else {
            0.0
        };
        *sample = (f64::from(*sample) + thump + air)
            .round()
            .clamp(f64::from(i16::MIN), f64::from(i16::MAX)) as i16;
    }
    let before = clip.clone();
    PopSuppressor::new(sr).process(&mut clip);

    // Deep vowel outside the burst must pass through untouched (no pumping).
    let vowel_win = sr as usize / 2..sr as usize / 2 + 1_600;
    let vowel_in = rms(&before[vowel_win.clone()]);
    let vowel_out = rms(&clip[vowel_win.clone()]);
    assert!(
        (vowel_out - vowel_in).abs() < vowel_in * 0.03,
        "110 Hz vowel must not be ducked: in={vowel_in} out={vowel_out}"
    );

    // Output is FIR-delayed by 256 samples; skip the 1.5 ms ducking attack.
    let burst_win = sr as usize + 560..sr as usize + 2_080;
    let thump_out = tone_amplitude(&clip[burst_win.clone()], sr, 50.0);
    assert!(
        thump_out < 1_200.0,
        "50 Hz plosive thump should be ducked by >17 dB: {thump_out}"
    );

    // The output is delayed by 256 samples, so compare against the equally
    // delayed unducked reference (the full-strength early click, not the
    // decayed tail sitting at the same output indices in the input).
    let click_win = sr as usize + 256..sr as usize + 376;
    let click_ref = click_win
        .clone()
        .map(|i| if i >= 256 { before[i - 256] } else { 0 })
        .map(|s| s.abs())
        .max()
        .unwrap_or(0);
    let click_out = clip[click_win].iter().map(|&s| s.abs()).max().unwrap_or(0);
    assert!(
        i32::from(click_out) * 2 <= i32::from(click_ref),
        "wideband air burst should be ducked by >=6 dB: {click_ref} -> {click_out}"
    );

    // ~0.45 s after the burst the smooth release is back within 5%.
    let tail_win = sr as usize + 9_600..sr as usize + 11_200;
    let tail_in = rms(&before[tail_win.clone()]);
    let tail_out = rms(&clip[tail_win.clone()]);
    assert!(
        (tail_out - tail_in).abs() < tail_in * 0.05,
        "speech after the burst must fully recover: in={tail_in} out={tail_out}"
    );
}

#[test]
fn dsp_suppresses_short_plosive_front_before_it_exits_lookahead() {
    let sr = 16_000u32;
    let n = sr as usize * 2;
    let mut clip: Vec<i16> = (0..n)
        .map(|i| {
            let t = i as f64 / f64::from(sr);
            let pi = std::f64::consts::PI;
            let v = (2.0 * pi * 113.0 * t).sin() * 400.0 + (2.0 * pi * 226.0 * t).sin() * 200.0;
            v.round() as i16
        })
        .collect();
    // 10 ms pressure pop right on top of a voiced syllable (slow sub-band
    // baseline is already charged, so only the 16 ms lookahead + 0.5 ms fast
    // envelope can duck the very first milliseconds).
    let pop_start = sr as usize + 1_600;
    for (offset, sample) in clip.iter_mut().skip(pop_start).take(160).enumerate() {
        let t = offset as f64 / f64::from(sr);
        let thump = (2.0 * std::f64::consts::PI * 55.0 * t).sin() * (-t / 0.004).exp() * 14_000.0;
        *sample = (f64::from(*sample) + thump).round() as i16;
    }
    let before = clip.clone();
    PopSuppressor::new(sr).process(&mut clip);

    let front = pop_start + 256..pop_start + 416;
    let in_peak = before[front.clone()]
        .iter()
        .map(|&s| s.abs())
        .max()
        .unwrap();
    let out_peak = clip[front].iter().map(|&s| s.abs()).max().unwrap();
    assert!(
        i32::from(out_peak) * 2 < i32::from(in_peak),
        "10 ms plosive front must already be ducked when exiting lookahead: {in_peak} -> {out_peak}"
    );
}

#[test]
fn dsp_deesser_softens_sibilance_without_ducking_vowels() {
    let sr = 16_000u32;
    let n = sr as usize * 2;
    let mut clip: Vec<i16> = (0..n)
        .map(|i| {
            let t = i as f64 / f64::from(sr);
            let mut v = (2.0 * std::f64::consts::PI * 1_000.0 * t).sin() * 2_000.0;
            if (sr as usize..sr as usize + 1_600).contains(&i) {
                v += (2.0 * std::f64::consts::PI * 3_200.0 * t).sin() * 7_000.0
                    + (2.0 * std::f64::consts::PI * 5_500.0 * t).sin() * 6_000.0;
            }
            v.round() as i16
        })
        .collect();
    let before = clip.clone();
    DeEsser::new(sr).process(&mut clip);

    // Output is FIR-delayed by 64 samples; skip the 1 ms de-esser attack.
    let burst_win = sr as usize + 160..sr as usize + 1_600;
    for freq in [3_200.0, 5_500.0] {
        let sibilant_in = tone_amplitude(&before[burst_win.clone()], sr, freq);
        let sibilant_out = tone_amplitude(&clip[burst_win.clone()], sr, freq);
        assert!(
            sibilant_out < sibilant_in * 0.75,
            "{freq} Hz sibilant burst should be softened by >2.5 dB: {sibilant_in} -> {sibilant_out}"
        );
    }
    let vowel_in = tone_amplitude(&before[burst_win.clone()], sr, 1_000.0);
    let vowel_out = tone_amplitude(&clip[burst_win], sr, 1_000.0);
    assert!(
        (vowel_out - vowel_in).abs() < vowel_in * 0.05,
        "1 kHz vowel must survive de-essing: in={vowel_in} out={vowel_out}"
    );
}

#[test]
fn dsp_tames_overload_blasts_and_recovers() {
    let sr = 16_000u32;
    let n = sr as usize * 2;
    // Deep-voiced vowel with a loud clipped blast at 1.0-1.3 s (AGC overload:
    // same 113 Hz fundamental + harmonics, driven to the rails).
    let mut clip: Vec<i16> = (0..n)
        .map(|i| {
            let t = i as f64 / f64::from(sr);
            let pi = std::f64::consts::PI;
            let amp = if (sr as usize..sr as usize + 4_800).contains(&i) {
                26_000.0
            } else {
                3_000.0
            };
            let v = (2.0 * pi * 113.0 * t).sin() * amp
                + (2.0 * pi * 226.0 * t).sin() * amp * 0.5
                + (2.0 * pi * 339.0 * t).sin() * amp * 0.3;
            v.round().clamp(f64::from(i16::MIN), f64::from(i16::MAX)) as i16
        })
        .collect();
    postprocess(&mut clip, sr);

    // The blast must be tamed well below the limiter rail (skip 30 ms attack).
    let blast_peak = clip[sr as usize + 480..sr as usize + 4_800]
        .iter()
        .map(|&s| s.abs())
        .max()
        .unwrap_or(0);
    assert!(
        blast_peak < 16_000,
        "overload blast should be ducked far below the rail: {blast_peak}"
    );
    // The quiet vowel before the blast keeps its leveled body (makeup ~2x on
    // 3000 amp -> ~6000 peak), and the recovery after the blast is complete.
    let pre = rms(&clip[sr as usize / 2..sr as usize / 2 + 1_600]);
    let post = rms(&clip[n - 3_200..n - 1_600]);
    assert!(
        (pre - post).abs() < pre * 0.10,
        "vowel level must recover after the blast: pre={pre} post={post}"
    );
}

#[test]
fn dsp_noise_suppressor_cleans_stationary_hiss() {
    use sofadec_platform_linux::voice::noise::NoiseSuppressor;
    let sr = 16_000u32;
    let n = sr as usize * 2;
    // 1 kHz tone in the middle half, pink-like noise everywhere.
    let mut clip = vec![0i16; n];
    let mut rng_state = 0x1234_5678u32;
    let (mut b0, mut b1, mut b2) = (0.0f64, 0.0, 0.0);
    for (i, sample) in clip.iter_mut().enumerate() {
        rng_state = rng_state
            .wrapping_mul(1_664_525)
            .wrapping_add(1_013_904_223);
        let white = (rng_state >> 8) as f64 / 8_388_608.0 - 1.0;
        b0 = 0.99765 * b0 + white * 0.099_046;
        b1 = 0.963 * b1 + white * 0.296_516_4;
        b2 = 0.57 * b2 + white * 1.052_691_3;
        let pink = (b0 + b1 + b2 + white * 0.1848) * 0.05;
        let tone = if (n / 4..3 * n / 4).contains(&i) {
            (2.0 * std::f64::consts::PI * 1_000.0 * i as f64 / f64::from(sr)).sin() * 4_000.0
        } else {
            0.0
        };
        *sample = (tone + pink * 300.0).round() as i16;
    }
    let noise_before = rms(&clip[..n / 8]);
    let tone_before = tone_amplitude(&clip[n / 2..n / 2 + 1_600], sr, 1_000.0);
    NoiseSuppressor::new().process(&mut clip, sr);
    let noise_after = rms(&clip[..n / 8]);
    let tone_after = tone_amplitude(&clip[n / 2..n / 2 + 1_600], sr, 1_000.0);
    assert!(
        noise_after < noise_before * 0.55,
        "stationary noise should drop by >5 dB: {noise_before} -> {noise_after}"
    );
    assert!(
        tone_after > tone_before * 0.8,
        "speech tone must survive suppression: {tone_before} -> {tone_after}"
    );
}

#[test]
fn dsp_edge_fades_attenuate_press_and_release_clunks() {
    let sr = 16_000u32;
    let mut clip = sine_wave(500.0, 5_000.0, sr, sr as usize * 2);
    postprocess(&mut clip, sr);

    let steady = clip[sr as usize..sr as usize + 1_600]
        .iter()
        .map(|&s| s.abs())
        .max()
        .unwrap_or(0);
    let head = clip[..160].iter().map(|&s| s.abs()).max().unwrap_or(0);
    let tail = clip[clip.len() - 160..]
        .iter()
        .map(|&s| s.abs())
        .max()
        .unwrap_or(0);
    assert!(
        i32::from(head) * 3 < i32::from(steady),
        "first 10 ms should be faded in (press clunk guard): head={head} steady={steady}"
    );
    assert!(
        i32::from(tail) * 20 < i32::from(steady),
        "last 10 ms should be faded out (release clunk guard): tail={tail} steady={steady}"
    );
}
