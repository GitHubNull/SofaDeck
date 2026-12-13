use std::fs;
use std::path::{Path, PathBuf};

use sofadec_platform::AutoLaunch;
use sofadec_platform_linux::autostart::XdgAutoLaunch;
use tempfile::tempdir;

fn entry_path(dir: &Path) -> PathBuf {
    dir.join("sofadec.desktop")
}

#[test]
fn initially_disabled() {
    let tmp = tempdir().unwrap();
    let auto = XdgAutoLaunch::new(
        tmp.path().join("autostart"),
        PathBuf::from("/usr/bin/sofadec"),
        vec!["--minimized".to_owned()],
    );

    assert!(!auto.is_enabled());
    assert!(!entry_path(auto.dir()).exists());
}

#[test]
fn enable_writes_desktop_entry_and_marks_enabled() {
    let tmp = tempdir().unwrap();
    let dir = tmp.path().join("nested").join("autostart");
    let auto = XdgAutoLaunch::new(
        dir.clone(),
        PathBuf::from("/usr/bin/sofadec"),
        vec!["--minimized".to_owned()],
    );

    auto.enable().unwrap();

    assert!(auto.is_enabled());
    let path = entry_path(&dir);
    assert!(path.is_file());
    let content = fs::read_to_string(&path).unwrap();
    assert!(content.contains("[Desktop Entry]"));
    assert!(content.contains("Exec="));
    assert!(content.contains("--minimized"));
    assert!(content.contains("Type=Application"));
    assert!(content.contains("Terminal=false"));
    assert!(content.contains("X-GNOME-Autostart-enabled=true"));
    assert_eq!(
        content,
        "[Desktop Entry]\n\
         Type=Application\n\
         Version=1.0\n\
         Name=SofaDeck\n\
         Comment=Chromecast Voice Remote shortcut panel\n\
         Exec=\"/usr/bin/sofadec\" --minimized\n\
         Terminal=false\n\
         NoDisplay=false\n\
         X-GNOME-Autostart-enabled=true\n"
    );
}

#[test]
fn repeated_enable_is_idempotent() {
    let tmp = tempdir().unwrap();
    let dir = tmp.path().join("autostart");
    let auto = XdgAutoLaunch::new(
        dir.clone(),
        PathBuf::from("/usr/bin/sofadec"),
        vec!["--minimized".to_owned()],
    );

    auto.enable().unwrap();
    let first = fs::read_to_string(entry_path(&dir)).unwrap();
    auto.enable().unwrap();
    let second = fs::read_to_string(entry_path(&dir)).unwrap();

    assert_eq!(first, second);
    assert!(auto.is_enabled());
    // No leftover temporary files from atomic_write.
    let entries: Vec<_> = fs::read_dir(&dir).unwrap().collect();
    assert_eq!(entries.len(), 1);
}

#[test]
fn disable_removes_entry_and_is_idempotent() {
    let tmp = tempdir().unwrap();
    let dir = tmp.path().join("autostart");
    let auto = XdgAutoLaunch::new(
        dir.clone(),
        PathBuf::from("/usr/bin/sofadec"),
        vec!["--minimized".to_owned()],
    );

    auto.enable().unwrap();
    assert!(auto.is_enabled());

    auto.disable().unwrap();
    assert!(!auto.is_enabled());
    assert!(!entry_path(&dir).exists());
    assert!(dir.is_dir(), "disable should only remove the desktop file");

    auto.disable().unwrap();
    assert!(!auto.is_enabled());
}

#[test]
fn exec_path_with_spaces_quotes_and_backslashes_is_escaped() {
    let tmp = tempdir().unwrap();
    let dir = tmp.path().join("autostart");
    let exec = PathBuf::from("/opt/Sofa Deck/bin/sofadec \"nightly\"\\v2");
    let auto = XdgAutoLaunch::new(
        dir.clone(),
        exec,
        vec![
            "--minimized".to_owned(),
            "two words".to_owned(),
            "a\"b".to_owned(),
            String::new(),
        ],
    );

    auto.enable().unwrap();
    assert!(auto.is_enabled());

    let content = fs::read_to_string(entry_path(&dir)).unwrap();
    let expected_exec = concat!(
        "Exec=\"/opt/Sofa Deck/bin/sofadec \\\"nightly\\\"\\\\v2\" ",
        "--minimized \"two words\" \"a\\\"b\" \"\""
    );
    assert!(
        content.contains(expected_exec),
        "unexpected desktop entry:\n{content}"
    );
}

#[test]
fn stale_desktop_entry_is_not_enabled_and_enable_overwrites_it() {
    let tmp = tempdir().unwrap();
    let dir = tmp.path().join("autostart");
    fs::create_dir_all(&dir).unwrap();
    fs::write(
        entry_path(&dir),
        "[Desktop Entry]\nType=Application\nExec=\"/old/path/sofadec\" --minimized\n",
    )
    .unwrap();

    let auto = XdgAutoLaunch::new(
        dir.clone(),
        PathBuf::from("/usr/bin/sofadec"),
        vec!["--minimized".to_owned()],
    );
    assert!(!auto.is_enabled());

    auto.enable().unwrap();
    assert!(auto.is_enabled());
    let content = fs::read_to_string(entry_path(&dir)).unwrap();
    assert!(!content.contains("/old/path/sofadec"));
    assert!(content.contains("Exec=\"/usr/bin/sofadec\" --minimized"));
}

#[test]
fn for_current_exe_constructs_without_writing() {
    let auto = XdgAutoLaunch::for_current_exe().unwrap();

    assert!(auto.exec().is_absolute());
    assert!(!auto.exec().as_os_str().is_empty());
    assert!(auto.args().iter().any(|arg| arg == "--minimized"));
    assert!(auto.dir().ends_with("autostart"));

    let expected_dir = std::env::var_os("XDG_CONFIG_HOME")
        .filter(|value| !value.is_empty())
        .map(PathBuf::from)
        .or_else(|| {
            std::env::var_os("HOME")
                .filter(|value| !value.is_empty())
                .map(|home| PathBuf::from(home).join(".config"))
        })
        .expect("either XDG_CONFIG_HOME or HOME must be set in the test environment")
        .join("autostart");
    assert_eq!(auto.dir(), expected_dir);
}
