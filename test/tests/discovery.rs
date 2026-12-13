use std::path::Path;

use sofadec_platform_linux::sysfs_remote_identity;

#[test]
fn bluetooth_uhid_sysfs_ids_identify_remote_without_opening_node() {
    let tmp = tempfile::tempdir().unwrap();
    let dev = tmp.path().join("event23/device/id");
    std::fs::create_dir_all(&dev).unwrap();
    std::fs::write(dev.join("vendor"), "18d1\n").unwrap();
    std::fs::write(dev.join("product"), "9450\n").unwrap();
    std::fs::write(
        tmp.path().join("event23/device/name"),
        "\"Chromecast Remote\"\n",
    )
    .unwrap();

    let id = sysfs_remote_identity(tmp.path(), Path::new("/dev/input/event23")).unwrap();
    assert_eq!(id.vendor_id, 0x18d1);
    assert_eq!(id.product_id, 0x9450);
    assert_eq!(id.name, "Chromecast Remote");
    assert_eq!(id.path, "/dev/input/event23");
}

#[test]
fn usb_sysfs_ids_and_name_fallback_identify_remote() {
    let tmp = tempfile::tempdir().unwrap();
    let dev = tmp.path().join("event5/device");
    std::fs::create_dir_all(&dev).unwrap();
    std::fs::write(dev.join("idVendor"), "18D1").unwrap();
    std::fs::write(dev.join("idProduct"), "9451").unwrap();
    std::fs::write(dev.join("name"), "Google TV Remote").unwrap();

    let id = sysfs_remote_identity(tmp.path(), Path::new("/dev/input/event5")).unwrap();
    assert_eq!((id.vendor_id, id.product_id), (0x18d1, 0x9451));
    assert_eq!(id.name, "Google TV Remote");
}

#[test]
fn non_remote_or_malformed_sysfs_is_ignored() {
    let tmp = tempfile::tempdir().unwrap();
    let dev = tmp.path().join("event0/device/id");
    std::fs::create_dir_all(&dev).unwrap();
    std::fs::write(dev.join("vendor"), "0000").unwrap();
    std::fs::write(dev.join("product"), "0001").unwrap();
    std::fs::write(tmp.path().join("event0/device/name"), "\"Power Button\"").unwrap();

    assert!(sysfs_remote_identity(tmp.path(), Path::new("/dev/input/event0")).is_none());
    assert!(sysfs_remote_identity(tmp.path(), Path::new("/dev/input/mice")).is_none());
}
