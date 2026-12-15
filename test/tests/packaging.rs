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

#[test]
fn tray_icons_share_brand_icon_and_premultiplied_argb_format() {
    let icons = sofadec_platform_linux::tray::debug_tray_icons().expect("tray icons decode");
    assert_eq!(icons.len(), 2);
    assert_eq!((icons[0].width, icons[0].height), (22, 22));
    assert_eq!((icons[1].width, icons[1].height), (32, 32));

    for icon in &icons {
        let (w, h) = (icon.width as usize, icon.height as usize);
        assert_eq!(icon.data.len(), w * h * 4);
        assert!(icon.data.chunks_exact(4).any(|px| px[0] == 0));
        assert!(icon.data.chunks_exact(4).any(|px| px[0] == 255));
        for px in icon.data.chunks_exact(4) {
            let [a, r, g, b] = [px[0], px[1], px[2], px[3]];
            assert!(r <= a && g <= a && b <= a, "non-premultiplied pixel {px:?}");
        }

        let (mut purple, mut cyan) = (0usize, 0usize);
        for px in icon.data.chunks_exact(4).filter(|px| px[0] == 255) {
            let [r, g, b] = [i16::from(px[1]), i16::from(px[2]), i16::from(px[3])];
            if b > r + 30 && r > g + 10 {
                purple += 1;
            } else if g > r + 40 && b > r + 40 {
                cyan += 1;
            }
        }
        assert!(
            purple >= 30 && purple > cyan * 3,
            "tray icon should be dominated by the brand purple sofa, got purple={purple} cyan={cyan}"
        );
    }
}
