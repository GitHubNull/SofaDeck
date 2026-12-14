use std::path::PathBuf;

fn repo_root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .expect("test crate lives under test/")
        .to_path_buf()
}

#[test]
fn desktop_launcher_declares_application_entry_and_brand_icon() {
    let entry = std::fs::read_to_string(repo_root().join("script/sofadec.desktop"))
        .expect("read script/sofadec.desktop");
    assert!(entry.starts_with("[Desktop Entry]\n"));
    for required in [
        "Type=Application",
        "Name=SofaDeck",
        "Exec=sofadec-app",
        "Icon=sofadec",
        "Terminal=false",
        "StartupWMClass=sofadec-app",
    ] {
        assert!(
            entry.lines().any(|line| line == required),
            "missing '{required}' in sofadec.desktop"
        );
    }
}

#[test]
fn window_icon_asset_is_512_square_rgba_png() {
    let img = sofadec_app::load_window_icon()
        .expect("embedded window icon decodes")
        .as_ref()
        .clone();
    assert_eq!(img.dimensions(), (512, 512));
    assert!(
        img.pixels().any(|px| px.0[3] == 0),
        "icon keeps transparent background"
    );
    assert!(
        img.pixels().any(|px| px.0[3] == 255),
        "icon has opaque foreground"
    );
}

#[test]
fn installers_refresh_hicolor_icon_cache() {
    let install_app = std::fs::read_to_string(repo_root().join("script/install-app.sh"))
        .expect("read script/install-app.sh");
    assert!(install_app.contains("index.theme"));
    assert!(install_app.contains("gtk-update-icon-cache -f -t \"$HICOLOR_DIR\""));

    let build_package = std::fs::read_to_string(repo_root().join("script/build-package.sh"))
        .expect("read script/build-package.sh");
    assert!(build_package.contains("gtk-update-icon-cache -f -t /usr/share/icons/hicolor"));
}
