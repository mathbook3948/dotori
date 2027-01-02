use std::time::Duration;

use dotori_core::llm::Meter;
use dotori_core::llm::Tokens;
use dotori_core::llm::Work;
use tokio::io::AsyncReadExt;
use tokio::io::AsyncWriteExt;
use tokio::net::TcpListener;
use tokio::sync::mpsc;
use tokio::time;

/// One request as the mock server read it.
pub(crate) struct Captured {
    pub(crate) head: String,
    pub(crate) body: String,
}

/// Serves `replies` in order, one per connection, and reports each request it read.
pub(crate) async fn serve(
    replies: Vec<(u16, &'static str)>,
) -> (String, mpsc::UnboundedReceiver<Captured>) {
    let listener = TcpListener::bind("127.0.0.1:0").await.expect("bound");
    let address = listener.local_addr().expect("has address");
    let (tx, rx) = mpsc::unbounded_channel();
    tokio::spawn(answer(listener, replies, tx));
    (format!("http://{address}"), rx)
}

/// Like [`serve`], but nothing listens at the address until `late` has passed, so a connection
/// made before that is refused.
pub(crate) async fn serve_late(
    late: Duration,
    replies: Vec<(u16, &'static str)>,
) -> (String, mpsc::UnboundedReceiver<Captured>) {
    let listener = TcpListener::bind("127.0.0.1:0").await.expect("bound");
    let address = listener.local_addr().expect("has address");
    drop(listener);
    let (tx, rx) = mpsc::unbounded_channel();
    tokio::spawn(async move {
        time::sleep(late).await;
        let listener = TcpListener::bind(address).await.expect("bound again");
        answer(listener, replies, tx).await;
    });
    (format!("http://{address}"), rx)
}

async fn answer(
    listener: TcpListener,
    replies: Vec<(u16, &'static str)>,
    tx: mpsc::UnboundedSender<Captured>,
) {
    for (status, body) in replies {
        let (mut stream, _) = listener.accept().await.expect("accepted");
        let mut read = Vec::new();
        let mut buffer = [0u8; 4096];
        let (head, length) = loop {
            let n = stream.read(&mut buffer).await.expect("readable");
            read.extend_from_slice(&buffer[..n]);
            if let Some(end) = read.windows(4).position(|w| w == b"\r\n\r\n") {
                let head = String::from_utf8_lossy(&read[..end]).into_owned();
                let length = head
                    .lines()
                    .find_map(|line| {
                        let (name, value) = line.split_once(':')?;
                        name.eq_ignore_ascii_case("content-length")
                            .then(|| value.trim().parse::<usize>().ok())?
                    })
                    .unwrap_or(0);
                read.drain(..end + 4);
                break (head, length);
            }
        };
        while read.len() < length {
            let n = stream.read(&mut buffer).await.expect("readable");
            read.extend_from_slice(&buffer[..n]);
        }
        let _ = tx.send(Captured {
            head,
            body: String::from_utf8_lossy(&read).into_owned(),
        });
        let response = format!(
            "HTTP/1.1 {status} Mock\r\ncontent-type: application/json\r\ncontent-length: {}\r\nconnection: close\r\n\r\n{body}",
            body.len()
        );
        stream
            .write_all(response.as_bytes())
            .await
            .expect("writable");
        let _ = stream.shutdown().await;
    }
}

/// A meter that keeps every count it is given.
#[derive(Debug, Default)]
pub(crate) struct Kept(pub(crate) std::sync::Mutex<Vec<(String, Work, Tokens)>>);

impl Kept {
    pub(crate) fn counts(&self) -> Vec<(String, Work, Tokens)> {
        self.0.lock().expect("unpoisoned").clone()
    }
}

impl Meter for Kept {
    fn count(&self, model: &str, work: Work, tokens: Tokens) {
        self.0
            .lock()
            .expect("unpoisoned")
            .push((model.to_owned(), work, tokens));
    }
}
