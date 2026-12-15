use std::time::{Duration, Instant};

use sofadec_platform_linux::atvv::{
    AtvvCaps, VoiceKeyEvent, mic_close_command, mic_keepalive_command, mic_open_command,
    parse_audio_start, parse_audio_sync, parse_caps_resp, parse_ctl_event,
};
use sofadec_platform_linux::atvv_mic::{AtvvMicController, KEEPALIVE_INTERVAL, VoiceDeviceCommand};

#[test]
fn start_search_maps_to_press() {
    assert_eq!(parse_ctl_event(&[0x08]), Some(VoiceKeyEvent::Pressed));
}

#[test]
fn audio_stop_maps_to_release_in_both_protocol_versions() {
    assert_eq!(parse_ctl_event(&[0x00]), Some(VoiceKeyEvent::Released));
    assert_eq!(
        parse_ctl_event(&[0x00, 0x00]),
        Some(VoiceKeyEvent::Released)
    );
    assert_eq!(
        parse_ctl_event(&[0x00, 0x02]),
        Some(VoiceKeyEvent::Released)
    );
    assert_eq!(parse_ctl_event(&[0x00, 0x01]), None);
    assert_eq!(parse_ctl_event(&[0x00, 0x02, 0x00]), None);
}

#[test]
fn session_plumbing_is_not_a_key_event() {
    assert_eq!(parse_ctl_event(&[0x04, 0x03, 0x02, 0x00]), None); // AUDIO_START
    assert_eq!(
        parse_ctl_event(&[0x0a, 0x02, 0x00, 0x01, 0x00, 0x00, 0x00]),
        None
    ); // AUDIO_SYNC
    assert_eq!(
        parse_ctl_event(&[0x0b, 0x01, 0x00, 0x02, 0x03, 0x00, 0xf0]),
        None
    ); // GET_CAPS_RESP v1.0
    assert_eq!(parse_ctl_event(&[]), None);
    assert_eq!(parse_ctl_event(&[0x08, 0x00]), None);
}

#[test]
fn caps_resp_parses_v04_big_endian_fields() {
    assert_eq!(
        parse_caps_resp(&[0x0b, 0x00, 0x01, 0x00, 0x02, 0x00, 0x86, 0x00, 0x14]),
        Some(AtvvCaps {
            version: 0x0001,
            codecs: 0x0002,
            frame_len: 134,
            notify_len: 20,
        })
    );
    assert_eq!(
        parse_caps_resp(&[0x0b, 0x00, 0x04, 0x00, 0x01, 0x00, 0x86, 0x00, 0x14]),
        Some(AtvvCaps {
            version: 0x0004,
            codecs: 0x0001,
            frame_len: 134,
            notify_len: 20,
        })
    );
}

#[test]
fn caps_resp_parses_v10_layout_and_ignores_trailing_bytes() {
    let chromecast_v10 = [0x0b, 0x01, 0x00, 0x02, 0x03, 0x00, 0xf0, 0x01, 0x00, 0x1a];
    let caps = parse_caps_resp(&chromecast_v10).expect("Chromecast v1.0 CAPS_RESP");
    assert_eq!(
        caps,
        AtvvCaps {
            version: 0x0100,
            codecs: 0x0002,
            frame_len: 240,
            notify_len: 0,
        }
    );
    assert!(caps.is_v10());
    assert_eq!(caps.codec_id(), 0x02);

    let minimal = [0x0b, 0x01, 0x00, 0x01, 0x01, 0x00, 0x14];
    let caps = parse_caps_resp(&minimal).expect("7-byte v1.0 CAPS_RESP");
    assert!(caps.is_v10());
    assert_eq!(caps.codecs, 0x0001);
    assert_eq!(caps.frame_len, 20);
    assert_eq!(caps.codec_id(), 0x01);
}

#[test]
fn caps_resp_rejects_invalid_or_truncated_frames() {
    assert_eq!(parse_caps_resp(&[0x04]), None);
    assert_eq!(
        parse_caps_resp(&[0x0b, 0x00, 0x01, 0x00, 0x02, 0x00, 0x86]),
        None
    );
    assert_eq!(
        parse_caps_resp(&[0x0b, 0x00, 0x01, 0x00, 0x02, 0x00, 0x03, 0x00, 0x14]),
        None
    );
    assert_eq!(parse_caps_resp(&[0x0b, 0x01, 0x00, 0x02, 0x03, 0x00]), None);
    assert_eq!(
        parse_caps_resp(&[0x0b, 0x01, 0x00, 0x02, 0x03, 0x00, 0x00]),
        None
    );
}

#[test]
fn audio_sync_parses_sequence_predictor_and_step_index() {
    assert_eq!(
        parse_audio_sync(&[0x0a, 0x02, 0x00, 0x07, 0xfe, 0x0c, 0x18]),
        Some((7, -500, 24))
    );
    assert_eq!(
        parse_audio_sync(&[0x0a, 0x02, 0x00, 0x07, 0x00, 0x00, 89]),
        None
    );
    assert_eq!(
        parse_audio_sync(&[0x0a, 0x02, 0x00, 0x07, 0x00, 0x00]),
        None
    );
    assert_eq!(
        parse_audio_sync(&[0x04, 0x03, 0x02, 0x00, 0x00, 0x00, 0x00]),
        None
    );
}

#[test]
fn v04_mic_open_selects_codec_identifier() {
    let c16 = parse_caps_resp(&[0x0b, 0x00, 0x04, 0x00, 0x02, 0x00, 0x86, 0x00, 0x14]).unwrap();
    let c8 = parse_caps_resp(&[0x0b, 0x00, 0x04, 0x00, 0x01, 0x00, 0x86, 0x00, 0x14]).unwrap();
    assert_eq!(mic_open_command(&c16), [0x0c, 0x00, 0x02]);
    assert_eq!(mic_open_command(&c8), [0x0c, 0x00, 0x01]);
    assert_eq!(mic_close_command(&c16, 7), [0x0d]);
    assert_eq!(mic_keepalive_command(&c16, 7), None);
}

fn chromecast_caps() -> AtvvCaps {
    parse_caps_resp(&[0x0b, 0x01, 0x00, 0x02, 0x03, 0x00, 0xa0, 0x01, 0x00]).unwrap()
}

#[test]
fn v10_mic_commands_and_audio_start_parsing() {
    let caps = chromecast_caps();
    assert_eq!(mic_open_command(&caps), [0x0c, 0x00]);
    assert_eq!(mic_close_command(&caps, 0), [0x0d, 0x00]);
    assert_eq!(mic_close_command(&caps, 200), [0x0d, 200]);
    assert_eq!(mic_keepalive_command(&caps, 200), Some([0x0e, 200]));

    assert_eq!(parse_audio_start(&[0x04, 0x03, 0x02, 0x07]), Some((3, 7)));
    assert_eq!(parse_audio_start(&[0x04, 0x00, 0x02, 0x00]), Some((0, 0)));
    assert_eq!(parse_audio_start(&[0x04]), Some((0, 0)));
    assert_eq!(parse_audio_start(&[0x08]), None);
}

#[test]
fn mic_controller_reopens_after_htt_stop_and_sends_keepalive() {
    let t0 = Instant::now();
    let mut ctl = AtvvMicController::default();
    ctl.set_caps(chromecast_caps());

    assert_eq!(ctl.on_control(&[0x04, 0x03, 0x02, 0x05], t0), None);
    assert_eq!(ctl.on_command(VoiceDeviceCommand::OpenMic, t0), None);

    assert_eq!(
        ctl.on_control(&[0x00, 0x02], t0),
        Some(vec![0x0c, 0x00]),
        "active latched stream reopens immediately on stop"
    );
    assert_eq!(ctl.on_command(VoiceDeviceCommand::OpenMic, t0), None);

    assert_eq!(ctl.on_control(&[0x04, 0x00, 0x02, 0x00], t0), None);
    assert_eq!(ctl.on_command(VoiceDeviceCommand::OpenMic, t0), None);

    let active = t0 + Duration::from_secs(20);
    assert_eq!(
        ctl.tick(t0 + KEEPALIVE_INTERVAL - Duration::from_millis(1), active),
        None
    );
    assert_eq!(
        ctl.tick(t0 + KEEPALIVE_INTERVAL, active),
        Some([0x0e, 0x00])
    );
    assert_eq!(ctl.tick(t0 + KEEPALIVE_INTERVAL, active), None);
    assert_eq!(
        ctl.tick(t0 + Duration::from_secs(45), t0 + Duration::from_secs(40)),
        None,
        "stale audio must not trigger keepalive"
    );

    assert_eq!(
        ctl.on_command(VoiceDeviceCommand::CloseMic, t0),
        Some(vec![0x0d, 0x00])
    );
    assert_eq!(ctl.on_command(VoiceDeviceCommand::CloseMic, t0), None);
}

#[test]
fn mic_controller_cancels_inflight_open_and_reopens_dropped_latch() {
    let t0 = Instant::now();
    let mut ctl = AtvvMicController::default();
    ctl.set_caps(chromecast_caps());

    assert_eq!(
        ctl.on_command(VoiceDeviceCommand::OpenMic, t0),
        Some(vec![0x0c, 0x00])
    );
    assert_eq!(
        ctl.on_command(VoiceDeviceCommand::CloseMic, t0),
        Some(vec![0x0d, 0x00])
    );
    assert_eq!(
        ctl.on_control(&[0x04, 0x00, 0x02, 0x00], t0),
        Some(vec![0x0d, 0x00]),
        "late reply to a cancelled software open must be closed immediately"
    );

    assert_eq!(
        ctl.on_command(VoiceDeviceCommand::OpenMic, t0),
        Some(vec![0x0c, 0x00])
    );
    assert_eq!(ctl.on_control(&[0x04, 0x00, 0x02, 0x00], t0), None);
    assert_eq!(ctl.on_control(&[0x00, 0x02], t0), Some(vec![0x0c, 0x00]));
    assert_eq!(
        ctl.on_command(VoiceDeviceCommand::OpenMic, t0),
        None,
        "latched session already reopened when the device dropped the software stream"
    );
}

#[test]
fn mic_controller_reopens_immediately_when_latched_stream_stops() {
    let t0 = Instant::now();
    let mut ctl = AtvvMicController::default();
    ctl.set_caps(chromecast_caps());

    assert_eq!(
        ctl.on_command(VoiceDeviceCommand::OpenMic, t0),
        Some(vec![0x0c, 0x00])
    );
    assert_eq!(ctl.on_control(&[0x04, 0x00, 0x02, 0x00], t0), None);

    assert_eq!(
        ctl.on_control(&[0x00, 0x01], t0 + Duration::from_secs(1)),
        Some(vec![0x0c, 0x00]),
        "device timeout (reason 1) while latched must immediately re-send MIC_OPEN"
    );
    assert_eq!(ctl.on_control(&[0x04, 0x00, 0x02, 0x00], t0), None);
    assert_eq!(
        ctl.on_control(&[0x00, 0x00], t0 + Duration::from_secs(2)),
        Some(vec![0x0c, 0x00]),
        "unexpected stop while still latched must immediately re-send MIC_OPEN"
    );

    assert_eq!(
        ctl.on_command(VoiceDeviceCommand::CloseMic, t0 + Duration::from_secs(3)),
        Some(vec![0x0d, 0x00])
    );
    assert_eq!(
        ctl.on_control(&[0x00, 0x01], t0 + Duration::from_secs(4)),
        None,
        "after CloseMic a device stop must not reopen the microphone"
    );
}
