use std::collections::BTreeMap;
use std::time::{Duration, Instant};

use sofadec_core::{
    Action, ActionError, ButtonId, ConfigStore, DEFAULT_TAP_MAX, SettingsDoc, VoiceGestureDecision,
    VoiceGestureLatch, VoiceGestureState, VoiceMode, VoiceSlotSettings,
};
use sofadec_engine::{VoiceSessionCoordinator, VoiceSessionEffect, VoiceSessionState};
use sofadec_platform::VoiceCaptureEvent;

fn enabled_slot(mode: VoiceMode, latch: bool) -> VoiceSlotSettings {
    VoiceSlotSettings {
        enabled: true,
        mode,
        latch,
    }
}

fn settings_with(slots: &[(ButtonId, VoiceSlotSettings)]) -> SettingsDoc {
    let mut doc = SettingsDoc::with_current_version();
    for (button, slot) in slots {
        doc.voice_slots.insert(*button, *slot);
    }
    doc.normalize();
    doc
}

#[test]
fn latch_short_press_latches_and_second_press_closes() {
    let t0 = Instant::now();
    let mut latch = VoiceGestureLatch::default();
    assert_eq!(DEFAULT_TAP_MAX, Duration::from_millis(550));
    assert_eq!(latch.state(), VoiceGestureState::Idle);
    assert!(!latch.is_active());
    assert!(!latch.is_latched());

    assert_eq!(
        latch.on_release(t0, true),
        VoiceGestureDecision::Ignore,
        "bare release without press must be ignored"
    );
    assert_eq!(latch.on_press(t0), VoiceGestureDecision::Open);
    assert_eq!(latch.state(), VoiceGestureState::Holding);
    assert!(latch.is_active());
    assert_eq!(
        latch.on_press(t0 + Duration::from_millis(20)),
        VoiceGestureDecision::Ignore,
        "duplicate press while holding must be ignored"
    );

    let released = t0 + Duration::from_millis(120);
    assert_eq!(
        latch.on_release(released, true),
        VoiceGestureDecision::Latch
    );
    assert_eq!(latch.state(), VoiceGestureState::Latched);
    assert!(latch.is_latched());
    assert!(latch.is_active());
    assert_eq!(
        latch.on_release(released + Duration::from_millis(50), true),
        VoiceGestureDecision::Ignore,
        "release after latch must not close the session"
    );

    let second_press = t0 + Duration::from_secs(2);
    assert_eq!(latch.on_press(second_press), VoiceGestureDecision::Close);
    assert_eq!(latch.state(), VoiceGestureState::Idle);
    assert!(!latch.is_active());
    assert_eq!(
        latch.on_release(second_press + Duration::from_millis(80), true),
        VoiceGestureDecision::Ignore,
        "release following the closing press must be ignored"
    );
}

#[test]
fn latch_long_press_boundary_is_exclusive_at_550ms() {
    let t0 = Instant::now();
    let mut latch = VoiceGestureLatch::default();

    latch.on_press(t0);
    assert_eq!(
        latch.on_release(t0 + Duration::from_millis(549), true),
        VoiceGestureDecision::Latch,
        "549ms is still a tap"
    );
    latch.reset();

    latch.on_press(t0);
    assert_eq!(
        latch.on_release(t0 + DEFAULT_TAP_MAX, true),
        VoiceGestureDecision::Close,
        "exactly 550ms must be treated as hold-to-talk"
    );
    assert_eq!(latch.state(), VoiceGestureState::Idle);

    latch.on_press(t0);
    assert_eq!(
        latch.on_release(t0 + Duration::from_millis(900), true),
        VoiceGestureDecision::Close
    );
    assert_eq!(latch.state(), VoiceGestureState::Idle);
}

#[test]
fn latch_disabled_short_press_closes_on_release() {
    let t0 = Instant::now();
    let mut latch = VoiceGestureLatch::default();
    latch.on_press(t0);
    assert_eq!(
        latch.on_release(t0 + Duration::from_millis(100), false),
        VoiceGestureDecision::Close
    );
    assert_eq!(latch.state(), VoiceGestureState::Idle);
}

#[test]
fn latch_reset_reports_whether_session_was_active() {
    let t0 = Instant::now();
    let mut latch = VoiceGestureLatch::default();
    assert!(!latch.reset());
    latch.on_press(t0);
    assert!(latch.reset());
    assert_eq!(latch.state(), VoiceGestureState::Idle);
    latch.on_press(t0);
    latch.on_release(t0 + Duration::from_millis(10), true);
    assert!(latch.reset());
    assert!(!latch.reset());
}

#[test]
fn settings_migrates_legacy_voice_capture_and_preserves_explicit_disabled_slot() {
    let dir = tempfile::tempdir().unwrap();
    let store = ConfigStore::new(dir.path().to_path_buf());

    std::fs::write(
        store.settings_path(),
        "schema_version: 1\nvoice_capture:\n  enabled: true\n",
    )
    .unwrap();
    let migrated = store.load_settings().unwrap();
    assert_eq!(
        migrated.voice_slots.get(&ButtonId::Mic),
        Some(&enabled_slot(VoiceMode::Record, false)),
        "legacy voice_capture.enabled=true migrates to Mic hold-to-talk"
    );
    assert!(migrated.voice_capture.enabled);

    let mut doc = migrated.clone();
    doc.normalize();
    assert_eq!(doc, migrated, "normalize must be idempotent");

    std::fs::write(
        store.settings_path(),
        r#"
schema_version: 1
voice_capture:
  enabled: true
voice_slots:
  mic:
    enabled: false
  back:
    mode: asr
"#,
    )
    .unwrap();
    let loaded = store.load_settings().unwrap();
    assert_eq!(
        loaded.voice_slots[&ButtonId::Mic],
        VoiceSlotSettings::default(),
        "explicit disabled Mic slot must never be overwritten by legacy flag"
    );
    assert_eq!(
        loaded.voice_slots[&ButtonId::Back],
        VoiceSlotSettings {
            enabled: false,
            mode: VoiceMode::Asr,
            latch: false,
        },
        "partial slot entries fill serde defaults"
    );
    assert!(!loaded.voice_capture.enabled);
    assert!(loaded.active_slot(ButtonId::Mic).is_none());

    std::fs::write(
        store.settings_path(),
        "schema_version: 1\nvoice_slots:\n  mic:\n    mode: unknown_mode\n",
    )
    .unwrap();
    assert!(store.load_settings().is_err());
    let fallback = store.load_settings().unwrap_or_default();
    assert!(!fallback.voice_capture.enabled);
}

#[test]
fn settings_mode_cycle_persists_across_store_reload() {
    let dir = tempfile::tempdir().unwrap();
    let store = ConfigStore::new(dir.path().to_path_buf());
    let mut doc = settings_with(&[
        (ButtonId::Mic, enabled_slot(VoiceMode::Record, true)),
        (ButtonId::Back, VoiceSlotSettings::default()),
    ]);
    store.save_settings(&doc).unwrap();

    assert_eq!(doc.cycle_slot_mode(ButtonId::Mic), Some(VoiceMode::Asr));
    store.save_settings(&doc).unwrap();
    let mut loaded = store.load_settings().unwrap();
    assert_eq!(loaded.voice_slots[&ButtonId::Mic].mode, VoiceMode::Asr);
    assert!(loaded.voice_capture.enabled);

    assert_eq!(loaded.cycle_slot_mode(ButtonId::Back), None);
    assert_eq!(
        doc.cycle_slot_mode(ButtonId::Back),
        None,
        "disabled slots cannot cycle mode"
    );
    doc.cycle_slot_mode(ButtonId::Mic);
    assert_eq!(doc.voice_slots[&ButtonId::Mic].mode, VoiceMode::Vmic);
    doc.cycle_slot_mode(ButtonId::Mic);
    assert_eq!(doc.voice_slots[&ButtonId::Mic].mode, VoiceMode::Record);
}

#[test]
fn voice_mode_cycle_action_parses_and_fails_closed_inside_composite() {
    let parsed: Action = serde_yaml::from_str("kind: voice_mode_cycle").unwrap();
    assert_eq!(parsed, Action::VoiceModeCycle);
    assert!(matches!(parsed.validate(), Ok(())));
    assert_eq!(parsed.label(), "语音模式切换");

    let nested = r#"
kind: composite
steps:
  - kind: voice_mode_cycle
"#;
    let parsed_nested: Action = serde_yaml::from_str(nested).unwrap();
    assert_eq!(
        parsed_nested,
        Action::Disabled,
        "VoiceModeCycle inside Composite must fail closed to Disabled"
    );
    let direct = Action::Composite {
        steps: vec![Action::VoiceModeCycle],
    };
    assert!(matches!(
        direct.validate(),
        Err(ActionError::VoiceModeCycleNotAllowedInComposite)
    ));
}

#[test]
fn coordinator_enforces_mutual_exclusion_and_per_slot_latch() {
    let t0 = Instant::now();
    let mut coord = VoiceSessionCoordinator::new(settings_with(&[
        (ButtonId::Mic, enabled_slot(VoiceMode::Record, true)),
        (ButtonId::Back, enabled_slot(VoiceMode::Asr, false)),
    ]));
    assert_eq!(coord.state(), VoiceSessionState::Idle);

    assert_eq!(
        coord.handle_edge(ButtonId::Mic, true, t0),
        VoiceSessionEffect::Begin {
            button: ButtonId::Mic,
            mode: VoiceMode::Record,
        }
    );
    assert_eq!(
        coord.handle_edge(ButtonId::Back, true, t0 + Duration::from_millis(30)),
        VoiceSessionEffect::None,
        "second voice button cannot steal an active session"
    );
    assert_eq!(
        coord.handle_edge(ButtonId::Back, false, t0 + Duration::from_millis(60)),
        VoiceSessionEffect::None
    );

    assert_eq!(
        coord.handle_edge(ButtonId::Mic, false, t0 + Duration::from_millis(100)),
        VoiceSessionEffect::None
    );
    assert_eq!(
        coord.state(),
        VoiceSessionState::Latched {
            button: ButtonId::Mic
        }
    );

    assert_eq!(
        coord.handle_edge(ButtonId::Back, true, t0 + Duration::from_millis(200)),
        VoiceSessionEffect::None,
        "latched session still owns the voice pipeline"
    );
    assert_eq!(
        coord.handle_edge(ButtonId::Mic, true, t0 + Duration::from_millis(400)),
        VoiceSessionEffect::End
    );
    assert_eq!(coord.state(), VoiceSessionState::Idle);
    assert_eq!(
        coord.handle_edge(ButtonId::Mic, false, t0 + Duration::from_millis(450)),
        VoiceSessionEffect::None
    );

    assert_eq!(
        coord.handle_edge(ButtonId::Back, true, t0 + Duration::from_millis(500)),
        VoiceSessionEffect::Begin {
            button: ButtonId::Back,
            mode: VoiceMode::Asr,
        }
    );
    assert_eq!(
        coord.handle_edge(ButtonId::Back, false, t0 + Duration::from_millis(600)),
        VoiceSessionEffect::End,
        "latch=false closes even on a 100ms tap"
    );
    assert_eq!(coord.state(), VoiceSessionState::Idle);

    assert_eq!(
        coord.handle_edge(ButtonId::Ok, true, t0),
        VoiceSessionEffect::None,
        "non-slot button is ignored"
    );
}

#[test]
fn coordinator_ends_session_when_owner_slot_is_removed_or_reconfigured() {
    let t0 = Instant::now();
    let mut coord = VoiceSessionCoordinator::new(settings_with(&[
        (ButtonId::Mic, enabled_slot(VoiceMode::Record, true)),
        (ButtonId::Back, enabled_slot(VoiceMode::Record, false)),
    ]));
    coord.handle_edge(ButtonId::Mic, true, t0);
    coord.handle_edge(ButtonId::Mic, false, t0 + Duration::from_millis(50));

    let unrelated = settings_with(&[
        (ButtonId::Mic, enabled_slot(VoiceMode::Record, true)),
        (ButtonId::Back, enabled_slot(VoiceMode::Vmic, false)),
    ]);
    assert_eq!(coord.update_settings(unrelated), VoiceSessionEffect::None);
    assert_eq!(
        coord.state(),
        VoiceSessionState::Latched {
            button: ButtonId::Mic
        }
    );

    let reconfigured = settings_with(&[
        (ButtonId::Mic, enabled_slot(VoiceMode::Asr, true)),
        (ButtonId::Back, enabled_slot(VoiceMode::Vmic, false)),
    ]);
    assert_eq!(coord.update_settings(reconfigured), VoiceSessionEffect::End);
    assert_eq!(coord.state(), VoiceSessionState::Idle);

    coord.handle_edge(ButtonId::Mic, true, t0 + Duration::from_secs(1));
    let mut removed = SettingsDoc::with_current_version();
    removed.voice_slots = BTreeMap::new();
    assert_eq!(coord.update_settings(removed), VoiceSessionEffect::End);
    assert_eq!(coord.owner(), None);
}

#[test]
fn coordinator_resets_on_terminal_capture_events_and_device_gone() {
    let t0 = Instant::now();
    let mut coord = VoiceSessionCoordinator::new(settings_with(&[(
        ButtonId::Mic,
        enabled_slot(VoiceMode::Record, true),
    )]));
    coord.handle_edge(ButtonId::Mic, true, t0);
    coord.handle_edge(ButtonId::Mic, false, t0 + Duration::from_millis(50));

    assert!(!coord.handle_capture_event(&VoiceCaptureEvent::Started));
    assert_eq!(
        coord.state(),
        VoiceSessionState::Latched {
            button: ButtonId::Mic
        }
    );
    assert!(coord.handle_capture_event(&VoiceCaptureEvent::Discarded {
        reason: String::new(),
    }));
    assert_eq!(coord.state(), VoiceSessionState::Idle);
    assert!(!coord.handle_capture_event(&VoiceCaptureEvent::Discarded {
        reason: String::new(),
    }));

    coord.handle_edge(ButtonId::Mic, true, t0 + Duration::from_secs(1));
    let wav = std::path::PathBuf::from("/tmp/rec.wav");
    assert!(coord.handle_capture_event(&VoiceCaptureEvent::Saved {
        path: wav,
        duration_ms: 100,
    }));
    assert_eq!(coord.state(), VoiceSessionState::Idle);

    assert_eq!(coord.handle_device_gone(), VoiceSessionEffect::None);
    coord.handle_edge(ButtonId::Mic, true, t0 + Duration::from_secs(2));
    assert_eq!(coord.handle_device_gone(), VoiceSessionEffect::End);
    assert_eq!(coord.state(), VoiceSessionState::Idle);
}

#[test]
fn coordinator_cycle_mode_resolves_fallback_target_and_resets_latch() {
    let t0 = Instant::now();
    let mut empty = VoiceSessionCoordinator::new(SettingsDoc::with_current_version());
    assert_eq!(empty.cycle_mode(ButtonId::PlayPause), None);

    let mut coord = VoiceSessionCoordinator::new(settings_with(&[
        (ButtonId::Back, enabled_slot(VoiceMode::Record, true)),
        (ButtonId::Mic, VoiceSlotSettings::default()),
    ]));
    assert_eq!(
        coord.cycle_mode(ButtonId::Mic),
        Some((ButtonId::Back, VoiceMode::Asr, false)),
        "disabled requested slot falls back to first enabled slot"
    );

    coord.handle_edge(ButtonId::Back, true, t0);
    coord.handle_edge(ButtonId::Back, false, t0 + Duration::from_millis(80));
    assert_eq!(
        coord.cycle_mode(ButtonId::PlayPause),
        Some((ButtonId::Back, VoiceMode::Vmic, true)),
        "cycling while latched ends the active session"
    );
    assert_eq!(coord.state(), VoiceSessionState::Idle);
}
