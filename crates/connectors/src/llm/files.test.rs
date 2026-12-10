use std::path::PathBuf;

use dotori_core::conversation::ThreadRef;
use dotori_core::id::ChannelId;
use dotori_core::id::ExternalMessageId;
use dotori_core::id::ExternalUserId;
use dotori_core::message::Address;
use dotori_core::message::Content;
use dotori_core::message::Message;
use dotori_core::message::Place;
use dotori_core::message::Role;
use dotori_core::message::Sender;
use image::GenericImageView;
use image::RgbaImage;

use super::*;

fn folder(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("dotori-files-{name}-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).expect("dir");
    dir
}

fn sent(paths: &[&Path]) -> Vec<Entry> {
    let attachments = paths
        .iter()
        .map(|path| attachment::describe(path).expect("described"))
        .collect();
    vec![Entry::Heard {
        thread: ThreadRef::new(0),
        message: Message {
            id: ExternalMessageId::new("1"),
            address: Address {
                channel: ChannelId::parse("app").expect("valid"),
                place: Place::new("main"),
            },
            sender: Sender {
                id: ExternalUserId::new("me"),
                name: String::from("Me"),
                role: Role::Owner,
            },
            content: Content::with_attachments("", attachments).expect("files"),
            audience: None,
            at: None,
        },
    }]
}

fn seen(files: &Files, conversation: &[Entry], at: usize) -> Now {
    let Entry::Heard { message, .. } = &conversation[0] else {
        unreachable!("sent makes a heard message")
    };
    files
        .now(&message.content.attachments()[at])
        .cloned()
        .expect("looked at")
}

fn decoded(picture: &Picture) -> (u32, u32) {
    let bytes = STANDARD.decode(&picture.data).expect("base64");
    image::load_from_memory(&bytes)
        .expect("a picture")
        .dimensions()
}

#[tokio::test]
async fn a_big_picture_is_sent_scaled_down_and_a_small_one_as_it_is() {
    let dir = folder("scale");
    let big = dir.join("wide.png");
    RgbaImage::from_pixel(3136, 1000, image::Rgba([10, 20, 30, 128]))
        .save(&big)
        .expect("saved");
    let small = dir.join("small.png");
    RgbaImage::from_pixel(40, 30, image::Rgba([1, 2, 3, 255]))
        .save(&small)
        .expect("saved");
    let conversation = sent(&[&big, &small]);

    let files = look(&conversation).await;

    let Now::Same(Some(wide)) = seen(&files, &conversation, 0) else {
        panic!("the wide picture is seen")
    };
    assert_eq!(wide.media_type, "image/png", "transparency keeps PNG");
    assert_eq!(decoded(&wide), (1568, 500));
    let Now::Same(Some(as_is)) = seen(&files, &conversation, 1) else {
        panic!("the small picture is seen")
    };
    assert_eq!(
        STANDARD.decode(&as_is.data).expect("base64"),
        fs::read(&small).expect("read")
    );
}

#[tokio::test]
async fn a_file_that_changed_or_went_away_is_told_and_not_shown() {
    let dir = folder("moved");
    let picture = dir.join("shot.png");
    RgbaImage::from_pixel(4, 4, image::Rgba([0, 0, 0, 255]))
        .save(&picture)
        .expect("saved");
    let notes = dir.join("notes.pdf");
    fs::write(&notes, b"%PDF-1.7 one").expect("written");
    let report = dir.join("report.pdf");
    fs::write(&report, b"%PDF-1.7").expect("written");
    let conversation = sent(&[&picture, &notes, &report]);
    fs::write(&notes, b"%PDF-1.7 longer now").expect("rewritten");
    fs::remove_file(&picture).expect("removed");

    let files = look(&conversation).await;

    assert_eq!(seen(&files, &conversation, 0), Now::Gone);
    assert_eq!(seen(&files, &conversation, 1), Now::Changed);
    assert_eq!(seen(&files, &conversation, 2), Now::Same(None));
}

#[tokio::test]
async fn a_file_on_another_pc_is_not_looked_at() {
    let dir = folder("elsewhere");
    let path = dir.join("a.pdf");
    fs::write(&path, b"%PDF").expect("written");
    let mut conversation = sent(&[&path]);
    let Entry::Heard { message, .. } = &mut conversation[0] else {
        unreachable!("sent makes a heard message")
    };
    let mut attachment = message.content.attachments()[0].clone();
    attachment.pc = Some(String::from("laptop"));
    message.content = Content::with_attachments("", vec![attachment]).expect("files");

    let files = look(&conversation).await;

    let Entry::Heard { message, .. } = &conversation[0] else {
        unreachable!("sent makes a heard message")
    };
    assert_eq!(files.now(&message.content.attachments()[0]), None);
}

#[test]
fn a_file_that_only_claims_to_be_a_picture_is_not_sent() {
    let dir = folder("claims");
    let path = dir.join("fake.png");
    fs::write(&path, b"\x89PNG\r\n\x1a\nnot really").expect("written");
    assert_eq!(encode(&path, ImageFormat::Png), None);
    assert_eq!(encode(&path, ImageFormat::Jpeg), None);
}
