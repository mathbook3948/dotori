use std::path::PathBuf;
use std::sync::Mutex;
use std::sync::atomic::AtomicBool;
use std::sync::atomic::AtomicUsize;
use std::sync::atomic::Ordering;

use dotori_connectors::channel::app::AppChannel;
use dotori_connectors::channel::app::Published;
use dotori_connectors::tool::basic::RUN_SHELL;
use dotori_core::message::Attachment;
use dotori_core::message::ImageFormat;
use dotori_core::record::RecordError;
use dotori_core::tool::ToolCallId;
use dotori_core::tool::ToolError;
use dotori_core::tool::ToolName;
use dotori_core::tool::ToolOutput;
use dotori_core::tool::ToolSpec;
use dotori_link::window::ToWindow;
use tokio::sync::broadcast;

use super::*;
use crate::room_cards::RoomCards;
use crate::settings::Settings;

const HERE: &str = "here";
const THERE: &str = "there";
const SEND: &str = "mail__send";

#[derive(Default)]
struct Ran(Mutex<Vec<String>>);

impl Ran {
    fn inputs(&self) -> Vec<String> {
        self.0.lock().expect("unpoisoned").clone()
    }
}

impl Toolbox for Ran {
    fn specs(&self) -> Vec<ToolSpec> {
        vec![ToolSpec {
            name: ToolName::listed(SEND).expect("a name"),
            description: String::from("Sends mail."),
            input_schema: String::from("{}"),
        }]
    }

    fn run(&self, call: ToolCall) -> BoxFuture<'_, Result<ToolOutput, ToolError>> {
        self.0.lock().expect("unpoisoned").push(call.input);
        Box::pin(async { Ok(ToolOutput::from("sent")) })
    }
}

struct Failing {
    store: SqliteStore,
    fails: Arc<AtomicBool>,
}

impl RecordStore for Failing {
    fn load(&self) -> BoxFuture<'_, Result<Vec<Record>, RecordError>> {
        self.store.load()
    }

    fn append(&self, records: Vec<Record>) -> BoxFuture<'_, Result<(), RecordError>> {
        if self.fails.load(Ordering::SeqCst) {
            return Box::pin(async {
                Err(RecordError {
                    detail: String::from("the disk is full"),
                })
            });
        }
        self.store.append(records)
    }
}

struct Pc {
    asking: Arc<Asking>,
    app: Arc<AppChannel>,
    ran: Arc<Ran>,
    forms: Arc<Forms>,
    outcomes: mpsc::UnboundedSender<Outcome>,
    heard: mpsc::UnboundedReceiver<Outcome>,
    lines: broadcast::Receiver<Published>,
    main: Arc<AtomicBool>,
    reached: Arc<AtomicBool>,
    fails: Arc<AtomicBool>,
    connector: Arc<Mutex<String>>,
    pc_named: Arc<Mutex<String>>,
    store: SqliteStore,
}

fn folder() -> PathBuf {
    static NEXT: AtomicUsize = AtomicUsize::new(0);
    let next = NEXT.fetch_add(1, Ordering::SeqCst);
    dotori_testing::place(&format!("kept-cards-{next}"))
}

fn pc(store: &SqliteStore, key: &str) -> Pc {
    let settings: Settings = serde_json::from_value(serde_json::json!({
        "commands_ask": true,
        "mcp": [{"name": "mail", "command": "mail-mcp", "ask": "every"}]
    }))
    .expect("settings");
    let (app, _) = AppChannel::bind().expect("bound");
    let app = Arc::new(app);
    let ran = Arc::<Ran>::default();
    let asking = Arc::new(Asking::new(
        crate::live::asked(&settings),
        Arc::clone(&ran) as Arc<dyn Toolbox>,
        Arc::clone(&app),
        RoomCards::new(Arc::clone(&app)).0,
    ));
    asking.on_pc(format!("{key} PC"));
    let vault = folder();
    let forms = Arc::new(Forms::new(
        Arc::clone(&app),
        Arc::new(crate::vault::Vault::without_keychain(&vault)),
        vault.join("settings.sqlite3"),
    ));
    let (outcomes, heard) = mpsc::unbounded_channel();
    let main = Arc::new(AtomicBool::new(true));
    let reached = Arc::new(AtomicBool::new(true));
    let fails = Arc::new(AtomicBool::new(false));
    let connector = Arc::new(Mutex::new(String::from("mail-mcp")));
    let now = Arc::clone(&connector);
    let pc_named = Arc::new(Mutex::new(String::from(HERE)));
    let named = Arc::clone(&pc_named);
    let runs_main = Arc::clone(&main);
    asking.keep_in(Book {
        store: store.clone(),
        records: Arc::new(Failing {
            store: store.clone(),
            fails: Arc::clone(&fails),
        }),
        pc: Some(key.to_owned()),
        main: Box::new(move || runs_main.load(Ordering::SeqCst)),
        reached: {
            let reached = Arc::clone(&reached);
            Box::new(move |_| reached.load(Ordering::SeqCst))
        },
        key_of: Box::new(|device| Some(device.to_owned())),
        pc_named: Box::new(move |_| {
            let key = named.lock().expect("unpoisoned").clone();
            let name = format!("{key} PC");
            Some(KnownPc {
                public_key: key,
                name,
            })
        }),
        outcomes: outcomes.clone(),
        forms: Arc::clone(&forms),
        runs: Box::new(|_, _| Box::pin(async { None })),
        connector: Arc::new(move |tool| {
            tool.contains("__")
                .then(|| now.lock().expect("unpoisoned").clone())
        }),
        words: Box::new(|call| Box::pin(async move { call })),
    });
    let lines = app.published();
    Pc {
        asking,
        app,
        ran,
        forms,
        outcomes,
        heard,
        lines,
        main,
        reached,
        fails,
        connector,
        pc_named,
        store: store.clone(),
    }
}

fn store(device: &str) -> SqliteStore {
    SqliteStore::new(folder(), device)
}

fn call(tool: &str) -> ToolCall {
    ToolCall {
        id: ToolCallId::new("toolu_1"),
        name: tool.to_owned(),
        input: String::from(r#"{"to":"kim@example.com"}"#),
    }
}

impl Pc {
    async fn asks(&mut self, tool: &str) -> u64 {
        self.asking.restore().await;
        let output = self.asking.run(call(tool)).await.expect("asks");
        assert!(output.waits_for_owner);
        self.card().await
    }

    async fn line(&mut self) -> ToWindow {
        let line = time::timeout(Duration::from_secs(10), self.lines.recv())
            .await
            .expect("a line in time")
            .expect("a line")
            .line;
        serde_json::from_str(&line).expect("reads")
    }

    async fn card(&mut self) -> u64 {
        match self.line().await {
            ToWindow::Ask { id, .. } => id,
            other => panic!("a card, not {other:?}"),
        }
    }

    async fn decides(&self, id: u64, ok: bool) {
        let decision = Decision {
            id,
            ok,
            app_wide: false,
        };
        crate::confirm::decided(&self.asking, &self.outcomes, None, decision, false).await;
    }

    async fn hears(&mut self) -> Outcome {
        time::timeout(Duration::from_secs(10), self.heard.recv())
            .await
            .expect("told in time")
            .expect("told")
    }

    async fn steps(&self) -> Vec<CardStep> {
        self.store
            .cards()
            .await
            .expect("read")
            .into_iter()
            .filter_map(|marked| match marked.record.entry {
                Entry::Card(step) => Some(step),
                _ => None,
            })
            .collect()
    }
}

async fn copied(from: &SqliteStore, to: &SqliteStore, device: &str) -> Vec<CardStep> {
    let rows = from
        .after(device, "", 100, 1 << 20)
        .await
        .expect("the lines");
    let steps = rows
        .iter()
        .filter_map(|row| match row.record()?.entry {
            Entry::Card(step) => Some(step),
            _ => None,
        })
        .collect();
    to.copy_in(rows).await.expect("copied");
    steps
}

fn named(line: ToWindow) -> Option<String> {
    match line {
        ToWindow::Ask {
            face: Some(face), ..
        } => face.pc,
        other => panic!("a card, not {other:?}"),
    }
}

#[tokio::test]
async fn a_commands_card_names_the_pc_it_runs_on_also_after_a_restart() {
    for (tool, on) in [
        ("run_shell", true),
        ("write_file", true),
        ("edit_file", true),
        (SEND, false),
    ] {
        let on = on.then(|| format!("{HERE} PC"));
        let store = store(HERE);
        let mut first = pc(&store, HERE);
        first.asking.restore().await;
        first.asking.run(call(tool)).await.expect("asks");
        assert_eq!(named(first.line().await), on, "{tool}");
        assert_eq!(first.asking.waiting_cards()[0].pc, on, "{tool}");

        let mut again = pc(&store, HERE);
        again.asking.restore().await;
        assert_eq!(named(again.line().await), on, "{tool} after a restart");
    }
}

#[tokio::test]
async fn a_card_waits_again_after_a_restart_and_its_call_runs_once_as_it_was_asked() {
    let store = store(HERE);
    let id = pc(&store, HERE).asks(SEND).await;

    let mut again = pc(&store, HERE);
    again.asking.restore().await;
    assert_eq!(again.card().await, id);
    assert!(again.asking.cards_wait());
    again.decides(id, true).await;

    let outcome = again.hears().await;
    assert!(outcome.text.ends_with("sent"), "{}", outcome.text);
    assert_eq!(outcome.call, Some(ToolCallId::new("toolu_1")));
    assert_eq!(again.ran.inputs(), [call(SEND).input]);

    let mut later = pc(&store, HERE);
    later.asking.restore().await;
    assert!(!later.asking.cards_wait());
    assert!(later.hears().await.text.starts_with("The owner allowed"));
    assert!(later.ran.inputs().is_empty());
}

#[tokio::test]
async fn a_card_that_waits_again_can_be_answered_by_what_the_owner_said_since_it_was_first_shown() {
    let store = store(HERE);
    let id = pc(&store, HERE).asks(SEND).await;
    let shown_by = dotori_core::clock::now_ms();
    time::sleep(Duration::from_millis(20)).await;

    let again = pc(&store, HERE);
    again.asking.restore().await;

    let waiting = again.asking.waiting_cards();
    assert_eq!(waiting.len(), 1);
    assert_eq!(waiting[0].id, id);
    assert_eq!(waiting[0].input, call(SEND).input);
    assert!(waiting[0].shown_ms <= shown_by, "{waiting:?} {shown_by}");
}

#[tokio::test]
async fn a_card_the_window_still_shows_is_not_shown_twice() {
    let store = store(HERE);
    let mut pc = pc(&store, HERE);
    let id = pc.asks(SEND).await;

    pc.asking.let_go().await;
    assert!(!pc.asking.cards_wait());
    pc.asking.restore().await;

    assert!(pc.asking.cards_wait());
    assert!(pc.lines.try_recv().is_err(), "nothing new to show");
    pc.decides(id, true).await;
    assert!(pc.hears().await.text.ends_with("sent"));
}

#[tokio::test]
async fn a_call_allowed_before_a_stop_is_told_as_unknown_and_never_runs_again() {
    let store = store(HERE);
    let mut first = pc(&store, HERE);
    let id = first.asks(SEND).await;
    first
        .asking
        .keep(
            None,
            CardStep::Answered {
                card: id,
                ok: true,
                app_wide: false,
            },
        )
        .await;

    let mut again = pc(&store, HERE);
    again.asking.restore().await;

    assert_eq!(again.hears().await.text, UNKNOWN);
    again.decides(id, true).await;
    assert!(again.ran.inputs().is_empty());
}

#[tokio::test]
async fn a_card_told_of_already_stays_over() {
    let store = store(HERE);
    let mut first = pc(&store, HERE);
    let id = first.asks(SEND).await;
    first.decides(id, false).await;
    let outcome = first.hears().await;
    let message = crate::confirm::incoming(&outcome).expect("a message");
    let heard = Entry::Heard {
        thread: dotori_core::conversation::ThreadRef::new(1),
        message: dotori_core::message::Message {
            id: message.id,
            address: dotori_core::message::Address {
                channel: dotori_core::id::ChannelId::parse(DECISION).expect("valid"),
                place: message.place,
            },
            sender: dotori_core::message::Sender {
                id: message.sender_id,
                name: message.sender_name,
                role: dotori_core::message::Role::Other,
            },
            content: message.content,
            audience: None,
            at: None,
            pc: None,
            host: None,
        },
    };
    let record = Record {
        at: SystemTime::now(),
        topic: None,
        entry: heard,
    };
    store.append(vec![record]).await.expect("kept");

    let mut again = pc(&store, HERE);
    again.asking.restore().await;

    assert!(!again.asking.cards_wait());
    assert!(again.heard.try_recv().is_err());
    assert!(again.lines.try_recv().is_err());
}

#[tokio::test]
async fn a_call_whose_connector_changed_since_the_card_does_not_run() {
    let store = store(HERE);
    let id = pc(&store, HERE).asks(SEND).await;

    let mut again = pc(&store, HERE);
    *again.connector.lock().expect("unpoisoned") = String::from("another-mcp");
    again.asking.restore().await;
    again.decides(id, true).await;

    assert_eq!(again.hears().await.text, CHANGED);
    assert!(again.ran.inputs().is_empty());
}

async fn asked_for_a_named_pc(pc: &mut Pc) -> u64 {
    pc.asking.restore().await;
    let mut command = call(RUN_SHELL);
    command.input = String::from(r#"{"pc":"office","command":"make"}"#);
    pc.asking.run(command).await.expect("asks");
    pc.card().await
}

#[tokio::test]
async fn a_card_names_the_pc_its_command_goes_to_once_and_not_the_one_the_assistant_is_on() {
    let mut pc = pc(&store(HERE), HERE);
    *pc.pc_named.lock().expect("unpoisoned") = String::from(THERE);
    pc.asking.restore().await;
    let mut command = call(RUN_SHELL);
    command.input = String::from(r#"{"pc":"THERE pc","command":"make"}"#);
    pc.asking.run(command).await.expect("asks");

    let ToWindow::Ask {
        face: Some(face), ..
    } = pc.line().await
    else {
        panic!("a card");
    };
    assert_eq!(face.pc.as_deref(), Some("there PC"));
    assert!(
        face.rows.iter().all(|row| !row.value.contains("THERE pc")),
        "{face:?}"
    );
}

#[tokio::test]
async fn a_command_for_a_named_pc_waits_on_where_the_main_session_goes() {
    let (first, other) = (store(HERE), store(THERE));
    let mut here = pc(&first, HERE);
    let command = asked_for_a_named_pc(&mut here).await;
    here.asking.let_go().await;
    assert!(here.asking.pass_on(THERE).await);
    copied(&first, &other, HERE).await;

    let mut there = pc(&other, THERE);
    there.asking.restore().await;
    there.decides(command, true).await;

    assert!(there.hears().await.text.ends_with("sent"));
    assert_eq!(there.ran.inputs().len(), 1);
}

#[tokio::test]
async fn a_command_does_not_run_once_its_name_means_another_pc_than_the_card_did() {
    let store = store(HERE);
    let mut pc = pc(&store, HERE);
    let command = asked_for_a_named_pc(&mut pc).await;

    *pc.pc_named.lock().expect("unpoisoned") = String::from(THERE);
    pc.decides(command, true).await;

    assert_eq!(pc.hears().await.text, RENAMED);
    assert!(pc.ran.inputs().is_empty());
}

#[tokio::test]
async fn an_allowed_call_the_record_cannot_hold_does_not_run() {
    let store = store(HERE);
    let mut pc = pc(&store, HERE);
    let id = pc.asks(SEND).await;

    pc.fails.store(true, Ordering::SeqCst);
    pc.decides(id, true).await;

    assert_eq!(pc.hears().await.text, NOT_WRITTEN);
    assert!(pc.ran.inputs().is_empty());
}

#[tokio::test]
async fn a_card_moves_with_the_main_session_but_a_command_for_the_first_pc_does_not() {
    let (first, other) = (store(HERE), store(THERE));
    let mut here = pc(&first, HERE);
    let mail = here.asks(SEND).await;
    let command = here.asks(RUN_SHELL).await;
    here.asking.let_go().await;
    assert!(here.asking.pass_on(THERE).await);
    copied(&first, &other, HERE).await;

    let mut there = pc(&other, THERE);
    there.asking.restore().await;

    let closed = there.hears().await;
    assert_eq!(closed.id, command);
    assert!(closed.text.starts_with(CLOSED), "{}", closed.text);
    there.decides(mail, true).await;
    assert!(there.hears().await.text.ends_with("sent"));
    assert_eq!(there.ran.inputs().len(), 1);
}

#[tokio::test]
async fn a_call_that_comes_to_ask_after_the_main_session_left_shows_no_card() {
    let store = store(HERE);
    let pc = pc(&store, HERE);
    pc.asking.restore().await;
    pc.asking.let_go().await;

    let refused = pc.asking.run(call("run_shell")).await;

    assert_eq!(refused, Err(ToolError::new(String::from(NOT_ASKED))));
    assert!(pc.asking.waiting_cards().is_empty());
    assert!(pc.steps().await.is_empty());
}

#[tokio::test]
async fn a_call_that_ends_after_the_main_session_moved_is_told_there() {
    let (first, other) = (store(HERE), store(THERE));
    let mut here = pc(&first, HERE);
    let id = here.asks(SEND).await;
    here.asking
        .keep(
            None,
            CardStep::Answered {
                card: id,
                ok: true,
                app_wide: false,
            },
        )
        .await;
    copied(&first, &other, HERE).await;
    let mut there = pc(&other, THERE);
    there.asking.restore().await;
    assert!(there.heard.try_recv().is_err(), "the call may still run");

    here.main.store(false, Ordering::SeqCst);
    let outcome = Outcome {
        id,
        call: Some(ToolCallId::new("toolu_1")),
        tool: String::from(SEND),
        text: String::from("sent at last"),
        files: vec![Attachment {
            path: String::from("/work/letter.png"),
            size: 1,
            modified_ms: 1,
            image: Some(ImageFormat::Png),
            pc: None,
        }],
        topic: None,
    };
    here.asking.tell(&here.outcomes, outcome).await;
    assert!(here.heard.try_recv().is_err());
    for step in copied(&first, &other, HERE).await {
        there.asking.arrived(step);
    }

    let told = there.hears().await.text;
    assert!(
        told.starts_with("sent at last\nYou have not seen the picture /work/letter.png"),
        "{told}"
    );
}

#[tokio::test]
async fn a_form_shows_again_and_keeps_nothing_typed_in_the_record() {
    let store = store(HERE);
    let asked = ToolCall {
        name: String::from(forms::ADD),
        input: String::from(r#"{"what":"secret","name":"todoist","hosts":["api.todoist.com"]}"#),
        ..call(SEND)
    };
    let first = pc(&store, HERE);
    let card = asked_card(first.asking.next_id(), &asked, &By::Form, None, None);
    let id = card.card;
    first.asking.keep_asked(None, card).await;

    let mut again = pc(&store, HERE);
    again.asking.restore().await;
    assert!(matches!(again.line().await, ToWindow::Form { id: shown, .. } if shown == id));
    let typed = [(String::from("value"), dotori_secret::Secret::from("tok-1"))];
    again.forms.fill((id, Some(typed.into())));

    let outcome = again.hears().await;
    assert_eq!((outcome.id, outcome.call), (id, None));
    assert!(!format!("{:?}", again.steps().await).contains("tok-1"));
}

#[tokio::test]
async fn an_erase_is_kept_without_what_its_card_shows() {
    let store = store(HERE);
    let pc = pc(&store, HERE);
    pc.asking.restore().await;
    let erase = ToolCall {
        name: String::from(forget::FORGET),
        input: serde_json::json!({
            "facts": ["f1"], "records": [], forget::FACTS_SHOWN: "likes iced coffee"
        })
        .to_string(),
        ..call(SEND)
    };
    pc.asking.run(erase).await.expect("asks");

    let steps = pc.steps().await;
    assert_eq!(steps.len(), 1);
    let kept = format!("{steps:?}");
    assert!(kept.contains("f1") && !kept.contains("coffee"), "{kept}");
    assert!(pc.app.shows_card(steps[0].card()));
}

#[tokio::test]
async fn a_call_another_pc_may_have_run_unheard_does_not_run_here() {
    let (first, other) = (store(HERE), store(THERE));
    let mut here = pc(&first, HERE);
    let id = here.asks(SEND).await;
    copied(&first, &other, HERE).await;
    here.decides(id, true).await;
    assert_eq!(here.ran.inputs().len(), 1);

    let mut there = pc(&other, THERE);
    there.reached.store(false, Ordering::SeqCst);
    there.asking.restore().await;
    assert_eq!(there.card().await, id);
    there.decides(id, true).await;

    assert_eq!(there.hears().await.text, MAY_HAVE_RUN);
    assert!(there.ran.inputs().is_empty());
}

#[tokio::test]
async fn an_answer_that_comes_over_while_a_call_waits_for_its_turn_settles_it() {
    let (first, other) = (store(HERE), store(THERE));
    let mut here = pc(&first, HERE);
    let id = here.asks(SEND).await;
    copied(&first, &other, HERE).await;
    let mut there = pc(&other, THERE);
    there.asking.restore().await;
    here.decides(id, true).await;

    let asking = Arc::clone(&there.asking);
    let outcomes = there.outcomes.clone();
    let decision = Decision {
        id,
        ok: true,
        app_wide: false,
    };
    let waits = tokio::spawn(async move {
        crate::confirm::decided(&asking, &outcomes, None, decision, false).await;
    });
    time::sleep(Duration::from_millis(100)).await;
    copied(&first, &other, HERE).await;
    waits.await.expect("decided");

    assert_eq!(there.hears().await.text, UNKNOWN);
    assert!(there.ran.inputs().is_empty());
}

#[tokio::test]
async fn a_card_comes_back_to_the_pc_that_passed_it_on_only_when_it_is_passed_back() {
    let (first, other) = (store(HERE), store(THERE));
    let mut here = pc(&first, HERE);
    let id = here.asks(SEND).await;
    here.asking.let_go().await;
    here.asking.pass_on(THERE).await;
    copied(&first, &other, HERE).await;
    let there = pc(&other, THERE);
    there.asking.restore().await;
    assert!(
        !there.asking.pass_on(HERE).await,
        "it runs the main session"
    );

    here.asking.restore().await;
    here.reached.store(false, Ordering::SeqCst);
    there.asking.let_go().await;
    assert!(there.asking.pass_on(HERE).await);
    copied(&other, &first, THERE).await;
    here.decides(id, true).await;

    assert!(here.hears().await.text.ends_with("sent"));
    assert_eq!(here.ran.inputs().len(), 1);
}

async fn apart(ask: ToolCall, by: Option<By>) -> (Pc, Pc, u64) {
    let mut here = pc(&store(HERE), HERE);
    let there = pc(&store(THERE), THERE);
    there.asking.restore().await;
    let id = match by {
        Some(by) => {
            let card = asked_card(here.asking.next_id(), &ask, &by, None, None);
            let id = card.card;
            here.asking.keep_asked(None, card).await;
            id
        }
        None => here.asks(&ask.name).await,
    };
    (here, there, id)
}

async fn links(here: &Pc, there: &Pc) {
    here.main.store(false, Ordering::SeqCst);
    here.asking.let_go().await;
    here.asking.pass_on(THERE).await;
    arrives(here, there).await;
}

async fn arrives(here: &Pc, there: &Pc) {
    for step in copied(&here.store, &there.store, HERE).await {
        there.asking.arrived(step);
    }
}

#[tokio::test]
async fn a_card_shown_while_both_pcs_ran_the_main_session_waits_where_it_goes_on() {
    let (here, mut there, id) = apart(call(SEND), None).await;

    links(&here, &there).await;
    arrives(&here, &there).await;
    assert_eq!(there.card().await, id);
    there.decides(id, true).await;

    assert!(there.hears().await.text.ends_with("sent"));
    assert_eq!(there.ran.inputs().len(), 1);
    assert!(matches!(there.line().await, ToWindow::Decided { .. }));
    assert!(there.heard.try_recv().is_err());
}

#[tokio::test]
async fn an_answer_that_comes_before_the_record_of_its_card_waits_for_it() {
    let (here, mut there, id) = apart(call(SEND), None).await;
    let shown = call(SEND);
    let face = crate::asked::face(&shown.name, &shown.input, None);
    there.app.ask(None, id, shown.name, shown.input, face);
    assert_eq!(there.card().await, id);

    tokio::join!(there.decides(id, true), async {
        time::sleep(Duration::from_millis(100)).await;
        links(&here, &there).await;
    });

    assert!(there.hears().await.text.ends_with("sent"));
    assert_eq!(there.ran.inputs().len(), 1);
}

#[tokio::test]
async fn a_form_shown_while_both_pcs_ran_the_main_session_is_filled_in_where_it_goes_on() {
    let form = ToolCall {
        name: String::from(forms::ADD),
        input: String::from(r#"{"what":"secret","name":"todoist","hosts":["api.todoist.com"]}"#),
        ..call(SEND)
    };
    let (here, mut there, id) = apart(form, Some(By::Form)).await;

    links(&here, &there).await;
    assert!(matches!(there.line().await, ToWindow::Form { id: shown, .. } if shown == id));
    let typed = [(String::from("value"), dotori_secret::Secret::from("tok-1"))];
    forms::filled(
        &there.asking,
        &there.forms,
        None,
        (id, Some(typed.into())),
        false,
    )
    .await;

    assert_eq!(there.hears().await.id, id);
}

#[tokio::test]
async fn a_card_answered_before_the_pcs_linked_again_does_not_wait() {
    let (mut here, mut there, id) = apart(call(SEND), None).await;
    let asked = copied(&here.store, &there.store, HERE).await;
    here.decides(id, false).await;
    here.hears().await;

    for step in asked {
        there.asking.arrived(step);
    }
    links(&here, &there).await;

    assert_eq!(there.hears().await.text, DECLINED);
    assert!(!matches!(there.line().await, ToWindow::Ask { .. }));
    assert!(!there.asking.cards_wait());
    assert!(there.ran.inputs().is_empty());
}

#[tokio::test]
async fn a_card_taken_up_while_its_first_pc_still_waits_runs_once_where_the_owner_answers_first() {
    let (mut here, mut there, id) = apart(call(SEND), None).await;
    arrives(&here, &there).await;
    assert_eq!(there.card().await, id);
    assert!(here.asking.cards_wait() && there.asking.cards_wait());

    here.decides(id, true).await;
    here.hears().await;
    arrives(&here, &there).await;
    there.decides(id, true).await;

    assert!(!there.asking.cards_wait());
    assert_eq!(here.ran.inputs().len(), 1);
    assert!(there.ran.inputs().is_empty());
}

#[tokio::test]
async fn a_card_taken_up_while_its_first_pc_still_waits_runs_only_once_that_pc_passed_it_on() {
    let (here, mut there, id) = apart(call(SEND), None).await;
    arrives(&here, &there).await;
    assert_eq!(there.card().await, id);

    tokio::join!(there.decides(id, true), async {
        time::sleep(Duration::from_millis(1200)).await;
        assert!(there.ran.inputs().is_empty(), "the first PC may run it");
        links(&here, &there).await;
    });

    assert!(there.hears().await.text.ends_with("sent"));
    assert_eq!(there.ran.inputs().len(), 1);
    assert!(here.ran.inputs().is_empty());
}
