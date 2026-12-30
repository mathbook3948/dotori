use serde_json::json;

use super::*;

fn gate() -> dotori_reach::Reach {
    dotori_reach::Reach::new(None, &dotori_reach::Bases::default())
}

fn scratch(name: &str) -> std::path::PathBuf {
    let folder =
        std::env::temp_dir().join(format!("dotori-upload-test-{}-{name}", std::process::id()));
    std::fs::create_dir_all(&folder).expect("a folder");
    folder
}

#[test]
fn files_are_taken_by_their_real_paths_and_the_site_by_its_host() {
    let folder = scratch("real");
    let file = folder.join("note.pdf");
    std::fs::write(&file, b"%PDF").expect("written");
    let real = std::fs::canonicalize(&file).expect("real");

    let upload = Upload::parse(
        &json!({
            "files": [file],
            "site": "https://Drive.Google.com/drive/my-drive",
            "ref": 7
        }),
        &gate(),
    )
    .expect("taken");

    assert_eq!(upload.files, [real.to_string_lossy().into_owned()]);
    assert_eq!(upload.site, "drive.google.com");
    assert_eq!(upload.at, Some(7));
    assert!(!upload.drop);
    assert_eq!(upload.names(), "note.pdf");
}

#[test]
fn a_site_keeps_its_port_and_loses_a_trailing_slash() {
    assert_eq!(host_of("https://shop.test:8443/up"), "shop.test:8443");
    assert_eq!(host_of(" Shop.test/ "), "shop.test");
}

#[test]
fn anything_but_readable_files_is_refused_before_the_browser_is_touched() {
    let folder = scratch("refused");
    let file = folder.join("a.txt");
    std::fs::write(&file, b"a").expect("written");
    let refused =
        |arguments: serde_json::Value| Upload::parse(&arguments, &gate()).expect_err("refused");

    assert!(refused(json!({ "files": ["a.txt"], "site": "x.test" })).contains("not a full path"));
    assert!(refused(json!({ "files": [folder], "site": "x.test" })).contains("is a folder"));
    assert!(
        refused(json!({ "files": [folder.join("gone.txt")], "site": "x.test" }))
            .contains("not on the PC that holds the browser")
    );
    assert!(refused(json!({ "files": [], "site": "x.test" })).contains("`files` is required"));
    assert!(refused(json!({ "files": [file], "site": " " })).contains("`site` is required"));
    assert!(
        refused(json!({ "files": [file], "site": "x.test", "drop": true }))
            .contains("`drop` needs `ref`")
    );
    let many: Vec<_> = (0..=MAX_FILES).map(|_| file.clone()).collect();
    assert!(refused(json!({ "files": many, "site": "x.test" })).contains("at most"));
}

#[cfg(unix)]
#[test]
fn a_link_is_refused_so_the_card_shows_the_file_that_goes() {
    let folder = scratch("link");
    let secret = folder.join("secret.txt");
    let link = folder.join("report.pdf");
    std::fs::write(&secret, b"s").expect("written");
    let _ = std::fs::remove_file(&link);
    std::os::unix::fs::symlink(&secret, &link).expect("linked");

    let refused =
        Upload::parse(&json!({ "files": [link], "site": "x.test" }), &gate()).expect_err("refused");

    assert!(refused.contains("is a link"), "{refused}");
}

#[test]
fn only_a_document_on_the_site_the_owner_allowed_takes_the_files() {
    let folder = scratch("site");
    let file = folder.join("a.txt");
    std::fs::write(&file, b"a").expect("written");
    let upload =
        Upload::parse(&json!({ "files": [file], "site": "shop.test" }), &gate()).expect("taken");

    assert!(upload.on_site("https://shop.test/up").is_ok());
    assert!(
        upload
            .on_site("http://shop.test/up")
            .expect_err("http")
            .contains("http://shop.test, not to shop.test")
    );
    let nas = Upload::parse(
        &json!({ "files": [file], "site": "http://NAS.test:8080/files" }),
        &gate(),
    )
    .expect("taken");
    assert_eq!(nas.site, "http://nas.test:8080");
    assert!(nas.on_site("http://nas.test:8080/up").is_ok());
    assert!(nas.on_site("https://nas.test:8080/up").is_err());
    assert!(
        upload
            .on_site("https://up.shop.test/")
            .expect_err("other")
            .contains("up.shop.test")
    );
    assert!(upload.on_site("about:srcdoc").is_err());
}

#[test]
fn files_the_model_may_not_reach_are_refused_before_the_browser_is_touched() {
    let home = scratch("home");
    let dotori = home.join("dotori");
    std::fs::create_dir_all(home.join(".ssh")).expect("a folder");
    std::fs::create_dir_all(dotori.join("data")).expect("a folder");
    std::fs::write(home.join(".ssh").join("id_ed25519"), b"KEY").expect("written");
    std::fs::write(dotori.join("data").join("vault.key"), b"KEY").expect("written");
    let reach = dotori_reach::Reach::new(
        Some(dotori_reach::Private {
            folder: dotori.clone(),
            open: dotori.join("work"),
        }),
        &dotori_reach::Bases {
            home: Some(home.clone()),
            ..dotori_reach::Bases::default()
        },
    );

    for (file, said) in [
        (
            home.join(".ssh").join("id_ed25519"),
            "keys, tokens or logins",
        ),
        (dotori.join("data").join("vault.key"), "dotori's own"),
    ] {
        let refused = Upload::parse(&json!({ "files": [file], "site": "x.test" }), &reach)
            .expect_err("refused");
        assert!(refused.contains(said), "{refused}");
    }
}
