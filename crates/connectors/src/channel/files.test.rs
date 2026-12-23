use tokio::io::AsyncReadExt;
use tokio::io::AsyncWriteExt;
use tokio::net::TcpListener;

use super::*;

fn work() -> &'static Path {
    attachment::test_work()
}

async fn serve(status: u16, kind: &'static str, body: Vec<u8>) -> String {
    let listener = TcpListener::bind("127.0.0.1:0").await.expect("bound");
    let address = listener.local_addr().expect("has address");
    tokio::spawn(async move {
        let (mut stream, _) = listener.accept().await.expect("accepted");
        let mut read = Vec::new();
        let mut buffer = [0u8; 4096];
        while !read.windows(4).any(|w| w == b"\r\n\r\n") {
            let n = stream.read(&mut buffer).await.expect("readable");
            if n == 0 {
                break;
            }
            read.extend_from_slice(&buffer[..n]);
        }
        let head = format!(
            "HTTP/1.1 {status} Mock\r\ncontent-type: {kind}\r\ncontent-length: {}\r\nconnection: close\r\n\r\n",
            body.len()
        );
        let _ = stream.write_all(head.as_bytes()).await;
        let _ = stream.write_all(&body).await;
        let _ = stream.shutdown().await;
    });
    format!("http://{address}/file")
}

fn offered(name: &str, size: Option<u64>, url: &str) -> Offered {
    Offered::ready(
        name.to_owned(),
        size,
        Ok(dotori_http::client().build().expect("a client").get(url)),
    )
}

#[tokio::test]
async fn a_sent_file_is_kept_under_its_own_name_and_handed_on_by_path() {
    let attachments = work().join(kept::ATTACHMENTS);
    let png = b"\x89PNG\r\n\x1a\n rest of the picture".to_vec();
    let first = serve(200, "image/png", png.clone()).await;
    let second = serve(200, "image/png", b"\x89PNG\r\n\x1a\n other".to_vec()).await;

    let (fetched, missed) = fetch(vec![
        offered("화면 캡처.PNG", Some(png.len() as u64), &first),
        offered("화면 캡처.PNG", None, &second),
    ])
    .await;

    assert!(missed.is_empty(), "{missed:?}");
    let paths: Vec<PathBuf> = fetched
        .iter()
        .map(|file| PathBuf::from(&file.path))
        .collect();
    assert_eq!(
        paths,
        [
            attachments.join("화면_캡처.png"),
            attachments.join("화면_캡처-2.png")
        ]
    );
    assert_eq!(std::fs::read(&paths[0]).expect("read"), png);
    assert_eq!(fetched[0].size, png.len() as u64);
    assert_eq!(
        fetched[0].image,
        Some(dotori_core::message::ImageFormat::Png)
    );
}

#[tokio::test]
async fn a_file_that_cannot_be_fetched_is_named_with_why_and_leaves_nothing_behind() {
    work();
    let gone = serve(404, "text/plain", b"no".to_vec()).await;
    let page = serve(200, "text/html", b"<html>sign in</html>".to_vec()).await;

    let (fetched, missed) = fetch(vec![
        offered("gone.pdf", Some(10), &gone),
        Offered {
            page_means: Some("the app needs files:read"),
            ..offered("report.pdf", Some(20), &page)
        },
        offered("huge.mov", Some(MOST + 1), "http://127.0.0.1:9/never"),
        Offered::ready(
            String::from("big.zip"),
            Some(30 << 20),
            Err(String::from("too large for bots")),
        ),
    ])
    .await;

    assert!(fetched.is_empty());
    let reasons: Vec<(&str, &str)> = missed
        .iter()
        .map(|missed| (missed.name.as_str(), missed.reason.as_str()))
        .collect();
    assert_eq!(reasons[0].0, "gone.pdf");
    assert!(reasons[0].1.contains("404"), "{}", reasons[0].1);
    assert_eq!(reasons[1], ("report.pdf", "the app needs files:read"));
    assert_eq!(
        reasons[2],
        ("huge.mov", "it is larger than the 1 GB dotori fetches")
    );
    assert_eq!(reasons[3], ("big.zip", "too large for bots"));
    assert_eq!(missed[3].size, Some(30 << 20));
    let left = std::fs::read_dir(work().join(kept::ATTACHMENTS))
        .map(|entries| {
            entries
                .flatten()
                .filter(|entry| {
                    let name = entry.file_name();
                    let name = name.to_string_lossy();
                    name.starts_with("gone") || name.starts_with("report")
                })
                .count()
        })
        .unwrap_or(0);
    assert_eq!(left, 0);
}

#[tokio::test]
async fn a_web_page_is_kept_when_the_file_is_one() {
    work();
    let page = serve(200, "text/html", b"<html>notes</html>".to_vec()).await;

    let (fetched, missed) = fetch(vec![Offered {
        page_means: Some("the app needs files:read"),
        ..offered("notes.html", None, &page)
    }])
    .await;

    assert!(missed.is_empty(), "{missed:?}");
    assert_eq!(fetched.len(), 1);
}

#[test]
fn a_file_too_large_for_a_channel_says_both_sizes() {
    let file = Outgoing {
        path: PathBuf::from("/tmp/movie.mp4"),
        name: String::from("movie.mp4"),
        size: 60 << 20,
    };
    assert_eq!(
        file.over(50 << 20, "Telegram"),
        Err(Unsent {
            name: String::from("movie.mp4"),
            reason: String::from("it is 60 MB, and Telegram takes files up to 50 MB"),
        })
    );
    assert_eq!(file.over(1 << 30, "Slack"), Ok(()));
}

#[test]
fn a_delivery_names_only_the_files_that_did_not_go() {
    assert!(delivered(Vec::new()).is_ok());
    let error = delivered(vec![
        Unsent {
            name: String::from("a.zip"),
            reason: String::from("too large"),
        },
        Unsent {
            name: String::from("b.pdf"),
            reason: String::from("gone"),
        },
    ])
    .expect_err("some did not go");
    assert_eq!(
        error.detail,
        "not sent: a.zip (too large), b.pdf (gone); any other file was sent"
    );
}

#[test]
fn sizes_read_as_the_channels_state_them() {
    assert_eq!(megabytes(1), "1 MB");
    assert_eq!(megabytes(20 << 20), "20 MB");
    assert_eq!(megabytes((20 << 20) + 1), "21 MB");
    assert_eq!(megabytes(1 << 30), "1 GB");
    assert_eq!(megabytes((1 << 30) + (512 << 20)), "1536 MB");
}

#[tokio::test]
async fn a_fetch_given_up_midway_leaves_nothing_behind() {
    let attachments = work().join(kept::ATTACHMENTS);
    let listener = TcpListener::bind("127.0.0.1:0").await.expect("bound");
    let address = listener.local_addr().expect("has address");
    let (sent, started) = tokio::sync::oneshot::channel::<()>();
    tokio::spawn(async move {
        let (mut stream, _) = listener.accept().await.expect("accepted");
        let mut buffer = [0u8; 4096];
        let _ = stream.read(&mut buffer).await;
        let head =
            "HTTP/1.1 200 Mock\r\ncontent-type: application/zip\r\ncontent-length: 1000000\r\n\r\n";
        let _ = stream.write_all(head.as_bytes()).await;
        let _ = stream.write_all(&[7u8; 1000]).await;
        let _ = sent.send(());
        std::future::pending::<()>().await;
    });
    let url = format!("http://{address}/file");

    let fetching = tokio::spawn(fetch(vec![offered("given-up.zip", None, &url)]));
    started.await.expect("began sending");
    let kept = attachments.join("given-up.zip");
    let written = || std::fs::metadata(&kept).is_ok_and(|kept| kept.len() > 0);
    for _ in 0..200 {
        if written() {
            break;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    assert!(written(), "the fetch began writing");
    fetching.abort();
    let _ = fetching.await;

    assert!(!kept.exists(), "the half-written file is gone");
}

fn carried(name: &str, bytes: &[u8]) -> Carried {
    Carried {
        name: name.to_owned(),
        data: BASE64.encode(bytes),
        id: String::new(),
    }
}

#[test]
fn a_file_a_phone_carries_is_kept_under_its_own_name_and_handed_on_by_path() {
    work();
    let png = [
        0x89, b'P', b'N', b'G', b'\r', b'\n', 0x1a, b'\n', 0, 0, 0, 0,
    ];

    let kept = keep_carried(vec![
        carried("beach.png", &png),
        carried("broken.txt", b"x"),
        Carried {
            name: String::from("not base64.txt"),
            data: String::from("%%%"),
            id: String::new(),
        },
    ]);

    assert_eq!(kept.len(), 3);
    assert_eq!(kept[2], None);
    let kept: Vec<Attachment> = kept.into_iter().flatten().collect();
    let photo = Path::new(&kept[0].path);
    assert_eq!(photo.parent(), attachment::attachments_folder());
    assert!(photo.file_name().is_some_and(|name| {
        name.to_string_lossy().starts_with("beach") && name.to_string_lossy().ends_with(".png")
    }));
    assert_eq!(std::fs::read(photo).expect("kept"), png);
    assert!(kept[0].image.is_some());
    assert_eq!(kept[1].size, 1);
}

#[test]
fn files_a_phone_carries_past_the_most_are_all_left_behind() {
    work();
    let half = vec![0u8; CARRIED_MOST / 2 + 1];

    let kept = keep_carried(vec![carried("one.bin", &half), carried("two.bin", &half)]);

    assert_eq!(kept, vec![None, None]);
}

#[test]
fn a_carried_file_is_answered_by_the_name_it_was_kept_under() {
    work();

    let kept = keep_carried(vec![
        carried("Sea View.JPG", b"one"),
        carried("Sea View.JPG", b"two"),
    ]);

    let names: Vec<String> = kept
        .iter()
        .map(|file| {
            let path = &file.as_ref().expect("kept").path;
            Path::new(path)
                .file_name()
                .expect("a name")
                .to_string_lossy()
                .into_owned()
        })
        .collect();
    assert_ne!(names[0], names[1]);
    assert!(names.iter().all(|name| name != "Sea View.JPG"));
    let read = |file: &Option<Attachment>| {
        std::fs::read(&file.as_ref().expect("kept").path).expect("kept")
    };
    assert_eq!(read(&kept[0]), b"one");
    assert_eq!(read(&kept[1]), b"two");
}

#[test]
fn only_files_with_no_other_home_are_carried_to_another_pc_and_only_as_many_as_fit() {
    let work = work();
    let kept = keep_carried(vec![carried("wave.txt", b"sea")]);
    let kept = kept[0].clone().expect("kept");
    let own_place = work.join("own-place.txt");
    std::fs::write(&own_place, b"mine").expect("written");
    let own_place = attachment::describe(&own_place).expect("described");
    let gone = Attachment {
        path: format!("{}-gone", kept.path),
        ..kept.clone()
    };
    let elsewhere = Attachment {
        pc: Some(String::from("Office")),
        ..kept.clone()
    };
    let too_large = Attachment {
        size: CARRIED_MOST as u64 + 1,
        ..kept.clone()
    };

    let sent = carry(&[own_place, gone, elsewhere, too_large, kept.clone()]);
    let came = keep(sent);

    assert_eq!(came[..4], [None, None, None, None]);
    let came = came[4].as_ref().expect("kept");
    assert_ne!(came.path, kept.path);
    assert_eq!(std::fs::read(&came.path).expect("kept"), b"sea");
}
