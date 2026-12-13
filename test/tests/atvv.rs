use sofadec_platform_linux::atvv::{VoiceKeyEvent, parse_ctl_event};

#[test]
fn start_search_maps_to_press() {
    assert_eq!(parse_ctl_event(&[0x08]), Some(VoiceKeyEvent::Pressed));
}

#[test]
fn audio_stop_maps_to_release() {
    assert_eq!(parse_ctl_event(&[0x00]), Some(VoiceKeyEvent::Released));
}

#[test]
fn session_plumbing_is_not_a_key_event() {
    assert_eq!(parse_ctl_event(&[0x04]), None); // AUDIO_START
    assert_eq!(parse_ctl_event(&[0x0a, 0x00, 0x00]), None); // frame sync
    assert_eq!(
        parse_ctl_event(&[0x0b, 0x00, 0x01, 0x00, 0x02, 0x00, 0x86, 0x00, 0x14]),
        None
    ); // GET_CAPS_RESP
    assert_eq!(parse_ctl_event(&[]), None);
    assert_eq!(parse_ctl_event(&[0x08, 0x00]), None);
}
