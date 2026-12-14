use std::fs;

use super::*;

fn scratch(name: &str) -> PathBuf {
    let folder = std::env::temp_dir().join(format!("dotori-about-{name}-{}", std::process::id()));
    let _ = fs::remove_dir_all(&folder);
    folder
}

fn carried(folder: &Path, at: &[&str]) -> PathBuf {
    let path = at
        .iter()
        .fold(folder.to_path_buf(), |path, part| path.join(part));
    fs::create_dir_all(path.parent().expect("a folder")).expect("folder made");
    fs::write(&path, "notices").expect("written");
    path
}

#[test]
fn the_notices_are_found_where_each_package_puts_them() {
    let folder = scratch("packages");
    let windows = carried(&folder, &["windows", NOTICES]);
    let mac = carried(&folder, &["dotori.app", "Contents", "Resources", NOTICES]);
    let deb = carried(&folder, &["usr", "share", "doc", "dotori", NOTICES]);

    assert_eq!(
        notices(&folder.join("windows").join("dotori.exe")),
        Some(windows)
    );
    assert_eq!(
        notices(
            &folder
                .join("dotori.app")
                .join("Contents")
                .join("MacOS")
                .join("dotori")
        ),
        Some(mac)
    );
    assert_eq!(
        notices(&folder.join("usr").join("bin").join("dotori")),
        Some(deb)
    );

    let _ = fs::remove_dir_all(&folder);
}

#[test]
fn a_build_no_package_carries_has_no_notices() {
    let folder = scratch("bare");
    fs::create_dir_all(folder.join("target").join("debug")).expect("folder made");

    assert_eq!(
        notices(&folder.join("target").join("debug").join("dotori")),
        None
    );

    let _ = fs::remove_dir_all(&folder);
}

#[test]
fn the_source_shows_without_its_scheme() {
    assert!(SOURCE.starts_with("https://"), "{SOURCE}");
    assert!(!source_shown().contains("://"), "{}", source_shown());
}
