use std::path::Path;

use sofadec_platform_linux::opener::{file_manager_dest, file_uri, show_items_args};

#[test]
fn file_uri_percent_encodes_spaces_unicode_and_reserved_chars() {
    let uri = file_uri(Path::new("/home/user/录音 01#2?.wav"));
    assert_eq!(uri, "file:///home/user/%E5%BD%95%E9%9F%B3%2001%232%3F.wav");
}

#[test]
fn file_uri_resolves_relative_paths_against_cwd() {
    let uri = file_uri(Path::new("rec-test.wav"));
    assert!(uri.starts_with("file:///"), "{uri}");
    assert!(uri.ends_with("/rec-test.wav"), "{uri}");
}

#[test]
fn cinnamon_targets_nemo_window_process_not_desktop_stub() {
    assert_eq!(file_manager_dest("X-Cinnamon"), "org.Nemo");
    assert_eq!(file_manager_dest("Cinnamon"), "org.Nemo");
    assert_eq!(
        file_manager_dest("ubuntu:GNOME"),
        "org.freedesktop.FileManager1"
    );
    assert_eq!(file_manager_dest("KDE"), "org.freedesktop.FileManager1");
    assert_eq!(file_manager_dest(""), "org.freedesktop.FileManager1");
}

#[test]
fn show_items_args_target_selected_bus_name() {
    let uri = "file:///tmp/rec-test.wav";
    let args = show_items_args("org.Nemo", uri);
    assert!(args.iter().any(|a| a == "--session"));
    assert!(args.iter().any(|a| a == "--dest=org.Nemo"));
    assert!(
        args.iter()
            .any(|a| a == "org.freedesktop.FileManager1.ShowItems")
    );
    assert!(args.iter().any(|a| a == &format!("array:string:{uri}")));
}
