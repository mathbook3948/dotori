use std::sync::Mutex;

use serde_json::json;

use dotori_mcp::fetch::WebAnswer;
use dotori_mcp::routine::WebFuture;

use super::*;

#[derive(Default)]
struct Pages {
    pages: Mutex<Vec<(String, u16, String)>>,
    asked: Mutex<Vec<String>>,
}

impl Pages {
    fn with(pages: &[(&str, u16, &str)]) -> Self {
        Self {
            pages: Mutex::new(
                pages
                    .iter()
                    .map(|(url, status, body)| ((*url).to_owned(), *status, (*body).to_owned()))
                    .collect(),
            ),
            asked: Mutex::default(),
        }
    }

    fn asked(&self) -> Vec<String> {
        self.asked.lock().expect("unpoisoned").clone()
    }
}

impl Web for Pages {
    fn send(&self, request: WebRequest) -> WebFuture<'_> {
        self.asked
            .lock()
            .expect("unpoisoned")
            .push(request.url.clone());
        let found = self
            .pages
            .lock()
            .expect("unpoisoned")
            .iter()
            .find(|(url, _, _)| *url == request.url)
            .cloned();
        Box::pin(async move {
            let (_, status, body) = found.unwrap_or((String::new(), 404, String::new()));
            Ok(WebAnswer {
                status,
                headers: Vec::new(),
                body,
                elsewhere: None,
            })
        })
    }
}

const API: &str = "https://api.github.com/repos/acme/skills/contents";
const RAW: &str = "https://raw.githubusercontent.com/acme/skills/main";

fn listing(items: &[(&str, &str, usize)]) -> String {
    serde_json::Value::Array(
        items
            .iter()
            .map(|(name, kind, size)| json!({ "name": name, "type": kind, "size": size }))
            .collect(),
    )
    .to_string()
}

fn folder() -> Source {
    Source::Folder {
        owner: String::from("acme"),
        repo: String::from("skills"),
        reference: String::from("main"),
        path: vec![String::from("pay")],
    }
}

#[test]
fn a_skill_md_address_and_a_github_folder_address_are_the_sources_and_nothing_else_is() {
    assert_eq!(
        Source::parse("https://example.com/skills/pay/SKILL.md#top").expect("a file"),
        Source::File(Url::parse("https://example.com/skills/pay/SKILL.md").expect("a url"))
    );
    assert_eq!(
        Source::parse("https://raw.githubusercontent.com/acme/skills/main/pay/SKILL.md")
            .expect("raw"),
        Source::File(
            Url::parse("https://raw.githubusercontent.com/acme/skills/main/pay/SKILL.md")
                .expect("a url")
        )
    );
    assert_eq!(
        Source::parse("https://github.com/acme/skills/tree/main/pay").expect("tree"),
        folder()
    );
    assert_eq!(
        Source::parse("https://github.com/acme/skills/tree/main/pay/").expect("tree"),
        folder(),
        "a trailing slash names the same folder"
    );
    assert_eq!(
        Source::parse("https://github.com/acme/skills/blob/main/pay/SKILL.md").expect("blob"),
        folder(),
        "the page of a SKILL.md stands for its folder"
    );
    assert_eq!(
        Source::parse("https://github.com/acme/skills/tree/main").expect("root"),
        Source::Folder {
            owner: String::from("acme"),
            repo: String::from("skills"),
            reference: String::from("main"),
            path: Vec::new(),
        }
    );
    assert_eq!(
        folder().address(),
        "https://github.com/acme/skills/tree/main/pay"
    );

    for refused in [
        "https://gitlab.com/acme/skills/tree/main/pay",
        "https://example.com/skills/pay",
        "https://example.com/",
        "https://github.com/acme/skills",
        "https://github.com/acme/skills/issues/3",
        "https://github.com/acme/skills/blob/main/pay/README.md",
        "https://github.com/acme/skills/tree/main/a%2fb",
        "ftp://example.com/SKILL.md",
        "file:///etc/SKILL.md",
        "not an address",
    ] {
        assert!(Source::parse(refused).is_err(), "{refused} was taken");
    }
}

#[test]
fn private_and_local_addresses_are_refused_as_fetch_url_refuses_them() {
    for refused in [
        "http://127.0.0.1/SKILL.md",
        "http://localhost:8080/SKILL.md",
        "http://192.168.1.5/SKILL.md",
        "http://10.0.0.1/pay/SKILL.md",
        "http://[::1]/SKILL.md",
        "http://169.254.169.254/SKILL.md",
    ] {
        let error = Source::parse(refused).expect_err(refused);
        assert!(
            error.contains("public") || error.contains("this machine"),
            "{refused}: {error}"
        );
    }
}

#[tokio::test]
async fn a_skill_md_address_fetches_that_file_alone() {
    let web = Pages::with(&[(
        "https://example.com/pay/SKILL.md",
        200,
        "---\nname: pay\n---\n",
    )]);

    let fetched = fetch(
        &web,
        &Source::parse("https://example.com/pay/SKILL.md").expect("a file"),
    )
    .await
    .expect("fetched");

    assert_eq!(fetched.files.len(), 1);
    assert_eq!(fetched.files[0].path, "SKILL.md");
    assert_eq!(web.asked(), ["https://example.com/pay/SKILL.md"]);
}

#[tokio::test]
async fn a_github_folder_is_read_within_the_one_level_rule_and_what_does_not_fit_is_left_out() {
    let web = Pages::with(&[
        (
            &format!("{API}/pay?ref=main"),
            200,
            &listing(&[
                ("SKILL.md", "file", 10),
                ("README.md", "file", 10),
                (".github", "dir", 0),
                ("references", "dir", 0),
                ("scripts", "dir", 0),
                ("tests", "dir", 0),
                ("link", "symlink", 0),
            ]),
        ),
        (
            &format!("{API}/pay/references?ref=main"),
            200,
            &listing(&[("login.md", "file", 5), ("deep", "dir", 0)]),
        ),
        (
            &format!("{API}/pay/scripts?ref=main"),
            200,
            &listing(&[("run.js", "file", 5)]),
        ),
        (&format!("{RAW}/pay/SKILL.md"), 200, "main text"),
        (&format!("{RAW}/pay/references/login.md"), 200, "login text"),
        (&format!("{RAW}/pay/scripts/run.js"), 200, "run text"),
    ]);

    let fetched = fetch(&web, &folder()).await.expect("fetched");

    let paths: Vec<&str> = fetched
        .files
        .iter()
        .map(|file| file.path.as_str())
        .collect();
    assert_eq!(paths, ["SKILL.md", "references/login.md", "scripts/run.js"]);
    assert_eq!(fetched.files[1].text, "login text");
    assert_eq!(
        fetched.skipped,
        ["README.md", "references/deep/", "tests/"],
        "what a skill has no place for is named, not silently dropped"
    );
    assert!(
        web.asked()
            .iter()
            .all(|url| url.starts_with("https://api.github.com/")
                || url.starts_with("https://raw.githubusercontent.com/")),
        "only GitHub's two hosts are asked: {:?}",
        web.asked()
    );
}

#[tokio::test]
async fn a_folder_that_breaks_a_cap_or_is_not_text_or_is_not_found_fails_with_the_reason() {
    let missing = Pages::default();
    let error = fetch(&missing, &folder()).await.expect_err("not found");
    assert!(error.contains("not found"), "{error}");

    let busy = Pages::with(&[(&format!("{API}/pay?ref=main"), 403, "rate limit")]);
    assert!(
        fetch(&busy, &folder())
            .await
            .expect_err("refused")
            .contains("too many")
    );

    let no_main = Pages::with(&[(
        &format!("{API}/pay?ref=main"),
        200,
        &listing(&[("README.md", "file", 3)]),
    )]);
    assert!(
        fetch(&no_main, &folder())
            .await
            .expect_err("no skill")
            .contains("no SKILL.md")
    );

    let big = Pages::with(&[(
        &format!("{API}/pay?ref=main"),
        200,
        &listing(&[("SKILL.md", "file", 1 << 20)]),
    )]);
    let error = fetch(&big, &folder()).await.expect_err("too long");
    assert!(error.contains("longer than"), "{error}");
    assert_eq!(
        big.asked().len(),
        1,
        "a file over the cap is not downloaded"
    );

    let binary = Pages::with(&[
        (
            &format!("{API}/pay?ref=main"),
            200,
            &listing(&[("SKILL.md", "file", 3)]),
        ),
        (&format!("{RAW}/pay/SKILL.md"), 200, "ab\u{FFFD}cd"),
    ]);
    assert!(
        fetch(&binary, &folder())
            .await
            .expect_err("binary")
            .contains("not UTF-8")
    );

    let file = Pages::with(&[(&format!("{API}/pay?ref=main"), 200, "{\"type\": \"file\"}")]);
    assert!(
        fetch(&file, &folder())
            .await
            .expect_err("a file")
            .contains("not a skill's folder")
    );
}

#[tokio::test]
async fn a_folder_with_more_files_than_a_skill_may_have_is_refused_whole() {
    let many: Vec<(String, &str, usize)> = (0..skills::MAX_FILES)
        .map(|n| (format!("f{n}.md"), "file", 1))
        .collect();
    let many: Vec<(&str, &str, usize)> = many
        .iter()
        .map(|(name, kind, size)| (name.as_str(), *kind, *size))
        .collect();
    let web = Pages::with(&[
        (
            &format!("{API}/pay?ref=main"),
            200,
            &listing(&[("SKILL.md", "file", 1), ("references", "dir", 0)]),
        ),
        (
            &format!("{API}/pay/references?ref=main"),
            200,
            &listing(&many),
        ),
    ]);

    let error = fetch(&web, &folder()).await.expect_err("too many");

    assert!(error.contains("more than 20 files"), "{error}");
}
