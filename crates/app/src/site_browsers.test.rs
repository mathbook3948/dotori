use dotori_connectors::peer::hub::Hub;
use dotori_connectors::peer::hub::HubConfig;
use dotori_connectors::peer::hub::KeptInMemory;
use dotori_connectors::peer::hub::join;
use dotori_connectors::peer::lease::Keeper;
use dotori_connectors::peer::now;
use dotori_link::Code;
use dotori_link::Identity;
use dotori_link::wire::Hello;
use dotori_mcp::trail::Seen;
use dotori_mcp::trail::Trail;
use std::sync::Arc;

use crate::home::Home;

use super::*;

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

async fn start(config: HubConfig, told_of_links: bool) -> (Linked, PcStore) {
    let (hub, mut heard) = Hub::start(config).await.expect("started");
    let own = hub.own().to_owned();
    let root = dotori_testing::place("site-browsers");
    let store = PcStore::new(&Home { root });
    let linked = Linked {
        keeper: Keeper::start(Arc::clone(&hub), own.clone(), &[]),
        hub,
        own,
    };
    let (hearing, kept) = (linked.clone(), store.clone());
    tokio::spawn(async move {
        while let Some(heard) = heard.recv().await {
            if told_of_links || heard.message["kind"] != "linked" {
                hear(&hearing, &kept, &heard);
            }
        }
    });
    tokio::spawn(share(linked.clone(), store.clone()));
    (linked, store)
}

async fn learns(store: &PcStore, site: &str, pc: &str) {
    time::timeout(Duration::from_secs(30), async {
        loop {
            let on = store.browsers_on(site).expect("read");
            if on
                .iter()
                .any(|on| on.pc.as_deref() == Some(pc) && on.logged_in_ms.is_some())
            {
                return;
            }
            time::sleep(Duration::from_millis(20)).await;
        }
    })
    .await
    .expect("told in time");
}

async fn learns_before_and_after_linking(told_of_links: bool) {
    let b_config = config("b", true);
    let a_config = config("a", false);
    let invited = b_config.keep.open_invite(now() + 600).expect("invite");
    let code = Code {
        public_key: b_config.identity.public,
        secret: invited,
        addresses: Vec::new(),
    };
    let (b, b_store) = start(b_config, told_of_links).await;
    b_store
        .saw("https://before.example", now_ms(), Seen::LoggedIn)
        .expect("kept");
    let hello = Hello {
        device: String::from("a"),
        name: String::from("a"),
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
    let (_a, a_store) = start(a_config, told_of_links).await;

    learns(&a_store, "before.example", &b.own).await;
    b_store
        .saw("https://after.example", now_ms(), Seen::LoggedIn)
        .expect("kept");
    learns(&a_store, "after.example", &b.own).await;

    assert_eq!(a_store.sites_here(i64::MIN).expect("read"), []);
}

#[tokio::test]
async fn a_pc_learns_where_the_owner_logged_in_before_and_after_it_linked() {
    learns_before_and_after_linking(true).await;
}

#[tokio::test]
async fn a_pc_reached_without_a_line_of_its_own_learns_the_same() {
    learns_before_and_after_linking(false).await;
}
