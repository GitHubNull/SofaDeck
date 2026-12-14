use std::fs;

use sofadec_core::{
    Action, AppProfile, AppProfilesDoc, ButtonBindings, ButtonId, ButtonTrigger, ConfigError,
    ConfigStore, KeyBindingsDoc, Router,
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
    let yaml = r#"
schema_version: 1
bindings:
  ok:
    kind: return
  back:
    kind: openmexia_device
    device: lamp
  home:
    kind: voice_hold_2
"#;
    let doc: KeyBindingsDoc = serde_yaml::from_str(yaml).unwrap();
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
    let text = serde_yaml::to_string(&action).unwrap();
    let parsed: Action = serde_yaml::from_str(&text).unwrap();
    assert_eq!(parsed, action);
    assert!(parsed.validate().is_ok());

    let empty: Action = serde_yaml::from_str("kind: key_combo\nkeys: []\n").unwrap();
    assert_eq!(empty, Action::Disabled);

    let nested = r#"
kind: composite
steps:
  - kind: composite
    steps:
      - kind: return
"#;
    assert_eq!(
        serde_yaml::from_str::<Action>(nested).unwrap(),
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

#[test]
fn settings_defaults_are_written_on_first_load() {
    let dir = tempfile::tempdir().unwrap();
    let store = ConfigStore::new(dir.path().to_path_buf());
    let settings = store.load_settings().unwrap();
    assert_eq!(settings.schema_version, 1);
    assert!(settings.tray.enabled);
    assert!(settings.tray.close_to_tray);
    assert!(!settings.autolaunch.enabled);
    assert!(!settings.voice_capture.enabled);
    assert_eq!(settings.voice_capture.max_duration_secs, 60);
    assert!(store.settings_path().exists());
}

#[test]
fn settings_roundtrip_and_partial_yaml_uses_defaults() {
    let dir = tempfile::tempdir().unwrap();
    let store = ConfigStore::new(dir.path().to_path_buf());
    let mut settings = store.load_settings().unwrap();
    settings.voice_capture.enabled = true;
    settings.voice_capture.output_dir = Some(dir.path().join("recs"));
    settings.normalize();
    assert!(settings.voice_slots.contains_key(&ButtonId::Mic));
    store.save_settings(&settings).unwrap();
    assert_eq!(store.load_settings().unwrap(), settings);

    std::fs::write(
        store.settings_path(),
        "schema_version: 1\ntray:\n  enabled: false\n",
    )
    .unwrap();
    let partial = store.load_settings().unwrap();
    assert!(!partial.tray.enabled);
    assert!(partial.tray.close_to_tray);
    assert!(!partial.voice_capture.enabled);
}

#[test]
fn asr_corrections_roundtrip_and_normalize() {
    let dir = tempfile::tempdir().unwrap();
    let store = ConfigStore::new(dir.path().to_path_buf());
    let mut settings = store.load_settings().unwrap();
    assert!(settings.asr.corrections.is_empty());

    settings.asr.corrections = vec![
        sofadec_core::AsrCorrection {
            from: "  复制没有问题  ".into(),
            to: "  复测没有问题 ".into(),
        },
        sofadec_core::AsrCorrection {
            from: "   ".into(),
            to: "无效".into(),
        },
        sofadec_core::AsrCorrection {
            from: "sofa deck".into(),
            to: "".into(),
        },
    ];
    settings.normalize();
    assert_eq!(
        settings.asr.corrections,
        vec![sofadec_core::AsrCorrection {
            from: "复制没有问题".into(),
            to: "复测没有问题".into(),
        }]
    );
    store.save_settings(&settings).unwrap();
    assert_eq!(store.load_settings().unwrap(), settings);
}

#[test]
fn settings_rejects_future_schema_and_malformed_yaml() {
    let dir = tempfile::tempdir().unwrap();
    let store = ConfigStore::new(dir.path().to_path_buf());
    std::fs::write(store.settings_path(), "schema_version: 2\n").unwrap();
    assert!(matches!(
        store.load_settings(),
        Err(ConfigError::UnsupportedVersion(2))
    ));

    std::fs::write(store.settings_path(), "tray: [not, a, map]").unwrap();
    assert!(matches!(store.load_settings(), Err(ConfigError::Parse(_))));
}
