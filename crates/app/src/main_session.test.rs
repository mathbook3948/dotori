use std::sync::Mutex as StdMutex;
use std::time::SystemTime;

use dotori_core::conversation::Entry;
use dotori_core::id::ExternalMessageId;
use dotori_core::id::ExternalUserId;
use dotori_core::message::Audience;
use dotori_core::message::Content;

use super::*;

#[derive(Default)]
struct Kept(StdMutex<Vec<(String, Option<String>)>>);

impl Kept {
    fn texts(&self) -> Vec<String> {
        self.held().into_iter().map(|(text, _)| text).collect()
    }

    fn held(&self) -> Vec<(String, Option<String>)> {
        self.0.lock().expect("unpoisoned").clone()
    }
}

impl Inbox for Kept {
    fn push(&self, incoming: Incoming) -> BoxFuture<'_, Result<(), InboxClosedError>> {
        self.0
            .lock()
            .expect("unpoisoned")
            .push((incoming.content.as_str().to_owned(), incoming.pc));
        Box::pin(async { Ok(()) })
    }
}

fn said(text: &str) -> Incoming {
    static NEXT: AtomicU64 = AtomicU64::new(0);
    let n = NEXT.fetch_add(1, Ordering::Relaxed);
    Incoming {
        id: ExternalMessageId::new(format!("said-{n}")),
        place: Place::new("main"),
        sender_id: ExternalUserId::new("owner"),
        sender_name: String::from("owner"),
        content: Content::parse(text.to_owned()).expect("content"),
        audience: Audience::Owner,
        at: None,
        pc: Some(String::from("집")),
        topic: None,
    }
}

fn from_phone(text: &str) -> Incoming {
    Incoming {
        pc: None,
        ..said(text)
    }
}

#[tokio::test]
async fn words_reach_the_agent_while_it_runs_here_and_wait_otherwise() {
    let route = Route::new(None, String::from("집"));
    let agent = Arc::new(Kept::default());
    let (app, _) = AppChannel::bind().expect("bound");

    route.push(said("먼저")).await.expect("kept");
    route
        .hand_to(Arc::clone(&agent) as Arc<dyn Inbox>, &app)
        .await;
    route.push(said("다음")).await.expect("pushed");
    route.elsewhere();
    route.push(said("나중")).await.expect("kept");

    assert_eq!(agent.texts(), ["먼저", "다음"]);
    let waiting: Vec<String> = route
        .waiting
        .lock()
        .expect("unpoisoned")
        .iter()
        .map(|said| said.incoming.content.as_str().to_owned())
        .collect();
    assert_eq!(waiting, ["나중"]);
}

struct Slow {
    kept: Kept,
    route: Arc<Route>,
}

impl Inbox for Slow {
    fn push(&self, incoming: Incoming) -> BoxFuture<'_, Result<(), InboxClosedError>> {
        let first = self.kept.0.lock().expect("unpoisoned").is_empty();
        let pushed = self.kept.push(incoming);
        Box::pin(async move {
            pushed.await?;
            if first {
                let _ = self.route.push(said("그사이")).await;
            }
            Ok(())
        })
    }
}

#[tokio::test]
async fn words_said_while_the_waiting_ones_are_handed_over_follow_them_to_the_agent() {
    let route = Route::new(None, String::from("집"));
    let agent = Arc::new(Slow {
        kept: Kept::default(),
        route: Arc::clone(&route),
    });
    let (app, _) = AppChannel::bind().expect("bound");
    route.push(said("먼저")).await.expect("kept");
    route.push(said("다음")).await.expect("kept");

    route
        .hand_to(Arc::clone(&agent) as Arc<dyn Inbox>, &app)
        .await;
    route.push(said("나중")).await.expect("pushed");

    assert_eq!(agent.kept.texts(), ["먼저", "다음", "그사이", "나중"]);
    assert!(route.waiting.lock().expect("unpoisoned").is_empty());
}

#[tokio::test]
async fn words_that_wait_keep_the_time_they_were_said() {
    let route = Route::new(None, String::from("집"));
    let at = UNIX_EPOCH + Duration::from_secs(1_700_000_000);
    let mut early = said("먼저");
    early.at = Some(at);

    route.push(early).await.expect("kept");

    let kept: Vec<Option<SystemTime>> = route
        .waiting
        .lock()
        .expect("unpoisoned")
        .iter()
        .map(|said| said.incoming.at)
        .collect();
    assert_eq!(kept, [Some(at)]);
}

#[tokio::test]
async fn words_the_agent_already_has_are_not_handed_to_it_again() {
    let route = Route::new(None, String::from("집"));
    let agent = Arc::new(Kept::default());
    let (app, _) = AppChannel::bind().expect("bound");
    let sent = from_phone("한 번만");
    route.push(sent.clone()).await.expect("kept");
    route.push(sent.clone()).await.expect("kept");

    route
        .hand_to(Arc::clone(&agent) as Arc<dyn Inbox>, &app)
        .await;
    route.push(sent).await.expect("pushed");

    assert_eq!(agent.held(), [(String::from("한 번만"), None)]);
}

struct Shuts(Kept);

impl Inbox for Shuts {
    fn push(&self, incoming: Incoming) -> BoxFuture<'_, Result<(), InboxClosedError>> {
        Box::pin(async move {
            self.0.push(incoming).await?;
            Err(InboxClosedError)
        })
    }
}

#[tokio::test]
async fn words_an_agent_did_not_take_still_reach_the_next_one() {
    let route = Route::new(None, String::from("집"));
    let (app, _) = AppChannel::bind().expect("bound");
    route.push(said("먼저")).await.expect("kept");
    route.hand_to(Arc::new(Shuts(Kept::default())), &app).await;

    let agent = Arc::new(Kept::default());
    route
        .hand_to(Arc::clone(&agent) as Arc<dyn Inbox>, &app)
        .await;

    assert_eq!(agent.texts(), ["먼저"]);
}

#[tokio::test]
async fn words_that_waited_name_the_pc_they_were_typed_on() {
    let route = Route::new(None, String::from("집"));
    let agent = Arc::new(Kept::default());
    let (app, _) = AppChannel::bind().expect("bound");

    route.push(said("먼저")).await.expect("kept");
    route
        .hand_to(Arc::clone(&agent) as Arc<dyn Inbox>, &app)
        .await;

    assert_eq!(
        agent.held(),
        [(String::from("먼저"), Some(String::from("집")))]
    );
}

#[tokio::test]
async fn the_main_session_names_this_pc_as_its_host() {
    let route = Route::new(None, String::from("집"));
    let (app, _) = AppChannel::bind().expect("bound");
    let app = Arc::new(app);
    let (rooms, _screen) = RoomCards::new(Arc::clone(&app));
    let agent = AgentApp {
        app,
        route,
        rooms,
        linked: None,
    };

    assert_eq!(agent.host().as_deref(), Some("집"));
}

#[tokio::test]
async fn alone_this_pc_always_runs_the_main_session() {
    gained(None).await;
    assert!(still_main(None));
    let lost = tokio::time::timeout(std::time::Duration::from_millis(50), lost(None)).await;
    assert!(lost.is_err());
}

struct Echo;

impl Toolbox for Echo {
    fn specs(&self) -> Vec<ToolSpec> {
        Vec::new()
    }

    fn run(&self, call: ToolCall) -> BoxFuture<'_, Result<ToolOutput, ToolError>> {
        Box::pin(async move { Ok(ToolOutput::from(call.name)) })
    }
}

fn call() -> ToolCall {
    ToolCall {
        id: dotori_core::tool::ToolCallId::new("c1"),
        name: String::from("mail__send"),
        input: String::from("{}"),
    }
}

#[tokio::test]
async fn a_pc_that_does_not_run_the_main_session_calls_no_tool() {
    let config = dotori_connectors::peer::hub::HubConfig {
        identity: dotori_link::Identity::generate().expect("key"),
        device: String::from("here"),
        name: String::from("here"),
        address: None,
        listen: None,
        keep: std::sync::Arc::new(dotori_connectors::peer::hub::KeptInMemory::default()),
    };
    let (hub, _heard) = Hub::start(config).await.expect("started");
    let linked = Linked {
        keeper: Keeper::start(Arc::clone(&hub), String::from("here"), &[]),
        hub,
        own: String::from("here"),
    };

    let alone = FencedTools {
        tools: Arc::new(Echo),
        linked: None,
    };
    assert_eq!(
        alone.run(call()).await.expect("ran"),
        ToolOutput::from("mail__send")
    );
    let fenced = FencedTools {
        tools: Arc::new(Echo),
        linked: Some(linked),
    };
    let refused = fenced.run(call()).await.expect_err("refused");
    assert!(refused.detail.contains("another PC"), "{}", refused.detail);
}

mod two_pcs {
    use dotori_connectors::channel::app::Answerer;
    use dotori_connectors::peer::hub::HubConfig;
    use dotori_connectors::peer::hub::KeptInMemory;
    use dotori_connectors::peer::hub::join;
    use dotori_connectors::peer::now;
    use dotori_link::Code;
    use dotori_link::Identity;
    use dotori_link::window::ToWindow;
    use dotori_link::wire::Hello;
    use tokio::sync::watch;
    use tokio::time;

    use super::*;

    const WAIT: Duration = Duration::from_secs(30);

    fn config(name: &str, listen: bool) -> HubConfig {
        HubConfig {
            identity: Identity::generate().expect("key"),
            device: name.to_owned(),
            name: name.to_owned(),
            address: None,
            listen: listen.then(|| "127.0.0.1:0".parse().expect("address")),
            keep: Arc::new(KeptInMemory::default()),
        }
    }

    fn app() -> Arc<AppChannel> {
        let (app, _) = AppChannel::bind().expect("bound");
        Arc::new(app)
    }

    async fn reply(app: &AppChannel, text: &str) {
        app.deliver(Place::new("main"), Content::parse(text).expect("words"))
            .await
            .expect("delivered");
    }

    fn replies(app: &AppChannel) -> Vec<String> {
        app.backlog(None)
            .lines
            .iter()
            .filter_map(|line| match serde_json::from_str(line) {
                Ok(ToWindow::Reply { text, .. }) => Some(text),
                _ => None,
            })
            .collect()
    }

    async fn start(
        config: HubConfig,
        wanted: &[&str],
        mut apps: watch::Receiver<Arc<AppChannel>>,
    ) -> (Linked, Arc<Route>) {
        let (hub, mut heard) = Hub::start(config).await.expect("started");
        let own = hub.own().to_owned();
        let keeper = Keeper::start(Arc::clone(&hub), own.clone(), wanted);
        let linked = Linked { hub, keeper, own };
        let route = Route::new(Some(linked.clone()), linked.hub.name_of(&linked.own));
        {
            let linked = linked.clone();
            let apps = apps.clone();
            let route = Arc::clone(&route);
            tokio::spawn(async move {
                while let Some(heard) = heard.recv().await {
                    linked.keeper.hear(&heard);
                    let app = Arc::clone(&apps.borrow());
                    hear_link(&linked, &app, &heard);
                    hear(&linked, &app, &route, &heard).await;
                }
            });
        }
        {
            let linked = linked.clone();
            let apps = apps.clone();
            let mut holder = linked.keeper.watch(MAIN_JOB).expect("watched");
            tokio::spawn(async move {
                loop {
                    let app = Arc::clone(&apps.borrow());
                    let answerer = holder.borrow_and_update().clone();
                    let answering = answerer.as_deref() == Some(linked.own.as_str());
                    app.answering(answering);
                    app.answerer_changed(match answerer {
                        None => Answerer::Nobody,
                        Some(_) if answering => Answerer::Here,
                        Some(answerer) => Answerer::Pc(answerer),
                    });
                    ask_backlog(&linked, &app);
                    if holder.changed().await.is_err() {
                        return;
                    }
                }
            });
        }
        {
            let linked = linked.clone();
            tokio::spawn(async move {
                loop {
                    let app = Arc::clone(&apps.borrow_and_update());
                    let mirroring = tokio::spawn(mirror(linked.clone(), app));
                    let changed = apps.changed().await;
                    mirroring.abort();
                    if changed.is_err() {
                        return;
                    }
                }
            });
        }
        (linked, route)
    }

    struct Pcs {
        main: Linked,
        later: Linked,
        main_route: Arc<Route>,
        later_route: Arc<Route>,
        main_apps: watch::Sender<Arc<AppChannel>>,
        _later_apps: watch::Sender<Arc<AppChannel>>,
        later_app: Arc<AppChannel>,
    }

    async fn two_pcs(
        main_app: Arc<AppChannel>,
        later_app: Arc<AppChannel>,
        later_wants: &[&str],
    ) -> Pcs {
        let later_config = config("later", true);
        let main_config = config("main", false);
        let secret = later_config.keep.open_invite(now() + 600).expect("invite");
        let (later_apps, later_watch) = watch::channel(Arc::clone(&later_app));
        let (later, later_route) = start(later_config.clone(), later_wants, later_watch).await;
        let code = Code {
            public_key: later_config.identity.public,
            secret,
            addresses: Vec::new(),
        };
        let address = later.hub.listening().expect("listening").to_string();
        join(
            &main_config.identity,
            &Hello {
                device: String::from("main"),
                name: String::from("main"),
                address: None,
                window: false,
                generation: None,
            },
            &code,
            std::slice::from_ref(&address),
            main_config.keep.as_ref(),
        )
        .await
        .expect("joined");
        let (main_apps, main_watch) = watch::channel(main_app);
        let (main, main_route) = start(main_config, &[MAIN_JOB], main_watch).await;
        until("both PCs agree which PC runs the main session", || {
            later.main_pc().is_some() && later.main_pc() == main.main_pc()
        })
        .await;
        Pcs {
            main,
            later,
            main_route,
            later_route,
            main_apps,
            _later_apps: later_apps,
            later_app,
        }
    }

    async fn until(what: &str, mut done: impl FnMut() -> bool) {
        time::timeout(WAIT, async {
            while !done() {
                time::sleep(Duration::from_millis(20)).await;
            }
        })
        .await
        .unwrap_or_else(|_| panic!("{what} in time"));
    }

    #[tokio::test]
    async fn a_pc_that_links_later_shows_the_conversation_from_its_start_once() {
        let main_app = app();
        reply(&main_app, "hello").await;
        reply(&main_app, "what should I call you?").await;
        let later_app = app();
        reply(&later_app, "a line only the later PC showed").await;

        let pcs = two_pcs(Arc::clone(&main_app), later_app, &[]).await;

        until(
            "the later PC shows what the main PC showed before they linked",
            || replies(&pcs.later_app) == ["hello", "what should I call you?"],
        )
        .await;
        reply(&main_app, "nice to meet you").await;
        until("a new line reaches the later PC", || {
            replies(&pcs.later_app).len() == 3
        })
        .await;
        time::sleep(Duration::from_millis(200)).await;

        assert_eq!(
            replies(&pcs.later_app),
            ["hello", "what should I call you?", "nice to meet you"]
        );
        assert_eq!(replies(&main_app), replies(&pcs.later_app));
    }

    #[tokio::test]
    async fn a_pc_that_links_while_dotori_is_at_work_shows_it_at_work() {
        let main_app = app();
        main_app.working(None, true);
        let later_app = app();

        let pcs = two_pcs(Arc::clone(&main_app), later_app, &[]).await;

        until("the later PC shows dotori at work", || {
            pcs.later_app.is_working(None)
        })
        .await;
        main_app.working(None, false);
        until("the later PC shows dotori done", || {
            !pcs.later_app.is_working(None)
        })
        .await;
    }

    #[tokio::test]
    async fn a_pc_that_still_holds_main_keeps_a_peers_working_word_for_after_it_yields() {
        let later_app = app();
        let later_config = config("later", true);
        let (later_apps, later_watch) = watch::channel(Arc::clone(&later_app));
        let (later, later_route) = start(later_config, &[MAIN_JOB], later_watch).await;
        until("the PC holds the main session alone", || later.runs_main()).await;
        let _keep = later_apps;

        let peer = String::from("peer-that-will-win");
        let heard = Heard {
            public_key: peer.clone(),
            device: String::from("peer"),
            line: 1,
            message: json!({ "kind": "working", "busy": true }),
        };
        assert!(hear(&later, &later_app, &later_route, &heard).await);
        assert!(
            !later_app.is_working(None),
            "while this PC answers, another PC's work does not show here"
        );

        later_app.answerer_changed(Answerer::Pc(peer));
        assert!(
            later_app.is_working(None),
            "once this PC yields to that peer, what the peer told already shows"
        );
    }

    #[tokio::test]
    async fn lines_a_pc_showed_while_it_answered_apart_reach_every_window() {
        let main_app = app();
        let later_app = app();
        reply(&main_app, "before they parted").await;
        time::sleep(Duration::from_millis(5)).await;
        later_app.answering(true);
        reply(&later_app, "answered while apart").await;
        later_app.answering(false);
        time::sleep(Duration::from_millis(5)).await;
        reply(&main_app, "the main PC went on").await;

        let pcs = two_pcs(Arc::clone(&main_app), later_app, &[]).await;

        let all = [
            "before they parted",
            "answered while apart",
            "the main PC went on",
        ];
        until("both PCs show every line in order", || {
            replies(&main_app) == all && replies(&pcs.later_app) == all
        })
        .await;
        reply(&main_app, "after they met").await;
        until("the next line follows", || {
            replies(&pcs.later_app).len() == 4
        })
        .await;
        assert_eq!(replies(&main_app), replies(&pcs.later_app));
        assert!(pcs.later_app.own_lines(None).is_empty());
    }

    #[tokio::test]
    async fn words_shown_only_on_a_pc_that_gave_the_main_session_up_reach_every_window() {
        let main_app = app();
        let pcs = two_pcs(Arc::clone(&main_app), app(), &[]).await;
        let sent = from_phone("넘기는 사이에 한 말");
        pcs.later_app.show_said(&sent, String::from("later"));
        assert_eq!(shown(&main_app, "넘기는 사이에 한 말"), 0);

        ask_backlog(&pcs.later, &pcs.later_app);

        until("the main PC shows it and says so", || {
            shown(&main_app, "넘기는 사이에 한 말") == 1 && pcs.later_app.own_lines(None).is_empty()
        })
        .await;
        main_app.show_said(&sent, String::from("later"));
        assert_eq!(shown(&main_app, "넘기는 사이에 한 말"), 1);
        assert_eq!(shown(&pcs.later_app, "넘기는 사이에 한 말"), 1);
    }

    #[tokio::test]
    async fn after_the_main_pc_restarts_its_new_lines_still_show() {
        let main_app = app();
        for n in 0..5 {
            reply(&main_app, &format!("line {n}")).await;
        }
        let pcs = two_pcs(main_app, app(), &[]).await;
        until("the later PC shows the first run", || {
            replies(&pcs.later_app).len() == 5
        })
        .await;

        let restarted = app();
        reply(&restarted, "kept from the record").await;
        pcs.main_apps.send_replace(Arc::clone(&restarted));
        time::sleep(Duration::from_millis(100)).await;
        reply(&restarted, "after the restart").await;

        until("the later PC shows the restarted run", || {
            replies(&pcs.later_app) == ["kept from the record", "after the restart"]
        })
        .await;
        reply(&restarted, "and on").await;
        until("the next line follows", || {
            replies(&pcs.later_app).len() == 3
        })
        .await;
        assert_eq!(replies(&restarted), replies(&pcs.later_app));
    }

    #[tokio::test]
    async fn after_another_pc_takes_the_main_session_the_first_one_shows_its_lines() {
        let main_app = app();
        let later_app = app();
        let pcs = two_pcs(Arc::clone(&main_app), Arc::clone(&later_app), &[MAIN_JOB]).await;
        let (held, held_app, other, other_app) = if pcs.main.runs_main() {
            (&pcs.main, &main_app, &pcs.later, &later_app)
        } else {
            (&pcs.later, &later_app, &pcs.main, &main_app)
        };
        reply(held_app, "before the move").await;
        until("the other PC follows", || replies(other_app).len() == 1).await;

        held.keeper.release_all();
        until("the other PC takes the main session", || {
            other.runs_main() && held.main_pc().as_deref() == Some(other.own.as_str())
        })
        .await;
        reply(other_app, "after the move").await;

        until("the first PC shows the new main PC's lines", || {
            replies(held_app) == ["before the move", "after the move"]
        })
        .await;
    }

    #[tokio::test]
    async fn words_typed_on_another_pc_reach_the_main_session_with_that_pc_named() {
        let main_app = app();
        let pcs = two_pcs(Arc::clone(&main_app), app(), &[]).await;
        let agent = Arc::new(Kept::default());
        pcs.main_route
            .hand_to(Arc::clone(&agent) as Arc<dyn Inbox>, &main_app)
            .await;

        let typed_there = Incoming {
            pc: Some(String::from("회사")),
            ..said("회사에서")
        };
        pcs.later_route.push(typed_there).await.expect("sent");
        pcs.main_route.push(said("집에서")).await.expect("pushed");

        until(
            "the words typed on the later PC reach the main session",
            || agent.held().len() == 2,
        )
        .await;
        let mut held = agent.held();
        held.sort();
        assert_eq!(
            held,
            [
                (String::from("집에서"), Some(String::from("집"))),
                (String::from("회사에서"), Some(String::from("later"))),
            ]
        );
    }

    #[tokio::test]
    async fn words_another_pc_heard_but_did_not_record_here_reach_the_agent_that_runs_here_next() {
        let main_app = app();
        let pcs = two_pcs(Arc::clone(&main_app), app(), &[]).await;
        let agent = Arc::new(Kept::default());
        pcs.main_route
            .hand_to(Arc::clone(&agent) as Arc<dyn Inbox>, &main_app)
            .await;
        let (recorded, lost) = (said("기록된 말"), said("사라질 말"));
        let id = recorded.id.clone();
        pcs.later_route.push(recorded).await.expect("sent");
        pcs.later_route.push(lost).await.expect("sent");
        until("the main PC hears both", || agent.held().len() == 2).await;
        pcs.later_route.flush().await;
        assert_eq!(agent.held().len(), 2, "nothing is sent twice on one line");

        pcs.later_route.recorded(&id);

        let next = Arc::new(Kept::default());
        pcs.later_route
            .hand_to(Arc::clone(&next) as Arc<dyn Inbox>, &pcs.later_app)
            .await;
        assert_eq!(next.texts(), ["사라질 말"]);
        assert!(pcs.later_route.waiting.lock().expect("held").is_empty());
    }

    #[tokio::test]
    async fn words_go_again_on_a_new_line_and_the_agent_that_has_them_takes_them_once() {
        let main_app = app();
        let pcs = two_pcs(Arc::clone(&main_app), app(), &[]).await;
        let agent = Arc::new(Kept::default());
        pcs.main_route
            .hand_to(Arc::clone(&agent) as Arc<dyn Inbox>, &main_app)
            .await;
        let word = said("한 번만");
        let id = word.id.clone();
        pcs.later_route.push(word).await.expect("sent");
        until("the main PC hears it", || agent.held().len() == 1).await;
        assert!(!pcs.later_route.has_words(), "nothing is left to send");

        for said in pcs.later_route.waiting.lock().expect("held").iter_mut() {
            said.sent = Some((pcs.main.own.clone(), u64::MAX));
        }
        pcs.later_route.recorded(&id);
        assert!(pcs.later_route.has_words(), "the new line has not had it");
        pcs.later_route.flush().await;
        assert!(pcs.later_route.waiting.lock().expect("held").is_empty());
        pcs.later_route.push(said("다음")).await.expect("sent");

        until("the next word comes", || agent.held().len() >= 2).await;
        assert_eq!(agent.texts(), ["한 번만", "다음"]);
    }

    fn shown(app: &AppChannel, wanted: &str) -> usize {
        app.backlog(None)
            .lines
            .iter()
            .filter(|line| {
                matches!(
                    serde_json::from_str(line),
                    Ok(ToWindow::Owner { text, .. }) if text == wanted
                )
            })
            .count()
    }

    #[tokio::test]
    async fn words_from_a_phone_on_another_pc_name_no_pc_and_reach_the_main_session_once() {
        let main_app = app();
        let pcs = two_pcs(Arc::clone(&main_app), app(), &[]).await;
        let agent = Arc::new(Kept::default());
        pcs.main_route
            .hand_to(Arc::clone(&agent) as Arc<dyn Inbox>, &main_app)
            .await;
        let sent = from_phone("폰에서");

        pcs.later_route.push(sent.clone()).await.expect("sent");
        pcs.later_route.push(sent.clone()).await.expect("sent");
        pcs.later_route.push(said("끝")).await.expect("sent");
        until("the last words reach the main session", || {
            agent.texts().iter().any(|text| text == "끝")
        })
        .await;
        pcs.main_route.push(sent).await.expect("pushed");

        assert_eq!(agent.texts(), ["폰에서", "끝"]);
        assert_eq!(agent.held()[0].1, None);
        assert_eq!(shown(&main_app, "폰에서"), 1);
    }

    #[tokio::test]
    async fn words_from_another_pc_that_a_stopping_agent_does_not_take_go_to_the_next_agent() {
        let main_app = app();
        let pcs = two_pcs(Arc::clone(&main_app), app(), &[]).await;
        pcs.main_route
            .hand_to(Arc::new(Shuts(Kept::default())), &main_app)
            .await;

        pcs.later_route
            .push(from_phone("폰에서"))
            .await
            .expect("sent");
        until("the words wait on the main PC", || {
            pcs.main_route.waiting.lock().expect("unpoisoned").len() == 1
        })
        .await;
        let agent = Arc::new(Kept::default());
        pcs.main_route
            .hand_to(Arc::clone(&agent) as Arc<dyn Inbox>, &main_app)
            .await;

        assert_eq!(agent.texts(), ["폰에서"]);
        assert_eq!(shown(&main_app, "폰에서"), 1);
    }

    #[tokio::test]
    async fn words_the_stopping_agent_here_does_not_take_go_to_the_pc_that_runs_the_main_session() {
        let main_app = app();
        let pcs = two_pcs(Arc::clone(&main_app), app(), &[]).await;
        let agent = Arc::new(Kept::default());
        pcs.main_route
            .hand_to(Arc::clone(&agent) as Arc<dyn Inbox>, &main_app)
            .await;
        pcs.later_route
            .hand_to(Arc::new(Shuts(Kept::default())), &pcs.later_app)
            .await;

        pcs.later_route
            .push(from_phone("옮기는 사이에"))
            .await
            .expect("the window stays open");

        until("the words reach the main PC", || !agent.texts().is_empty()).await;
        assert_eq!(agent.texts(), ["옮기는 사이에"]);
    }

    #[tokio::test]
    async fn a_turn_left_here_is_kept_until_the_agent_on_the_main_pc_says_it_took_it() {
        let pcs = two_pcs(app(), app(), &[]).await;
        let left = |text: &str| Left {
            topic: None,
            threads: Vec::new(),
            entries: vec![Entry::Unsent {
                text: text.to_owned(),
            }],
        };
        let kept = |route: &Route| -> Vec<(String, Left)> {
            route
                .left
                .lock()
                .expect("unpoisoned")
                .iter()
                .cloned()
                .collect()
        };

        pcs.later_route
            .leave(vec![left("아직 못 한 말"), left("다른 말")])
            .await;
        pcs.later_route
            .push(from_phone("뒤에 한 말"))
            .await
            .expect("sent");
        until("the main PC heard all that came before", || {
            !pcs.main_route
                .waiting
                .lock()
                .expect("unpoisoned")
                .is_empty()
        })
        .await;

        let waiting = kept(&pcs.later_route);
        assert_eq!(waiting.len(), 2, "no agent runs on the main PC yet");
        pcs.main.hub.send(
            &pcs.later.own,
            json!({ "kind": TURN_TAKEN, "id": waiting[0].0 }),
        );
        until("only the turn that was not taken is kept", || {
            kept(&pcs.later_route) == waiting[1..]
        })
        .await;
    }

    #[tokio::test]
    async fn words_sent_at_once_from_another_pc_come_once_and_in_order() {
        let main_app = app();
        let pcs = two_pcs(Arc::clone(&main_app), app(), &[]).await;
        let agent = Arc::new(Kept::default());
        pcs.main_route
            .hand_to(Arc::clone(&agent) as Arc<dyn Inbox>, &main_app)
            .await;
        let texts: Vec<String> = (0..20).map(|n| format!("말 {n}")).collect();

        let sending = texts.iter().map(|text| pcs.later_route.push(said(text)));
        let sending: Vec<_> = sending.collect();
        let flushing = Arc::clone(&pcs.later_route);
        let other = tokio::spawn(async move { flushing.flush().await });
        for sent in sending {
            sent.await.expect("sent");
        }
        other.await.expect("flushed");

        until("every word comes", || agent.texts().len() >= 20).await;
        assert_eq!(agent.texts(), texts);
        assert!(
            pcs.later_route
                .waiting
                .lock()
                .expect("unpoisoned")
                .iter()
                .all(|said| said.sent.is_some()),
            "every word went out"
        );
    }

    struct Files(StdMutex<Vec<Attachment>>);

    impl Inbox for Files {
        fn push(&self, incoming: Incoming) -> BoxFuture<'_, Result<(), InboxClosedError>> {
            self.0
                .lock()
                .expect("unpoisoned")
                .extend(incoming.content.attachments().iter().cloned());
            Box::pin(async { Ok(()) })
        }
    }

    #[tokio::test]
    async fn a_file_kept_on_another_pc_comes_whole_and_one_with_its_own_place_there_by_path() {
        let folder = dotori_testing::place("said-files");
        let kept_in = folder.join("work/attachments");
        std::fs::create_dir_all(&kept_in).expect("folder");
        dotori_connectors::attachment::attachments_in(kept_in.clone());
        let photo = kept_in.join("beach.png");
        std::fs::write(&photo, b"\x89PNG\r\n\x1a\n waves").expect("written");
        let own_place = folder.join("notes.txt");
        std::fs::write(&own_place, b"notes").expect("written");
        let main_app = app();
        let pcs = two_pcs(Arc::clone(&main_app), app(), &[]).await;
        let agent = Arc::new(Files(StdMutex::new(Vec::new())));
        pcs.main_route
            .hand_to(Arc::clone(&agent) as Arc<dyn Inbox>, &main_app)
            .await;
        let files = [&photo, &own_place]
            .map(|path| dotori_connectors::attachment::describe(path).expect("described"));

        let sent = Incoming {
            content: Content::with_attachments("사진", files.to_vec()).expect("content"),
            ..from_phone("사진")
        };
        pcs.later_route.push(sent).await.expect("sent");

        until("the files reach the main session", || {
            agent.0.lock().expect("unpoisoned").len() == 2
        })
        .await;
        let came = agent.0.lock().expect("unpoisoned").clone();
        assert_eq!(came[0].pc, None);
        assert_ne!(came[0].path, files[0].path);
        assert!(came[0].image.is_some());
        assert_eq!(
            std::fs::read(&came[0].path).expect("kept"),
            std::fs::read(&photo).expect("read")
        );
        assert_eq!(came[1].pc.as_deref(), Some("later"));
        assert_eq!(came[1].path, files[1].path);
    }

    #[tokio::test]
    async fn words_the_main_session_took_are_known_as_taken_on_the_other_pcs() {
        let main_app = app();
        let pcs = two_pcs(Arc::clone(&main_app), app(), &[]).await;
        let sent = from_phone("메인에서");
        until("the later PC follows the main one", || {
            main_app.show_said(&said("준비"), String::from("elsewhere"));
            shown(&pcs.later_app, "준비") > 0
        })
        .await;

        main_app.show_said(&sent, String::from("elsewhere"));
        until("the later PC shows it", || {
            shown(&pcs.later_app, "메인에서") == 1
        })
        .await;
        pcs.later_app.show_said(&sent, String::from("elsewhere"));

        assert_eq!(shown(&pcs.later_app, "메인에서"), 1);
    }
}

struct LetsGo {
    kept: Kept,
    route: Arc<Route>,
}

impl Inbox for LetsGo {
    fn push(&self, incoming: Incoming) -> BoxFuture<'_, Result<(), InboxClosedError>> {
        self.route.elsewhere();
        self.kept.push(incoming)
    }
}

#[tokio::test]
async fn words_this_pc_has_not_handed_over_when_it_lets_the_main_session_go_stay_for_the_next() {
    let route = Route::new(None, String::from("집"));
    let agent = Arc::new(LetsGo {
        kept: Kept::default(),
        route: Arc::clone(&route),
    });
    let (app, _) = AppChannel::bind().expect("bound");
    route.push(said("먼저")).await.expect("kept");
    route.push(said("다음")).await.expect("kept");

    route
        .hand_to(Arc::clone(&agent) as Arc<dyn Inbox>, &app)
        .await;
    route.push(said("나중")).await.expect("kept");

    assert_eq!(agent.kept.texts(), ["먼저"]);
    let waiting: Vec<String> = route
        .waiting
        .lock()
        .expect("unpoisoned")
        .iter()
        .map(|said| said.incoming.content.as_str().to_owned())
        .collect();
    assert_eq!(waiting, ["다음", "나중"]);
}

#[tokio::test]
async fn words_the_owner_says_to_the_agent_here_tell_the_heed() {
    let route = Route::new(None, String::from("집"));
    let heed = Arc::new(Heed::default());
    route.heeded_by(Arc::clone(&heed));
    let agent = Arc::new(Kept::default());
    let (app, _) = AppChannel::bind().expect("bound");

    route.push(said("먼저")).await.expect("kept");
    assert!(
        !heed.spoke_since(),
        "words that wait for the main session elsewhere stop nothing here"
    );
    route
        .hand_to(Arc::clone(&agent) as Arc<dyn Inbox>, &app)
        .await;
    route.push(said("멈춰")).await.expect("pushed");

    assert!(heed.spoke_since());
}
