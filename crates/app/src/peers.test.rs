use super::*;
use crate::settings::PcSettings;
use crate::settings::PeerSettings;

fn named(pc: Option<&str>, peers: Option<&str>) -> Settings {
    Settings {
        pc: pc.map(|name| PcSettings {
            name: Some(name.to_owned()),
        }),
        peers: peers.map(|name| PeerSettings {
            name: Some(name.to_owned()),
            ..PeerSettings::default()
        }),
        ..Settings::default()
    }
}

#[test]
fn the_name_the_owner_gave_wins_over_the_one_kept_in_peers() {
    assert_eq!(name(&named(Some("서재"), Some("desk"))), "서재");
    assert_eq!(name(&named(None, Some("desk"))), "desk");
    assert_eq!(name(&named(Some("  "), Some("desk"))), "desk");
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
fn an_address_written_in_peers_is_the_only_one_an_invite_offers() {
    let settings = Settings {
        peers: Some(PeerSettings {
            address: Some(String::from("desk.tail.ts.net:47820")),
            ..PeerSettings::default()
        }),
        ..Settings::default()
    };

    assert_eq!(
        reaches(&settings),
        [Reach {
            route: Route::Set,
            address: String::from("desk.tail.ts.net:47820"),
        }]
    );
}

#[test]
fn a_pc_that_listens_on_one_address_offers_only_that_one() {
    let settings = Settings {
        peers: Some(PeerSettings {
            listen: Some(String::from("192.168.0.5:5000")),
            ..PeerSettings::default()
        }),
        ..Settings::default()
    };

    assert_eq!(
        reaches(&settings),
        [Reach {
            route: Route::Local,
            address: String::from("192.168.0.5:5000"),
        }]
    );
}

#[test]
fn a_pc_gives_the_others_its_likeliest_address_only_while_they_may_reach_it() {
    let listening = Settings {
        peers: Some(PeerSettings {
            listen: Some(String::from("192.168.0.5:5000")),
            ..PeerSettings::default()
        }),
        ..Settings::default()
    };

    assert_eq!(advertised(&listening).as_deref(), Some("192.168.0.5:5000"));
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
fn a_pc_turned_away_keeps_its_values_but_listens_and_advertises_nowhere() {
    let away = Settings {
        peers: Some(PeerSettings {
            listen: Some(String::from("192.168.0.5:5000")),
            address: Some(String::from("desk.tail.net:5000")),
            off: true,
            ..PeerSettings::default()
        }),
        ..Settings::default()
    };

    assert_eq!(listen(&away), Ok(None));
    assert_eq!(advertised(&away), None);
    assert_eq!(
        offered(None, &reaches(&away)),
        vec![String::from("desk.tail.net:5000")],
        "a code made now still goes to the owner's address"
    );
}
