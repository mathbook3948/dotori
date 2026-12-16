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
use dotori_core::tool::ToolCallId;
use dotori_core::tool::ToolError;
use dotori_core::tool::ToolOutput;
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
            host: None,
            pc: None,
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

#[tokio::test]
async fn a_picture_a_tool_made_is_looked_at_like_one_the_owner_sent() {
    let dir = folder("made");
    let path = dir.join("window.png");
    RgbaImage::from_pixel(4, 4, image::Rgba([0, 0, 0, 255]))
        .save(&path)
        .expect("saved");
    let made = attachment::describe(&path).expect("described");
    let conversation = vec![
        Entry::ToolReturned {
            call: ToolCallId::new("c1"),
            result: Ok(ToolOutput {
                text: String::from("a window"),
                attachments: vec![made.clone()],
                waits_for_owner: false,
            }),
        },
        Entry::ToolReturned {
            call: ToolCallId::new("c2"),
            result: Err(ToolError {
                detail: String::from("failed"),
            }),
        },
    ];

    let files = look(&conversation).await;

    assert!(matches!(files.now(&made), Some(Now::Same(Some(_)))));
}

#[test]
fn a_file_that_only_claims_to_be_a_picture_is_not_sent() {
    let dir = folder("claims");
    let path = dir.join("fake.png");
    fs::write(&path, b"\x89PNG\r\n\x1a\nnot really").expect("written");
    assert_eq!(encode(&path, ImageFormat::Png), None);
    assert_eq!(encode(&path, ImageFormat::Jpeg), None);
}

#[test]
fn pictures_once_encoded_are_not_encoded_again_however_many_there_are() {
    let dir = folder("many");
    let paths: Vec<PathBuf> = (0..MOST_PICTURES + 5)
        .map(|n| {
            let path = dir.join(format!("shot-{n}.png"));
            RgbaImage::new(4, 4).save(&path).expect("saved");
            path
        })
        .collect();
    let conversation = sent(&paths.iter().map(PathBuf::as_path).collect::<Vec<_>>());
    let Entry::Heard { message, .. } = &conversation[0] else {
        unreachable!("sent makes a heard message")
    };
    let album = Mutex::new(Album::new());
    looked(message.content.attachments(), &album, None);
    looked(message.content.attachments(), &album, None);
    assert_eq!(album.lock().expect("album").encoded, paths.len());
}

#[test]
fn the_album_keeps_no_more_bytes_than_a_request_carries_and_drops_the_least_used() {
    let mut album = Album::new();
    let mega = |n: u64| {
        let key = (format!("/shot-{n}.png"), n, n);
        let picture = Arc::new(Picture {
            media_type: "image/png",
            data: "A".repeat(4 * 1024 * 1024),
        });
        (key, picture)
    };
    for n in 0..4 {
        let (key, picture) = mega(n);
        album.put(key, picture);
    }
    assert!(album.get(&mega(0).0).is_some(), "used again");
    let (key, picture) = mega(4);
    album.put(key, picture);
    assert!(album.bytes <= MOST_PICTURE_BYTES);
    assert!(album.get(&mega(0).0).is_some(), "used lately, so kept");
    assert!(
        album.get(&mega(1).0).is_none(),
        "used longest ago, so dropped"
    );
}

#[test]
fn a_file_in_the_attachments_folder_is_marked_read_and_one_elsewhere_is_left_alone() {
    let root = folder("touch");
    let attachments = root.join("work").join("attachments");
    let lookalike = root.join("mine").join("work").join("attachments");
    let pasted = attachments.join("notes.txt");
    let own = lookalike.join("notes.txt");
    let long_ago = SystemTime::now() - Duration::from_secs(40 * 24 * 60 * 60);
    for path in [&pasted, &own] {
        fs::create_dir_all(path.parent().expect("a folder")).expect("dir");
        fs::write(path, b"notes").expect("written");
    }
    let conversation = sent(&[&pasted, &own]);
    for path in [&pasted, &own] {
        fs::File::options()
            .write(true)
            .open(path)
            .expect("opened")
            .set_times(fs::FileTimes::new().set_accessed(long_ago))
            .expect("set");
    }
    let accessed = |path: &Path| fs::metadata(path).expect("meta").accessed().expect("time");
    let changed = |path: &Path| fs::metadata(path).expect("meta").modified().expect("time");
    let before = changed(&pasted);

    let Entry::Heard { message, .. } = &conversation[0] else {
        unreachable!("sent makes a heard message")
    };
    looked(
        message.content.attachments(),
        &Mutex::new(Album::new()),
        Some(&attachments),
    );

    assert!(accessed(&pasted) > long_ago + Duration::from_secs(60));
    assert_eq!(
        changed(&pasted),
        before,
        "the modified time still tells a change"
    );
    assert!(
        accessed(&own) < long_ago + Duration::from_secs(60),
        "a folder of the owner's with the same name is not dotori's"
    );
}
