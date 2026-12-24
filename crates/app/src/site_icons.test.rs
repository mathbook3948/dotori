use std::cell::RefCell;
use std::collections::HashMap;
use std::fs::File;
use std::future::Future;
use std::io::Cursor;
use std::time::Duration;
use std::time::SystemTime;

use dotori_mcp::fetch::Got;
use image::DynamicImage;
use image::ImageFormat;
use image::Rgba;
use image::RgbaImage;

use super::*;

struct Web {
    files: HashMap<String, Got>,
    asked: RefCell<Vec<String>>,
}

impl Web {
    fn new(files: &[(&str, &str, Vec<u8>)]) -> Self {
        Self {
            files: files
                .iter()
                .map(|(url, kind, body)| {
                    (
                        (*url).to_owned(),
                        Got {
                            url: (*url).to_owned(),
                            kind: (*kind).to_owned(),
                            body: body.clone(),
                        },
                    )
                })
                .collect(),
            asked: RefCell::new(Vec::new()),
        }
    }
}

impl Read for Web {
    fn read(&self, url: &str, longest: usize) -> impl Future<Output = Result<Got, String>> {
        self.asked.borrow_mut().push(url.to_owned());
        let got = self
            .files
            .get(url)
            .filter(|got| got.body.len() <= longest)
            .cloned()
            .ok_or_else(|| String::from("the server answered 404 Not Found"));
        async move { got }
    }
}

fn found(web: &Web, origin: &str) -> Option<Vec<u8>> {
    tokio::runtime::Builder::new_current_thread()
        .build()
        .unwrap()
        .block_on(find(web, origin))
}

fn png(side: u32, color: [u8; 4]) -> Vec<u8> {
    let image = RgbaImage::from_pixel(side, side, Rgba(color));
    let mut png = Vec::new();
    DynamicImage::ImageRgba8(image)
        .write_to(&mut Cursor::new(&mut png), ImageFormat::Png)
        .unwrap();
    png
}

fn ico(side: u32) -> Vec<u8> {
    let image = RgbaImage::from_pixel(side, side, Rgba([0, 120, 212, 255]));
    let mut ico = Vec::new();
    DynamicImage::ImageRgba8(image)
        .write_to(&mut Cursor::new(&mut ico), ImageFormat::Ico)
        .unwrap();
    ico
}

fn side_of(png: &[u8]) -> (u32, u32) {
    let image = image::load_from_memory(png).unwrap();
    (image.width(), image.height())
}

#[test]
fn a_page_names_its_icons_best_first() {
    let html = r#"<html><head>
        <link rel="icon" href="/favicon-16.png" sizes="16x16">
        <LINK REL="shortcut icon" HREF="icons/big.png" SIZES="96x96">
        <link rel=apple-touch-icon href=//cdn.example.net/touch.png>
        <link rel="mask-icon" href="/mask.svg">
        <link rel="stylesheet" href="/site.css">
        <link rel="icon" type="image/svg+xml" href="https://static.example.net/logo.svg?v=1&amp;b=2">
    </head></html>"#;
    assert_eq!(
        links("https://example.com/login/start?next=1", html),
        [
            "https://static.example.net/logo.svg?v=1&b=2",
            "https://cdn.example.net/touch.png",
            "https://example.com/login/icons/big.png",
            "https://example.com/favicon-16.png",
        ]
    );
}

#[test]
fn a_page_cannot_name_an_icon_on_another_scheme() {
    let html = r#"<link rel="icon" href="javascript:alert(1)"><link rel="icon" href="file:///etc/passwd"><link rel="icon" href="">"#;
    assert!(links("https://example.com/", html).is_empty());
}

#[test]
fn an_icon_written_into_the_page_is_read_from_it() {
    let inline_png = STANDARD.encode(png(16, [10, 20, 30, 255]));
    let html = format!(r#"<link rel="icon" href="data:image/png;base64,{inline_png}">"#);
    let web = Web::new(&[("https://example.com/", "text/html", html.into_bytes())]);
    let icon = found(&web, "https://example.com").expect("the inline icon");
    assert_eq!(side_of(&icon), (SIDE, SIDE));
    assert_eq!(*web.asked.borrow(), ["https://example.com/"]);
}

#[test]
fn a_sign_in_host_takes_the_icon_of_the_page_it_sends_the_owner_to() {
    let mut web = Web::new(&[(
        "https://www.office.com/favicon.ico",
        "image/x-icon",
        ico(32),
    )]);
    web.files.insert(
        String::from("https://login.microsoftonline.com/"),
        Got {
            url: String::from("https://www.office.com/login?es=Click"),
            kind: String::from("text/html; charset=utf-8"),
            body: br#"<link rel="shortcut icon" href="/favicon.ico">"#.to_vec(),
        },
    );
    let icon = found(&web, "https://login.microsoftonline.com").expect("the page's icon");
    assert_eq!(side_of(&icon), (SIDE, SIDE));
    assert_eq!(
        *web.asked.borrow(),
        [
            "https://login.microsoftonline.com/",
            "https://www.office.com/favicon.ico",
        ]
    );
}

#[test]
fn the_domain_above_a_site_is_never_asked() {
    let web = Web::new(&[("https://github.io/favicon.ico", "image/x-icon", ico(32))]);
    assert_eq!(found(&web, "https://someone.github.io"), None);
    assert_eq!(
        *web.asked.borrow(),
        [
            "https://someone.github.io/",
            "https://someone.github.io/favicon.ico",
        ]
    );
}

#[test]
fn a_site_whose_page_names_nothing_gives_its_favicon() {
    let web = Web::new(&[
        ("https://crates.io/", "text/html", b"<html></html>".to_vec()),
        ("https://crates.io/favicon.ico", "image/x-icon", ico(48)),
    ]);
    assert!(found(&web, "https://crates.io").is_some());
}

#[test]
fn an_icon_that_does_not_read_as_a_picture_is_passed_over() {
    let html =
        r#"<link rel="icon" href="/broken.png" sizes="64x64"><link rel="icon" href="/good.png">"#;
    let web = Web::new(&[
        (
            "https://example.com/",
            "text/html",
            html.as_bytes().to_vec(),
        ),
        (
            "https://example.com/broken.png",
            "image/png",
            b"not a picture".to_vec(),
        ),
        (
            "https://example.com/good.png",
            "image/png",
            png(24, [200, 30, 30, 255]),
        ),
    ]);
    assert!(found(&web, "https://example.com").is_some());
}

#[test]
fn a_site_with_no_icon_anywhere_gives_none() {
    let web = Web::new(&[(
        "https://portal.example.com/",
        "text/html",
        b"<p>hi</p>".to_vec(),
    )]);
    assert_eq!(found(&web, "https://portal.example.com"), None);
}

#[test]
fn an_icon_is_kept_square_at_its_side() {
    let wide = {
        let image = RgbaImage::from_pixel(40, 20, Rgba([0, 0, 0, 255]));
        let mut png = Vec::new();
        DynamicImage::ImageRgba8(image)
            .write_to(&mut Cursor::new(&mut png), ImageFormat::Png)
            .unwrap();
        png
    };
    let kept = shrink(&wide).unwrap();
    assert_eq!(side_of(&kept), (SIDE, SIDE));
    let image = image::load_from_memory(&kept).unwrap().to_rgba8();
    assert_eq!(image.get_pixel(SIDE / 2, 0).0[3], 0, "the top stays clear");
    assert_eq!(image.get_pixel(SIDE / 2, SIDE / 2).0[3], 255);
}

#[test]
fn a_drawn_icon_is_kept_as_a_picture() {
    let svg = br##"<?xml version="1.0"?><svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 10 10"><rect width="10" height="10" fill="#f80"/></svg>"##;
    assert_eq!(side_of(&shrink(svg).unwrap()), (SIDE, SIDE));
}

#[test]
fn a_drawn_icon_never_draws_a_file_from_this_pc() {
    let file = std::env::temp_dir().join(format!("dotori-site-icon-{}.svg", std::process::id()));
    std::fs::write(
        &file,
        r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 16 16"><rect width="16" height="16" fill="red"/></svg>"#,
    )
    .unwrap();
    let svg = format!(
        r#"<svg xmlns="http://www.w3.org/2000/svg" xmlns:xlink="http://www.w3.org/1999/xlink" viewBox="0 0 16 16"><image width="16" height="16" xlink:href="{}"/></svg>"#,
        file.display()
    );
    assert_eq!(shrink(svg.as_bytes()), None);
    std::fs::remove_file(&file).unwrap();
}

#[test]
fn an_empty_or_clear_icon_is_none() {
    assert_eq!(shrink(b"<html>oops</html>"), None);
    assert_eq!(shrink(&png(16, [0, 0, 0, 0])), None);
}

#[test]
fn each_site_has_a_file_named_for_its_host() {
    let folder = Path::new("/cache/sites");
    assert_eq!(
        path(folder, &site("https://Login.Example.com:8443")),
        Some(folder.join("login.example.com_8443.png"))
    );
    assert_eq!(path(folder, &site("https://../../etc")), None);
    assert_eq!(path(folder, &site("https://example.com/a")), None);
    assert_eq!(path(folder, &site("example.com")), None);
    let picture = |address: &str| path(folder, &Source::Picture(address.to_owned()));
    let first = picture("https://a.example/icon.png").unwrap();
    assert!(first.starts_with(folder));
    assert!(
        first
            .file_name()
            .unwrap()
            .to_string_lossy()
            .starts_with("picture-")
    );
    assert_eq!(picture("https://a.example/icon.png"), Some(first.clone()));
    assert_ne!(picture("https://a.example/other.png"), Some(first));
}

#[tokio::test]
async fn a_site_is_asked_from_a_blocking_task_of_a_running_program() {
    let folder = std::env::temp_dir().join(format!("dotori-site-icons-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&folder);
    let source = site("https://localhost");
    let (at, asked) = (folder.clone(), source.clone());
    let changed = tokio::task::spawn_blocking(move || refresh(&at, &[asked]))
        .await
        .expect("asked without a panic");
    assert!(!changed);
    assert_eq!(kept(&folder, &source), Kept::Nothing);
}

fn site(origin: &str) -> Source {
    Source::Site(origin.to_owned())
}

#[test]
fn a_named_picture_is_read_only_from_https_or_inline() {
    let web = Web::new(&[(
        "https://a.example/icon.png",
        "image/png",
        png(32, [9, 9, 9, 255]),
    )]);
    let read = |address: &str| {
        tokio::runtime::Builder::new_current_thread()
            .build()
            .unwrap()
            .block_on(picture(&web, address))
    };
    assert!(read("https://a.example/icon.png").is_some());
    assert_eq!(read("http://a.example/icon.png"), None);
    assert_eq!(read("file:///etc/hosts"), None);
    assert_eq!(read("data:text/html,<b>hi</b>"), None);
    let inline = format!(
        "data:image/png;base64,{}",
        STANDARD.encode(png(16, [1, 2, 3, 255]))
    );
    assert!(read(&inline).is_some());
}

#[test]
fn a_site_that_gave_no_icon_is_asked_again_after_a_week() {
    let folder = std::env::temp_dir().join(format!("dotori-site-icons-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&folder);
    let now = SystemTime::now();
    let origin = &site("https://example.com");
    assert!(is_due(&folder, origin, now), "never asked");
    let file = path(&folder, origin).unwrap();
    keep(&folder, &file, &[]).unwrap();
    assert!(!is_due(&folder, origin, now), "asked just now");
    assert_eq!(shown(&folder, origin), None);
    File::options()
        .write(true)
        .open(&file)
        .unwrap()
        .set_modified(now - ASK_AGAIN - Duration::from_secs(60))
        .unwrap();
    assert!(is_due(&folder, origin, now), "asked over a week ago");
    keep(&folder, &file, &png(SIDE, [1, 2, 3, 255])).unwrap();
    assert!(
        !is_due(&folder, origin, now + ASK_AGAIN * 10),
        "an icon is kept"
    );
    assert_eq!(shown(&folder, origin), Some(file));
    std::fs::remove_dir_all(&folder).unwrap();
}

#[test]
fn an_icon_goes_only_after_a_week_that_no_source_named_it() {
    let folder = std::env::temp_dir().join(format!("dotori-icon-folder-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&folder);
    let now = SystemTime::now();
    let used = site("https://used.example");
    let left = Source::Picture(String::from("https://a.example/old.png"));
    for source in [&used, &left] {
        keep(&folder, &path(&folder, source).unwrap(), &[1]).unwrap();
    }

    forget_unused(&folder, &[], now);
    assert!(
        path(&folder, &left).unwrap().exists(),
        "an empty list loses nothing"
    );

    let later = now + ASK_AGAIN + Duration::from_secs(60);
    forget_unused(
        &folder,
        std::slice::from_ref(&used),
        now + Duration::from_secs(60),
    );
    forget_unused(&folder, std::slice::from_ref(&used), later);
    assert!(path(&folder, &used).unwrap().exists(), "named, so used");
    assert!(
        !path(&folder, &left).unwrap().exists(),
        "unnamed for a week"
    );
    std::fs::remove_dir_all(&folder).unwrap();
}

#[test]
fn what_is_kept_for_a_source_says_whether_a_look_still_has_to_ask() {
    let folder = std::env::temp_dir().join(format!("dotori-kept-{}", std::process::id()));
    std::fs::create_dir_all(&folder).expect("a folder");
    let given = Source::Site(String::from("https://given.example"));
    let none = Source::Site(String::from("https://none.example"));
    let unasked = Source::Site(String::from("https://unasked.example"));
    let given_at = path(&folder, &given).expect("a file");
    std::fs::write(&given_at, [1]).expect("written");
    std::fs::write(path(&folder, &none).expect("a file"), []).expect("written");

    assert_eq!(kept(&folder, &given), Kept::Icon(given_at));
    assert_eq!(
        kept(&folder, &none),
        Kept::Nothing,
        "it gave none a moment ago"
    );
    assert_eq!(kept(&folder, &unasked), Kept::Due);
    let _ = std::fs::remove_dir_all(&folder);
}

#[test]
fn only_the_formats_sites_serve_icons_in_are_decoded() {
    let opaque = DynamicImage::ImageRgba8(RgbaImage::from_pixel(16, 16, Rgba([9, 99, 199, 255])));
    let written = |format: ImageFormat| {
        let mut bytes = Vec::new();
        opaque
            .write_to(&mut Cursor::new(&mut bytes), format)
            .expect("written");
        bytes
    };

    for taken in [
        ImageFormat::Png,
        ImageFormat::Bmp,
        ImageFormat::Gif,
        ImageFormat::Ico,
    ] {
        assert!(shrink(&written(taken)).is_some(), "{taken:?}");
    }
    for refused in [ImageFormat::Tiff, ImageFormat::Pnm, ImageFormat::Qoi] {
        assert_eq!(shrink(&written(refused)), None, "{refused:?}");
    }
}
