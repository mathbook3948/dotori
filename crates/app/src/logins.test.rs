use std::sync::atomic::AtomicUsize;
use std::sync::atomic::Ordering;

use dotori_connectors::peer::hub::Hub;
use dotori_connectors::peer::hub::HubConfig;
use dotori_connectors::peer::hub::KeptInMemory;
use dotori_connectors::peer::hub::join;
use dotori_connectors::peer::lease::Keeper;
use dotori_connectors::peer::lease::Pace;
use dotori_connectors::peer::now;
use dotori_link::Code;
use dotori_link::Identity;
use dotori_link::wire::Hello;
use dotori_secret::Secret;

use super::*;

static NEXT: AtomicUsize = AtomicUsize::new(0);

const FAST: Pace = Pace {
    renew: Duration::from_millis(250),
    ttl: Duration::from_millis(2_500),
};

struct Pc {
    linked: Linked,
    fleet: Arc<Fleet>,
    store: PcStore,
    sent: i64,
    _root: std::path::PathBuf,
}

impl Drop for Pc {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self._root);
    }
}

fn hub_config(name: &str, listen: bool) -> HubConfig {
    HubConfig {
        identity: Identity::generate().expect("key"),
        device: name.to_owned(),
        name: name.to_owned(),
        address: None,
        listen: listen.then(|| "127.0.0.1:0".parse().expect("address")),
        keep: Arc::new(KeptInMemory::default()),
    }
}

async fn start_pc(name: &str, config: HubConfig, bound: usize) -> Pc {
    let n = NEXT.fetch_add(1, Ordering::SeqCst);
    let root =
        std::env::temp_dir().join(format!("dotori-logins-{name}-{}-{n}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    std::fs::create_dir_all(&root).expect("home");
    let store = PcStore::new(&Home { root: root.clone() });
    let (hub, mut heard) = Hub::start(config).await.expect("started");
    let own = hub.own().to_owned();
    let keeper = Keeper::start_paced(Arc::clone(&hub), own.clone(), &[BROWSER_JOB], FAST);
    let linked = Linked { hub, keeper, own };
    let fleet = Arc::new(Fleet::default());
    fleet.set_bound_logins(bound);
    fleet.link(linked.clone());
    {
        let linked = linked.clone();
        let fleet = Arc::clone(&fleet);
        let store = store.clone();
        tokio::spawn(async move {
            while let Some(heard) = heard.recv().await {
                linked.keeper.hear(&heard);
                if fleet.hear(&heard) {
                    continue;
                }
                hear(&linked, &store, &heard);
            }
        });
    }
    Pc {
        linked,
        fleet,
        store,
        sent: 0,
        _root: root,
    }
}

async fn pair(inviter: &HubConfig, inviter_hub: &Hub, joiner: &HubConfig, name: &str) {
    let secret = inviter.keep.open_invite(now() + 600).expect("invite");
    let code = Code {
        public_key: inviter.identity.public,
        secret,
        addresses: Vec::new(),
    };
    let hello = Hello {
        device: name.to_owned(),
        name: name.to_owned(),
        address: None,
        window: false,
    };
    let address = inviter_hub.listening().expect("listening").to_string();
    join(
        &joiner.identity,
        &hello,
        &code,
        std::slice::from_ref(&address),
        joiner.keep.as_ref(),
    )
    .await
    .expect("joined");
}

async fn wait_for_holder(pc: &Pc, expected: &str) {
    let mut watch = pc.linked.keeper.watch(BROWSER_JOB).expect("watched");
    let expected = expected.to_owned();
    time::timeout(
        Duration::from_secs(10),
        watch.wait_for(|holder| holder.as_deref() == Some(expected.as_str())),
    )
    .await
    .expect("browser holder settled in time")
    .expect("watched");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_pc_without_bound_logins_yields_the_browser_when_idle_and_flushes_its_cookies() {
    let b_cfg = hub_config("b", true);
    let mut b = start_pc("b", b_cfg.clone(), 0).await;
    wait_for_holder(&b, &b.linked.own).await;

    let c_cfg = hub_config("c", false);
    pair(&b_cfg, &b.linked.hub, &c_cfg, "c").await;
    let mut c = start_pc("c", c_cfg, 0).await;
    wait_for_holder(&c, &b.linked.own).await;

    let from_b = LoginCopy {
        at: 500,
        cookies: Secret::new(vec![
            json!({ "name": "sid", "value": "from-b", "domain": ".plain.test" }),
        ]),
        stayed: Vec::new(),
    };
    b.store.keep_ours(&from_b).expect("b kept ours");

    let a_cfg = hub_config("a", false);
    pair(&b_cfg, &b.linked.hub, &a_cfg, "a").await;
    let mut a = start_pc("a", a_cfg, 1).await;

    time::timeout(Duration::from_secs(10), async {
        while !b.fleet.another_holds_more_bound_logins()
            || !c.fleet.another_holds_more_bound_logins()
        {
            time::sleep(Duration::from_millis(20)).await;
        }
    })
    .await
    .expect("b and c hear that a holds a bound login");

    step_browser_holder(&b.linked, &b.fleet, &b.store, &mut b.sent, true);
    assert!(
        b.linked.keeper.holds(BROWSER_JOB),
        "a busy holder keeps the browser until its tool call finishes"
    );

    step_browser_holder(&c.linked, &c.fleet, &c.store, &mut c.sent, false);
    step_browser_holder(&b.linked, &b.fleet, &b.store, &mut b.sent, false);
    step_browser_holder(&a.linked, &a.fleet, &a.store, &mut a.sent, false);

    wait_for_holder(&a, &a.linked.own).await;
    wait_for_holder(&b, &a.linked.own).await;
    wait_for_holder(&c, &a.linked.own).await;

    time::timeout(Duration::from_secs(5), async {
        while a.store.newer().is_none() {
            time::sleep(Duration::from_millis(20)).await;
        }
    })
    .await
    .expect("a receives b's flushed non-bound cookies");
    assert_eq!(
        a.store.newer().expect("newer").cookies.expose(),
        from_b.cookies.expose()
    );

    b.linked.hub.stop_listening();
    a.linked.keeper.release_all();
    a.linked.hub.hang_up_all();
    time::timeout(Duration::from_secs(10), async {
        while b.fleet.another_holds_more_bound_logins() {
            time::sleep(Duration::from_millis(20)).await;
        }
    })
    .await
    .expect("b notices a left");
    step_browser_holder(&b.linked, &b.fleet, &b.store, &mut b.sent, false);
    wait_for_holder(&b, &b.linked.own).await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn two_pcs_with_the_same_bound_login_count_do_not_yield_to_each_other() {
    let a_cfg = hub_config("tie-a", true);
    let mut a = start_pc("tie-a", a_cfg.clone(), 1).await;
    wait_for_holder(&a, &a.linked.own).await;

    let b_cfg = hub_config("tie-b", false);
    pair(&a_cfg, &a.linked.hub, &b_cfg, "tie-b").await;
    let b = start_pc("tie-b", b_cfg, 1).await;
    wait_for_holder(&b, &a.linked.own).await;

    time::sleep(Duration::from_millis(200)).await;
    assert!(!a.fleet.another_holds_more_bound_logins());
    assert!(!b.fleet.another_holds_more_bound_logins());

    step_browser_holder(&a.linked, &a.fleet, &a.store, &mut a.sent, false);
    assert!(a.linked.keeper.holds(BROWSER_JOB));
}
