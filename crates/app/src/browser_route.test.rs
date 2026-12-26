use super::*;

struct Echo;

impl Toolbox for Echo {
    fn specs(&self) -> Vec<ToolSpec> {
        Vec::new()
    }

    fn run(&self, call: ToolCall) -> BoxFuture<'_, Result<ToolOutput, ToolError>> {
        Box::pin(async move { Ok(ToolOutput::from(format!("here {}", call.name))) })
    }
}

impl InTab for Echo {
    fn run_in(&self, _tab: String, call: ToolCall) -> BoxFuture<'_, Result<ToolOutput, ToolError>> {
        self.run(call)
    }
}

struct Owned;

impl Toolbox for Owned {
    fn specs(&self) -> Vec<ToolSpec> {
        Vec::new()
    }

    fn run(&self, call: ToolCall) -> BoxFuture<'_, Result<ToolOutput, ToolError>> {
        Box::pin(async move { Ok(ToolOutput::from(format!("owner {}", call.name))) })
    }
}

impl InTab for Owned {
    fn run_in(&self, _tab: String, call: ToolCall) -> BoxFuture<'_, Result<ToolOutput, ToolError>> {
        self.run(call)
    }
}

fn call(name: &str) -> ToolCall {
    ToolCall {
        id: ToolCallId::new("1"),
        name: name.to_owned(),
        input: String::from("{}"),
    }
}

#[tokio::test]
async fn alone_every_tool_runs_here() {
    let route = BrowserRoute::new(Arc::new(Echo), Arc::new(Echo));

    assert_eq!(
        route.run(call("run_in_browser")).await.expect("ran"),
        ToolOutput::from("here run_in_browser")
    );
    assert_eq!(
        route.run(call("fetch_url")).await.expect("ran"),
        ToolOutput::from("here fetch_url")
    );
}

#[tokio::test]
async fn a_checks_browser_call_runs_in_the_tab_it_was_given_and_never_a_main_session_tool() {
    let route = BrowserRoute::new(Arc::new(Echo), Arc::new(Echo));

    assert_eq!(
        route
            .in_tab(Tab::Run(String::from("run1")), call("run_in_browser"))
            .await
            .expect("ran"),
        ToolOutput::from("here run_in_browser")
    );
    for owner_only in ["ask_owner_to_fill", "ask_owner_in_browser", "upload_files"] {
        let refused = route
            .in_tab(Tab::Run(String::from("run1")), call(owner_only))
            .await
            .expect_err("refused");
        assert!(
            refused.detail.contains("not a tool a run's tab has"),
            "{refused:?}"
        );
    }
}

#[tokio::test]
async fn a_checks_fill_login_runs_with_the_owners_tools_in_its_tab_and_only_there() {
    let route = BrowserRoute::new(Arc::new(Echo), Arc::new(Owned));

    assert_eq!(
        route
            .in_tab(Tab::Run(String::from("run1")), call("fill_login"))
            .await
            .expect("ran"),
        ToolOutput::from("owner fill_login")
    );
    assert!(route.in_tab(Tab::Main, call("fill_login")).await.is_err());
}

#[tokio::test]
async fn an_answer_from_the_browsers_pc_reaches_the_call_waiting_for_it() {
    let route = BrowserRoute::new(Arc::new(Echo), Arc::new(Echo));
    let (tx, rx) = oneshot::channel();
    route
        .waiting
        .lock()
        .expect("unpoisoned")
        .insert(7, (String::from("b"), tx));
    let from = |key: &str, message: Value| Heard {
        line: 0,
        public_key: key.to_owned(),
        device: key.to_owned(),
        message,
    };
    let heard = |message: Value| from("b", message);

    assert!(route.hear(&from(
        "c",
        json!({ "kind": "tool_result", "id": 7, "result": "forged" })
    )));
    assert!(route.hear(&heard(
        json!({ "kind": "tool_result", "id": 7, "error": "no page" })
    )));
    assert!(!route.hear(&heard(json!({ "kind": "marks" }))));

    assert_eq!(rx.await.expect("answered"), Err(String::from("no page")));
}

mod linked {
    use std::path::PathBuf;

    use dotori_connectors::peer::hub::Hub;
    use dotori_connectors::peer::hub::HubConfig;
    use dotori_connectors::peer::hub::join;
    use dotori_connectors::peer::lease::Keeper;
    use dotori_connectors::peer::now;
    use dotori_link::Code;
    use dotori_link::Identity;
    use dotori_link::hex;
    use dotori_link::wire::Hello;

    use super::*;

    struct Named(&'static str);

    impl Toolbox for Named {
        fn specs(&self) -> Vec<ToolSpec> {
            Vec::new()
        }

        fn run(&self, call: ToolCall) -> BoxFuture<'_, Result<ToolOutput, ToolError>> {
            Box::pin(async move {
                Ok(ToolOutput::from(format!(
                    "{} ran {} with {}",
                    self.0, call.name, call.input
                )))
            })
        }
    }

    impl InTab for Named {
        fn run_in(
            &self,
            tab: String,
            call: ToolCall,
        ) -> BoxFuture<'_, Result<ToolOutput, ToolError>> {
            Box::pin(async move {
                Ok(ToolOutput::from(format!(
                    "{} ran {} in tab {tab} with {}",
                    self.0, call.name, call.input
                )))
            })
        }
    }

    fn config(name: &str, listen: bool) -> HubConfig {
        let folder: PathBuf =
            std::env::temp_dir().join(format!("dotori-route-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&folder);
        std::fs::create_dir_all(&folder).expect("folder");
        HubConfig {
            identity: Identity::generate().expect("key"),
            device: name.to_owned(),
            name: name.to_owned(),
            address: None,
            listen: listen.then(|| "127.0.0.1:0".parse().expect("address")),
            keep: std::sync::Arc::new(dotori_connectors::peer::hub::KeptInMemory::default()),
        }
    }

    async fn start(
        config: HubConfig,
        wanted: &[&str],
        local: &'static str,
    ) -> (Arc<BrowserRoute>, Linked) {
        start_with(config, wanted, Arc::new(Named(local)), None).await
    }

    async fn start_with(
        config: HubConfig,
        wanted: &[&str],
        local: Arc<dyn InTab>,
        running_job: Option<String>,
    ) -> (Arc<BrowserRoute>, Linked) {
        let (hub, mut heard) = Hub::start(config).await.expect("started");
        let own = hub.own().to_owned();
        let keeper = Keeper::start(Arc::clone(&hub), own.clone(), wanted);
        let linked = Linked { hub, keeper, own };
        let route = BrowserRoute::new(Arc::clone(&local), Arc::new(Named("owner")));
        route.link(
            linked.clone(),
            Arc::new(move |key: String| {
                let runs = running_job.as_deref() == Some(key.as_str());
                Box::pin(async move { runs })
            }),
        );
        {
            let linked = linked.clone();
            let route = Arc::clone(&route);
            tokio::spawn(async move {
                while let Some(heard) = heard.recv().await {
                    linked.keeper.hear(&heard);
                    route.hear(&heard);
                }
            });
        }
        (route, linked)
    }

    async fn learns_main(learner: &Linked, main: &Linked) {
        let mut holder = learner.keeper.watch("main").expect("watched");
        let key = main.own.clone();
        time::timeout(
            Duration::from_secs(30),
            holder.wait_for(|holder| holder.as_deref() == Some(key.as_str())),
        )
        .await
        .expect("the PC with the browser learns who runs the main session in time")
        .expect("watched");
    }

    #[tokio::test]
    async fn a_browser_call_runs_on_the_pc_with_the_browser_and_other_tools_run_here() {
        let b_config = config("b", true);
        let a_config = config("a", false);
        let (b_route, b) = start(b_config.clone(), &[BROWSER_JOB], "B").await;
        let secret = b_config.keep.open_invite(now() + 600).expect("invite");
        let code = Code {
            public_key: b_config.identity.public,
            secret,
            addresses: Vec::new(),
        };
        let hello = Hello {
            device: String::from("a"),
            name: String::from("a"),
            address: None,
            window: false,
        };
        let address = b.hub.listening().expect("listening").to_string();
        join(
            &a_config.identity,
            &hello,
            &code,
            std::slice::from_ref(&address),
            a_config.keep.as_ref(),
        )
        .await
        .expect("joined");
        let (a_route, a) = start(a_config, &["main"], "A").await;
        let mut holder = a.keeper.watch(BROWSER_JOB).expect("watched");
        let b_key = b.own.clone();
        time::timeout(
            Duration::from_secs(30),
            holder.wait_for(|holder| holder.as_deref() == Some(b_key.as_str())),
        )
        .await
        .expect("a learns b holds the browser in time")
        .expect("watched");
        learns_main(&b, &a).await;

        let mut browser = call("run_in_browser");
        browser.input = String::from(r#"{"code":"1"}"#);
        assert_eq!(
            a_route.run(browser).await.expect("ran"),
            ToolOutput::from(r#"B ran run_in_browser with {"code":"1"}"#)
        );
        assert_eq!(
            a_route.run(call("fetch_url")).await.expect("ran"),
            ToolOutput::from("A ran fetch_url with {}")
        );
        assert_eq!(
            b_route.run(call("read_page")).await.expect("ran"),
            ToolOutput::from("B ran read_page with {}")
        );

        for owner_tool in MAIN_TOOLS {
            assert_eq!(
                a_route
                    .owner_route()
                    .run(call(owner_tool))
                    .await
                    .expect("the main session's own tools run on the browser's PC"),
                ToolOutput::from(format!("owner ran {owner_tool} with {{}}")),
                "{owner_tool}"
            );
        }

        let mut checked = call("run_in_browser");
        checked.input = String::from(r#"{"code":"1"}"#);
        let ran = a_route
            .in_tab(Tab::Run(String::from("run1")), checked)
            .await
            .expect("a check's call runs in a tab of its own on the browser's PC");
        let tab = ran
            .text
            .strip_prefix("B ran run_in_browser in tab ")
            .and_then(|rest| rest.strip_suffix(r#" with {"code":"1"}"#))
            .expect("ran in a tab on B");
        assert!(tab.ends_with("-run1"), "{tab}");
        assert!(Tab::run(tab).is_some(), "{tab}");
        let logged_in = a_route
            .in_tab(Tab::Run(String::from("run1")), call("fill_login"))
            .await
            .expect("fill_login runs in a check's tab on the browser's PC, with the owner's tools");
        let tab = logged_in
            .text
            .strip_prefix("owner ran fill_login in tab ")
            .and_then(|rest| rest.strip_suffix(" with {}"))
            .expect("ran in a tab on B");
        assert!(tab.ends_with("-run1"), "{tab}");
        for owner_only in ["ask_owner_to_fill", "ask_owner_in_browser", "upload_files"] {
            let refused = a_route
                .in_tab(Tab::Run(String::from("run1")), call(owner_only))
                .await;
            assert!(refused.is_err(), "{owner_only}: {refused:?}");
        }
        let in_the_owners_tab = a_route
            .in_tab(Tab::Main, call("fill_login"))
            .await
            .expect_err("a check never logs in in the owner's tab");
        assert!(
            in_the_owners_tab
                .detail
                .contains("not a tool a run's tab has"),
            "{in_the_owners_tab:?}"
        );
    }

    struct Slow(Arc<std::sync::atomic::AtomicBool>);

    impl Toolbox for Slow {
        fn specs(&self) -> Vec<ToolSpec> {
            Vec::new()
        }

        fn run(&self, _call: ToolCall) -> BoxFuture<'_, Result<ToolOutput, ToolError>> {
            Box::pin(async move {
                time::sleep(Duration::from_secs(3)).await;
                self.0.store(true, std::sync::atomic::Ordering::SeqCst);
                Ok(ToolOutput::from("acted"))
            })
        }
    }

    impl InTab for Slow {
        fn run_in(
            &self,
            _tab: String,
            call: ToolCall,
        ) -> BoxFuture<'_, Result<ToolOutput, ToolError>> {
            self.run(call)
        }
    }

    #[tokio::test]
    async fn a_call_given_up_on_another_pc_never_finishes_its_work() {
        let b_config = config("slow-b", true);
        let a_config = config("slow-a", false);
        let acted = Arc::new(std::sync::atomic::AtomicBool::new(false));
        let (b_route, b) = start_with(
            b_config.clone(),
            &[BROWSER_JOB],
            Arc::new(Slow(Arc::clone(&acted))),
            None,
        )
        .await;
        let secret = b_config.keep.open_invite(now() + 600).expect("invite");
        let code = Code {
            public_key: b_config.identity.public,
            secret,
            addresses: Vec::new(),
        };
        let hello = Hello {
            device: String::from("slow-a"),
            name: String::from("slow-a"),
            address: None,
            window: false,
        };
        let address = b.hub.listening().expect("listening").to_string();
        join(
            &a_config.identity,
            &hello,
            &code,
            std::slice::from_ref(&address),
            a_config.keep.as_ref(),
        )
        .await
        .expect("joined");
        let (a_route, a) = start(a_config, &["main"], "A").await;
        let mut holder = a.keeper.watch(BROWSER_JOB).expect("watched");
        let b_key = b.own.clone();
        time::timeout(
            Duration::from_secs(30),
            holder.wait_for(|holder| holder.as_deref() == Some(b_key.as_str())),
        )
        .await
        .expect("a learns b holds the browser in time")
        .expect("watched");
        learns_main(&b, &a).await;

        let gave_up =
            time::timeout(Duration::from_secs(1), a_route.run(call("run_in_browser"))).await;
        assert!(
            gave_up.is_err(),
            "the call is still running when a gives up"
        );
        time::sleep(Duration::from_secs(4)).await;

        assert!(
            !acted.load(std::sync::atomic::Ordering::SeqCst),
            "b stopped the call"
        );
        assert!(b_route.running.lock().expect("unpoisoned").is_empty());
    }

    async fn browser_on_b(name: &str, b_runs_a_job: bool) -> (Arc<BrowserRoute>, Linked) {
        let b_config = config(&format!("{name}-b"), true);
        let a_config = config(&format!("{name}-a"), false);
        let a_key = hex(&a_config.identity.public);
        let (_, b) = start_with(
            b_config.clone(),
            &[BROWSER_JOB],
            Arc::new(Named("B")),
            b_runs_a_job.then_some(a_key),
        )
        .await;
        let secret = b_config.keep.open_invite(now() + 600).expect("invite");
        let code = Code {
            public_key: b_config.identity.public,
            secret,
            addresses: Vec::new(),
        };
        let hello = Hello {
            device: format!("{name}-a"),
            name: format!("{name}-a"),
            address: None,
            window: false,
        };
        let address = b.hub.listening().expect("listening").to_string();
        join(
            &a_config.identity,
            &hello,
            &code,
            std::slice::from_ref(&address),
            a_config.keep.as_ref(),
        )
        .await
        .expect("joined");
        let (a_route, a) = start(a_config, &[], "A").await;
        let mut holder = a.keeper.watch(BROWSER_JOB).expect("watched");
        let b_key = b.own.clone();
        time::timeout(
            Duration::from_secs(30),
            holder.wait_for(|holder| holder.as_deref() == Some(b_key.as_str())),
        )
        .await
        .expect("a learns b holds the browser in time")
        .expect("watched");
        (a_route, a)
    }

    fn browse(name: &str, run: &str) -> Browse {
        Browse {
            name: name.to_owned(),
            arguments: json!({ "code": "1" }),
            tab: Tab::Run(run.to_owned()),
        }
    }

    #[tokio::test]
    async fn a_sub_sessions_browser_call_runs_on_the_browsers_pc_while_its_pc_runs_a_job() {
        let (a_route, _a) = browser_on_b("relay", true).await;

        let ran = a_route
            .for_sub_session(browse("run_in_browser", "first"))
            .await
            .expect("ran");
        let other = a_route
            .for_sub_session(browse("run_in_browser", "second"))
            .await
            .expect("ran");
        let owner_only = a_route.for_sub_session(browse("fill", "first")).await;
        let logging_in = a_route.for_sub_session(browse("fill_login", "first")).await;
        let Where::Elsewhere(linked, pc) = a_route.browser_pc("fill_login") else {
            panic!("the browser is on another PC");
        };
        let sent = a_route
            .elsewhere(
                linked,
                &pc,
                call("fill_login"),
                Caller::SubSession(Tab::Run(String::from("first"))),
            )
            .await
            .expect_err("the browser's PC refuses a sub-session's fill_login");

        let tab = |said: &str| {
            said.strip_prefix("B ran run_in_browser in tab ")
                .and_then(|rest| rest.strip_suffix(r#" with {"code":"1"}"#))
                .map(str::to_owned)
                .expect("ran in a tab on B")
        };
        assert!(tab(&ran).ends_with("-first"), "{ran}");
        assert!(tab(&other).ends_with("-second"), "{other}");
        assert_eq!(
            tab(&ran).strip_suffix("-first"),
            tab(&other).strip_suffix("-second"),
            "both runs are named by A"
        );
        assert!(Tab::run(&tab(&ran)).is_some(), "{ran}");
        assert!(owner_only.is_err(), "{owner_only:?}");
        assert!(logging_in.is_err(), "{logging_in:?}");
        assert!(sent.detail.contains("main session's alone"), "{sent:?}");
    }

    #[tokio::test]
    async fn a_checks_browser_call_from_a_pc_that_does_not_run_the_main_session_is_refused() {
        let (a_route, _a) = browser_on_b("check-not-main", true).await;

        let refused = a_route
            .in_tab(Tab::Run(String::from("run1")), call("run_in_browser"))
            .await
            .expect_err("refused");

        assert!(
            refused.detail.contains("runs the main session"),
            "{refused:?}"
        );
    }

    #[tokio::test]
    async fn a_sub_sessions_browser_call_from_a_pc_running_no_job_is_refused() {
        let (a_route, _a) = browser_on_b("no-job", false).await;

        let refused = a_route
            .for_sub_session(browse("run_in_browser", "first"))
            .await
            .expect_err("refused");

        assert!(refused.contains("delegated job"), "{refused}");
    }
}

#[tokio::test]
async fn a_call_the_caller_gave_up_on_is_stopped_and_only_by_that_caller() {
    let route = BrowserRoute::new(Arc::new(Echo), Arc::new(Echo));
    let task = tokio::spawn(time::sleep(Duration::from_secs(60)));
    route
        .running
        .lock()
        .expect("unpoisoned")
        .insert((String::from("a"), 3), task.abort_handle());
    let from = |key: &str| Heard {
        line: 0,
        public_key: key.to_owned(),
        device: key.to_owned(),
        message: json!({ "kind": "tool_cancel", "id": 3 }),
    };

    assert!(route.hear(&from("c")));
    assert!(!task.is_finished());
    assert!(route.hear(&from("a")));

    assert!(task.await.expect_err("stopped").is_cancelled());
}

#[test]
fn each_job_is_kept_apart() {
    let home = crate::home::Home {
        root: std::env::temp_dir().join(format!("dotori-jobs-{}", std::process::id())),
    };
    let _ = std::fs::remove_dir_all(&home.root);
    let store = PcStore::new(&home);
    write_job(&store, "linked", false);
    write_job(&store, "browser", true);
    assert_eq!(store.job("browser").expect("read"), Some(true));
    assert_eq!(store.job("linked").expect("read"), Some(false));
    let _ = std::fs::remove_dir_all(&home.root);
}

#[tokio::test]
async fn busy_is_true_only_while_a_browser_tool_runs() {
    struct Held(Arc<tokio::sync::Notify>, Arc<tokio::sync::Notify>);
    impl Toolbox for Held {
        fn specs(&self) -> Vec<ToolSpec> {
            Vec::new()
        }

        fn run(&self, call: ToolCall) -> BoxFuture<'_, Result<ToolOutput, ToolError>> {
            let started = Arc::clone(&self.0);
            let release = Arc::clone(&self.1);
            Box::pin(async move {
                started.notify_one();
                release.notified().await;
                Ok(ToolOutput::from(call.name))
            })
        }
    }
    impl InTab for Held {
        fn run_in(
            &self,
            _tab: String,
            call: ToolCall,
        ) -> BoxFuture<'_, Result<ToolOutput, ToolError>> {
            self.run(call)
        }
    }

    let started = Arc::new(tokio::sync::Notify::new());
    let release = Arc::new(tokio::sync::Notify::new());
    let route = BrowserRoute::new(
        Arc::new(Held(Arc::clone(&started), Arc::clone(&release))),
        Arc::new(Echo),
    );
    assert!(!route.busy());

    let non_browser = {
        let route = Arc::clone(&route);
        tokio::spawn(async move { route.run(call("fetch_url")).await })
    };
    started.notified().await;
    assert!(!route.busy(), "non-browser tools never mark browser busy");
    release.notify_one();
    non_browser.await.expect("joined").expect("ran");

    let browser = {
        let route = Arc::clone(&route);
        tokio::spawn(async move { route.run(call("run_in_browser")).await })
    };
    started.notified().await;
    assert!(route.busy(), "an in-flight browser call marks browser busy");
    release.notify_one();
    browser.await.expect("joined").expect("ran");
    assert!(!route.busy(), "browser is idle again once the call ends");
}
