use serde_json::json;

use super::*;

async fn asked(arguments: Value) -> Result<Source, String> {
    Source::asked(&arguments).await
}

fn url(text: &str) -> Url {
    Url::parse(text).expect("an address")
}

struct Page {
    folder: PathBuf,
    path: PathBuf,
}

impl Page {
    fn new(name: &str) -> Self {
        let folder =
            std::env::temp_dir().join(format!("dotori-shot-{name}-{}", std::process::id()));
        std::fs::create_dir_all(&folder).expect("a folder");
        let path = folder.join("a page.html");
        std::fs::write(&path, "<h1>hi</h1>").expect("written");
        Self { folder, path }
    }
}

impl Drop for Page {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.folder);
    }
}

#[tokio::test]
async fn a_picture_is_of_one_file_or_one_address() {
    let page = Page::new("one");
    let path = page.path.to_str().expect("a path");
    assert!(matches!(
        asked(json!({ "path": path })).await,
        Ok(Source::File(_))
    ));
    for address in [
        "http://localhost:3000/a",
        "http://app.localhost/",
        "https://127.0.0.1:8443/",
        "http://[::1]:5173/",
    ] {
        assert!(
            matches!(
                asked(json!({ "url": address })).await,
                Ok(Source::ThisPc(_))
            ),
            "{address}"
        );
    }
    for arguments in [
        json!({}),
        json!({ "url": "http://localhost/", "path": path }),
        json!({ "url": 3 }),
        json!({ "url": "localhost:3000" }),
        json!({ "url": format!("file://{path}") }),
        json!({ "url": "http://192.168.0.1/" }),
        json!({ "url": "http://169.254.169.254/latest" }),
        json!({ "url": "chrome://settings" }),
        json!({ "path": "a page.html" }),
        json!({ "path": page.folder }),
        json!({ "path": page.folder.join("gone.html") }),
    ] {
        assert!(asked(arguments.clone()).await.is_err(), "{arguments}");
    }
}

#[tokio::test]
async fn a_page_loads_only_what_its_source_may() {
    let page = Page::new("loads");
    let file = Url::from_file_path(&page.path).expect("an address");
    let folder = Url::from_directory_path(&page.folder).expect("an address");
    let here = url("http://127.0.0.1:9/api");
    let network = url("http://192.168.0.1/");
    let embedded = url("data:text/plain,hi");
    let from_file = Source::File(file.clone());
    let from_here = Source::ThisPc(url("http://localhost:3000/"));
    let from_internet = Source::Internet(url("https://example.com/"));

    for source in [&from_file, &from_here, &from_internet] {
        assert!(!source.admits(&network).await, "{source:?}");
        assert!(source.admits(&embedded).await, "{source:?}");
        assert!(source.admits(&url("https://1.1.1.1/a.css")).await);
        assert!(!source.admits(&url("chrome://version")).await);
    }
    assert!(from_file.admits(&file).await);
    assert!(!from_file.admits(&folder).await);
    assert!(!from_file.admits(&url("file://server/share/a.html")).await);
    assert!(!from_here.admits(&file).await);
    assert!(!from_internet.admits(&file).await);
    assert!(!from_file.admits(&here).await);
    assert!(!from_file.admits(&url("http://localhost:3000/")).await);
    assert!(from_here.admits(&here).await);
    assert!(!from_internet.admits(&here).await);
}

#[cfg(unix)]
#[tokio::test]
async fn a_file_that_holds_the_owners_keys_is_not_opened() {
    let keys = dotori_reach::Bases::here()
        .home
        .expect("a home")
        .join(".ssh/id_ed25519");
    let refused = asked(json!({ "path": keys })).await.expect_err("refused");
    assert!(refused.contains("keys"), "{refused}");
    let page = Source::File(url("file:///tmp/a.html"));
    assert!(
        !page
            .admits(&Url::from_file_path(&keys).expect("an address"))
            .await
    );
}

#[tokio::test(start_paused = true)]
async fn a_page_is_ready_once_loaded_and_quiet() {
    let source = Source::ThisPc(url("http://localhost/"));
    let mut loading = Loading::new();
    let request = json!({ "requestId": "1" });
    let worker = json!({ "requestId": "2", "loaderId": "" });
    loading.note("Network.requestWillBeSent", &worker, &source, "f");
    loading.note("Network.requestWillBeSent", &request, &source, "f");
    loading.note("Page.loadEventFired", &json!({}), &source, "f");
    time::advance(QUIET).await;
    assert!(!loading.quiet(), "a request is under way");
    loading.note("Network.loadingFinished", &request, &source, "f");
    assert!(!loading.quiet(), "it only just finished");
    time::advance(QUIET).await;
    assert!(loading.quiet());
}

#[test]
fn a_file_strays_when_anything_it_loads_came_from_a_private_address() {
    if fetch::proxied() {
        return;
    }
    let source = Source::File(url("file:///tmp/a.html"));
    for (address, strayed) in [("", false), ("93.184.215.14", false), ("127.0.0.1", true)] {
        let mut loading = Loading::new();
        let answered = json!({ "type": "Image", "response": { "remoteIPAddress": address } });
        loading.note("Network.responseReceived", &answered, &source, "f");
        assert_eq!(loading.strayed.is_some(), strayed, "{address}");
    }
}

#[test]
fn a_profile_left_long_ago_is_removed_and_one_in_use_is_kept() {
    let page = Page::new("left");
    let profile = page.folder.join(format!("{PROFILE}1"));
    let other = page.folder.join("other");
    std::fs::create_dir_all(profile.join("Default")).expect("a folder");
    std::fs::create_dir_all(&other).expect("a folder");
    remove_left(&page.folder, LEFT_FOR);
    assert!(profile.exists(), "it may be in use");
    remove_left(&page.folder, Duration::ZERO);
    assert!(!profile.exists());
    assert!(other.exists());
}

#[test]
fn an_internet_page_that_a_private_address_answered_strays() {
    let answered = |address: &str| {
        json!({
            "type": "Document",
            "frameId": "f",
            "response": { "status": 200, "remoteIPAddress": address },
        })
    };
    if fetch::proxied() {
        return;
    }
    let source = Source::Internet(url("https://example.com/"));
    for (address, strayed) in [
        ("93.184.215.14", false),
        ("127.0.0.1", true),
        ("[::1]", true),
    ] {
        let mut loading = Loading::new();
        loading.note("Network.responseReceived", &answered(address), &source, "f");
        assert_eq!(loading.strayed.is_some(), strayed, "{address}");
        assert_eq!(loading.status, Some(200));
    }
}
