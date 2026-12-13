use std::fs;

use serde_json::json;
use sofadec_core::{
    Action, AppProfile, AppProfilesDoc, ButtonBindings, ButtonId, ButtonTrigger, ConfigStore,
    KeyBindingsDoc, Router,
};
use sofadec_platform::{OutKey, WindowIdentity};

#[test]
fn default_bindings_match_motedeck_contract() {
    let doc = KeyBindingsDoc::default();
    let b = &doc.bindings;
    assert_eq!(
        b.action_for(ButtonId::Power, ButtonTrigger::SingleClick),
        Some(&Action::Escape)
    );
    assert_eq!(
        b.action_for(ButtonId::Up, ButtonTrigger::SingleClick),
        Some(&Action::ArrowUp)
    );
    assert_eq!(
        b.action_for(ButtonId::Ok, ButtonTrigger::SingleClick),
        Some(&Action::Return)
    );
    assert_eq!(
        b.action_for(ButtonId::Back, ButtonTrigger::SingleClick),
        Some(&Action::DeleteBackward)
    );
    assert_eq!(
        b.action_for(ButtonId::VolumeUp, ButtonTrigger::SingleClick),
        Some(&Action::SystemVolumeUp)
    );
    assert_eq!(
        b.action_for(ButtonId::Home, ButtonTrigger::SingleClick),
        Some(&Action::ShowDesktop)
    );
    assert_eq!(
        b.action_for(ButtonId::Menu, ButtonTrigger::SingleClick),
        Some(&Action::ContextMenu)
    );
    assert_eq!(
        b.action_for(ButtonId::Tv, ButtonTrigger::SingleClick),
        Some(&Action::AppSwitcher)
    );
    assert_eq!(
        b.action_for(ButtonId::VolumeMute, ButtonTrigger::SingleClick),
        Some(&Action::SystemVolumeMute)
    );
    assert_eq!(
        b.action_for(ButtonId::PlayPause, ButtonTrigger::SingleClick),
        Some(&Action::PlayPause)
    );
    assert_eq!(
        b.action_for(ButtonId::Mic, ButtonTrigger::SingleClick),
        None
    );
}

#[test]
fn unknown_v2_action_fails_closed_to_disabled() {
    let value = json!({
        "schema_version": 1,
        "bindings": {
            "ok": {"kind": "return"},
            "back": {"kind": "openmexia_device", "device": "lamp"},
            "home": {"kind": "voice_hold_2"}
        }
    });
    let doc: KeyBindingsDoc = serde_json::from_value(value).unwrap();
    assert_eq!(
        doc.bindings
            .action_for(ButtonId::Ok, ButtonTrigger::SingleClick),
        Some(&Action::Return)
    );
    assert_eq!(
        doc.bindings
            .action_for(ButtonId::Back, ButtonTrigger::SingleClick),
        None
    );
    assert_eq!(
        doc.bindings
            .action_for(ButtonId::Home, ButtonTrigger::SingleClick),
        None
    );
}

#[test]
fn key_combo_roundtrip_and_validation() {
    let action = Action::KeyCombo {
        keys: vec![OutKey::LeftCtrl, OutKey::LeftShift, OutKey::S],
    };
    let text = serde_json::to_string(&action).unwrap();
    assert_eq!(
        text,
        r#"{"kind":"key_combo","keys":["left_ctrl","left_shift","s"]}"#
    );
    let parsed: Action = serde_json::from_str(&text).unwrap();
    assert_eq!(parsed, action);
    assert!(parsed.validate().is_ok());

    let empty: Action = serde_json::from_str(r#"{"kind":"key_combo","keys":[]}"#).unwrap();
    assert_eq!(empty, Action::Disabled);

    let nested = json!({
        "kind": "composite",
        "steps": [{"kind": "composite", "steps": [{"kind": "return"}]}]
    });
    assert_eq!(
        serde_json::from_value::<Action>(nested).unwrap(),
        Action::Disabled
    );
}

#[test]
fn composite_step_limit_enforced() {
    let steps = vec![Action::Return; 21];
    assert!(Action::Composite { steps }.validate().is_err());
    assert!(
        Action::Composite {
            steps: vec![Action::Return; 20]
        }
        .validate()
        .is_ok()
    );
}

#[test]
fn config_store_creates_and_reloads_atomically() {
    let dir = tempfile::tempdir().unwrap();
    let store = ConfigStore::new(dir.path().to_path_buf());

    let doc = store.load_key_bindings().unwrap();
    assert_eq!(doc, KeyBindingsDoc::default());

    let mut custom = doc.clone();
    custom.bindings.set(
        ButtonId::Ok,
        ButtonTrigger::DoubleClick,
        Some(Action::MouseRightClick),
    );
    store.save_key_bindings(&custom).unwrap();
    let loaded = store.load_key_bindings().unwrap();
    assert_eq!(loaded, custom);

    let leftovers: Vec<_> = fs::read_dir(dir.path())
        .unwrap()
        .map(|e| e.unwrap().file_name())
        .filter(|n| n.to_string_lossy().ends_with(".tmp"))
        .collect();
    assert!(
        leftovers.is_empty(),
        "no temp files should remain after atomic write"
    );
}

#[test]
fn app_profile_sparse_overlay_inherits_overrides_and_clears() {
    let dir = tempfile::tempdir().unwrap();
    let store = ConfigStore::new(dir.path().to_path_buf());
    let mut global = store.load_key_bindings().unwrap();
    global.bindings.set(
        ButtonId::Back,
        ButtonTrigger::LongPress,
        Some(Action::ShowDesktop),
    );
    store.save_key_bindings(&global).unwrap();

    let mut overrides = ButtonBindings::default();
    overrides.set(
        ButtonId::Ok,
        ButtonTrigger::SingleClick,
        Some(Action::KeyCombo {
            keys: vec![OutKey::F5],
        }),
    );
    overrides.set(
        ButtonId::Home,
        ButtonTrigger::SingleClick,
        Some(Action::Disabled),
    );
    let profiles = AppProfilesDoc {
        schema_version: 1,
        profiles: vec![AppProfile {
            id: "browser".into(),
            name: "浏览器".into(),
            enabled: true,
            match_exe: vec!["google-chrome".into()],
            match_wm_class: vec!["google-chrome".into()],
            overrides,
        }],
    };
    store.save_profiles(&profiles).unwrap();

    let mut router = Router::new(global, store.load_profiles().unwrap());
    router.set_window(Some(WindowIdentity {
        wm_class: "Google-chrome".into(),
        wm_instance: "google-chrome".into(),
        process: "Google-Chrome".into(),
        title: "SofaDeck".into(),
    }));
    assert_eq!(
        router.active_profile().map(|p| p.name.as_str()),
        Some("浏览器")
    );
    assert_eq!(
        router.action_for(ButtonId::Ok, ButtonTrigger::SingleClick),
        Some(Action::KeyCombo {
            keys: vec![OutKey::F5]
        })
    );
    assert_eq!(
        router.action_for(ButtonId::Up, ButtonTrigger::SingleClick),
        Some(Action::ArrowUp),
        "unmentioned keys inherit global"
    );
    assert_eq!(
        router.action_for(ButtonId::Home, ButtonTrigger::SingleClick),
        None,
        "explicit Disabled clears global binding"
    );
    assert_eq!(
        router.action_for(ButtonId::Back, ButtonTrigger::LongPress),
        Some(Action::ShowDesktop),
        "unmentioned secondary inherits global"
    );

    router.set_window(Some(WindowIdentity {
        wm_class: "kitty".into(),
        wm_instance: "kitty".into(),
        process: "kitty".into(),
        title: "zsh".into(),
    }));
    assert_eq!(router.active_profile(), None);
    assert_eq!(
        router.action_for(ButtonId::Ok, ButtonTrigger::SingleClick),
        Some(Action::Return)
    );
    assert_eq!(
        router.action_for(ButtonId::Home, ButtonTrigger::SingleClick),
        Some(Action::ShowDesktop)
    );
}
