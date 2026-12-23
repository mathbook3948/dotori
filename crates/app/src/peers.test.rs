use super::*;
use crate::settings::PcSettings;
use crate::settings::PeerSettings;
use dotori_connectors::peer::hub::Keep;

fn named(pc: Option<&str>) -> Settings {
    Settings {
        pc: pc.map(|name| PcSettings {
            name: Some(name.to_owned()),
        }),
        ..Settings::default()
    }
}

#[test]
fn the_name_the_owner_gave_wins_over_the_computer_name() {
    assert_eq!(name(&named(Some("서재"))), "서재");
    assert_eq!(name(&named(Some("  "))), unnamed());
    assert_eq!(name(&named(None)), unnamed());
}

#[test]
fn a_pc_without_a_name_goes_by_the_computer_name() {
    let unnamed = name(&Settings::default());

    assert!(!unnamed.trim().is_empty());
    assert_eq!(
        unnamed,
        computer_name().unwrap_or_else(|| String::from("이 PC"))
    );
}

#[test]
fn an_invite_offers_tailscale_first_then_the_local_network_each_once() {
    let ip = |text: &str| Some(text.parse::<IpAddr>().expect("ip"));

    let chosen = chosen(
        47820,
        [ip("192.168.0.5"), ip("100.101.102.103"), ip("192.168.0.5")],
    );

    assert_eq!(
        chosen,
        [
            Reach {
                route: Route::Tailscale,
                address: String::from("100.101.102.103:47820"),
            },
            Reach {
                route: Route::Local,
                address: String::from("192.168.0.5:47820"),
            },
        ]
    );
}

#[test]
fn an_invite_leaves_out_addresses_no_other_pc_can_dial() {
    let ip = |text: &str| Some(text.parse::<IpAddr>().expect("ip"));

    let chosen = chosen(
        1,
        [
            None,
            ip("127.0.0.1"),
            ip("0.0.0.0"),
            ip("169.254.3.4"),
            ip("::1"),
            ip("100.128.0.1"),
        ],
    );

    assert_eq!(
        chosen,
        [Reach {
            route: Route::Local,
            address: String::from("100.128.0.1:1"),
        }]
    );
}

#[test]
fn a_pc_listens_and_gives_the_others_an_address_only_while_they_may_reach_it() {
    let reachable = Settings {
        peers: Some(PeerSettings::default()),
        ..Settings::default()
    };

    assert_eq!(
        listen(&reachable),
        Some(SocketAddr::from(([0, 0, 0, 0], PORT)))
    );
    assert_eq!(
        advertised(&reachable),
        reaches().into_iter().next().map(|reach| reach.address)
    );
    assert_eq!(listen(&Settings::default()), None);
    assert_eq!(advertised(&Settings::default()), None);
}

#[test]
fn a_code_carries_one_way_the_chosen_one_while_it_has_an_address_else_the_first() {
    let both = [
        Reach {
            route: Route::Tailscale,
            address: String::from("100.64.0.5:5000"),
        },
        Reach {
            route: Route::Local,
            address: String::from("192.168.0.5:5000"),
        },
    ];
    assert_eq!(offered(None, &both), ["100.64.0.5:5000"]);
    assert_eq!(offered(Some(Route::Local), &both), ["192.168.0.5:5000"]);
    assert_eq!(offered(Some(Route::Local), &both[..1]), ["100.64.0.5:5000"]);
    assert_eq!(offered(Some(Route::Local), &[]), Vec::<String>::new());
    assert_eq!(picked(Some(Route::Local), &both), Some(Route::Local));
}

#[test]
fn a_pc_turned_away_listens_and_advertises_nowhere() {
    let away = Settings {
        peers: Some(PeerSettings { off: true }),
        ..Settings::default()
    };

    assert_eq!(listen(&away), None);
    assert_eq!(advertised(&away), None);
}

fn home(name: &str) -> Home {
    let root = std::env::temp_dir().join(format!("dotori-peers-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    std::fs::create_dir_all(&root).expect("a home");
    Home { root }
}

#[test]
fn an_invite_that_let_the_others_reach_this_pc_stops_them_again_once_it_is_over() {
    for gone in [false, true] {
        let home = home(if gone { "invite-gone" } else { "invite-past" });
        let store = PcStore::new(&home);
        let_reach(&home, false).expect("off");
        store.open_invite(1_600).expect("an invite");
        let_reach(&home, true).expect("on");
        store.keep_reach_opened(Some(1_600)).expect("noted");

        assert_eq!(close_opened_reach(&home, 1_000), Ok(None));
        let reachable = |home: &Home| {
            Settings::load(&home.settings())
                .expect("loaded")
                .reachable()
                .is_some()
        };
        assert!(reachable(&home));

        let now = if gone {
            store.close_invite();
            1_001
        } else {
            1_600
        };
        let closed = close_opened_reach(&home, now).expect("closed");
        assert!(closed.is_some_and(|settings| settings.reachable().is_none()));
        assert!(!reachable(&home));
        assert_eq!(store.reach_opened_until(), None);

        let_reach(&home, true).expect("on");
        assert_eq!(close_opened_reach(&home, 9_999), Ok(None));
        assert!(reachable(&home), "what the owner turned on stays on");
        let _ = std::fs::remove_dir_all(&home.root);
    }
}

#[tokio::test]
async fn a_device_that_joined_with_the_invite_can_still_reach_this_pc_afterwards() {
    use dotori_connectors::peer::hub::KeptInMemory;
    use dotori_connectors::peer::hub::join;
    use dotori_link::Code;
    use dotori_link::Identity;

    let home = home("invite-joined");
    let store = PcStore::new(&home);
    let_reach(&home, false).expect("off");
    let until = dotori_connectors::peer::now() + 600;
    let secret = store.open_invite(until).expect("an invite");
    let (_, settings) = let_reach(&home, true).expect("on");
    store.keep_reach_opened(Some(until)).expect("noted");
    let config = HubConfig {
        listen: Some("127.0.0.1:0".parse().expect("address")),
        ..config(&home, &settings).expect("config")
    };
    let public_key = config.identity.public;
    let (hub, _heard) = Hub::start(config).await.expect("started");
    let address = hub.listening().expect("listening").to_string();
    let phone = Identity::generate().expect("key");
    let greeting = Hello {
        device: String::from("phone"),
        name: String::from("phone"),
        address: None,
        window: true,
    };

    join(
        &phone,
        &greeting,
        &Code {
            public_key,
            secret,
            addresses: Vec::new(),
        },
        std::slice::from_ref(&address),
        &KeptInMemory::default(),
    )
    .await
    .expect("joined");
    for _ in 0..200 {
        if store.invite().is_none() {
            break;
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }

    assert!(store.invite().is_none(), "the invite is used");
    assert_eq!(close_opened_reach(&home, until - 1), Ok(None));
    assert_eq!(close_opened_reach(&home, until + 1), Ok(None));
    assert!(
        Settings::load(&home.settings())
            .expect("loaded")
            .reachable()
            .is_some(),
        "the device has no other way back in"
    );
    let _ = std::fs::remove_dir_all(&home.root);
}
