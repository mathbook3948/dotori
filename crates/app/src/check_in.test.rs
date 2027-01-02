use std::collections::VecDeque;
use std::future;
use std::num::NonZeroUsize;
use std::time::Duration;
use std::time::SystemTime;
use std::time::UNIX_EPOCH;

use dotori_core::channel::AppWindow;
use dotori_core::channel::InboxClosedError;
use dotori_core::channel::Traffic;
use dotori_core::conversation::Action;
use dotori_core::conversation::ThreadRef;
use dotori_core::llm::Model;
use dotori_core::llm::ModelError;
use dotori_core::llm::ModelReply;
use dotori_core::llm::ModelRequest;
use dotori_core::message::Address;
use dotori_core::message::Message;
use dotori_core::message::Sender;
use dotori_core::runtime::Agent;
use dotori_core::runtime::AgentConfig;
use dotori_core::runtime::Ports;
use dotori_core::sub_session::SubSessionReply;
use dotori_core::sub_session::SubSessionRunner;
use dotori_core::sub_session::SubSessionSpec;
use jiff::civil::date;
use jiff::tz::offset;
use tokio::sync::mpsc;
use tokio::sync::oneshot;

use super::*;
use crate::idle::NoTools;

const HOUR: i64 = 60 * 60 * 1000;
const MINUTE: i64 = 60 * 1000;

fn at(hour: i8, minute: i8) -> Timestamp {
    date(2026, 12, 7)
        .at(hour, minute, 0, 0)
        .to_zoned_datetime(seoul())
        .expect("a time")
        .timestamp()
}

fn seoul() -> TimeZone {
    TimeZone::fixed(offset(9))
}

fn later(from: Timestamp, ms: i64) -> Timestamp {
    Timestamp::from_millisecond(from.as_millisecond() + ms).expect("a time")
}

struct Took(Option<i64>);

impl Elsewhere for Took {
    fn may_have_run_before(&self, _slot: i64) -> Option<i64> {
        self.0
    }
}

fn checks(took: Option<i64>) -> CheckInChannel {
    let folder = dotori_testing::place("check-in");
    let routines = Routines::new(folder.join("routines.sqlite3"), folder.join("routines"));
    routines
        .set_zone(Some("Asia/Seoul"), 1)
        .expect("the owner's zone");
    CheckInChannel::new(
        routines,
        Arc::default(),
        Topics::new(folder.join("topics.sqlite3")),
        Arc::new(Took(took)),
        0,
    )
}

fn heard(channel: &str, topic: Option<&str>, at: Timestamp) -> Record {
    let channel = ChannelId::parse(channel).expect("a valid id");
    Record {
        at: UNIX_EPOCH + Duration::from_millis(at.as_millisecond().unsigned_abs()),
        topic: topic.map(str::to_owned),
        entry: Entry::Heard {
            thread: ThreadRef::new(1),
            message: Message {
                id: ExternalMessageId::new("m"),
                sender: Sender {
                    id: ExternalUserId::new("u"),
                    name: String::from("owner"),
                    role: Role::on(&channel),
                },
                address: Address {
                    channel,
                    place: Place::new("here"),
                },
                content: Content::parse("hello").expect("words"),
                audience: Some(Audience::Owner),
                at: None,
                pc: None,
                host: None,
            },
        },
    }
}

fn acted(topic: Option<&str>, at: Timestamp) -> Record {
    Record {
        entry: Entry::Acted {
            actions: Vec::new(),
            answered: 1,
            trace: None,
            more: false,
        },
        ..heard("app", topic, at)
    }
}

fn is_due(checks: &CheckInChannel, now: Timestamp) -> bool {
    checks.due(&seoul(), now).expect("read").is_some()
}

#[test]
fn a_look_comes_four_hours_after_the_last_one_and_the_first_only_starts_the_count() {
    let checks = checks(None);
    checks.talk.follow(&heard("app", None, at(8, 0)));

    assert!(!is_due(&checks, at(9, 0)), "the first time");
    assert_eq!(
        checks.routines.checked_in(),
        Ok(Some(at(9, 0).as_millisecond()))
    );
    assert!(!is_due(&checks, at(12, 59)));
    assert!(is_due(&checks, at(13, 0)));
}

#[test]
fn a_restored_backup_starts_the_count_again() {
    let restored = at(12, 0).as_millisecond();
    let checks = CheckInChannel {
        lives_since: restored,
        ..checks(None)
    };
    checks.talk.follow(&heard("app", None, at(8, 0)));
    let last = at(8, 0).as_millisecond();
    checks.routines.set_checked_in(last).expect("kept");

    assert!(!is_due(&checks, at(15, 59)));
    let due = checks.due(&seoul(), at(16, 0)).expect("read");
    assert_eq!(due.map(|due| due.last), Some(restored));
}

#[test]
fn no_look_comes_before_the_owner_ever_talked_or_once_it_is_turned_off() {
    let checks = checks(None);
    let last = at(9, 0).as_millisecond();
    checks.routines.set_checked_in(last).expect("kept");
    assert!(!is_due(&checks, at(14, 0)), "nobody talked yet");

    checks.talk.follow(&heard("app", None, at(8, 0)));
    assert!(is_due(&checks, at(14, 0)));
    checks.routines.set_checks_in(false, 5).expect("off");
    assert!(!is_due(&checks, at(14, 0)));
}

#[test]
fn a_look_due_at_night_waits_for_the_day_and_is_made_once() {
    let checks = checks(None);
    checks.talk.follow(&heard("app", None, at(8, 0)));
    let last = later(at(19, 0), 0).as_millisecond();
    checks.routines.set_checked_in(last).expect("kept");

    assert!(!is_due(&checks, at(23, 0)));
    assert!(!is_due(&checks, later(at(7, 59), 24 * HOUR)));
    let morning = later(at(8, 0), 24 * HOUR);
    assert!(is_due(&checks, morning));
    checks
        .routines
        .set_checked_in(morning.as_millisecond())
        .expect("kept");
    assert!(!is_due(&checks, later(morning, 4 * HOUR - MINUTE)));
    assert!(is_due(&checks, later(morning, 4 * HOUR)));
}

#[test]
fn a_look_waits_until_every_channel_was_quiet_for_half_an_hour() {
    for (channel, topic) in [
        ("app", None),
        ("app", Some("trip")),
        ("slack", None),
        (DECISION, None),
    ] {
        let checks = checks(None);
        let last = at(9, 0).as_millisecond();
        checks.routines.set_checked_in(last).expect("kept");
        checks.talk.follow(&heard(channel, topic, at(12, 50)));
        checks.talk.follow(&acted(topic, at(12, 55)));

        assert!(!is_due(&checks, at(13, 24)), "{channel} {topic:?}");
        assert!(is_due(&checks, at(13, 25)), "{channel} {topic:?}");
    }
}

#[test]
fn what_dotori_says_by_itself_is_not_talk_until_the_owner_answers() {
    let talk = Talk::default();
    talk.follow(&heard("app", None, at(9, 0)));
    for (n, channel) in (0..).zip([CHECK_IN, crate::routines::ROUTINE, GREETING]) {
        talk.follow(&heard(channel, None, at(10 + n, 0)));
        talk.follow(&acted(None, at(10 + n, 1)));
    }
    assert_eq!(talk.last(), Some(at(9, 0).as_millisecond()));

    talk.follow(&heard("app", None, at(14, 0)));
    talk.follow(&acted(None, at(14, 1)));
    assert_eq!(talk.last(), Some(at(14, 1).as_millisecond()));
}

#[test]
fn a_look_the_pc_before_may_have_made_waits_to_hear_from_it() {
    let took = at(15, 0).as_millisecond();
    let checks = checks(Some(took));
    checks.talk.follow(&heard("app", None, at(8, 0)));
    let last = at(9, 0).as_millisecond();
    checks.routines.set_checked_in(last).expect("kept");

    assert!(!is_due(&checks, at(15, 1)));
    assert!(is_due(&checks, at(15, 30)), "it never told");

    checks
        .routines
        .set_checked_in(at(14, 50).as_millisecond())
        .expect("heard");
    assert!(!is_due(&checks, at(15, 30)), "it told");
}

#[test]
fn the_notice_names_the_last_look_and_the_channels_talked_in_since() {
    let due = Due {
        slot: 7,
        last: at(9, 5).as_millisecond(),
    };
    let alone = notice(&due, &[], &seoul());
    let text = alone.content.as_str();
    assert!(text.contains("checked at 2026-12-07 09:05"), "{text}");
    assert!(
        !text.contains("read_topic") && !text.contains('{'),
        "{text}"
    );

    let with = notice(&due, &[String::from("t-1"), String::from("t-2")], &seoul());
    let text = with.content.as_str();
    assert!(text.contains("read_topic: t-1, t-2."), "{text}");

    let talk = Talk::default();
    talk.follow(&heard("app", Some("old"), at(8, 0)));
    talk.follow(&heard("app", Some("new"), at(10, 0)));
    talk.follow(&heard("app", None, at(10, 0)));
    assert_eq!(talk.topics_since(due.last), ["new"]);
}

struct Timed {
    checks: Arc<CheckInChannel>,
    times: tokio::sync::Mutex<mpsc::UnboundedReceiver<(Timestamp, oneshot::Sender<()>)>>,
}

impl Channel for Timed {
    fn id(&self) -> &ChannelId {
        self.checks.id()
    }

    fn run(&self, inbox: Arc<dyn Inbox>) -> BoxFuture<'_, Result<(), ChannelError>> {
        Box::pin(async move {
            while let Some((now, looked)) = self.times.lock().await.recv().await {
                let _ = self.checks.look(&inbox, now).await;
                let _ = looked.send(());
            }
            future::pending().await
        })
    }

    fn deliver(&self, place: Place, content: Content) -> BoxFuture<'_, Result<(), ChannelError>> {
        self.checks.deliver(place, content)
    }

    fn private_place(&self) -> Place {
        self.checks.private_place()
    }
}

struct Window {
    id: ChannelId,
    shown: mpsc::UnboundedSender<Traffic>,
    said: mpsc::UnboundedSender<String>,
    owner: tokio::sync::Mutex<mpsc::UnboundedReceiver<&'static str>>,
}

impl Channel for Window {
    fn id(&self) -> &ChannelId {
        &self.id
    }

    fn run(&self, inbox: Arc<dyn Inbox>) -> BoxFuture<'_, Result<(), ChannelError>> {
        Box::pin(async move {
            while let Some(text) = self.owner.lock().await.recv().await {
                let _: Result<(), InboxClosedError> = inbox
                    .push(Incoming {
                        id: ExternalMessageId::new(text),
                        place: Place::new("main"),
                        sender_id: ExternalUserId::new("owner"),
                        sender_name: String::from("owner"),
                        content: Content::parse(text).expect("words"),
                        audience: Audience::Owner,
                        at: None,
                        pc: None,
                        topic: None,
                    })
                    .await;
            }
            future::pending().await
        })
    }

    fn deliver(&self, _place: Place, content: Content) -> BoxFuture<'_, Result<(), ChannelError>> {
        let _ = self.said.send(content.as_str().to_owned());
        Box::pin(async { Ok(()) })
    }

    fn private_place(&self) -> Place {
        Place::new("main")
    }
}

impl AppWindow for Window {
    fn show(&self, traffic: Traffic) -> BoxFuture<'_, Result<(), ChannelError>> {
        let _ = self.shown.send(traffic);
        Box::pin(async { Ok(()) })
    }
}

#[derive(Clone, Copy)]
enum Turn {
    Silent,
    Says(&'static str),
    Hangs,
}

struct Scripted {
    turns: Mutex<VecDeque<Turn>>,
    asked: mpsc::UnboundedSender<Vec<Entry>>,
}

impl Model for Scripted {
    fn complete(&self, request: ModelRequest) -> BoxFuture<'_, Result<ModelReply, ModelError>> {
        let thread = request
            .conversation
            .iter()
            .rev()
            .find_map(|entry| match entry {
                Entry::Heard { thread, .. } => Some(*thread),
                _ => None,
            });
        let _ = self.asked.send(request.conversation);
        let turn = locked(&self.turns).pop_front().unwrap_or(Turn::Silent);
        Box::pin(async move {
            let actions = match (turn, thread) {
                (Turn::Hangs, _) => future::pending().await,
                (Turn::Says(text), Some(thread)) => vec![Action::Say {
                    thread,
                    content: Content::parse(text).expect("words"),
                    privately: false,
                }],
                _ => Vec::new(),
            };
            Ok(ModelReply {
                actions,
                trace: None,
                unsent: None,
                more: false,
            })
        })
    }
}

struct NoJobs;

impl SubSessionRunner for NoJobs {
    fn run(&self, _spec: SubSessionSpec) -> BoxFuture<'_, SubSessionReply> {
        Box::pin(future::pending())
    }
}

#[derive(Default)]
struct Kept(Mutex<Vec<Record>>);

impl RecordStore for Kept {
    fn load(&self) -> BoxFuture<'_, Result<Vec<Record>, RecordError>> {
        let kept = locked(&self.0).clone();
        Box::pin(async move { Ok(kept) })
    }

    fn append(&self, records: Vec<Record>) -> BoxFuture<'_, Result<(), RecordError>> {
        locked(&self.0).extend(records);
        Box::pin(async { Ok(()) })
    }
}

struct Running {
    _agent: Agent,
    checks: Arc<CheckInChannel>,
    kept: Arc<Kept>,
    times: mpsc::UnboundedSender<(Timestamp, oneshot::Sender<()>)>,
    owner: mpsc::UnboundedSender<&'static str>,
    shown: mpsc::UnboundedReceiver<Traffic>,
    said: mpsc::UnboundedReceiver<String>,
    asked: mpsc::UnboundedReceiver<Vec<Entry>>,
}

impl Running {
    async fn start(turns: &[Turn], earlier: Vec<Record>) -> Self {
        let checks = Arc::new(checks(None));
        checks
            .routines
            .set_checked_in(at(9, 0).as_millisecond())
            .expect("kept");
        let kept = Arc::new(Kept(Mutex::new(earlier)));
        let (times, timed) = mpsc::unbounded_channel();
        let (owner, owners) = mpsc::unbounded_channel();
        let (shown_tx, shown) = mpsc::unbounded_channel();
        let (said_tx, said) = mpsc::unbounded_channel();
        let (asked_tx, asked) = mpsc::unbounded_channel();
        let one = |n| NonZeroUsize::new(n).expect("non-zero");
        let agent = Agent::spawn_continuing(
            AgentConfig {
                queue_capacity: one(8),
                seen_capacity: one(8),
                tool_timeout: Duration::from_secs(5),
                gather_for: Duration::ZERO,
                past_until: None,
            },
            Ports {
                app: Arc::new(Window {
                    id: ChannelId::parse("app").expect("a valid id"),
                    shown: shown_tx,
                    said: said_tx,
                    owner: tokio::sync::Mutex::new(owners),
                }),
                channels: vec![Arc::new(Timed {
                    checks: Arc::clone(&checks),
                    times: tokio::sync::Mutex::new(timed),
                })],
                model: Arc::new(Scripted {
                    turns: Mutex::new(turns.iter().copied().collect()),
                    asked: asked_tx,
                }),
                toolbox: Arc::new(NoTools),
                ends: crate::pc_tools::tests::alone("check-in-ends"),
                sub_sessions: Arc::new(NoJobs),
                records: Arc::new(Overheard {
                    store: Arc::clone(&kept) as Arc<dyn RecordStore>,
                    talk: Arc::clone(&checks.talk),
                }),
            },
            Vec::new(),
            None,
        )
        .await
        .expect("an agent");
        Self {
            _agent: agent,
            checks,
            kept,
            times,
            owner,
            shown,
            said,
            asked,
        }
    }

    fn comes(&self, now: Timestamp) -> oneshot::Receiver<()> {
        let (looked_tx, looked) = oneshot::channel();
        let _ = self.times.send((now, looked_tx));
        looked
    }

    fn records(&self) -> usize {
        locked(&self.kept.0).len()
    }
}

async fn soon<T>(what: &str, wait: impl Future<Output = T>) -> T {
    tokio::time::timeout(Duration::from_secs(5), wait)
        .await
        .unwrap_or_else(|_| panic!("{what} never came"))
}

#[tokio::test]
async fn a_look_that_finds_nothing_leaves_no_trace_and_counts() {
    let earlier = vec![heard("app", None, at(9, 0)), acted(None, at(9, 1))];
    let mut dotori = Running::start(&[Turn::Silent], earlier).await;

    soon("the look", dotori.comes(at(13, 0)))
        .await
        .expect("looked");

    let asked = dotori.asked.try_recv().expect("the model was asked");
    let Some(Entry::Heard { message, .. }) = asked.last() else {
        panic!("{asked:?}");
    };
    assert_eq!(message.sender.role, Role::CheckIn);
    assert_eq!(dotori.records(), 2, "nothing was added");
    assert!(dotori.shown.try_recv().is_err());
    let counted = dotori.checks.routines.checked_in();
    assert_eq!(counted, Ok(Some(at(13, 0).as_millisecond())));
    soon("the next", dotori.comes(at(16, 59)))
        .await
        .expect("looked");
    assert!(dotori.asked.try_recv().is_err(), "four hours from that one");
}

#[tokio::test]
async fn what_a_look_brings_up_reaches_the_owner_and_stays_in_the_conversation() {
    let earlier = vec![heard("app", None, at(9, 0)), acted(None, at(9, 1))];
    let said = "내일 치과 예약이 회의와 겹쳐요";
    let mut dotori = Running::start(&[Turn::Says(said)], earlier).await;

    soon("the look", dotori.comes(at(13, 0)))
        .await
        .expect("looked");

    let words = soon("the words", async {
        loop {
            let shown = dotori.shown.recv().await.expect("a line");
            if shown.who == "dotori" {
                break shown;
            }
        }
    })
    .await;
    assert_eq!(words.text, said);
    assert_eq!(words.address.channel.as_str(), CHECK_IN);
    assert!(dotori.records() >= 4, "the notice and the words");

    dotori.owner.send("그럼 옮겨 줘").expect("sent");
    dotori.asked.try_recv().expect("the look");
    let asked = soon("the next call", dotori.asked.recv())
        .await
        .expect("asked");
    assert!(
        asked.iter().any(|entry| matches!(entry, Entry::Acted { actions, .. }
            if matches!(actions.as_slice(), [Action::Say { content, .. }] if content.as_str() == said))),
        "the owner can answer it"
    );
}

#[tokio::test]
async fn the_owner_who_speaks_during_a_look_is_answered_at_once_as_if_there_was_none() {
    let earlier = vec![heard("app", None, at(9, 0)), acted(None, at(9, 1))];
    let mut dotori = Running::start(&[Turn::Hangs, Turn::Says("네, 여기 있어요")], earlier).await;

    let looked = dotori.comes(at(13, 0));
    soon("the look", dotori.asked.recv()).await.expect("asked");
    dotori.owner.send("지금 바빠?").expect("sent");

    let asked = soon("the answer", dotori.asked.recv())
        .await
        .expect("asked");
    assert!(asked.iter().all(
        |entry| !matches!(entry, Entry::Heard { message, .. } if message.sender.role == Role::CheckIn)
    ));
    assert_eq!(
        soon("the reply", dotori.said.recv()).await.as_deref(),
        Some("네, 여기 있어요")
    );
    soon("the look", looked).await.expect("given up");
    let counted = dotori.checks.routines.checked_in();
    assert_eq!(
        counted,
        Ok(Some(at(9, 0).as_millisecond())),
        "it did not count"
    );
}

#[tokio::test]
async fn no_look_starts_while_dotori_is_at_work() {
    let now = Timestamp::try_from(SystemTime::now()).expect("a time");
    let mut dotori = Running::start(&[Turn::Hangs], vec![heard("app", None, at(9, 0))]).await;
    dotori.owner.send("정리해 줘").expect("sent");
    soon("the work", dotori.asked.recv()).await.expect("asked");

    let day = at(13, 0);
    *locked(&dotori.checks.talk.topics) = HashMap::from([(
        None,
        Talked {
            with_owner: true,
            last: at(9, 0).as_millisecond(),
        },
    )]);
    soon("the look", dotori.comes(day))
        .await
        .expect("turned down");

    assert!(dotori.asked.try_recv().is_err());
    assert!(dotori.checks.gave_way.load(Ordering::Relaxed) >= now.as_millisecond());
}
