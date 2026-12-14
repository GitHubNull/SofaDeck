use std::collections::{HashMap, HashSet};

use sofadec_platform::TextInjector;
use sofadec_platform_linux::x11_text::{
    KeyAction, UNICODE_KEYSYM_BASE, XK_RETURN, XK_TAB, find_free_keycodes, plan_text,
    plan_text_with_scratch, select_scratch_keycodes, unicode_keysym, unshifted_keycode_map,
};

#[test]
fn unicode_keysym_handles_ascii_controls_and_multilingual() {
    assert_eq!(unicode_keysym('a'), 0x61);
    assert_eq!(unicode_keysym(' '), 0x20);
    assert_eq!(unicode_keysym('~'), 0x7e);
    assert_eq!(unicode_keysym('\n'), XK_RETURN);
    assert_eq!(unicode_keysym('\r'), XK_RETURN);
    assert_eq!(unicode_keysym('\t'), XK_TAB);
    assert_eq!(unicode_keysym('中'), UNICODE_KEYSYM_BASE | 0x4e2d);
    assert_eq!(unicode_keysym('é'), UNICODE_KEYSYM_BASE | 0x00e9);
    assert_eq!(unicode_keysym('🎉'), UNICODE_KEYSYM_BASE | 0x1f389);
}

#[test]
fn find_free_keycodes_selects_only_fully_zero_rows() {
    let keysyms = [65, 0, 0, 0, 66, 0, 0, 0, 0, 0];
    assert_eq!(find_free_keycodes(8, 2, &keysyms, 4), vec![9, 11, 12]);
    assert_eq!(find_free_keycodes(8, 2, &keysyms, 1), vec![9]);
    assert_eq!(find_free_keycodes(8, 1, &keysyms, 4), vec![9, 10, 11, 13]);
    assert!(find_free_keycodes(8, 2, &[65, 97, 66, 0], 4).is_empty());
}

#[test]
fn unshifted_keycode_map_uses_first_column_and_keeps_first_match() {
    let keysyms = [65, 97, 0, 0, 66, 0, 65, 0];
    let map: HashMap<_, _> = unshifted_keycode_map(8, 2, &keysyms);
    assert_eq!(map.get(&65), Some(&8));
    assert_eq!(map.get(&97), None, "shifted level must not be used");
    assert_eq!(map.get(&66), Some(&10));
    assert_eq!(map.len(), 2);
}

#[test]
fn plan_text_reuses_existing_ascii_and_cycles_scratch_for_unicode() {
    let mut keysyms = vec![0u32; 48 * 2];
    keysyms[30 * 2] = 0x61;
    keysyms[31 * 2] = 0x62;
    keysyms[36 * 2] = XK_RETURN;
    let min = 8;

    assert_eq!(plan_text("", min, 2, &keysyms).unwrap(), vec![]);
    let plan = plan_text("ab中\n日", min, 2, &keysyms).unwrap();
    assert_eq!(plan[0], KeyAction::Existing(38));
    assert_eq!(plan[1], KeyAction::Existing(39));
    assert_eq!(
        plan[2],
        KeyAction::Remap {
            keycode: 8,
            keysym: UNICODE_KEYSYM_BASE | 0x4e2d,
        }
    );
    assert_eq!(plan[3], KeyAction::Existing(44));
    assert_eq!(
        plan[4],
        KeyAction::Remap {
            keycode: 9,
            keysym: UNICODE_KEYSYM_BASE | 0x65e5,
        }
    );
}

#[test]
fn select_scratch_prefers_free_then_borrows_high_non_modifier_unpressed() {
    let mut keysyms = vec![0x61u32; 16];
    keysyms[2] = 0;
    keysyms[7] = 0;
    keysyms[15] = 0;
    let mut pressed = [0u8; 32];
    pressed[1] |= 1 << 2; // keycode 10 is physically held
    let protected = HashSet::from([12u8]); // keycode 12 provides text's unshifted keysym
    let modifiers = [13u8, 14];

    let chosen = select_scratch_keycodes(8, 1, &keysyms, &pressed, &modifiers, &protected, 4);
    assert_eq!(chosen, vec![15, 23, 22, 21]);

    let none = select_scratch_keycodes(
        8,
        1,
        &keysyms,
        &[0xff; 32],
        &[8, 9, 11, 12, 13, 14, 15],
        &protected,
        4,
    );
    assert!(none.is_empty(), "all keys pressed/modifier/protected");
}

#[test]
fn full_keymap_borrows_scratch_and_repeated_chars_share_keycode() {
    let full = vec![0x62u32; 8];
    let chosen = select_scratch_keycodes(8, 1, &full, &[0; 32], &[], &HashSet::new(), 4);
    assert_eq!(chosen, vec![15, 14, 13, 12]);

    let plan = plan_text_with_scratch("中中a文", 8, 1, &full, &chosen).unwrap();
    assert_eq!(
        plan,
        vec![
            KeyAction::Remap {
                keycode: 15,
                keysym: UNICODE_KEYSYM_BASE | 0x4e2d,
            },
            KeyAction::Remap {
                keycode: 15,
                keysym: UNICODE_KEYSYM_BASE | 0x4e2d,
            },
            KeyAction::Remap {
                keycode: 14,
                keysym: 0x61,
            },
            KeyAction::Remap {
                keycode: 13,
                keysym: UNICODE_KEYSYM_BASE | 0x6587,
            },
        ]
    );

    let single = plan_text_with_scratch("中文a文", 8, 1, &full, &[15]).unwrap();
    assert_eq!(
        single,
        vec![
            KeyAction::Remap {
                keycode: 15,
                keysym: UNICODE_KEYSYM_BASE | 0x4e2d,
            },
            KeyAction::Remap {
                keycode: 15,
                keysym: UNICODE_KEYSYM_BASE | 0x6587,
            },
            KeyAction::Remap {
                keycode: 15,
                keysym: 0x61,
            },
            KeyAction::Remap {
                keycode: 15,
                keysym: UNICODE_KEYSYM_BASE | 0x6587,
            },
        ]
    );
    assert_eq!(
        plan_text_with_scratch("b中", 8, 1, &full, &[15]).unwrap(),
        vec![
            KeyAction::Existing(8),
            KeyAction::Remap {
                keycode: 15,
                keysym: UNICODE_KEYSYM_BASE | 0x4e2d,
            },
        ]
    );
    assert!(plan_text_with_scratch("中", 8, 1, &full, &[]).is_err());
}

#[test]
fn consecutive_unicode_remaps_use_distinct_keycodes_within_scratch_batch() {
    let keysyms = vec![0u32; 16];
    let plan = plan_text("语音输入延迟测试abc中文", 8, 1, &keysyms).unwrap();
    let remaps: Vec<u8> = plan
        .iter()
        .filter_map(|action| match action {
            KeyAction::Remap { keycode, .. } => Some(*keycode),
            KeyAction::Existing(_) => None,
        })
        .collect();
    assert_eq!(
        remaps,
        vec![8, 9, 10, 11, 8, 9, 10, 11, 8, 9, 10, 11, 8],
        "remaps must round-robin across the 4 scratch keycodes"
    );
    for batch in remaps.chunks(4) {
        let unique: HashSet<_> = batch.iter().collect();
        assert_eq!(
            unique.len(),
            batch.len(),
            "batched remaps must never overwrite an untapped keycode: {batch:?}"
        );
    }
}

#[test]
#[ignore = "requires a live X11 session; types only into an isolated self-focused window"]
fn live_x11_repeated_sentences_leave_keymap_untouched() {
    use x11rb::connection::Connection;
    use x11rb::protocol::xproto::{
        ConnectionExt, CreateWindowAux, EventMask, InputFocus, WindowClass,
    };
    use x11rb::wrapper::ConnectionExt as _;

    let (conn, screen_num) = x11rb::rust_connection::RustConnection::connect(None).unwrap();
    let screen = &conn.setup().roots[screen_num];
    let win = conn.generate_id().unwrap();
    conn.create_window(
        screen.root_depth,
        win,
        screen.root,
        0,
        0,
        160,
        40,
        0,
        WindowClass::INPUT_OUTPUT,
        screen.root_visual,
        &CreateWindowAux::new()
            .override_redirect(1)
            .event_mask(EventMask::KEY_PRESS),
    )
    .unwrap();
    conn.map_window(win).unwrap();
    conn.set_input_focus(InputFocus::PARENT, win, 0u32).unwrap();
    conn.sync().unwrap();
    let focused = conn.get_input_focus().unwrap().reply().unwrap().focus;
    if focused != win {
        conn.destroy_window(win).unwrap();
        conn.flush().unwrap();
        eprintln!("skipping: another client holds X11 focus ({focused:#x})");
        return;
    }

    let min = conn.setup().min_keycode;
    let count = conn.setup().max_keycode - min + 1;
    let snapshot = || {
        let reply = conn
            .get_keyboard_mapping(min, count)
            .unwrap()
            .reply()
            .unwrap();
        (reply.keysyms_per_keycode, reply.keysyms)
    };
    let before = snapshot();

    let mut injector = sofadec_platform_linux::x11_text::X11TextInjector::connect().unwrap();
    for sentence in ["你好世界", "第二句也能正常上屏，不会报没有空闲键码。"]
    {
        let (stride, keysyms) = snapshot();
        let existing = unshifted_keycode_map(min, stride, &keysyms);
        let mut protected = HashSet::new();
        let mut needed_unique = Vec::new();
        for ch in sentence.chars() {
            let keysym = unicode_keysym(ch);
            if let Some(&kc) = existing.get(&keysym) {
                protected.insert(kc);
            } else if !needed_unique.contains(&keysym) {
                needed_unique.push(keysym);
            }
        }
        let pressed = conn.query_keymap().unwrap().reply().unwrap().keys;
        let modifiers = conn
            .get_modifier_mapping()
            .unwrap()
            .reply()
            .unwrap()
            .keycodes;
        let scratch = select_scratch_keycodes(
            min,
            stride,
            &keysyms,
            &pressed,
            &modifiers,
            &protected,
            4usize.min(needed_unique.len()),
        );
        let plan = plan_text_with_scratch(sentence, min, stride, &keysyms, &scratch).unwrap();
        let expected_keycodes: Vec<u8> = plan
            .iter()
            .map(|action| match action {
                KeyAction::Existing(kc) | KeyAction::Remap { keycode: kc, .. } => *kc,
            })
            .collect();

        injector.type_text(sentence).unwrap();
        conn.sync().unwrap();
        let mut pressed_keycodes = Vec::new();
        while let Ok(Some(ev)) = conn.poll_for_event() {
            if let x11rb::protocol::Event::KeyPress(kp) = ev {
                assert_eq!(kp.event, win);
                pressed_keycodes.push(kp.detail);
            }
        }
        assert_eq!(pressed_keycodes, expected_keycodes);
    }
    drop(injector);
    assert_eq!(snapshot(), before, "keymap must be restored after typing");

    conn.destroy_window(win).unwrap();
    conn.flush().unwrap();
}
