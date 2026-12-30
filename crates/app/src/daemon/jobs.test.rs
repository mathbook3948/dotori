use std::time::Duration;

use dotori_connectors::peer::hub::Hub;
use dotori_connectors::peer::hub::HubConfig;
use dotori_connectors::peer::hub::KeptInMemory;
use dotori_connectors::peer::hub::join;
use dotori_connectors::peer::lease::Keeper;
use dotori_connectors::peer::now;
use dotori_link::Code;
use dotori_link::Identity;
use dotori_link::wire::Hello;
use tokio::time;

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

async fn start(config: HubConfig, wanted: &[&str]) -> Linked {
    let (hub, mut heard) = Hub::start(config).await.expect("started");
    let own = hub.own().to_owned();
    let keeper = Keeper::start(Arc::clone(&hub), own.clone(), wanted);
    let hearing = Arc::clone(&keeper);
    tokio::spawn(async move {
        while let Some(heard) = heard.recv().await {
            hearing.hear(&heard);
        }
    });
    Linked { hub, keeper, own }
}

async fn refreshes(store: &PcStore, expected: bool) {
    time::timeout(Duration::from_secs(40), async {
        while store.job(REFRESH_JOB).expect("read") != Some(expected) {
            time::sleep(Duration::from_millis(20)).await;
        }
    })
    .await
    .unwrap_or_else(|_| panic!("the logins are kept fresh here: {expected}"));
}

#[tokio::test]
async fn the_main_pc_refreshes_logins_only_while_no_older_pc_does() {
    let old_config = config("old", true);
    let new_config = config("new", false);
    let code = Code {
        public_key: old_config.identity.public,
        secret: old_config.keep.open_invite(now() + 600).expect("invite"),
        addresses: Vec::new(),
    };
    let old = start(old_config, &[OLD_BROWSER_JOB]).await;
    let hello = Hello {
        device: String::from("new"),
        name: String::from("new"),
        address: None,
        window: false,
    };
    let address = old.hub.listening().expect("listening").to_string();
    join(
        &new_config.identity,
        &hello,
        &code,
        std::slice::from_ref(&address),
        new_config.keep.as_ref(),
    )
    .await
    .expect("joined");
    let new = start(new_config, &[MAIN_JOB]).await;
    let store = PcStore::new(&Home {
        root: std::env::temp_dir().join(format!("dotori-refresher-{}", new.own)),
    });
    let mut main = new.keeper.watch(MAIN_JOB).expect("watched");
    let mut browser = new.keeper.watch(OLD_BROWSER_JOB).expect("watched");
    time::timeout(Duration::from_secs(40), async {
        let _ = main.wait_for(Option::is_some).await;
        let _ = browser.wait_for(Option::is_some).await;
    })
    .await
    .expect("both jobs are held in time");

    tokio::spawn(write_refresher(Some(new.clone()), store.clone()));
    refreshes(&store, false).await;
    old.keeper.want(OLD_BROWSER_JOB, false);
    old.hub.stop_listening();
    old.hub.hang_up_all();

    refreshes(&store, true).await;
}
