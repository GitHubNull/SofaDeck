use sofadec_core::ButtonId;
use sofadec_platform::OutKey;
use sofadec_platform_linux::{KeycodeTable, MAX_X11_SAFE_EVDEV_CODE, out_key_code};

#[test]
fn chromecast_voice_remote_hardware_codes_map_to_logical_buttons() {
    let table = KeycodeTable::builtin();
    let cases = [
        (103, ButtonId::Up),
        (108, ButtonId::Down),
        (105, ButtonId::Left),
        (106, ButtonId::Right),
        (353, ButtonId::Ok),
        (28, ButtonId::Ok),
        (152, ButtonId::Power),
        (158, ButtonId::Back),
        (172, ButtonId::Home),
        (164, ButtonId::PlayPause),
        (115, ButtonId::VolumeUp),
        (114, ButtonId::VolumeDown),
        (113, ButtonId::VolumeMute),
        (377, ButtonId::Tv),
        (217, ButtonId::Mic),
        (588, ButtonId::Youtube),
        (589, ButtonId::Netflix),
    ];
    for (code, expected) in cases {
        assert_eq!(
            table.lookup(code),
            Some(expected),
            "evdev code {code} should map to {expected:?}"
        );
    }
    // 2026-12-13 hardware capture: ▣ input-source emits KEY_TV (377); KEY_PROG1 (148)
    // and KEY_KBDILLUMUP (230) are not emitted by any physical key on 18d1:9450.
    assert_eq!(table.lookup(377), Some(ButtonId::Tv));
    assert_eq!(table.lookup(148), None);
    assert_eq!(table.lookup(230), None);
}

#[test]
fn all_injectable_out_keys_stay_within_x11_safe_range() {
    for key in OutKey::ALL {
        let code = out_key_code(*key);
        assert!(
            code <= MAX_X11_SAFE_EVDEV_CODE,
            "{key:?} code {code} exceeds X11 safe limit {MAX_X11_SAFE_EVDEV_CODE}"
        );
    }
    assert!(KeycodeTable::builtin().lookup(353).is_some());
    assert!(out_key_code(OutKey::Left) <= MAX_X11_SAFE_EVDEV_CODE);
    assert!(out_key_code(OutKey::Right) <= MAX_X11_SAFE_EVDEV_CODE);
}
