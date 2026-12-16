use std::cell::RefCell;
use std::collections::HashMap;
use std::fs;

use super::*;

const SOURCE: &str = "https://github.com/acme/dotori";
const LATEST: &str = "https://api.github.com/repos/acme/dotori/releases/latest";

#[derive(Default)]
struct Stand {
    pages: HashMap<String, Vec<u8>>,
    asked: RefCell<Vec<String>>,
}

impl Stand {
    fn with(mut self, url: &str, body: &[u8]) -> Self {
        self.pages.insert(url.to_owned(), body.to_vec());
        self
    }
}

impl Web for Stand {
    fn each_chunk(
        &self,
        url: &str,
        longest: usize,
        take: &mut dyn FnMut(&[u8]) -> Result<(), String>,
    ) -> impl Future<Output = Result<(), String>> {
        self.asked.borrow_mut().push(url.to_owned());
        let answer = match self.pages.get(url) {
            Some(body) if body.len() <= longest => body.chunks(3).try_for_each(take),
            Some(_) => Err(String::from("too large")),
            None => Err(String::from("the server answered 404 Not Found")),
        };
        async move { answer }
    }
}

fn download(tag: &str, name: &str) -> String {
    format!("https://github.com/acme/dotori/releases/download/{tag}/{name}")
}

fn release(tag: &str) -> String {
    let asset = |name: String| json_asset(&name, &download(tag, &name));
    serde_json::json!({
        "tag_name": tag,
        "html_url": format!("https://github.com/acme/dotori/releases/tag/{tag}"),
        "assets": [
            asset(format!("dotori-{tag}-windows-x64-setup.exe")),
            asset(format!("dotori-{tag}-macos-arm64.dmg")),
            asset(format!("dotori-{tag}-linux-amd64.deb")),
            asset(format!("dotori-{tag}-linux-x86_64.tar.gz")),
            asset(String::from("SHA256SUMS")),
        ]
    })
    .to_string()
}

fn json_asset(name: &str, url: &str) -> serde_json::Value {
    serde_json::json!({ "name": name, "browser_download_url": url, "size": 7 })
}

fn sha(body: &[u8]) -> String {
    Sha256::digest(body)
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect()
}

fn dmg() -> Installer {
    Installer {
        kind: Kind::MacDisk,
        name: String::from("dotori-v0.1.2-macos-arm64.dmg"),
        url: download("v0.1.2", "dotori-v0.1.2-macos-arm64.dmg"),
        sums: download("v0.1.2", "SHA256SUMS"),
        size: 7,
    }
}

fn scratch(name: &str) -> PathBuf {
    let folder =
        std::env::temp_dir().join(format!("dotori-releases-{name}-{}", std::process::id()));
    let _ = fs::remove_dir_all(&folder);
    folder
}

fn run<T>(work: impl Future<Output = T>) -> T {
    block_on(work).expect("a runtime")
}

#[test]
fn a_newer_release_names_its_page_and_this_pc_s_installer() {
    let found = newer(&release("v0.1.2"), SOURCE, "0.1.1", Some(Kind::MacDisk)).expect("newer");

    assert_eq!(found.version, "0.1.2");
    assert_eq!(
        found.page,
        "https://github.com/acme/dotori/releases/tag/v0.1.2"
    );
    assert_eq!(found.installer, Some(dmg()));
}

#[test]
fn the_same_or_an_older_release_is_not_newer() {
    assert_eq!(newer(&release("v0.1.1"), SOURCE, "0.1.1", None), None);
    assert_eq!(newer(&release("v0.1.0"), SOURCE, "0.1.1", None), None);
}

#[test]
fn versions_compare_as_numbers_not_words() {
    assert!(newer(&release("v0.1.10"), SOURCE, "0.1.9", None).is_some());
    assert!(newer(&release("v0.2.0"), SOURCE, "0.1.10", None).is_some());
    assert!(newer(&release("v1.0.0"), SOURCE, "0.99.99", None).is_some());
}

#[test]
fn an_installer_away_from_the_release_s_own_download_address_is_not_taken() {
    let name = "dotori-v0.1.2-macos-arm64.dmg";
    for elsewhere in [
        format!("http://github.com/acme/dotori/releases/download/v0.1.2/{name}"),
        format!("https://example.com/acme/dotori/releases/download/v0.1.2/{name}"),
        format!("https://github.com/other/dotori/releases/download/v0.1.2/{name}"),
        format!("https://github.com/acme/dotori/releases/download/v0.1.1/{name}"),
        download("v0.1.2", "another-name.dmg"),
    ] {
        let answer = serde_json::json!({
            "tag_name": "v0.1.2",
            "html_url": "https://github.com/acme/dotori/releases/tag/v0.1.2",
            "assets": [
                json_asset(name, &elsewhere),
                json_asset("SHA256SUMS", &download("v0.1.2", "SHA256SUMS")),
            ]
        })
        .to_string();

        let found = newer(&answer, SOURCE, "0.1.1", Some(Kind::MacDisk)).expect("newer");

        assert_eq!(found.installer, None, "{elsewhere}");
    }
}

#[test]
fn a_release_without_checksums_offers_only_its_page() {
    let name = "dotori-v0.2.0-windows-x64-setup.exe";
    let answer = serde_json::json!({
        "tag_name": "v0.2.0",
        "html_url": "https://github.com/acme/dotori/releases/tag/v0.2.0",
        "assets": [json_asset(name, &download("v0.2.0", name))]
    })
    .to_string();

    let found = newer(&answer, SOURCE, "0.1.1", Some(Kind::WindowsSetup)).expect("newer");

    assert_eq!(found.installer, None);
    assert_eq!(
        found.page,
        "https://github.com/acme/dotori/releases/tag/v0.2.0"
    );
}

#[test]
fn an_answer_that_is_not_a_release_says_nothing() {
    assert_eq!(newer("not json", SOURCE, "0.1.1", None), None);
    assert_eq!(
        newer(r#"{"message": "Not Found"}"#, SOURCE, "0.1.1", None),
        None
    );
    assert_eq!(newer(&release("nightly"), SOURCE, "0.1.1", None), None);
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
        let found = newer(&release("v0.1.2"), SOURCE, "0.1.1", Some(kind)).expect("newer");
        let name = found.installer.expect("an installer").name;
        assert!(name.ends_with(kind.ending()), "{kind:?} took {name}");
    }
}

#[test]
fn the_check_asks_github_about_the_repository_dotori_comes_from() {
    let web = Stand::default().with(LATEST, release("v9.0.0").as_bytes());

    let found = run(asked(&web, SOURCE, "0.1.1", None)).expect("newer");

    assert_eq!(found.version, "9.0.0");
    assert_eq!(*web.asked.borrow(), vec![LATEST.to_owned()]);
}

#[test]
fn a_check_that_cannot_reach_github_says_nothing() {
    assert_eq!(run(asked(&Stand::default(), SOURCE, "0.1.1", None)), None);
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
fn checksums_are_read_the_way_sha256sum_writes_them() {
    let hash = "a".repeat(64);
    let sums = format!("{hash}  dotori.dmg\n{}  other.deb\n", "b".repeat(64));
    assert_eq!(sum_of(&sums, "dotori.dmg"), Some(hash.as_str()));
    assert_eq!(
        sum_of(&format!("{hash} *dotori.dmg"), "dotori.dmg"),
        Some(hash.as_str())
    );
    assert_eq!(sum_of(&sums, "dotori"), None);
    assert_eq!(sum_of("short  dotori.dmg", "dotori.dmg"), None);
}

#[test]
fn an_installer_the_checksums_vouch_for_lands_whole_in_the_folder() {
    let folder = scratch("whole");
    let body = b"disk image bytes";
    let sums = format!("{}  {}\n", sha(body), dmg().name);
    let web = Stand::default()
        .with(&dmg().sums, sums.as_bytes())
        .with(&dmg().url, body);

    let got = RefCell::new(Vec::new());
    let path = run(fetched(&web, &folder, &dmg(), &|so_far| {
        got.borrow_mut().push(so_far)
    }))
    .expect("fetched");

    assert_eq!(got.into_inner(), [3, 6, 9, 12, 15, 16]);
    assert_eq!(path, folder.join(&dmg().name));
    assert_eq!(fs::read(&path).expect("read"), body);
    assert!(!folder.join(format!("{}.part", dmg().name)).exists());
    let _ = fs::remove_dir_all(&folder);
}

#[test]
fn an_installer_whose_hash_differs_is_not_kept() {
    let folder = scratch("differs");
    let sums = format!("{}  {}\n", sha(b"what was published"), dmg().name);
    let web = Stand::default()
        .with(&dmg().sums, sums.as_bytes())
        .with(&dmg().url, b"something else");

    assert_eq!(
        run(fetched(&web, &folder, &dmg(), &|_| {})),
        Err(Unfetched::Unverified)
    );
    assert_eq!(fs::read_dir(&folder).expect("listed").count(), 0);
    let _ = fs::remove_dir_all(&folder);
}

#[test]
fn an_installer_the_checksums_do_not_name_is_not_fetched() {
    let folder = scratch("unnamed");
    let sums = format!("{}  another-file.dmg\n", "a".repeat(64));
    let web = Stand::default()
        .with(&dmg().sums, sums.as_bytes())
        .with(&dmg().url, b"disk image");

    assert_eq!(
        run(fetched(&web, &folder, &dmg(), &|_| {})),
        Err(Unfetched::Unverified)
    );
    assert_eq!(*web.asked.borrow(), vec![dmg().sums]);
    assert!(!folder.join(&dmg().name).exists());
}

#[test]
fn a_fetched_installer_takes_the_place_of_the_one_before() {
    let folder = scratch("old");
    fs::create_dir_all(&folder).expect("folder made");
    fs::write(folder.join("dotori-v0.1.1-macos-arm64.dmg"), "old").expect("written");
    let sums = format!("{}  {}\n", sha(b"new"), dmg().name);
    let web = Stand::default()
        .with(&dmg().sums, sums.as_bytes())
        .with(&dmg().url, b"new");

    run(fetched(&web, &folder, &dmg(), &|_| {})).expect("fetched");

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
    assert_eq!(left, vec![dmg().name]);
    let _ = fs::remove_dir_all(&folder);
}

#[test]
fn an_installer_name_that_leaves_the_folder_is_refused() {
    let folder = scratch("bad");
    for name in ["../dotori.dmg", "a/b.dmg", ".hidden", ""] {
        let installer = Installer {
            name: name.to_owned(),
            ..dmg()
        };
        assert!(
            run(fetched(&Stand::default(), &folder, &installer, &|_| {})).is_err(),
            "{name}"
        );
    }
    assert!(!folder.exists());
}

#[test]
fn a_failed_download_leaves_no_installer_behind() {
    let folder = scratch("gone");
    let sums = format!("{}  {}\n", sha(b"x"), dmg().name);
    let web = Stand::default().with(&dmg().sums, sums.as_bytes());

    assert!(matches!(
        run(fetched(&web, &folder, &dmg(), &|_| {})),
        Err(Unfetched::Failed(_))
    ));
    assert_eq!(fs::read_dir(&folder).expect("listed").count(), 0);
    let _ = fs::remove_dir_all(&folder);
}
