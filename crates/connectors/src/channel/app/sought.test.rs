use std::collections::VecDeque;
use std::sync::Mutex;
use std::time::Duration;

use tokio::time;

use super::*;

struct Found {
    next: Mutex<VecDeque<Sought>>,
    ways: watch::Sender<()>,
}

impl Found {
    fn in_turn(found: impl IntoIterator<Item = Sought>) -> Arc<Self> {
        Arc::new(Self {
            next: Mutex::new(found.into_iter().collect()),
            ways: watch::Sender::new(()),
        })
    }
}

impl Seeking for Found {
    fn seek(self: Arc<Self>, _: String, _: bool) -> BoxFuture<'static, Sought> {
        let found = self
            .next
            .lock()
            .unwrap()
            .pop_front()
            .expect("one seek too many");
        Box::pin(async move { found })
    }

    fn read(self: Arc<Self>, _: String, _: u64) -> BoxFuture<'static, Option<FilePiece>> {
        Box::pin(async { None })
    }

    fn reach(&self) -> Option<watch::Receiver<()>> {
        Some(self.ways.subscribe())
    }
}

async fn heard(lines: &mut mpsc::UnboundedReceiver<String>) -> Option<(Option<String>, bool)> {
    let line = time::timeout(Duration::from_secs(5), lines.recv())
        .await
        .expect("nothing was told")?;
    match serde_json::from_str(&line).unwrap() {
        ToWindow::SoughtFile { at, elsewhere, .. } => Some((at, elsewhere)),
        other => panic!("{other:?}"),
    }
}

#[tokio::test]
async fn a_file_out_of_reach_is_told_again_once_its_pc_comes_back() {
    let found = Found::in_turn([Sought::Gone, Sought::Here("/received/a.png".to_owned())]);
    let (out, mut lines) = mpsc::unbounded_channel();
    answer(found.clone(), "/away/a.png".to_owned(), false, out);
    assert_eq!(heard(&mut lines).await, Some((None, false)));

    found.ways.send_replace(());
    assert_eq!(
        heard(&mut lines).await,
        Some((Some("/received/a.png".to_owned()), false)),
    );
    assert_eq!(heard(&mut lines).await, None);
}

#[tokio::test]
async fn a_file_the_owner_asked_for_is_looked_for_once() {
    let found = Found::in_turn([Sought::Elsewhere]);
    let (out, mut lines) = mpsc::unbounded_channel();
    answer(found, "/away/a.png".to_owned(), true, out);
    assert_eq!(heard(&mut lines).await, Some((None, true)));
    assert_eq!(heard(&mut lines).await, None);
}
