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
fn a_pc_hands_out_one_way_the_chosen_one_while_it_has_an_address_else_the_first() {
    let on = |via: &str| Settings {
        peers: Some(PeerSettings {
            listen: Some(String::from("192.168.0.5:5000")),
            via: Some(via.to_owned()),
            ..PeerSettings::default()
        }),
        ..Settings::default()
    };

    assert_eq!(via(&on("local")), Some(Route::Local));
    assert_eq!(
        offered(&on("local")),
        [Reach {
            route: Route::Local,
            address: String::from("192.168.0.5:5000"),
        }]
    );
    assert_eq!(via(&on("tailscale")), Some(Route::Tailscale));
    assert_eq!(offered(&on("tailscale")), offered(&on("local")));
    assert_eq!(via(&on("anything")), None);
    assert_eq!(via_word(Route::Local), Some("local"));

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
    assert_eq!(picked(&on("anything"), &both), Some(Route::Tailscale));
    assert_eq!(picked(&on("local"), &both), Some(Route::Local));
    assert_eq!(picked(&on("local"), &both[..1]), Some(Route::Tailscale));
    assert_eq!(picked(&on("local"), &[]), None);
}
