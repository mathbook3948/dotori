use dotori_secret::Secret;
use std::sync::Mutex as StdMutex;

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
    Incoming {
        id: ExternalMessageId::new("1"),
        place: Place::new("main"),
        sender_id: ExternalUserId::new("owner"),
        sender_name: String::from("owner"),
        content: Content::parse(text.to_owned()).expect("content"),
        audience: Audience::Owner,
        at: None,
        pc: None,
    }
}

#[tokio::test]
async fn words_reach_the_agent_while_it_runs_here_and_wait_otherwise() {
    let route = Route::new(None, String::from("집"));
    let agent = Arc::new(Kept::default());
    let (app, _) = AppChannel::bind(Secret::new(String::from("token"))).expect("bound");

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
        .map(|(content, _, _)| content.as_str().to_owned())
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
    let (app, _) = AppChannel::bind(Secret::new(String::from("token"))).expect("bound");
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
        .map(|(_, _, at)| *at)
        .collect();
    assert_eq!(kept, [Some(at)]);
}

#[tokio::test]
async fn words_typed_here_name_this_pc_and_words_from_another_keep_theirs() {
    let route = Route::new(None, String::from("집"));
    let agent = Arc::new(Kept::default());
    let (app, _) = AppChannel::bind(Secret::new(String::from("token"))).expect("bound");
    route
        .hand_to(Arc::clone(&agent) as Arc<dyn Inbox>, &app)
        .await;
    let mut elsewhere = said("저기서");
    elsewhere.pc = Some(String::from("회사"));

    route.push(said("여기서")).await.expect("pushed");
    route.push(elsewhere).await.expect("pushed");

    assert_eq!(
        agent.held(),
        [
            (String::from("여기서"), Some(String::from("집"))),
            (String::from("저기서"), Some(String::from("회사"))),
        ]
    );
}

#[tokio::test]
async fn words_that_waited_name_the_pc_they_were_typed_on() {
    let route = Route::new(None, String::from("집"));
    let agent = Arc::new(Kept::default());
    let (app, _) = AppChannel::bind(Secret::new(String::from("token"))).expect("bound");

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
    let (app, _) = AppChannel::bind(Secret::new(String::from("token"))).expect("bound");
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
    assert!(still_main(None).is_ok());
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
    let folder = std::env::temp_dir().join(format!("dotori-fence-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&folder);
    std::fs::create_dir_all(&folder).expect("folder");
    let config = dotori_connectors::peer::hub::HubConfig {
        identity: dotori_connectors::peer::Identity::generate().expect("key"),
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

    let _ = std::fs::remove_dir_all(folder);
}

mod two_pcs {
    use dotori_connectors::channel::app::ToWindow;
    use dotori_connectors::peer::Code;
    use dotori_connectors::peer::Identity;
    use dotori_connectors::peer::hub::HubConfig;
    use dotori_connectors::peer::hub::KeptInMemory;
    use dotori_connectors::peer::hub::join;
    use dotori_connectors::peer::now;
    use dotori_connectors::peer::wire::Hello;
    use dotori_secret::Secret;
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
        let (app, _) = AppChannel::bind(Secret::new(String::from("token"))).expect("bound");
        Arc::new(app)
    }

    async fn reply(app: &AppChannel, text: &str) {
        app.deliver(Place::new("main"), Content::parse(text).expect("words"))
            .await
            .expect("delivered");
    }

    fn replies(app: &AppChannel) -> Vec<String> {
        app.backlog()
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
                    let answering =
                        holder.borrow_and_update().as_deref() == Some(linked.own.as_str());
                    app.answering(answering);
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
        assert!(pcs.later_app.own_lines().is_empty());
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

        pcs.later_route.push(said("회사에서")).await.expect("sent");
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
                (String::from("집에서"), Some(String::from("main"))),
                (String::from("회사에서"), Some(String::from("later"))),
            ]
        );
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
    let (app, _) = AppChannel::bind(Secret::new(String::from("token"))).expect("bound");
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
        .map(|(content, _, _)| content.as_str().to_owned())
        .collect();
    assert_eq!(waiting, ["다음", "나중"]);
}

#[tokio::test]
async fn words_the_owner_says_to_the_agent_here_tell_the_heed() {
    let route = Route::new(None, String::from("집"));
    let heed = Arc::new(Heed::default());
    route.heeded_by(Arc::clone(&heed));
    let agent = Arc::new(Kept::default());
    let (app, _) = AppChannel::bind(Secret::new(String::from("token"))).expect("bound");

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
