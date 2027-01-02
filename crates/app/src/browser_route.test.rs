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
    let route = BrowserRoute::new(Arc::new(Echo), Arc::new(Owned));

    assert_eq!(
        route.run(call("run_in_browser")).await.expect("ran"),
        ToolOutput::from("owner run_in_browser")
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
    locked(&route.waiting).insert(7, (String::from("b"), tx));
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

    assert_eq!(
        rx.await.expect("answered"),
        Answered {
            ran: Err(String::from("no page")),
            shut: false,
        }
    );
}

mod linked {

    use dotori_connectors::peer::hub::Hub;
    use dotori_connectors::peer::hub::HubConfig;
    use dotori_connectors::peer::hub::join;
    use dotori_connectors::peer::lease::Keeper;
    use dotori_connectors::peer::now;
    use dotori_link::Code;
    use dotori_link::Identity;
    use dotori_link::hex;
    use dotori_link::wire::Hello;
    use dotori_mcp::trail::Seen;
    use dotori_mcp::trail::Trail;
    use tokio::sync::watch;

    use crate::main_session::OLD_BROWSER_JOB;
    use crate::pc_store::PcStore;
    use crate::pc_store::Visited;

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
        HubConfig {
            identity: Identity::generate().expect("key"),
            device: name.to_owned(),
            name: name.to_owned(),
            address: None,
            listen: listen.then(|| "127.0.0.1:0".parse().expect("address")),
            keep: std::sync::Arc::new(dotori_connectors::peer::hub::KeptInMemory::default()),
        }
    }

    fn store() -> PcStore {
        PcStore::new(&crate::home::Home {
            root: dotori_testing::place("route-store"),
        })
    }

    async fn start(
        config: HubConfig,
        wanted: &[&str],
        named: &'static str,
    ) -> (Arc<BrowserRoute>, Linked) {
        start_with(config, wanted, Arc::new(Named(named)), None).await
    }

    async fn start_with(
        config: HubConfig,
        wanted: &[&str],
        browser: Arc<dyn InTab>,
        running_job: Option<String>,
    ) -> (Arc<BrowserRoute>, Linked) {
        let (hub, mut heard) = Hub::start(config).await.expect("started");
        let own = hub.own().to_owned();
        let keeper = Keeper::start(Arc::clone(&hub), own.clone(), wanted);
        let linked = Linked { hub, keeper, own };
        let route = BrowserRoute::new(Arc::new(Named("local")), browser);
        route.link(
            BrowserLinks {
                linked: linked.clone(),
                store: store(),
                shown: watch::Sender::new(None).subscribe(),
                has_account: Arc::new(|site, unasked| {
                    site == "kept.example" || (site == "asks.example" && !unasked)
                }),
            },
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

    struct Pair {
        a_route: Arc<BrowserRoute>,
        a: Linked,
        b_route: Arc<BrowserRoute>,
        b: Linked,
    }

    async fn pair(name: &str, a_wants: &[&str], b_browser: Arc<dyn InTab>, a_job: bool) -> Pair {
        let b_config = config(&format!("{name}-b"), true);
        let a_config = config(&format!("{name}-a"), false);
        let a_key = hex(&a_config.identity.public);
        let (b_route, b) =
            start_with(b_config.clone(), &[], b_browser, a_job.then_some(a_key)).await;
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
            generation: None,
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
        let (a_route, a) = start(a_config, a_wants, "A").await;
        time::timeout(Duration::from_secs(30), async {
            while a.hub.linked().is_empty() || b.hub.linked().is_empty() {
                time::sleep(Duration::from_millis(20)).await;
            }
        })
        .await
        .expect("linked in time");
        if a_wants.contains(&"main") {
            for learner in [&a, &b] {
                let mut holder = learner.keeper.watch("main").expect("watched");
                time::timeout(
                    Duration::from_secs(30),
                    holder.wait_for(|holder| holder.as_deref() == Some(a.own.as_str())),
                )
                .await
                .expect("both learn who runs the main session in time")
                .expect("watched");
            }
        }
        Pair {
            a_route,
            a,
            b_route,
            b,
        }
    }

    fn with(name: &str, input: &Value) -> ToolCall {
        ToolCall {
            input: input.to_string(),
            ..call(name)
        }
    }

    fn ran_on(ran: &Result<ToolOutput, ToolError>) -> &str {
        ran.as_ref()
            .expect("ran")
            .text
            .split_once(' ')
            .expect("a name")
            .0
    }

    #[tokio::test]
    async fn a_call_goes_to_the_browser_it_belongs_in_and_its_tab_stays_there() {
        let Pair {
            a_route,
            b_route,
            b,
            ..
        } = pair("belongs", &["main"], Arc::new(Named("B")), false).await;
        let b_name = "belongs-b";

        let first = a_route.run(with("read_page", &json!({}))).await;
        assert_eq!(ran_on(&first), "A", "the main session's PC to start with");
        let named = a_route
            .run(with(
                "read_page",
                &json!({ "url": "https://work.example/", "pc": b_name }),
            ))
            .await;
        assert_eq!(ran_on(&named), "B");
        assert!(
            named
                .expect("ran")
                .next
                .is_some_and(|next| next.contains(b_name)),
            "the model learns which PC the tab moved to"
        );
        let stayed = a_route
            .run(with("run_in_browser", &json!({ "code": "1" })))
            .await;
        assert_eq!(ran_on(&stayed), "B");
        assert_eq!(stayed.expect("ran").next, None);
        for tool in MAIN_TOOLS {
            let ran = a_route.owner_route().run(call(tool)).await;
            assert_eq!(ran_on(&ran), "B", "{tool} acts on the page of its tab");
        }

        a_route
            .links
            .get()
            .expect("linked")
            .store
            .keep_sites_of(
                &b.own,
                &[Visited {
                    site: String::from("shop.example"),
                    host: String::from("www.shop.example"),
                    opened_ms: 5,
                    logged_in_ms: Some(5),
                    shut_ms: None,
                }],
            )
            .expect("kept");
        let checked = a_route
            .in_tab(
                Tab::Run(String::from("run1")),
                with(
                    "run_in_browser",
                    &json!({ "code": "await page.goto('https://www.shop.example/cart')" }),
                ),
            )
            .await;
        assert_eq!(ran_on(&checked), "B", "the browser logged in to the site");
        let text = checked.expect("ran").text;
        let tab = text
            .strip_prefix("B ran run_in_browser in tab ")
            .and_then(|rest| rest.split_once(' '))
            .expect("ran in a tab on B")
            .0;
        assert!(tab.ends_with("-run1"), "{tab}");
        assert!(Tab::run(tab).is_some(), "{tab}");
        let logged_in = a_route
            .in_tab(Tab::Run(String::from("run1")), call("fill_login"))
            .await;
        assert_eq!(ran_on(&logged_in), "B");

        assert_eq!(ran_on(&a_route.run(call("fetch_url")).await), "local");
        assert_eq!(ran_on(&b_route.run(call("fetch_url")).await), "local");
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

    #[tokio::test]
    async fn a_pc_that_goes_off_ends_the_call_waiting_on_its_browser() {
        let Pair { a_route, b, .. } = pair(
            "goes-off",
            &["main"],
            Arc::new(Slow {
                acted: Arc::default(),
                takes: Duration::from_secs(120),
            }),
            false,
        )
        .await;
        let waiting = tokio::spawn(async move {
            a_route
                .run(with("read_page", &json!({ "pc": "goes-off-b" })))
                .await
        });
        time::sleep(Duration::from_millis(500)).await;
        b.hub.stop_listening();
        b.hub.hang_up_all();

        let ended = time::timeout(Duration::from_secs(60), waiting)
            .await
            .expect("ended long before the call's own wait")
            .expect("joined")
            .expect_err("no answer");

        assert!(ended.detail.contains("goes-off-b went off"), "{ended:?}");
    }

    struct Slow {
        acted: Arc<std::sync::atomic::AtomicBool>,
        takes: Duration,
    }

    impl Toolbox for Slow {
        fn specs(&self) -> Vec<ToolSpec> {
            Vec::new()
        }

        fn run(&self, _call: ToolCall) -> BoxFuture<'_, Result<ToolOutput, ToolError>> {
            Box::pin(async move {
                time::sleep(self.takes).await;
                self.acted.store(true, Ordering::SeqCst);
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
        let acted = Arc::new(std::sync::atomic::AtomicBool::new(false));
        let Pair {
            a_route, b_route, ..
        } = pair(
            "slow",
            &["main"],
            Arc::new(Slow {
                acted: Arc::clone(&acted),
                takes: Duration::from_secs(3),
            }),
            false,
        )
        .await;

        let gave_up = time::timeout(
            Duration::from_secs(1),
            a_route.run(with(
                "run_in_browser",
                &json!({ "code": "1", "pc": "slow-b" }),
            )),
        )
        .await;
        assert!(
            gave_up.is_err(),
            "the call is still running when a gives up"
        );
        time::sleep(Duration::from_secs(4)).await;

        assert!(!acted.load(Ordering::SeqCst), "b stopped the call");
        assert!(locked(&b_route.running).is_empty());
    }

    fn browse(name: &str, run: &str, pc: &str) -> Browse {
        Browse {
            name: name.to_owned(),
            arguments: json!({ "code": "1", "pc": pc }),
            tab: Tab::Run(run.to_owned()),
        }
    }

    #[tokio::test]
    async fn a_sub_sessions_browser_call_runs_on_another_pc_while_its_pc_runs_a_job() {
        let Pair { a_route, b, .. } = pair("relay", &[], Arc::new(Named("B")), true).await;
        let linked = &a_route.links.get().expect("linked").linked;

        let here = a_route
            .for_sub_session(browse("run_in_browser", "third", "relay-a"))
            .await
            .expect("ran");
        let ran = a_route
            .for_sub_session(browse("run_in_browser", "first", "relay-b"))
            .await
            .expect("ran");
        let other = a_route
            .for_sub_session(browse("run_in_browser", "second", "relay-b"))
            .await
            .expect("ran");
        let owner_only = a_route
            .for_sub_session(browse("fill", "first", "relay-b"))
            .await;
        let logging_in = a_route
            .for_sub_session(browse("fill_login", "first", "relay-b"))
            .await;
        let (sent, _) = a_route
            .elsewhere(
                linked,
                &b.own,
                call("ask_owner_to_fill"),
                Caller::SubSession(Tab::Run(String::from("first"))),
            )
            .await;
        let sent = sent.expect_err("the browser's PC refuses a tool that asks the owner");

        let tab = |said: &str| {
            said.strip_prefix("B ran run_in_browser in tab ")
                .and_then(|rest| rest.split_once(' '))
                .map(|(tab, _)| tab.to_owned())
                .expect("ran in a tab on B")
        };
        assert!(
            here.starts_with("A ran run_in_browser in tab third "),
            "{here}"
        );
        assert!(tab(&ran).ends_with("-first"), "{ran}");
        assert!(tab(&other).ends_with("-second"), "{other}");
        assert_eq!(
            tab(&ran).strip_suffix("-first"),
            tab(&other).strip_suffix("-second"),
            "both runs are named by A"
        );
        assert!(Tab::run(&tab(&ran)).is_some(), "{ran}");
        assert!(owner_only.is_err(), "{owner_only:?}");
        assert!(
            logging_in
                .as_ref()
                .is_ok_and(|ran| ran.starts_with("B ran fill_login in tab ")),
            "{logging_in:?}"
        );
        assert!(sent.detail.contains("main session's alone"), "{sent:?}");
    }

    #[tokio::test]
    async fn a_checks_browser_call_from_a_pc_that_does_not_run_the_main_session_is_refused() {
        let Pair { a_route, .. } = pair("check-not-main", &[], Arc::new(Named("B")), true).await;

        let refused = a_route
            .in_tab(
                Tab::Run(String::from("run1")),
                with("run_in_browser", &json!({ "pc": "check-not-main-b" })),
            )
            .await
            .expect_err("refused");

        assert!(
            refused.detail.contains("runs the main session"),
            "{refused:?}"
        );
    }

    #[tokio::test]
    async fn a_sub_sessions_browser_call_from_a_pc_running_no_job_is_refused() {
        let Pair { a_route, .. } = pair("no-job", &[], Arc::new(Named("B")), false).await;

        let refused = a_route
            .for_sub_session(browse("run_in_browser", "first", "no-job-b"))
            .await
            .expect_err("refused");

        assert!(refused.contains("delegated job"), "{refused}");
    }

    #[tokio::test]
    async fn while_an_older_pc_has_the_shared_browser_unknown_sites_go_on_opening_there() {
        let Pair { a_route, b, .. } = pair("older", &["main"], Arc::new(Named("B")), false).await;
        b.keeper.want(OLD_BROWSER_JOB, true);
        let mut holder = b.keeper.watch(OLD_BROWSER_JOB).expect("watched");
        let mut heard = a_route
            .links
            .get()
            .expect("linked")
            .linked
            .keeper
            .watch(OLD_BROWSER_JOB)
            .expect("watched");
        time::timeout(Duration::from_secs(30), async {
            let _ = holder.wait_for(Option::is_some).await;
            let _ = heard.wait_for(Option::is_some).await;
        })
        .await
        .expect("held in time");

        let ran = a_route
            .run(with("read_page", &json!({ "url": "https://new.example/" })))
            .await;

        assert_eq!(ran_on(&ran), "B");
    }

    fn visited(site: &str, opened_ms: i64, logged_in_ms: Option<i64>) -> Visited {
        Visited {
            site: site.to_owned(),
            host: site.to_owned(),
            opened_ms,
            logged_in_ms,
            shut_ms: None,
        }
    }

    #[tokio::test]
    async fn a_site_opens_where_it_is_logged_in_and_else_where_it_was_last_open() {
        let Pair {
            a_route: _a_route,
            a,
            b,
            ..
        } = pair("sites", &["main"], Arc::new(Named("B")), false).await;
        let sites = store();
        let from_b = [
            visited("both.example", 1, Some(1)),
            visited("opened.example", 9, None),
            visited("kept.example", 1, None),
        ];
        sites.keep_sites_of(&b.own, &from_b).expect("kept");
        let from_a = [
            visited("both.example", 9, None),
            visited("opened.example", 1, None),
        ];
        sites.keep_sites_of(&a.own, &from_a).expect("kept");
        let gone = [visited("gone.example", 1, Some(1))];
        sites.keep_sites_of("taken-away", &gone).expect("kept");
        let links = BrowserLinks {
            linked: a.clone(),
            store: sites.clone(),
            shown: watch::Sender::new(Some(b.own.clone())).subscribe(),
            has_account: Arc::new(|site, unasked| {
                site == "kept.example" || (site == "asks.example" && !unasked)
            }),
        };
        let picks = Picks::default();
        let run = |name: &str| Tab::Run(name.to_owned());
        let pick = |tab: &Tab, input: Value| {
            picks
                .pick(&links, tab, &input.to_string())
                .map(|picked| picked.pc)
        };
        let open = |site: &str| json!({ "url": format!("https://{site}/") });

        assert_eq!(pick(&run("1"), open("both.example")), Ok(b.own.clone()));
        assert_eq!(pick(&run("1"), open("opened.example")), Ok(b.own.clone()));
        assert_eq!(
            pick(&run("1"), open("gone.example")),
            Ok(a.own.clone()),
            "a PC the owner took away counts for nothing"
        );
        assert_eq!(pick(&run("1"), open("new.example")), Ok(a.own.clone()));
        assert_eq!(pick(&run("2"), json!({})), Ok(a.own.clone()));
        assert_eq!(
            pick(&Tab::Main, json!({})),
            Ok(b.own.clone()),
            "the page the owner sees"
        );

        let named = json!({ "url": "https://both.example/", "pc": "Sites-A" });
        assert_eq!(pick(&run("3"), named), Ok(a.own.clone()));
        assert_eq!(
            pick(&run("3"), open("www.both.example")),
            Ok(a.own.clone()),
            "the PC the owner named keeps the site"
        );
        let named = json!({ "url": "https://new.example/", "pc": "sites-b" });
        assert_eq!(pick(&run("4"), named), Ok(b.own.clone()));
        assert_eq!(
            pick(&run("4"), open("unknown.example")),
            Ok(b.own.clone()),
            "and a site no PC knows"
        );
        assert!(pick(&run("4"), json!({ "pc": "nobody" })).is_err());

        let server = |port: u16| json!({ "url": format!("http://localhost:{port}/") });
        sites
            .keep_sites_of(&b.own, &[visited("localhost", 9, Some(9))])
            .expect("kept");
        assert_eq!(
            pick(&run("6"), server(3000)),
            Ok(a.own.clone()),
            "a run means the PC it is on"
        );
        let unsaid = pick(&Tab::Main, server(3000)).expect_err("which PC is not said");
        assert!(
            unsaid.contains("sites-a") && unsaid.contains("sites-b"),
            "{unsaid}"
        );
        let said = json!({ "url": "http://127.0.0.1:3000/", "pc": "sites-b" });
        assert_eq!(pick(&Tab::Main, said), Ok(b.own.clone()));
        assert_eq!(
            pick(&Tab::Main, server(3000)),
            Ok(b.own.clone()),
            "the PC named for it stays"
        );

        sites
            .keep_sites_of(
                &b.own,
                &[
                    visited("kept.example", 2, Some(2)),
                    visited("asks.example", 2, Some(2)),
                ],
            )
            .expect("kept");
        b.hub.stop_listening();
        b.hub.hang_up_all();
        time::timeout(Duration::from_secs(30), async {
            while !a.hub.linked().is_empty() {
                time::sleep(Duration::from_millis(20)).await;
            }
        })
        .await
        .expect("off in time");

        let off = pick(&run("5"), open("both.example")).expect_err("logged in on a PC that is off");
        assert!(off.contains("sites-b"), "{off}");
        assert_eq!(
            pick(&run("5"), open("kept.example")),
            Ok(a.own.clone()),
            "the vault can log in on another PC"
        );
        let asks = pick(&run("5"), open("asks.example")).expect_err("nobody to ask in a run");
        assert!(asks.contains("sites-b"), "{asks}");
        assert_eq!(
            pick(&Tab::Main, open("asks.example")),
            Ok(a.own.clone()),
            "the main session can ask the owner for the account"
        );
        assert_eq!(pick(&run("5"), open("opened.example")), Ok(a.own.clone()));
        let page = pick(&run("4"), json!({})).expect_err("its page is on a PC that is off");
        assert!(page.contains("sites-b"), "{page}");
        assert_eq!(pick(&run("4"), open("new.example")), Ok(a.own.clone()));
    }

    #[derive(Default)]
    struct AsksLogin(OnceLock<PcStore>);

    impl Toolbox for AsksLogin {
        fn specs(&self) -> Vec<ToolSpec> {
            Vec::new()
        }

        fn run(&self, call: ToolCall) -> BoxFuture<'_, Result<ToolOutput, ToolError>> {
            Box::pin(async move {
                let input: Value = serde_json::from_str(&call.input).expect("an object");
                if let Some(url) = input["url"].as_str() {
                    self.0
                        .get()
                        .expect("a store")
                        .saw(url, now_ms(), Seen::Shut)
                        .expect("kept");
                }
                Ok(ToolOutput::from("B shows a login"))
            })
        }
    }

    impl InTab for AsksLogin {
        fn run_in(
            &self,
            _tab: String,
            call: ToolCall,
        ) -> BoxFuture<'_, Result<ToolOutput, ToolError>> {
            self.run(call)
        }
    }

    #[tokio::test]
    async fn a_sub_session_asked_for_a_login_on_the_pc_it_named_goes_on_where_the_owner_is_logged_in()
     {
        let asks = Arc::new(AsksLogin::default());
        let Pair {
            a_route, b_route, ..
        } = pair("walled", &[], Arc::clone(&asks) as Arc<dyn InTab>, true).await;
        let store_of = |route: &BrowserRoute| route.links.get().expect("linked").store.clone();
        asks.0.set(store_of(&b_route)).expect("set once");
        let here = store_of(&a_route);
        for site in ["https://ci.work.example", "https://ci.kept.example"] {
            here.saw(site, 5, Seen::LoggedIn).expect("kept");
        }
        let open = |url: &str, pc: Option<&str>| {
            let mut arguments = json!({ "url": url });
            if let Some(pc) = pc {
                arguments["pc"] = json!(pc);
            }
            a_route.for_sub_session(Browse {
                name: String::from("read_page"),
                arguments,
                tab: Tab::Run(String::from("run")),
            })
        };

        let walled = open("https://ci.work.example/job/1", Some("walled-b"))
            .await
            .expect("ran");
        assert!(walled.contains("B shows a login"), "{walled}");
        assert!(
            walled.contains("the browser on walled-a is logged in to it"),
            "{walled}"
        );
        assert!(!walled.contains("fill_login"), "{walled}");
        let again = open("https://ci.work.example/job/1", None)
            .await
            .expect("ran");
        assert!(again.starts_with("A ran read_page"), "{again}");

        let kept = open("https://ci.kept.example/", Some("walled-b"))
            .await
            .expect("ran");
        assert!(kept.contains("walled-a is logged in"), "{kept}");
        assert!(
            kept.contains("log in on walled-b with fill_login"),
            "{kept}"
        );
        let nobody = open("https://new.example/", Some("walled-b"))
            .await
            .expect("ran");
        assert!(!nobody.contains("asks for a login in"), "{nobody}");
        let vault_alone = open("https://other.kept.example/", Some("walled-b"))
            .await
            .expect("ran");
        assert!(vault_alone.contains("with fill_login"), "{vault_alone}");
    }

    #[tokio::test]
    async fn a_pc_a_site_asked_for_a_login_gives_way_until_the_site_opens_there_again() {
        let Pair {
            a_route: _a_route,
            a,
            b,
            ..
        } = pair("shut", &["main"], Arc::new(Named("B")), false).await;
        let sites = store();
        let links = BrowserLinks {
            linked: a.clone(),
            store: sites.clone(),
            shown: watch::Sender::new(None).subscribe(),
            has_account: Arc::new(|_, _| false),
        };
        let on_b = |host: &str, at: i64, seen: Seen| {
            let seen = Visited {
                site: String::from("work.example"),
                host: host.to_owned(),
                opened_ms: if seen == Seen::Open { at } else { 0 },
                logged_in_ms: (seen == Seen::LoggedIn).then_some(at),
                shut_ms: (seen == Seen::Shut).then_some(at),
            };
            sites.keep_sites_of(&b.own, &[seen]).expect("kept");
        };
        let on_a = |host: &str, at: i64, seen: Seen| {
            sites
                .saw(&format!("http://{host}:8080/"), at, seen)
                .expect("kept");
        };
        let picks = Picks::default();
        let pick = |host: &str| {
            let input = json!({ "url": format!("http://{host}:8080/job") });
            picks
                .pick(&links, &Tab::Run(String::from("1")), &input.to_string())
                .map(|picked| picked.pc)
        };

        on_a("ci.work.example", 1, Seen::Open);
        on_b("ci.work.example", 2, Seen::Shut);
        assert_eq!(
            pick("ci.work.example"),
            Ok(a.own.clone()),
            "a login page is no sign that the site opens there"
        );
        on_b("git.work.example", 3, Seen::LoggedIn);
        assert_eq!(pick("git.work.example"), Ok(b.own.clone()));
        assert_eq!(
            pick("ci.work.example"),
            Ok(b.own.clone()),
            "a login on the site since may hold for this host too"
        );
        on_b("ci.work.example", 4, Seen::Shut);
        assert_eq!(pick("ci.work.example"), Ok(a.own.clone()), "but it did not");
        assert_eq!(pick("git.work.example"), Ok(b.own.clone()));
        on_a("ci.work.example", 5, Seen::LoggedIn);
        on_b("ci.work.example", 6, Seen::Open);
        assert_eq!(
            pick("ci.work.example"),
            Ok(a.own.clone()),
            "a login on the host itself goes before a later one elsewhere on the site"
        );
        on_a("ci.work.example", 7, Seen::Shut);
        assert_eq!(pick("ci.work.example"), Ok(b.own.clone()), "it ran out");
        on_b("ci.work.example", 8, Seen::Shut);
        assert_eq!(
            pick("ci.work.example"),
            Ok(a.own.clone()),
            "shut on both, where the owner last logged in to it"
        );
    }
}

#[tokio::test]
async fn a_call_the_caller_gave_up_on_is_stopped_and_only_by_that_caller() {
    let route = BrowserRoute::new(Arc::new(Echo), Arc::new(Echo));
    let task = tokio::spawn(time::sleep(Duration::from_secs(60)));
    locked(&route.running).insert((String::from("a"), 3), task.abort_handle());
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
