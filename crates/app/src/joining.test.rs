use std::sync::Arc;

use dotori_connectors::peer::hub::Hub;
use dotori_connectors::peer::hub::HubConfig;
use dotori_connectors::peer::hub::Keep;
use dotori_connectors::peer::hub::KeptInMemory;
use dotori_connectors::peer::now;
use dotori_link::Identity;

use super::*;
use crate::settings::Settings;

fn home(name: &str) -> Home {
    let root = std::env::temp_dir().join(format!("dotori-joining-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    std::fs::create_dir_all(&root).expect("a home");
    Home { root }
}

fn reachable(home: &Home) -> bool {
    Settings::load(&home.settings())
        .expect("settings")
        .reachable()
        .is_some()
}

#[tokio::test(flavor = "multi_thread")]
async fn a_pc_that_joins_lets_the_others_reach_it_so_they_can_link_without_the_pc_it_joined() {
    let keep = Arc::new(KeptInMemory::default());
    let identity = Identity::generate().expect("a key pair");
    let (other, _heard) = Hub::start(HubConfig {
        identity: identity.clone(),
        device: String::from("desktop"),
        name: String::from("desktop"),
        address: None,
        listen: Some("127.0.0.1:0".parse().expect("an address")),
        keep: Arc::clone(&keep) as Arc<dyn Keep>,
    })
    .await
    .expect("started");
    let address = other.listening().expect("listening").to_string();
    let code = Code {
        public_key: identity.public,
        secret: keep.open_invite(now() + 600).expect("an invite"),
        addresses: vec![address.clone()],
    };
    let joining = home("joins");
    assert!(!reachable(&joining));

    join_in_background(&joining, code, vec![address])
        .await
        .expect("answered")
        .expect("joined");

    assert!(reachable(&joining));
    let _ = std::fs::remove_dir_all(&joining.root);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_pc_that_fails_to_join_goes_back_to_not_being_reached() {
    let identity = Identity::generate().expect("a key pair");
    let (_, secret) = dotori_connectors::peer::Invite::new(now() + 600).expect("an invite");
    let code = Code {
        public_key: identity.public,
        secret,
        addresses: Vec::new(),
    };
    let joining = home("fails");

    let joined = join_in_background(&joining, code, vec![String::from("127.0.0.1:1")])
        .await
        .expect("answered");

    assert!(joined.is_err());
    assert!(!reachable(&joining));
    let _ = std::fs::remove_dir_all(&joining.root);
}
