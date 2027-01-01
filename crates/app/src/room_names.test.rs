use std::future;
use std::sync::Mutex;

use dotori_connectors::channel::card::Card;
use dotori_connectors::channel::card::Posted;
use dotori_connectors::channel::card::Press;
use dotori_connectors::channel::link::Link;
use dotori_connectors::channel::room::Rooms;
use dotori_core::BoxFuture;
use dotori_core::channel::AppWindow;
use dotori_core::channel::Channel;
use dotori_core::channel::ChannelError;
use dotori_core::channel::Inbox;
use dotori_core::channel::Traffic;
use dotori_core::id::ChannelId;
use dotori_core::message::Address;
use tokio::sync::broadcast;
use tokio::sync::mpsc;
use tokio::sync::watch;

use super::*;
use dotori_core::message::Content;

const WAIT: Duration = Duration::from_secs(5);
const FAST: Timing = Timing {
    again: Duration::from_millis(50),
    wait: Duration::from_millis(200),
};

struct Chat {
    id: ChannelId,
    name: Mutex<Option<String>>,
    asked: mpsc::UnboundedSender<String>,
}

impl Chat {
    fn new(id: &str, name: Option<&str>) -> (Arc<Self>, mpsc::UnboundedReceiver<String>) {
        let (asked, heard) = mpsc::unbounded_channel();
        let chat = Arc::new(Self {
            id: ChannelId::parse(id).expect("id"),
            name: Mutex::new(name.map(str::to_owned)),
            asked,
        });
        (chat, heard)
    }

    fn rename(&self, name: &str) {
        *self.name.lock().expect("unpoisoned") = Some(name.to_owned());
    }
}

impl Channel for Chat {
    fn id(&self) -> &ChannelId {
        &self.id
    }

    fn run(&self, _: Arc<dyn Inbox>) -> BoxFuture<'_, Result<(), ChannelError>> {
        Box::pin(future::pending())
    }

    fn deliver(&self, _: Place, _: Content) -> BoxFuture<'_, Result<(), ChannelError>> {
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
        mpsc::unbounded_channel().1
    }

    fn direct_place(&self) -> Option<Place> {
        None
    }

    fn link(&self) -> watch::Receiver<Link> {
        watch::channel(Link::Up).1
    }

    fn room(&self, place: Place) -> BoxFuture<'_, Option<RoomName>> {
        let _ = self.asked.send(place.as_str().to_owned());
        let name = self.name.lock().expect("unpoisoned").clone();
        Box::pin(async move {
            match name {
                Some(name) => Some(RoomName::Shared {
                    group: None,
                    name,
                    thread: None,
                }),
                None => future::pending().await,
            }
        })
    }
}

fn app() -> Arc<AppChannel> {
    Arc::new(AppChannel::bind().expect("bound").0)
}

async fn heard(app: &AppChannel, channel: &str, place: &str) {
    app.show(Traffic {
        address: Address {
            channel: ChannelId::parse(channel).expect("id"),
            place: Place::new(place),
        },
        who: String::from("Sora"),
        text: String::from("hi"),
        topic: None,
        files: Vec::new(),
        before_card: false,
    })
    .await
    .expect("shown");
}

async fn next_named(
    lines: &mut broadcast::Receiver<dotori_connectors::channel::app::Published>,
) -> ToWindow {
    time::timeout(WAIT, async {
        loop {
            let line = lines.recv().await.expect("line").line;
            let shown: ToWindow = serde_json::from_str(&line).expect("json");
            if matches!(shown, ToWindow::Named { .. }) {
                return shown;
            }
        }
    })
    .await
    .expect("named in time")
}

fn named(channel: &str, place: &str, name: Option<&str>) -> ToWindow {
    ToWindow::Named {
        channel: channel.to_owned(),
        place: place.to_owned(),
        room: name.map(|name| RoomName::Shared {
            group: None,
            name: name.to_owned(),
            thread: None,
        }),
    }
}

#[tokio::test]
async fn a_place_a_line_shows_is_named_by_its_channel() {
    let app = app();
    let (discord, _) = Chat::new("discord", Some("#general"));
    let mut lines = app.published();
    tokio::spawn(follow(Arc::clone(&app), vec![discord], FAST));

    heard(&app, "discord", "30/40").await;

    assert_eq!(
        next_named(&mut lines).await,
        named("discord", "30/40", Some("#general"))
    );
}

#[tokio::test]
async fn a_place_no_channel_names_in_time_is_told_as_unnamed() {
    let app = app();
    let (quiet, _) = Chat::new("discord", None);
    let mut lines = app.published();
    tokio::spawn(follow(Arc::clone(&app), vec![quiet], FAST));

    heard(&app, "discord", "30/40").await;
    heard(&app, "telegram", "-5/9").await;

    let mut told = vec![next_named(&mut lines).await, next_named(&mut lines).await];
    told.sort_by_key(|named| format!("{named:?}"));
    assert_eq!(
        told,
        [
            named("discord", "30/40", None),
            named("telegram", "-5/9", None)
        ]
    );
}

#[tokio::test]
async fn a_rename_reaches_the_windows_on_the_next_round_and_nothing_else_is_told_again() {
    let app = app();
    let (slack, mut asked) = Chat::new("slack", Some("#general"));
    let mut lines = app.published();
    tokio::spawn(follow(
        Arc::clone(&app),
        vec![Arc::clone(&slack) as Arc<dyn Cards>],
        FAST,
    ));
    heard(&app, "slack", "C1/1.2").await;
    assert_eq!(
        next_named(&mut lines).await,
        named("slack", "C1/1.2", Some("#general"))
    );
    for _ in 0..3 {
        time::timeout(WAIT, asked.recv())
            .await
            .expect("asked again");
    }

    slack.rename("#lobby");

    assert_eq!(
        next_named(&mut lines).await,
        named("slack", "C1/1.2", Some("#lobby"))
    );
}

#[tokio::test]
async fn lines_from_before_dotori_started_are_named_and_decisions_and_routines_are_not_asked() {
    let app = app();
    app.show_earlier(
        None,
        &[
            ToWindow::Traffic {
                channel: String::from("telegram"),
                place: String::from("-5/9"),
                who: String::from("Sora"),
                text: String::from("hi"),
                at: 0,
                files: Vec::new(),
                came: None,
                before_card: false,
            },
            ToWindow::Traffic {
                channel: String::from(DECISION),
                place: String::from("shell"),
                who: String::from("Sora"),
                text: String::from("ok"),
                at: 0,
                files: Vec::new(),
                came: None,
                before_card: false,
            },
            ToWindow::Traffic {
                channel: String::from(ROUTINE),
                place: String::from("daily"),
                who: String::from("dotori"),
                text: String::from("done"),
                at: 0,
                files: Vec::new(),
                came: None,
                before_card: false,
            },
        ],
    );
    let (telegram, mut asked) = Chat::new("telegram", Some("Family"));
    let mut lines = app.published();
    tokio::spawn(follow(Arc::clone(&app), vec![telegram], FAST));

    assert_eq!(
        next_named(&mut lines).await,
        named("telegram", "-5/9", Some("Family"))
    );
    assert_eq!(asked.recv().await.as_deref(), Some("-5/9"));
    time::sleep(FAST.again * 3).await;
    while let Ok(place) = asked.try_recv() {
        assert_eq!(place, "-5/9");
    }
}
