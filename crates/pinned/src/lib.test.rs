use std::path::PathBuf;

use tokio::io::AsyncReadExt;
use tokio::io::AsyncWriteExt;

use super::*;

const HELLO: Pinned = Pinned {
    digest: "2cf24dba5fb0a30e26e83b2ac5b9e29e1b161e5c1fa7425e73043362938b9824",
    size: 5,
};

fn folder(name: &str) -> PathBuf {
    std::env::temp_dir().join(format!("dotori-pinned-{name}-{}", std::process::id()))
}

async fn serving(body: &'static [u8]) -> String {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
        .await
        .expect("bound");
    let address = listener.local_addr().expect("address");
    tokio::spawn(async move {
        while let Ok((mut stream, _)) = listener.accept().await {
            let mut asked = [0_u8; 1024];
            let _ = stream.read(&mut asked).await;
            let head = format!(
                "HTTP/1.1 200 OK\r\ncontent-length: {}\r\nconnection: close\r\n\r\n",
                body.len()
            );
            let _ = stream.write_all(head.as_bytes()).await;
            let _ = stream.write_all(body).await;
        }
    });
    format!("http://{address}/file")
}

#[test]
fn a_file_of_another_size_or_digest_is_refused() {
    let refused = HELLO.checked(5, &[0; 32], "a file").expect_err("damaged");
    assert!(refused.contains("damaged"), "{refused}");
    let digest: Vec<u8> = (0..32)
        .map(|at| u8::from_str_radix(&HELLO.digest[at * 2..at * 2 + 2], 16).expect("hex"))
        .collect();
    assert!(HELLO.checked(5, &digest, "a file").is_ok());
    assert!(HELLO.checked(4, &digest, "a file").is_err());
}

#[test]
fn only_drafts_left_long_ago_by_another_download_of_the_file_are_dropped() {
    let folder = folder("drafts");
    std::fs::create_dir_all(&folder).expect("made");
    let long_ago = std::time::SystemTime::now() - WAIT - Duration::from_secs(60);
    for (name, old) in [
        ("tokenizer.part.1", true),
        ("tokenizer.part.2", false),
        ("model.part.3", true),
    ] {
        let file = std::fs::File::create(folder.join(name)).expect("made");
        if old {
            file.set_modified(long_ago).expect("aged");
        }
    }
    drop_abandoned_drafts(&folder.join("tokenizer.json"), WAIT);
    let mut left: Vec<String> = std::fs::read_dir(&folder)
        .expect("listed")
        .map(|entry| {
            entry
                .expect("entry")
                .file_name()
                .to_string_lossy()
                .into_owned()
        })
        .collect();
    left.sort();
    assert_eq!(left, ["model.part.3", "tokenizer.part.2"]);
    let _ = std::fs::remove_dir_all(&folder);
}

#[tokio::test]
async fn the_pinned_file_is_placed_and_another_is_left_out() {
    let folder = folder("fetch");
    let path = folder.join("hello.txt");
    HELLO
        .fetch(&serving(b"hello").await, &path, "a file")
        .await
        .expect("fetched");
    assert_eq!(std::fs::read(&path).expect("read"), b"hello");
    assert!(HELLO.verify(&path, "a file").is_ok());
    let other = folder.join("other.txt");
    let refused = HELLO
        .fetch(&serving(b"howdy").await, &other, "a file")
        .await
        .expect_err("damaged");
    assert!(refused.contains("damaged"), "{refused}");
    assert!(!other.exists());
    let _ = std::fs::remove_dir_all(&folder);
}

#[test]
fn a_damaged_file_is_removed_when_verified() {
    let folder = folder("verify");
    std::fs::create_dir_all(&folder).expect("made");
    let path = folder.join("hello.txt");
    std::fs::write(&path, b"howdy").expect("written");
    assert!(HELLO.present(&path));
    assert!(HELLO.verify(&path, "a file").is_err());
    assert!(!path.exists());
    let _ = std::fs::remove_dir_all(&folder);
}
