use dotori_mcp::ToolFuture;
use dotori_mcp::daemon_channel::Called;
use dotori_mcp::daemon_channel::Connectors;
use dotori_mcp::daemon_channel::serve as serve_daemon;
use serde_json::Value;
use serde_json::json;

use dotori_core::tool::ToolName;

use super::*;

struct Named(&'static str);

impl Tool for Named {
    fn name(&self) -> ToolName {
        ToolName::own(self.0)
    }

    fn description(&self) -> &str {
        "A tool."
    }

    fn input_schema(&self) -> Value {
        json!({ "type": "object" })
    }

    fn call(&self, _: Value) -> ToolFuture<'_> {
        Box::pin(async { Ok("done".into()) })
    }
}

async fn listening(names: &[&'static str]) -> (Tools, Arc<McpTools>, McpAddress) {
    let server = Server::new(
        Secret::from("secret"),
        names
            .iter()
            .map(|name| Arc::new(Named(name)) as Arc<dyn Tool>)
            .collect(),
    );
    let tools = server.tools();
    let listener = TcpListener::bind("127.0.0.1:0").await.expect("bound");
    let url = format!(
        "http://127.0.0.1:{}{PATH}",
        listener.local_addr().expect("address").port()
    );
    tokio::spawn(server.serve(listener));
    let connected = McpTools::connect(url.clone(), Secret::from("secret"))
        .await
        .expect("connected");
    (
        tools,
        Arc::new(connected),
        McpAddress {
            url,
            token: Secret::from("secret"),
            tools: Vec::new(),
        },
    )
}

async fn child(program: &str, args: &[&str]) -> Child {
    let mut command = Command::new(program);
    command.args(args).kill_on_drop(true);
    let mut child = command.spawn().expect("spawned");
    if program == "true" {
        child.wait().await.expect("ended");
    }
    child
}

async fn shared(alive: bool, names: &[&'static str]) -> (SharedTools, Tools) {
    let (offered, tools, address) = listening(names).await;
    let (_, owner, _) = listening(&[]).await;
    let child = if alive {
        child("sleep", &["60"]).await
    } else {
        child("true", &[]).await
    };
    let running = Running {
        child,
        screen: screen_door(),
        tools: Arc::clone(&tools),
        owner: Arc::clone(&owner),
        address,
    };
    (
        SharedTools {
            specs: std::sync::Mutex::new(tools.specs()),
            run_specs: std::sync::Mutex::new(tools.specs()),
            owner_specs: std::sync::Mutex::new(owner.specs()),
            running: Mutex::new(running),
            daemon: Door {
                name: Name::DaemonChannel,
                port: 0,
                secret: Secret::default(),
            },
        },
        offered,
    )
}

fn screen_door() -> Door {
    Door {
        name: Name::BrowserScreen,
        port: 4242,
        secret: Secret::from("screen"),
    }
}

#[tokio::test]
async fn the_browser_screen_is_found_only_while_its_server_runs() {
    let (running, _) = shared(true, &[]).await;
    let (ended, _) = shared(false, &[]).await;

    assert_eq!(running.door().await, Some(screen_door()));
    assert_eq!(ended.door().await, None);
}

fn names(shared: &SharedTools) -> Vec<String> {
    shared
        .specs()
        .into_iter()
        .map(|spec| spec.name.to_string())
        .collect()
}

#[tokio::test]
async fn a_job_is_told_the_names_of_the_tools_it_may_call_unasked() {
    let (shared, _) = shared(true, &["read_one", "read_two"]).await;

    let address = shared.address().await.expect("the server runs");

    assert_eq!(address.tools, ["read_one", "read_two"]);
}

#[tokio::test]
async fn the_poll_reads_the_tools_the_server_lists_now() {
    let (shared, offered) = shared(true, &["read_one"]).await;
    let mut more = offered.read().await.clone();
    more.push(Arc::new(Named("read_two")));
    offered.replace(more).await;

    shared.refresh().await.expect("listed");

    assert_eq!(names(&shared), ["read_one", "read_two"]);
}

#[tokio::test]
async fn the_poll_does_not_start_a_stopped_server_but_a_real_call_does() {
    let (shared, _) = shared(false, &["read_one"]).await;

    let polled = shared.refresh().await.expect_err("it stopped");
    let called = shared
        .run(ToolCall {
            id: dotori_core::tool::ToolCallId::new("1"),
            name: String::from("read_one"),
            input: String::from("{}"),
        })
        .await
        .expect_err("tried to start it");

    assert!(!polled.contains("start again"), "{polled}");
    assert!(called.detail.contains("start again"), "{}", called.detail);
    assert_eq!(
        names(&shared),
        ["read_one"],
        "the poll left the tools alone"
    );
}

#[tokio::test]
async fn the_poll_does_not_wait_behind_a_call_that_is_starting_the_server() {
    let (shared, _) = shared(false, &["read_one"]).await;
    let _starting = shared.running.lock().await;

    let polled = time::timeout(Duration::from_secs(2), shared.refresh())
        .await
        .expect("the poll came back at once");

    assert!(polled.is_err());
}

struct Elsewhere;

impl Connectors for Elsewhere {
    fn listed(&self) -> Vec<Listed> {
        ["notes__add", "read_page"]
            .map(|name| Listed {
                name: name.to_owned(),
                description: String::from("Works on another PC."),
                input_schema: json!({ "type": "object" }),
            })
            .into()
    }

    fn call(&self, called: Called) -> ToolFuture<'static> {
        Box::pin(async move { Ok(format!("{} there", called.name).into()) })
    }
}

#[tokio::test]
async fn a_run_has_the_connectors_of_the_other_pcs_beside_the_tools_here() {
    let (door, doorway) = dotori_link::door::open(Name::DaemonChannel).expect("opened");
    tokio::spawn(serve_daemon(
        doorway.admit().expect("admitting"),
        Arc::new(|_| Box::pin(async { Ok(dotori_mcp::Given::default()) })),
        Arc::new(|_| Box::pin(async { Ok(dotori_mcp::Given::default()) })),
        Arc::new(Elsewhere),
    ));
    let (shared, tools) = shared(true, &["read_page"]).await;
    let folder = dotori_testing::folder("tools-elsewhere");
    let relays = Relays {
        home: Home::closed(folder.clone()).expect("a home"),
        vault: Arc::new(Vault::without_keychain(&folder)),
        base: vec![Arc::new(Named("read_page"))],
        shared: tools.clone(),
        elsewhere: listed_elsewhere(&door).await.expect("listed"),
        daemon: door,
        connected: RelaySet::default(),
        seen: None,
    };

    relays.show().await;
    shared.refresh().await.expect("listed");

    assert_eq!(
        names(&shared),
        ["read_page"],
        "the main session has its own way"
    );
    let address = shared.address().await.expect("running");
    assert_eq!(address.tools, ["read_page", "notes__add"]);
    let listed = tools.read().await;
    assert_eq!(listed[0].call(json!({})).await, Ok("done".into()));
    assert_eq!(
        listed[1].call(json!({})).await,
        Ok("notes__add there".into())
    );
}
