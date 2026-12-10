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
