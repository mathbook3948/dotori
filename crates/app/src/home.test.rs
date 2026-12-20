use super::*;

#[cfg(unix)]
#[test]
fn the_home_and_its_top_folders_are_closed_to_other_users_even_when_made_before() {
    use std::os::unix::fs::PermissionsExt;

    let root = env::temp_dir().join(format!("dotori-home-{}", std::process::id()));
    let _ = fs::remove_dir_all(&root);
    fs::create_dir_all(root.join("run")).expect("made with the usual mode");

    let home = Home::private(root.clone()).expect("made private");

    for folder in [
        home.root.clone(),
        root.join("data"),
        root.join("run"),
        root.join("cache"),
    ] {
        let mode = fs::metadata(&folder).expect("there").permissions().mode();
        assert_eq!(mode & 0o777, 0o700, "{}", folder.display());
    }
    let _ = fs::remove_dir_all(&root);
}
