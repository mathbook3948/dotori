use std::sync::Mutex as StdMutex;

use dotori_core::id::ExternalMessageId;
use dotori_core::id::ExternalUserId;
use dotori_core::message::Audience;
use dotori_core::message::Content;

use super::*;

#[derive(Default)]
struct Kept(StdMutex<Vec<String>>);

impl Inbox for Kept {
    fn push(&self, incoming: Incoming) -> BoxFuture<'_, Result<(), InboxClosedError>> {
        self.0
            .lock()
            .expect("unpoisoned")
            .push(incoming.content.as_str().to_owned());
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
    }
}

#[tokio::test]
async fn words_reach_the_agent_while_it_runs_here_and_wait_otherwise() {
    let route = Route::new(None);
    let agent = Arc::new(Kept::default());

    route.push(said("먼저")).await.expect("kept");
    route.to_agent(Arc::clone(&agent) as Arc<dyn Inbox>);
    route.push(said("다음")).await.expect("pushed");
    route.elsewhere();
    route.push(said("나중")).await.expect("kept");

    assert_eq!(*agent.0.lock().expect("unpoisoned"), ["다음"]);
    let waiting: Vec<String> = route
        .waiting
        .lock()
        .expect("unpoisoned")
        .iter()
        .map(|(content, _, _)| content.as_str().to_owned())
        .collect();
    assert_eq!(waiting, ["먼저", "나중"]);
}

#[tokio::test]
async fn words_that_wait_keep_the_time_they_were_said() {
    let route = Route::new(None);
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

    async fn start(config: HubConfig, wanted: &[&str], app: Arc<AppChannel>) -> Linked {
        let (hub, mut heard) = Hub::start(config).await.expect("started");
        let own = hub.own().to_owned();
        let keeper = Keeper::start(Arc::clone(&hub), own.clone(), wanted);
        let linked = Linked { hub, keeper, own };
        let route = Route::new(Some(linked.clone()));
        {
            let linked = linked.clone();
            let app = Arc::clone(&app);
            tokio::spawn(async move {
                while let Some(heard) = heard.recv().await {
                    linked.keeper.hear(&heard);
                    hear_link(&linked, &heard);
                    hear(&linked, &app, &route, &heard).await;
                }
            });
        }
        {
            let linked = linked.clone();
            let mut holder = linked.keeper.watch(MAIN_JOB).expect("watched");
            tokio::spawn(async move {
                ask_backlog(&linked);
                while holder.changed().await.is_ok() {
                    ask_backlog(&linked);
                }
            });
        }
        tokio::spawn(mirror(linked.clone(), app));
        linked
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

        let later_config = config("later", true);
        let main_config = config("main", false);
        let secret = later_config.keep.open_invite(now() + 600).expect("invite");
        let later = start(later_config.clone(), &[], Arc::clone(&later_app)).await;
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
        let main = start(main_config, &[MAIN_JOB], Arc::clone(&main_app)).await;

        until(
            "the later PC shows what the main PC showed before they linked",
            || replies(&later_app) == ["hello", "what should I call you?"],
        )
        .await;
        reply(&main_app, "nice to meet you").await;
        until("a new line reaches the later PC", || {
            replies(&later_app).len() == 3
        })
        .await;
        time::sleep(Duration::from_millis(200)).await;

        assert!(main.runs_main());
        assert_eq!(
            replies(&later_app),
            ["hello", "what should I call you?", "nice to meet you"]
        );
        assert_eq!(replies(&main_app), replies(&later_app));
    }
}
