use std::path::PathBuf;

use dotori_core::conversation::Entry;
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

use base64::Engine as _;
use base64::engine::general_purpose::STANDARD;

use super::*;

fn folder(name: &str) -> PathBuf {
    dotori_testing::folder(&format!("files-{name}"))
}

fn request(conversation: &[Entry]) -> ModelRequest {
    crate::llm::samples::request(conversation.to_vec())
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

fn carried_files(conversation: &[Entry]) -> Vec<Sent> {
    conversation
        .iter()
        .flat_map(files_of)
        .map(|file| Sent {
            at: At::Here(file.path.clone()),
            file: file.clone(),
            carried: true,
        })
        .collect()
}

fn noise(path: &Path, side: u32, seed: u32) {
    let mut state = seed.wrapping_mul(2_654_435_761) | 1;
    RgbaImage::from_fn(side, side, |_, _| {
        state ^= state << 13;
        state ^= state >> 17;
        state ^= state << 5;
        let [r, g, b, _] = state.to_le_bytes();
        image::Rgba([r, g, b, 255])
    })
    .save(path)
    .expect("saved");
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

    let files = look(&request(&conversation), Room::DEFAULT).await;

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

    let files = look(&request(&conversation), Room::DEFAULT).await;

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

    let files = look(&request(&conversation), Room::DEFAULT).await;

    let Entry::Heard { message, .. } = &conversation[0] else {
        unreachable!("sent makes a heard message")
    };
    assert_eq!(files.now(&message.content.attachments()[0]), None);
}

#[tokio::test]
async fn a_picture_on_another_pc_is_seen_through_the_copy_here() {
    let dir = folder("copied");
    let copy = dir.join("copy.png");
    RgbaImage::from_pixel(4, 4, image::Rgba([0, 0, 0, 255]))
        .save(&copy)
        .expect("saved");
    let mut there = attachment::describe(&copy).expect("described");
    there.path = String::from("C:\\shot.png");
    there.pc = Some(String::from("laptop"));
    let mut own = attachment::describe(&copy).expect("described");
    own.pc = Some(String::from("desk"));
    let mut conversation = sent(&[&copy]);
    let Entry::Heard { message, .. } = &mut conversation[0] else {
        unreachable!("sent makes a heard message")
    };
    message.content = Content::with_attachments("", vec![there.clone(), own]).expect("files");
    let mut request = request(&conversation);
    request.files.pc = Some(String::from("desk"));

    let without = look(&request, Room::DEFAULT).await;
    request.files.copies.push(dotori_core::llm::CopyHere {
        pc: String::from("laptop"),
        path: there.path.clone(),
        here: copy.to_string_lossy().into_owned(),
    });
    let with = look(&request, Room::DEFAULT).await;

    assert_eq!(seen(&without, &conversation, 0), Now::Away);
    assert!(matches!(seen(&with, &conversation, 0), Now::Same(Some(_))));
    assert!(matches!(seen(&with, &conversation, 1), Now::Same(Some(_))));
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
                next: None,
                running: None,
            }),
        },
        Entry::ToolReturned {
            call: ToolCallId::new("c2"),
            result: Err(ToolError::new(String::from("failed"))),
        },
    ];

    let files = look(&request(&conversation), Room::DEFAULT).await;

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
fn only_the_newest_pictures_a_request_shows_are_read_and_only_once() {
    let dir = folder("many");
    let paths: Vec<PathBuf> = (0..MOST_PICTURES + 5)
        .map(|n| {
            let path = dir.join(format!("shot-{n}.png"));
            RgbaImage::new(4, 4).save(&path).expect("saved");
            path
        })
        .collect();
    let conversation = sent(&paths.iter().map(PathBuf::as_path).collect::<Vec<_>>());
    let album = Mutex::new(Album::new());
    looked(&carried_files(&conversation), &album, None);
    let files = looked(&carried_files(&conversation), &album, None);

    assert_eq!(album.lock().expect("album").encoded, MOST_PICTURES);
    assert_eq!(seen(&files, &conversation, 4), Now::LeftOut);
    assert!(matches!(seen(&files, &conversation, 5), Now::Same(Some(_))));
}

#[test]
fn pictures_too_heavy_together_are_not_read_again_in_each_request() {
    let dir = folder("heavy");
    let paths: Vec<PathBuf> = (0..8)
        .map(|n| {
            let path = dir.join(format!("shot-{n}.png"));
            noise(&path, 950, n + 1);
            path
        })
        .collect();
    let conversation = sent(&paths.iter().map(PathBuf::as_path).collect::<Vec<_>>());
    let album = Mutex::new(Album::new());
    looked(&carried_files(&conversation), &album, None);
    let once = album.lock().expect("album").encoded;
    let files = looked(&carried_files(&conversation), &album, None);

    let fit = (0..paths.len())
        .filter(|at| matches!(seen(&files, &conversation, *at), Now::Same(Some(_))))
        .count();
    assert!((1..paths.len()).contains(&fit), "{fit} fit");
    assert_eq!(once, fit + 1, "the first past the most is weighed once");
    assert_eq!(album.lock().expect("album").encoded, once);
}

#[test]
fn a_picture_a_request_no_longer_carries_is_not_read() {
    let dir = folder("before");
    let path = dir.join("shot.png");
    RgbaImage::new(4, 4).save(&path).expect("saved");
    let conversation = sent(&[&path]);
    let album = Mutex::new(Album::new());
    let old: Vec<Sent> = carried_files(&conversation)
        .into_iter()
        .map(|sent| Sent {
            carried: false,
            ..sent
        })
        .collect();

    let files = looked(&old, &album, None);

    assert_eq!(seen(&files, &conversation, 0), Now::LeftOut);
    assert_eq!(album.lock().expect("album").encoded, 0);
}

#[test]
fn the_album_keeps_no_more_bytes_than_a_request_carries_and_drops_the_least_used() {
    let mut album = Album::new();
    let mega = |n: u64| {
        let key = (format!("/shot-{n}.png"), n, n);
        let picture = Arc::new(Picture {
            path: PathBuf::from("/made.png"),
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

    looked(
        &carried_files(&conversation),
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
