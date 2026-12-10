use std::path::PathBuf;

use super::*;

fn folder(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("dotori-attachment-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("dir");
    dir
}

#[test]
fn a_file_is_described_as_it_is_now() {
    let path = folder("now").join("shot.png");
    std::fs::write(&path, b"\x89PNG\r\n\x1a\nrest").expect("written");
    let described = describe(&path).expect("described");
    assert_eq!(described.path, path.to_string_lossy());
    assert_eq!(described.size, 12);
    assert_eq!(described.image, Some(ImageFormat::Png));
    assert_eq!(described.pc, None);
    assert!(described.modified_ms > 0);
}

#[test]
fn only_absolute_paths_to_files_are_described() {
    let dir = folder("kinds");
    assert!(describe(Path::new("relative.pdf")).is_err());
    assert!(describe(&dir).is_err());
    assert!(describe(&dir.join("gone.pdf")).is_err());
}

#[test]
fn an_attachment_reads_back_as_written() {
    let attachment = Attachment {
        path: String::from("/home/me/a.webp"),
        size: 3,
        modified_ms: 4,
        image: Some(ImageFormat::Webp),
        pc: Some(String::from("laptop")),
    };
    let line = serde_json::to_string(&AttachmentForm::of(&attachment)).expect("written");
    let read: AttachmentForm = serde_json::from_str(&line).expect("read");
    assert_eq!(read.into_attachment(), attachment);
}
