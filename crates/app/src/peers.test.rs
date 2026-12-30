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

    let expected_port = if cfg!(debug_assertions) {
        PORT + 1
    } else {
        PORT
    };
    assert_eq!(
        listen(&door(&reachable)),
        Some(SocketAddr::from(([0, 0, 0, 0], expected_port)))
    );
    assert_eq!(
        advertised(&reachable),
        reaches().into_iter().next().map(|reach| reach.address)
    );
    assert_eq!(listen(&door(&Settings::default())), None);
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
        peers: Some(PeerSettings {
            off: true,
            web: false,
        }),
        ..Settings::default()
    };

    assert_eq!(listen(&door(&away)), None);
    assert_eq!(advertised(&away), None);
}

#[test]
fn a_pc_opened_only_to_browsers_listens_but_gives_the_others_no_address() {
    let page = Door {
        lines: false,
        page: Some(PathBuf::from("web")),
    };
    let settings = Settings {
        peers: Some(PeerSettings {
            off: true,
            web: true,
        }),
        ..Settings::default()
    };

    assert!(listen(&page).is_some());
    assert_eq!(advertised(&settings), None);
    assert_eq!(
        door(&settings),
        Door {
            lines: false,
            page: None
        },
        "this test's build carries no page"
    );
}

#[test]
fn the_page_is_found_where_each_package_puts_it() {
    let root = dotori_testing::folder("page-beside");
    let carried = |at: &str| {
        let folder = root.join(at);
        std::fs::create_dir_all(&folder).expect("made");
        std::fs::write(folder.join("index.html"), "page").expect("written");
        folder
    };
    for (program, page) in [
        ("windows/dotori.exe", "windows/web"),
        (
            "Dotori.app/Contents/MacOS/dotori",
            "Dotori.app/Contents/Resources/web",
        ),
        ("usr/bin/dotori", "usr/share/dotori/web"),
    ] {
        assert_eq!(page_beside(&root.join(program)), None);
        let page = carried(page);
        assert_eq!(page_beside(&root.join(program)), Some(page));
    }
}

fn home(name: &str) -> Home {
    Home {
        root: dotori_testing::folder(&format!("peers-{name}")),
    }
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
}

#[tokio::test]
async fn a_pc_fails_on_a_taken_peer_port_before_reading_its_sealed_identity() {
    let taken = tokio::net::TcpListener::bind("127.0.0.1:0")
        .await
        .expect("taken");
    let occupied = taken.local_addr().expect("address");
    let settings = Settings {
        peers: Some(PeerSettings::default()),
        ..Settings::default()
    };

    let broken = home("taken-port-broken-key");
    let pc_key = broken.pc_key();
    std::fs::create_dir_all(pc_key.parent().expect("data folder")).expect("data folder");
    std::fs::write(&pc_key, b"not-a-key").expect("corrupt key");

    let error = start_at(&broken, &settings, &Handle::current(), Some(occupied))
        .await
        .expect_err("port is taken");
    assert!(
        error.contains("cannot listen on"),
        "expected port bind failure before reading the key, got: {error}"
    );

    let fresh = home("taken-port-fresh");
    let error = start_at(&fresh, &settings, &Handle::current(), Some(occupied))
        .await
        .expect_err("port is taken");
    assert!(
        error.contains("cannot listen on"),
        "expected port bind failure, got: {error}"
    );
    assert!(
        !fresh.pc_key().exists(),
        "a taken port never triggers creating or reading the PC seal key"
    );

    drop(taken);
}

#[tokio::test]
async fn a_pc_listens_on_its_claimed_port_and_releases_it_if_identity_fails() {
    let settings = Settings {
        peers: Some(PeerSettings::default()),
        ..Settings::default()
    };
    let good = home("claimed-port-good");
    let (hub, _heard) = start_at(
        &good,
        &settings,
        &Handle::current(),
        Some("127.0.0.1:0".parse().expect("address")),
    )
    .await
    .expect("started");
    assert!(hub.listening().is_some());
    drop(hub);

    let probe = tokio::net::TcpListener::bind("127.0.0.1:0")
        .await
        .expect("probe");
    let free = probe.local_addr().expect("address");
    drop(probe);

    let broken = home("claimed-port-broken-key");
    let pc_key = broken.pc_key();
    std::fs::create_dir_all(pc_key.parent().expect("data folder")).expect("data folder");
    std::fs::write(&pc_key, b"not-a-key").expect("corrupt key");

    let error = start_at(&broken, &settings, &Handle::current(), Some(free))
        .await
        .expect_err("corrupt key fails");
    assert!(
        error.contains("is not a key"),
        "expected key error, got: {error}"
    );
    tokio::net::TcpListener::bind(free)
        .await
        .expect("port is released after identity failure");
}
