use std::path::PathBuf;

use dotori_connectors::peer::Peer;
use dotori_connectors::peer::hub::Hub;
use dotori_connectors::peer::hub::HubConfig;
use dotori_connectors::peer::hub::Keep;
use dotori_connectors::peer::hub::KeptInMemory;
use dotori_connectors::peer::hub::join;
use dotori_connectors::peer::lease::Keeper;
use dotori_connectors::peer::now;
use dotori_link::Code;
use dotori_link::Identity;
use dotori_link::wire::Hello;
use dotori_reach::Reach;

use super::*;

const SOON: Duration = Duration::from_secs(2);

struct Nothing;

impl Toolbox for Nothing {
    fn specs(&self) -> Vec<ToolSpec> {
        Vec::new()
    }

    fn run(&self, _: ToolCall) -> BoxFuture<'_, Result<ToolOutput, ToolError>> {
        Box::pin(async { panic!("only the file and shell tools are called") })
    }
}

struct Pc {
    tools: Arc<PcTools>,
    linked: Linked,
    folder: PathBuf,
}

impl Pc {
    fn main(&self) -> Placed {
        main_of(&self.tools)
    }
}

fn main_of(tools: &Arc<PcTools>) -> Placed {
    Placed {
        tools: Arc::clone(tools),
        rest: Arc::new(OnPcs {
            tools: Arc::clone(tools),
            rest: Arc::new(Nothing),
        }),
    }
}

fn tools_of(name: &str) -> (PcTools, PathBuf) {
    let folder =
        std::env::temp_dir().join(format!("dotori-pc-tools-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&folder);
    std::fs::create_dir_all(&folder).expect("made");
    let folder = folder.canonicalize().expect("real");
    let basic = BasicTools {
        folder: folder.clone(),
        limit: Duration::from_secs(20),
        hidden_env: Vec::new(),
        reach: Reach::here(None),
        sandbox: None,
    };
    let ground = Ground::new(Reach::here(None), folder.clone());
    (PcTools::new(basic, ground, name.to_owned()), folder)
}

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

async fn start(config: HubConfig, wanted: &[&str], silent: Duration, deaf: bool) -> Pc {
    let (mut tools, folder) = tools_of(&config.name);
    tools.silent = silent;
    let tools = Arc::new(tools);
    let (hub, mut heard) = Hub::start(config).await.expect("started");
    let own = hub.own().to_owned();
    let keeper = Keeper::start(Arc::clone(&hub), own.clone(), wanted);
    let linked = Linked { hub, keeper, own };
    tools.link(linked.clone());
    let (hearing, keeper) = (Arc::clone(&tools), Arc::clone(&linked.keeper));
    tokio::spawn(async move {
        while let Some(heard) = heard.recv().await {
            keeper.hear(&heard);
            if !deaf {
                hearing.hear(&heard);
            }
        }
    });
    Pc {
        tools,
        linked,
        folder,
    }
}

fn approve_off(keep: &dyn Keep, name: &str, key: &str) {
    keep.edit_book(&mut |book| {
        book.approve(Peer {
            device: name.to_lowercase(),
            name: name.to_owned(),
            public_key: key.repeat(32),
            address: None,
            since: now(),
            heard: now(),
            window: false,
        })
    })
    .expect("approved");
}

async fn linked(
    prefix: &str,
    home_wants: &[&str],
    silent: Duration,
    office_is_deaf: bool,
) -> (Pc, Pc) {
    let office_config = config(&format!("{prefix}-office"), true);
    let home_config = config(&format!("{prefix}-home"), false);
    approve_off(home_config.keep.as_ref(), "Attic", "ab");
    let office = start(office_config.clone(), &[], silent, office_is_deaf).await;
    let code = Code {
        public_key: office_config.identity.public,
        secret: office_config.keep.open_invite(now() + 600).expect("invite"),
        addresses: Vec::new(),
    };
    let hello = Hello {
        device: home_config.device.clone(),
        name: home_config.name.clone(),
        address: None,
        window: false,
    };
    let address = office
        .linked
        .hub
        .listening()
        .expect("listening")
        .to_string();
    join(
        &home_config.identity,
        &hello,
        &code,
        std::slice::from_ref(&address),
        home_config.keep.as_ref(),
    )
    .await
    .expect("joined");
    let home = start(home_config, home_wants, silent, false).await;
    time::timeout(Duration::from_secs(30), async {
        while !places::is_reached(&home.linked, &office.linked.own) {
            time::sleep(Duration::from_millis(20)).await;
        }
    })
    .await
    .expect("linked in time");
    (office, home)
}

async fn office_and_home(prefix: &str, office_is_deaf: bool) -> (Pc, Pc) {
    let silent = if office_is_deaf { SOON } else { SILENT };
    let (office, home) = linked(prefix, &["main"], silent, office_is_deaf).await;
    let mut holder = office.linked.keeper.watch("main").expect("watched");
    let key = home.linked.own.clone();
    time::timeout(
        Duration::from_secs(30),
        holder.wait_for(|holder| holder.as_deref() == Some(key.as_str())),
    )
    .await
    .expect("the office PC learns which PC runs the main session in time")
    .expect("watched");
    (office, home)
}

fn call(name: &str, input: Value) -> ToolCall {
    ToolCall {
        id: ToolCallId::new("c"),
        name: name.to_owned(),
        input: input.to_string(),
    }
}

#[tokio::test]
async fn a_call_works_on_the_pc_it_names_and_on_no_other() {
    let (office, home) = office_and_home("names", false).await;
    let main = home.main();

    let unnamed = main
        .run(call(
            WRITE_FILE,
            json!({ "path": "a.json", "content": "{}" }),
        ))
        .await
        .expect_err("no PC is named");
    assert!(!home.folder.join("a.json").exists());
    let next = unnamed.next.expect("how to go on");
    assert!(
        next.contains("Attic (off or asleep now), names-home, names-office"),
        "{next}"
    );

    main.run(call(
        WRITE_FILE,
        json!({ "pc": "NAMES-OFFICE", "path": "a.json", "content": "{}" }),
    ))
    .await
    .expect("written there");
    assert_eq!(
        std::fs::read_to_string(office.folder.join("a.json")).expect("there"),
        "{}"
    );
    assert!(!home.folder.join("a.json").exists());

    let shell = main
        .run(call(
            RUN_SHELL,
            json!({ "pc": "names-office", "command": "echo hi > b.txt", "purpose": "say hi" }),
        ))
        .await
        .expect("ran there")
        .text;
    assert!(shell.starts_with("exit code: 0"), "{shell}");
    assert!(office.folder.join("b.txt").exists());

    main.run(call(
        WRITE_FILE,
        json!({ "pc": "names-home", "path": "c.txt", "content": "x" }),
    ))
    .await
    .expect("written here by name");
    assert!(home.folder.join("c.txt").exists());

    let gone = main
        .run(call(READ_FILE, json!({ "pc": "Attic", "path": "a.json" })))
        .await
        .expect_err("the attic PC is off");
    assert!(gone.detail.contains("not linked now"), "{gone}");
}

#[tokio::test]
async fn an_error_there_comes_back_with_how_to_go_on() {
    let (office, home) = office_and_home("error", false).await;
    std::fs::write(office.folder.join("scan.pdf"), b"%PDF-1.7\n").expect("written");

    let error = home
        .main()
        .run(call(
            READ_FILE,
            json!({ "pc": "error-office", "path": "scan.pdf" }),
        ))
        .await
        .expect_err("not text");

    assert!(error.detail.contains("PDF"), "{error}");
    assert!(
        error
            .next
            .is_some_and(|next| next.contains("read_document"))
    );
}

#[tokio::test]
async fn the_rules_that_count_are_those_of_the_pc_the_call_names() {
    let (office, home) = office_and_home("rules", false).await;
    let write = |pc: &str| {
        call(
            WRITE_FILE,
            json!({ "pc": pc, "path": office.folder.join("a.txt"), "content": "x" }),
        )
    };

    let there = home.tools.look(&write("rules-office")).await.expect("told");
    let here = home.tools.look(&write("rules-home")).await.expect("told");

    assert_eq!(there, office.tools.ground.look(&write("rules-office")));
    assert_ne!(there, here, "another PC's work folder is not this one's");
}

#[tokio::test]
async fn a_call_said_twice_is_done_once_and_only_for_the_main_pc() {
    let (office, home) = office_and_home("twice", false).await;
    let ask = |id: u64, line: &str| {
        json!({
            "kind": ASK,
            "id": id,
            "what": What::Run,
            "tool": RUN_SHELL,
            "input": json!({ "command": format!("echo {line}>> log.txt") }).to_string(),
        })
    };
    for _ in 0..3 {
        home.linked.hub.send(&office.linked.own, ask(7, "one"));
    }
    office.linked.hub.send(&home.linked.own, ask(9, "stranger"));
    let log = office.folder.join("log.txt");
    time::timeout(Duration::from_secs(20), async {
        while !std::fs::read_to_string(&log).is_ok_and(|log| log.contains("one")) {
            time::sleep(Duration::from_millis(20)).await;
        }
    })
    .await
    .expect("done in time");
    home.linked.hub.send(&office.linked.own, ask(7, "one"));
    home.linked
        .hub
        .send(&office.linked.own, json!({ "kind": DROP, "id": 8 }));
    home.linked.hub.send(&office.linked.own, ask(8, "dropped"));
    home.main()
        .run(call(
            RUN_SHELL,
            json!({ "pc": "twice-office", "command": "echo last>> log.txt" }),
        ))
        .await
        .expect("ran after all the others");

    let lines: Vec<String> = std::fs::read_to_string(&log)
        .expect("written")
        .lines()
        .map(|line| line.trim().to_owned())
        .collect();
    assert_eq!(lines, ["one", "last"]);
    assert!(!home.folder.join("log.txt").exists());
}

#[tokio::test]
async fn a_pc_the_main_session_left_still_hears_how_its_call_ended() {
    let (office, home) = office_and_home("left", false).await;
    let left = &office;
    let ran = Answer::Ran {
        text: String::from("exit code: 0"),
        next: None,
    };
    locked(&home.tools.jobs).put((left.linked.own.clone(), 7), Job::Done(answer_of(7, &ran)));
    let (answer, answered) = oneshot::channel();
    locked(&left.tools.waiting).insert(
        7,
        Waiting {
            pc: home.linked.own.clone(),
            answer: Some(answer),
            taken: true,
            heard: Instant::now(),
        },
    );

    left.linked.hub.send(
        &home.linked.own,
        json!({ "kind": ASK, "id": 7, "what": What::Run, "tool": RUN_SHELL, "input": "{}" }),
    );

    let answer = time::timeout(Duration::from_secs(20), answered)
        .await
        .expect("answered in time")
        .expect("answered");
    assert!(
        matches!(&answer, Answer::Ran { text, .. } if text == "exit code: 0"),
        "{answer:?}"
    );
}

#[tokio::test]
async fn a_call_made_before_the_other_pc_knows_the_main_session_moved_is_done_once_it_does() {
    let (office, home) = linked("moved", &[], Duration::from_secs(60), false).await;
    let main = home.main();

    let (ran, ()) = tokio::join!(
        main.run(call(
            WRITE_FILE,
            json!({ "pc": "moved-office", "path": "a.txt", "content": "x" }),
        )),
        async {
            time::sleep(Duration::from_millis(500)).await;
            assert!(!office.folder.join("a.txt").exists());
            home.linked.keeper.want("main", true);
        }
    );

    ran.expect("done once the office PC knows");
    assert!(office.folder.join("a.txt").exists());
}

#[tokio::test]
async fn a_name_two_pcs_share_means_neither() {
    let config = config("shared", false);
    approve_off(config.keep.as_ref(), "Shared", "cd");
    let pc = start(config, &["main"], SOON, false).await;

    let error = pc
        .main()
        .run(call(
            WRITE_FILE,
            json!({ "pc": "shared", "path": "a.txt", "content": "x" }),
        ))
        .await
        .expect_err("it could mean either");

    assert!(error.detail.contains("more than one PC"), "{error}");
    assert!(!pc.folder.join("a.txt").exists());
}

#[tokio::test]
async fn a_pc_that_does_not_know_these_calls_is_told_of_soon() {
    let (_office, home) = office_and_home("deaf", true).await;

    let error = home
        .main()
        .run(call(
            RUN_SHELL,
            json!({ "pc": "deaf-office", "command": "echo hi" }),
        ))
        .await
        .expect_err("nobody takes it");

    assert!(error.detail.contains("did not take this call"), "{error}");
}

#[tokio::test]
async fn an_owner_with_one_pc_names_none() {
    let (tools, folder) = tools_of("alone");
    let main = main_of(&Arc::new(tools));
    for (input, file) in [
        (json!({ "path": "a.txt", "content": "x" }), "a.txt"),
        (
            json!({ "pc": "Alone", "path": "b.txt", "content": "x" }),
            "b.txt",
        ),
    ] {
        main.run(call(WRITE_FILE, input)).await.expect("written");
        assert!(folder.join(file).exists());
    }
}
