use std::future;
use std::time::Duration;

use dotori_connectors::channel::link::Block;
use dotori_core::channel::InboxClosedError;
use dotori_core::message::Incoming;
use tokio::time::timeout;

use super::*;
use dotori_core::message::Content;

const WAIT: Duration = Duration::from_secs(5);

struct Chat {
    id: ChannelId,
    name: &'static str,
    said: mpsc::UnboundedSender<(&'static str, String)>,
    runs: mpsc::UnboundedSender<&'static str>,
    presses: Mutex<Option<mpsc::UnboundedSender<Press>>>,
    link: watch::Sender<Link>,
}

impl Chat {
    fn new(
        name: &'static str,
        said: &mpsc::UnboundedSender<(&'static str, String)>,
        runs: &mpsc::UnboundedSender<&'static str>,
    ) -> Arc<Self> {
        Arc::new(Self {
            id: ChannelId::parse(SLACK).expect("an id"),
            name,
            said: said.clone(),
            runs: runs.clone(),
            presses: Mutex::new(None),
            link: watch::Sender::new(Link::Starting),
        })
    }

    fn press(&self, tag: &str) {
        let presses = self.presses.lock().expect("unpoisoned");
        let presses = presses.as_ref().expect("someone listens");
        let _ = presses.send(Press {
            tag: tag.to_owned(),
            button: 0,
            posted: Posted {
                room: String::from("C1"),
                message: String::from("1"),
            },
        });
    }
}

impl Channel for Chat {
    fn id(&self) -> &ChannelId {
        &self.id
    }

    fn run(&self, _: Arc<dyn Inbox>) -> BoxFuture<'_, Result<(), ChannelError>> {
        let _ = self.runs.send(self.name);
        Box::pin(future::pending())
    }

    fn deliver(&self, _: Place, content: Content) -> BoxFuture<'_, Result<(), ChannelError>> {
        let _ = self.said.send((self.name, content.as_str().to_owned()));
        Box::pin(async { Ok(()) })
    }

    fn private_place(&self) -> Place {
        Place::new("@owner")
    }
}

impl Rooms for Chat {}

impl Cards for Chat {
    fn post(&self, _: Place, _: Card) -> BoxFuture<'_, Result<Posted, ChannelError>> {
        Box::pin(async {
            Err(ChannelError {
                detail: String::from("no cards here"),
            })
        })
    }

    fn settle(
        &self,
        _: Posted,
        _: Option<Card>,
        _: String,
    ) -> BoxFuture<'_, Result<(), ChannelError>> {
        Box::pin(async { Ok(()) })
    }

    fn presses(&self) -> mpsc::UnboundedReceiver<Press> {
        let (presses, heard) = mpsc::unbounded_channel();
        *self.presses.lock().expect("unpoisoned") = Some(presses);
        heard
    }

    fn direct_place(&self) -> Option<Place> {
        None
    }

    fn room(&self, _: Place) -> BoxFuture<'_, Option<RoomName>> {
        let name = self.name;
        Box::pin(async move {
            Some(RoomName::Shared {
                group: None,
                name: String::from(name),
                thread: None,
            })
        })
    }

    fn link(&self) -> watch::Receiver<Link> {
        self.link.subscribe()
    }
}

struct Nowhere;

impl Inbox for Nowhere {
    fn push(&self, _: Incoming) -> BoxFuture<'_, Result<(), InboxClosedError>> {
        Box::pin(async { Ok(()) })
    }
}

async fn next<T>(seen: &mut mpsc::UnboundedReceiver<T>) -> T {
    timeout(WAIT, seen.recv())
        .await
        .expect("in time")
        .expect("open")
}

#[tokio::test]
async fn a_channel_swapped_in_runs_and_takes_the_next_reply_under_the_same_session() {
    let (said, mut heard) = mpsc::unbounded_channel();
    let (runs, mut ran) = mpsc::unbounded_channel();
    let slots = Arc::new(ChannelSlots::new().expect("slots"));
    let slack = slots
        .all()
        .into_iter()
        .find(|slot| slot.id().as_str() == SLACK)
        .expect("a slack slot");
    let running = Arc::clone(&slack);
    let session = tokio::spawn(async move { running.run(Arc::new(Nowhere)).await });

    assert!(
        slack
            .deliver(Place::new("C1"), Content::parse("hi").expect("words"))
            .await
            .is_err()
    );

    let first = Chat::new("first", &said, &runs);
    slots.fill(&[Arc::clone(&first) as Arc<dyn Cards>], &[SLACK]);
    assert_eq!(next(&mut ran).await, "first");
    slack
        .deliver(Place::new("C1"), Content::parse("one").expect("words"))
        .await
        .expect("delivered");
    assert_eq!(next(&mut heard).await, ("first", String::from("one")));

    let second = Chat::new("second", &said, &runs);
    slots.fill(&[Arc::clone(&second) as Arc<dyn Cards>], &[SLACK]);
    assert_eq!(next(&mut ran).await, "second");
    slack
        .deliver(Place::new("C1"), Content::parse("two").expect("words"))
        .await
        .expect("delivered");
    assert_eq!(next(&mut heard).await, ("second", String::from("two")));
    assert!(!session.is_finished(), "the session never starts again");

    slots.fill(&[], &[SLACK]);
    assert!(
        slack
            .deliver(Place::new("C1"), Content::parse("three").expect("words"))
            .await
            .is_err()
    );
    session.abort();
}

#[tokio::test]
async fn a_slot_whose_kind_did_not_change_keeps_its_channel() {
    let (said, _heard) = mpsc::unbounded_channel();
    let (runs, mut ran) = mpsc::unbounded_channel();
    let slots = Arc::new(ChannelSlots::new().expect("slots"));
    let slack = slots
        .all()
        .into_iter()
        .find(|slot| slot.id().as_str() == SLACK)
        .expect("a slack slot");
    let running = Arc::clone(&slack);
    let session = tokio::spawn(async move { running.run(Arc::new(Nowhere)).await });
    let first = Chat::new("first", &said, &runs);
    slots.fill(&[Arc::clone(&first) as Arc<dyn Cards>], &[SLACK]);
    assert_eq!(next(&mut ran).await, "first");

    let other = Chat::new("other", &said, &runs);
    slots.fill(&[other as Arc<dyn Cards>], &[TELEGRAM]);

    assert!(
        timeout(Duration::from_millis(200), ran.recv())
            .await
            .is_err(),
        "slack did not start again"
    );
    session.abort();
}

#[tokio::test]
async fn presses_reach_the_room_cards_from_whichever_channel_the_slot_holds() {
    let (said, _heard) = mpsc::unbounded_channel();
    let (runs, _ran) = mpsc::unbounded_channel();
    let slots = ChannelSlots::new().expect("slots");
    let slack = slots
        .all()
        .into_iter()
        .find(|slot| slot.id().as_str() == SLACK)
        .expect("a slack slot");
    let mut presses = slack.presses();

    let first = Chat::new("first", &said, &runs);
    slots.fill(&[Arc::clone(&first) as Arc<dyn Cards>], &[SLACK]);
    first.press("a");
    assert_eq!(next(&mut presses).await.tag, "a");

    let second = Chat::new("second", &said, &runs);
    slots.fill(&[Arc::clone(&second) as Arc<dyn Cards>], &[SLACK]);
    second.press("b");
    assert_eq!(next(&mut presses).await.tag, "b");
}

#[tokio::test]
async fn a_slot_says_how_the_channel_it_holds_is_connected() {
    let (said, _heard) = mpsc::unbounded_channel();
    let (runs, mut ran) = mpsc::unbounded_channel();
    let slots = Arc::new(ChannelSlots::new().expect("slots"));
    let (_, mut seen) = slots
        .links()
        .into_iter()
        .find(|(kind, _)| kind.as_str() == SLACK)
        .expect("a slack link");
    let slack = slots
        .all()
        .into_iter()
        .find(|slot| slot.id().as_str() == SLACK)
        .expect("a slack slot");
    let running = Arc::clone(&slack);
    let session = tokio::spawn(async move { running.run(Arc::new(Nowhere)).await });
    let seen_as = |wanted: Link, seen: &mut watch::Receiver<Link>| {
        let mut seen = seen.clone();
        async move {
            timeout(WAIT, seen.wait_for(|now| *now == wanted))
                .await
                .expect("in time")
                .expect("open");
        }
    };

    let first = Chat::new("first", &said, &runs);
    slots.fill(&[Arc::clone(&first) as Arc<dyn Cards>], &[SLACK]);
    assert_eq!(next(&mut ran).await, "first");
    first.link.send_replace(Link::Blocked(Block::ContentIntent));
    seen_as(Link::Blocked(Block::ContentIntent), &mut seen).await;
    first.link.send_replace(Link::Up);
    seen_as(Link::Up, &mut seen).await;

    slots.fill(&[], &[SLACK]);
    seen_as(Link::Starting, &mut seen).await;
    session.abort();
}
