use super::*;

fn url(text: &str) -> Url {
    Url::parse(text).expect("a URL")
}

fn folder(name: &str) -> PathBuf {
    let folder =
        std::env::temp_dir().join(format!("dotori-downloads-{}-{name}", std::process::id()));
    let _ = std::fs::remove_dir_all(&folder);
    std::fs::create_dir_all(&folder).expect("made");
    folder
}

#[test]
fn a_name_comes_from_the_last_part_of_the_path() {
    assert_eq!(stem(&url("https://x.kr/files/notice.pdf")), "notice");
    assert_eq!(
        stem(&url("https://x.kr/a/%EA%B3%B5%EA%B3%A0%EB%AC%B8.pdf")),
        "공고문"
    );
    assert_eq!(
        stem(&url("https://x.kr/a/report%202026.v2.docx/")),
        "report_2026_v2"
    );
    assert_eq!(stem(&url("https://x.kr/download?id=7")), "download");
    assert_eq!(stem(&url("https://x.kr/")), "document");
    assert_eq!(
        stem(&url("https://x.kr/..%2F..%2Fetc%2Fpasswd")),
        "etc_passwd"
    );
    assert_eq!(stem(&url("https://x.kr/con.pdf")), "document");
    assert_eq!(
        stem(&url(&format!("https://x.kr/{}.pdf", "a".repeat(300)))).len(),
        80
    );
}

#[test]
fn a_document_is_saved_without_replacing_one_of_the_same_name() {
    let work = folder("same-name");
    let from = url("https://x.kr/notice.pdf");
    let first = save(&work, &from, Format::Pdf, b"%PDF-1 first").expect("saved");
    let second = save(&work, &from, Format::Pdf, b"%PDF-1 second").expect("saved");
    assert_eq!(first, work.join("downloads").join("notice.pdf"));
    assert_eq!(second, work.join("downloads").join("notice-2.pdf"));
    assert_eq!(std::fs::read(&first).expect("read"), b"%PDF-1 first");
    assert_eq!(std::fs::read(&second).expect("read"), b"%PDF-1 second");
    let docx = save(&work, &url("https://x.kr/form"), Format::Docx, b"PK").expect("saved");
    assert_eq!(docx, work.join("downloads").join("form.docx"));
}

#[test]
fn a_pasted_picture_is_kept_in_attachments_under_a_new_name() {
    let work = folder("pasted");
    let first = pasted(&work, "png", b"one").expect("saved");
    let second = pasted(&work, "png", b"two").expect("saved");
    assert_eq!(first, work.join("attachments").join("pasted.png"));
    assert_eq!(second, work.join("attachments").join("pasted-2.png"));
    assert_eq!(std::fs::read(&first).expect("read"), b"one");
    assert_eq!(std::fs::read(&second).expect("read"), b"two");
}

#[test]
fn a_picture_of_a_window_is_kept_beside_the_pasted_ones() {
    let work = folder("window");
    pasted(&work, "png", b"pasted").expect("saved");
    let first = window_picture(&work, "jpg", b"one").expect("saved");
    let second = window_picture(&work, "jpg", b"two").expect("saved");
    assert_eq!(first, work.join("attachments").join("window.jpg"));
    assert_eq!(second, work.join("attachments").join("window-2.jpg"));
    assert_eq!(std::fs::read(&second).expect("read"), b"two");
}
