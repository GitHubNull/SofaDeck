use std::collections::BTreeMap;
use std::fs;

use sofadec_core::backup::list_backups;
use sofadec_core::{
    Action, AppProfile, AppProfilesDoc, BundleError, ButtonId, ButtonTrigger, CloseMode,
    ConfigStore, KeyBindingsDoc, SettingsDoc,
};
use sofadec_platform::OutKey;

fn sample_profile(id: &str, name: &str) -> AppProfile {
    let mut profile = AppProfile {
        id: id.into(),
        name: name.into(),
        enabled: true,
        match_exe: vec!["nemo".into()],
        match_wm_class: vec!["Nemo".into()],
        overrides: Default::default(),
    };
    profile.overrides.set(
        ButtonId::Ok,
        ButtonTrigger::LongPress,
        Some(Action::MouseLeftHold),
    );
    profile
}

fn seed_store(
    store: &ConfigStore,
) -> (
    KeyBindingsDoc,
    AppProfilesDoc,
    BTreeMap<u16, ButtonId>,
    SettingsDoc,
) {
    let mut bindings = KeyBindingsDoc::default();
    bindings.bindings.set(
        ButtonId::Back,
        ButtonTrigger::SingleClick,
        Some(Action::CloseApplication {
            mode: CloseMode::Specified,
            target: Some("gedit".into()),
        }),
    );
    bindings.bindings.set(
        ButtonId::Menu,
        ButtonTrigger::DoubleClick,
        Some(Action::Composite {
            steps: vec![
                Action::LaunchApp {
                    target: "firefox".into(),
                },
                Action::KeyCombo {
                    keys: vec![OutKey::LeftCtrl, OutKey::L],
                },
            ],
        }),
    );
    let profiles = AppProfilesDoc {
        schema_version: 1,
        profiles: vec![sample_profile("p-nemo", "文件管理器")],
    };
    let mut keycodes = BTreeMap::new();
    keycodes.insert(312, ButtonId::PlayPause);
    let mut settings = SettingsDoc::with_current_version();
    settings.tray.enabled = false;
    settings.voice_capture.enabled = true;
    settings.voice_slots.insert(
        ButtonId::Mic,
        sofadec_core::VoiceSlotSettings {
            enabled: true,
            mode: sofadec_core::VoiceMode::Record,
            latch: true,
        },
    );

    store.save_key_bindings(&bindings).unwrap();
    store.save_profiles(&profiles).unwrap();
    store.save_keycode_overrides(&keycodes).unwrap();
    store.save_settings(&settings).unwrap();
    (bindings, profiles, keycodes, settings)
}

#[test]
fn bundle_round_trip_restores_all_documents_and_backs_up_current() {
    let src_dir = tempfile::tempdir().unwrap();
    let src = ConfigStore::new(src_dir.path().join("cfg"));
    let (bindings, profiles, keycodes, settings) = seed_store(&src);

    let export_dir = tempfile::tempdir().unwrap();
    let bundle_path = export_dir.path().join("backup.yaml");
    src.export_bundle(&bundle_path).unwrap();

    let dst_dir = tempfile::tempdir().unwrap();
    let dst = ConfigStore::new(dst_dir.path().to_path_buf());
    seed_store(&dst);
    let names = [
        "key_bindings.yaml",
        "app_profiles.yaml",
        "keycodes.yaml",
        "settings.yaml",
    ];
    let before: Vec<Vec<u8>> = names
        .iter()
        .map(|n| fs::read(dst_dir.path().join(n)).unwrap())
        .collect();

    let outcome = dst.import_bundle(&bundle_path).unwrap();
    let backup = outcome
        .backup_dir
        .expect("existing config must be backed up");
    assert_eq!(outcome.imported_profile, None);
    assert_eq!(dst.load_key_bindings().unwrap(), bindings);
    assert_eq!(dst.load_profiles().unwrap(), profiles);
    assert_eq!(dst.load_keycode_overrides(), keycodes);
    assert_eq!(dst.load_settings().unwrap(), settings);

    for (name, expected) in names.iter().zip(before) {
        assert_eq!(&fs::read(backup.join(name)).unwrap(), &expected);
    }
    assert_eq!(list_backups(dst.root()), vec![backup]);
}

#[test]
fn bundle_rejects_invalid_envelope_without_touching_disk() {
    let dir = tempfile::tempdir().unwrap();
    let store = ConfigStore::new(dir.path().to_path_buf());
    let (_, _, _, settings) = seed_store(&store);
    let before = fs::read(store.settings_path()).unwrap();

    let export_dir = tempfile::tempdir().unwrap();
    let bad_kind = export_dir.path().join("kind.yaml");
    fs::write(
        &bad_kind,
        "kind: other-app\nbundle_version: 1\nkey_bindings: {}\napp_profiles: {}\nsettings: {}\n",
    )
    .unwrap();
    assert!(matches!(
        store.import_bundle(&bad_kind),
        Err(BundleError::WrongKind(_))
    ));

    let bad_ver = export_dir.path().join("ver.yaml");
    let mut doc = sofadec_core::ConfigBundle::new(
        KeyBindingsDoc::default(),
        AppProfilesDoc::default(),
        BTreeMap::new(),
        settings,
    );
    doc.bundle_version = 99;
    fs::write(&bad_ver, serde_yaml::to_string(&doc).unwrap()).unwrap();
    assert!(matches!(
        store.import_bundle(&bad_ver),
        Err(BundleError::UnsupportedVersion(99))
    ));

    let bad_schema = export_dir.path().join("schema.yaml");
    doc.bundle_version = 1;
    doc.settings.schema_version = 99;
    fs::write(&bad_schema, serde_yaml::to_string(&doc).unwrap()).unwrap();
    assert!(matches!(
        store.import_bundle(&bad_schema),
        Err(BundleError::UnsupportedSchema(99))
    ));

    assert_eq!(fs::read(store.settings_path()).unwrap(), before);
    assert!(list_backups(store.root()).is_empty());
}

#[test]
fn bundle_import_keeps_valid_bindings_and_fails_closed_on_bad_action() {
    let dir = tempfile::tempdir().unwrap();
    let store = ConfigStore::new(dir.path().to_path_buf());
    seed_store(&store);
    let export_dir = tempfile::tempdir().unwrap();
    let path = export_dir.path().join("partial.yaml");
    fs::write(
        &path,
        r#"
kind: sofadec-config-bundle
bundle_version: 1
key_bindings:
  schema_version: 1
  bindings:
    back:
      kind: unknown_future_action
    ok:
      kind: close_application
      mode: specified
    home:
      kind: key_combo
      keys: [left_ctrl, c]
app_profiles:
  schema_version: 1
  profiles: []
settings:
  schema_version: 1
"#,
    )
    .unwrap();

    store.import_bundle(&path).unwrap();
    let loaded = store.load_key_bindings().unwrap();
    assert_eq!(
        loaded.bindings.bindings.get(&ButtonId::Back),
        Some(&Action::Disabled)
    );
    assert_eq!(
        loaded
            .bindings
            .action_for(ButtonId::Back, ButtonTrigger::SingleClick),
        None
    );
    assert_eq!(
        loaded.bindings.bindings.get(&ButtonId::Ok),
        Some(&Action::Disabled)
    );
    assert_eq!(
        loaded
            .bindings
            .action_for(ButtonId::Home, ButtonTrigger::SingleClick),
        Some(&Action::KeyCombo {
            keys: vec![OutKey::LeftCtrl, OutKey::C]
        })
    );
}

#[test]
fn profile_export_import_upserts_by_id_and_rejects_mismatched_kind() {
    let dir = tempfile::tempdir().unwrap();
    let store = ConfigStore::new(dir.path().to_path_buf());
    let (_, mut profiles, _, _) = seed_store(&store);
    let export_dir = tempfile::tempdir().unwrap();
    let path = export_dir.path().join("nemo.yaml");
    store.export_profile("p-nemo", &path).unwrap();

    profiles.profiles[0].name = "被修改的名称".into();
    store.save_profiles(&profiles).unwrap();
    let outcome = store.import_profile(&path).unwrap();
    assert_eq!(outcome.imported_profile.as_deref(), Some("p-nemo"));
    assert!(outcome.backup_dir.is_some());
    let loaded = store.load_profiles().unwrap();
    assert_eq!(loaded.profiles.len(), 1);
    assert_eq!(loaded.profiles[0].name, "文件管理器");

    let mut second = sample_profile("p-code", "编辑器");
    second.match_exe = vec!["code".into()];
    let path2 = export_dir.path().join("code.yaml");
    fs::write(
        &path2,
        serde_yaml::to_string(&sofadec_core::ProfileBundle::new(second)).unwrap(),
    )
    .unwrap();
    store.import_profile(&path2).unwrap();
    assert_eq!(store.load_profiles().unwrap().profiles.len(), 2);

    let bundle_path = export_dir.path().join("full.yaml");
    store.export_bundle(&bundle_path).unwrap();
    assert!(matches!(
        store.import_profile(&bundle_path),
        Err(BundleError::WrongKind(_))
    ));
}

#[test]
fn export_refuses_config_dir_and_fresh_import_needs_no_backup() {
    let dir = tempfile::tempdir().unwrap();
    let store = ConfigStore::new(dir.path().join("cfg"));
    seed_store(&store);
    assert!(matches!(
        store.export_bundle(&store.root().join("self.yaml")),
        Err(BundleError::InsideConfigDir)
    ));
    assert!(!store.root().join("self.yaml").exists());

    let fresh = ConfigStore::new(dir.path().join("fresh"));
    let bundle_path = dir.path().join("bundle.yaml");
    store.export_bundle(&bundle_path).unwrap();
    let outcome = fresh.import_bundle(&bundle_path).unwrap();
    assert!(outcome.backup_dir.is_none());
    assert_eq!(
        fresh.load_key_bindings().unwrap(),
        store.load_key_bindings().unwrap()
    );
}
