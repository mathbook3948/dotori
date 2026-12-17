use super::*;

#[test]
fn content_keeps_the_text_as_given() {
    assert_eq!(
        Content::parse(" hi ").map(|content| content.as_str().to_owned()),
        Ok(String::from(" hi "))
    );
}

#[test]
fn blank_content_is_rejected() {
    assert_eq!(Content::parse(""), Err(EmptyContentError));
    assert_eq!(Content::parse(" \n\t"), Err(EmptyContentError));
}

fn file(path: &str) -> Attachment {
    Attachment {
        path: path.to_owned(),
        size: 1,
        modified_ms: 0,
        image: None,
        pc: None,
    }
}

#[test]
fn files_alone_are_something_said() {
    let content = Content::with_attachments(" ", vec![file("/a.pdf")]).expect("files");
    assert_eq!(content.as_str(), " ");
    assert_eq!(content.attachments(), [file("/a.pdf")]);
    assert_eq!(
        Content::with_attachments(" ", Vec::new()),
        Err(EmptyContentError)
    );
}

#[test]
fn pictures_are_told_by_their_first_bytes() {
    for (head, format) in [
        (&b"\x89PNG\r\n\x1a\n...."[..], Some(ImageFormat::Png)),
        (&[0xFF, 0xD8, 0xFF, 0xE0][..], Some(ImageFormat::Jpeg)),
        (&b"GIF89a.."[..], Some(ImageFormat::Gif)),
        (&b"RIFF\0\0\0\0WEBPVP8 "[..], Some(ImageFormat::Webp)),
        (&b"RIFF\0\0\0\0WAVE"[..], None),
        (&b"%PDF-1.7"[..], None),
        (&b""[..], None),
    ] {
        assert_eq!(ImageFormat::sniff(head), format, "{head:?}");
    }
}

#[test]
fn a_quote_keeps_only_the_start_of_long_words() {
    let long = "가".repeat(Quote::KEPT + 50);
    let quote = Quote::new(Speaker::Assistant, &long, None);
    assert_eq!(quote.text().chars().count(), Quote::KEPT + 1);
    assert!(quote.text().ends_with('…'));
    let again = Quote::new(Speaker::Assistant, quote.text(), None);
    assert_eq!(again, quote);
}

#[test]
fn a_short_quote_is_kept_whole() {
    let quote = Quote::new(Speaker::Owner, "  내일 몇 시야?\n", None);
    assert_eq!(quote.text(), "내일 몇 시야?");
    assert_eq!(quote.by(), Speaker::Owner);
}

#[test]
fn the_text_of_split_content_keeps_its_quote() {
    let quote = Quote::new(Speaker::Assistant, "earlier", None);
    let content = Content::with_attachments("that one", vec![file("/a.txt")])
        .expect("content")
        .quoting(Some(quote.clone()));
    let (text, files) = content.split();
    assert_eq!(text.expect("text").quote(), Some(&quote));
    assert_eq!(files.expect("files").quote(), None);
}
