use std::cell::RefCell;
use std::collections::HashMap;
use std::fs;

use super::*;

const SOURCE: &str = "https://github.com/acme/dotori";
const LATEST: &str = "https://api.github.com/repos/acme/dotori/releases/latest";

#[derive(Default)]
struct Web {
    pages: HashMap<String, Vec<u8>>,
    asked: RefCell<Vec<String>>,
}

impl Web {
    fn with(mut self, url: &str, body: &str) -> Self {
        self.pages.insert(url.to_owned(), body.as_bytes().to_vec());
        self
    }
}

impl Read for Web {
    fn read(&self, url: &str, longest: usize) -> impl Future<Output = Result<Got, String>> {
        self.asked.borrow_mut().push(url.to_owned());
        let answer = match self.pages.get(url) {
            Some(body) if body.len() <= longest => Ok(Got {
                url: url.to_owned(),
                kind: String::new(),
                body: body.clone(),
            }),
            Some(_) => Err(String::from("too large")),
            None => Err(String::from("the server answered 404 Not Found")),
        };
        async move { answer }
    }
}

fn release(tag: &str) -> String {
    serde_json::json!({
        "tag_name": tag,
        "html_url": format!("https://github.com/acme/dotori/releases/tag/{tag}"),
        "assets": [
            { "name": format!("dotori-{tag}-windows-x64-setup.exe"), "browser_download_url": "https://example.com/setup.exe" },
            { "name": format!("dotori-{tag}-macos-arm64.dmg"), "browser_download_url": "https://example.com/dotori.dmg" },
            { "name": format!("dotori-{tag}-linux-amd64.deb"), "browser_download_url": "https://example.com/dotori.deb" },
            { "name": format!("dotori-{tag}-linux-x86_64.tar.gz"), "browser_download_url": "https://example.com/dotori.tar.gz" },
            { "name": "SHA256SUMS", "browser_download_url": "https://example.com/SHA256SUMS" }
        ]
    })
    .to_string()
}

fn run<T>(work: impl Future<Output = T>) -> T {
    block_on(work).expect("a runtime")
}

#[test]
fn a_newer_release_names_its_page_and_this_pc_s_installer() {
    let found = newer(&release("v0.1.2"), "0.1.1", Some(Kind::MacDisk)).expect("newer");

    assert_eq!(found.version, "0.1.2");
    assert_eq!(
        found.page,
        "https://github.com/acme/dotori/releases/tag/v0.1.2"
    );
    assert_eq!(
        found.installer,
        Some(Installer {
            name: String::from("dotori-v0.1.2-macos-arm64.dmg"),
            url: String::from("https://example.com/dotori.dmg"),
        })
    );
}

#[test]
fn the_same_or_an_older_release_is_not_newer() {
    assert_eq!(newer(&release("v0.1.1"), "0.1.1", None), None);
    assert_eq!(newer(&release("v0.1.0"), "0.1.1", None), None);
}

#[test]
fn versions_compare_as_numbers_not_words() {
    assert!(newer(&release("v0.1.10"), "0.1.9", None).is_some());
    assert!(newer(&release("v0.2.0"), "0.1.10", None).is_some());
    assert!(newer(&release("v1.0.0"), "0.99.99", None).is_some());
}

#[test]
fn a_release_without_this_pc_s_installer_still_names_its_page() {
    let answer = serde_json::json!({
        "tag_name": "v0.2.0",
        "html_url": "https://github.com/acme/dotori/releases/tag/v0.2.0",
        "assets": []
    })
    .to_string();

    let found = newer(&answer, "0.1.1", Some(Kind::WindowsSetup)).expect("newer");

    assert_eq!(found.installer, None);
    assert_eq!(
        found.page,
        "https://github.com/acme/dotori/releases/tag/v0.2.0"
    );
}

#[test]
fn an_answer_that_is_not_a_release_says_nothing() {
    assert_eq!(newer("not json", "0.1.1", None), None);
    assert_eq!(newer(r#"{"message": "Not Found"}"#, "0.1.1", None), None);
    assert_eq!(newer(&release("nightly"), "0.1.1", None), None);
}

#[test]
fn linux_takes_the_package_only_when_a_package_put_the_program_under_usr() {
    assert_eq!(
        Kind::linux(Path::new("/usr/bin/dotori")),
        Kind::LinuxPackage
    );
    assert_eq!(
        Kind::linux(Path::new("/home/owner/dotori/dotori")),
        Kind::LinuxArchive
    );
}

#[test]
fn each_installer_kind_matches_only_its_own_file() {
    for kind in [
        Kind::WindowsSetup,
        Kind::MacDisk,
        Kind::LinuxPackage,
        Kind::LinuxArchive,
    ] {
        let found = newer(&release("v0.1.2"), "0.1.1", Some(kind)).expect("newer");
        let name = found.installer.expect("an installer").name;
        assert!(name.ends_with(kind.ending()), "{kind:?} took {name}");
    }
}

#[test]
fn the_check_asks_github_about_the_repository_dotori_comes_from() {
    let web = Web::default().with(LATEST, &release("v9.0.0"));

    let found = run(asked(&web, SOURCE, "0.1.1", None)).expect("newer");

    assert_eq!(found.version, "9.0.0");
    assert_eq!(*web.asked.borrow(), vec![LATEST.to_owned()]);
}

#[test]
fn a_check_that_cannot_reach_github_says_nothing() {
    let web = Web::default();

    assert_eq!(run(asked(&web, SOURCE, "0.1.1", None)), None);
}

#[test]
fn only_a_github_repository_address_is_asked() {
    assert_eq!(latest_address(SOURCE).as_deref(), Some(LATEST));
    assert_eq!(
        latest_address("https://github.com/acme/dotori/").as_deref(),
        Some(LATEST)
    );
    assert_eq!(latest_address("https://example.com/acme/dotori"), None);
    assert_eq!(latest_address("https://github.com/acme"), None);
    assert_eq!(
        latest_address("https://github.com/acme/dotori/tree/main"),
        None
    );
}

#[test]
fn the_built_in_source_is_a_repository_github_can_be_asked_about() {
    assert!(latest_address(about::SOURCE).is_some());
}

#[test]
fn a_fetched_installer_lands_whole_in_the_folder() {
    let folder = std::env::temp_dir().join(format!("dotori-releases-{}", std::process::id()));
    let _ = fs::remove_dir_all(&folder);
    let installer = Installer {
        name: String::from("dotori-v0.1.2-macos-arm64.dmg"),
        url: String::from("https://example.com/dotori.dmg"),
    };
    let web = Web::default().with(&installer.url, "disk image");

    let path = run(fetched(&web, &folder, &installer)).expect("fetched");

    assert_eq!(path, folder.join("dotori-v0.1.2-macos-arm64.dmg"));
    assert_eq!(fs::read_to_string(&path).expect("read"), "disk image");
    assert!(!folder.join("dotori-v0.1.2-macos-arm64.dmg.part").exists());
    let _ = fs::remove_dir_all(&folder);
}

#[test]
fn a_fetched_installer_takes_the_place_of_the_one_before() {
    let folder = std::env::temp_dir().join(format!("dotori-releases-old-{}", std::process::id()));
    let _ = fs::remove_dir_all(&folder);
    fs::create_dir_all(&folder).expect("folder made");
    fs::write(folder.join("dotori-v0.1.1-macos-arm64.dmg"), "old").expect("written");
    let installer = Installer {
        name: String::from("dotori-v0.1.2-macos-arm64.dmg"),
        url: String::from("https://example.com/dotori.dmg"),
    };
    let web = Web::default().with(&installer.url, "new");

    run(fetched(&web, &folder, &installer)).expect("fetched");

    let left: Vec<String> = fs::read_dir(&folder)
        .expect("listed")
        .map(|entry| {
            entry
                .expect("entry")
                .file_name()
                .to_string_lossy()
                .into_owned()
        })
        .collect();
    assert_eq!(left, vec![installer.name.clone()]);
    let _ = fs::remove_dir_all(&folder);
}

#[test]
fn an_installer_name_that_leaves_the_folder_is_refused() {
    let folder = std::env::temp_dir().join(format!("dotori-releases-bad-{}", std::process::id()));
    let web = Web::default().with("https://example.com/x", "x");
    for name in ["../dotori.dmg", "a/b.dmg", ".hidden", ""] {
        let installer = Installer {
            name: name.to_owned(),
            url: String::from("https://example.com/x"),
        };
        assert!(run(fetched(&web, &folder, &installer)).is_err(), "{name}");
    }
    assert!(!folder.exists());
}

#[test]
fn a_failed_fetch_leaves_no_installer_behind() {
    let folder = std::env::temp_dir().join(format!("dotori-releases-gone-{}", std::process::id()));
    let _ = fs::remove_dir_all(&folder);
    let installer = Installer {
        name: String::from("dotori-v0.1.2-linux-amd64.deb"),
        url: String::from("https://example.com/missing.deb"),
    };

    assert!(run(fetched(&Web::default(), &folder, &installer)).is_err());
    assert!(!folder.join(&installer.name).exists());
}
