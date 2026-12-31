use std::path::PathBuf;

use super::*;

fn folder() -> PathBuf {
    dotori_testing::place("secrets")
}

fn hosts(given: &[&str]) -> Result<Vec<String>, String> {
    hosts_of(
        &given
            .iter()
            .map(|host| (*host).to_owned())
            .collect::<Vec<_>>(),
        false,
    )
}

#[test]
fn a_name_is_short_and_free_of_the_marks_the_vault_names_use() {
    assert_eq!(name_of("  todoist ").as_deref(), Ok("todoist"));
    assert_eq!(name_of("토스 증권").as_deref(), Ok("토스 증권"));
    for bad in ["", "a:b", "a#b", "a\nb", &"x".repeat(41)] {
        assert!(name_of(bad).is_err(), "{bad:?} is refused");
    }
}

#[test]
fn hosts_are_bare_lowercase_names_given_once() {
    assert_eq!(
        hosts(&["API.Todoist.com", "todoist.com", "api.todoist.com"]),
        Ok(vec![
            String::from("api.todoist.com"),
            String::from("todoist.com")
        ])
    );
    for bad in [
        "https://api.todoist.com",
        "api.todoist.com:443",
        "api.todoist.com/v1",
        "localhost",
        "*.com",
        "*.todoist.com",
        "*.co.uk",
        "127.0.0.1",
        "::1",
        "[::1]",
        "10.0.0",
        "10.0.0.8/24",
        "-a.com",
        "",
    ] {
        assert!(hosts(&[bad]).is_err(), "{bad:?} is refused");
    }
    assert!(hosts(&[]).is_err());
}

#[test]
fn a_kept_secret_is_listed_by_name_and_hosts_replaced_by_name_and_forgotten() {
    let folder = folder();
    let vault = Vault::without_keychain(&folder);
    let api = hosts(&["api.todoist.com"]).expect("hosts");
    assert_eq!(replaced(&vault, "todoist"), Ok(None));

    keep(
        &vault,
        "todoist",
        "tok-1",
        Terms {
            hosts: &api,
            id: None,
            commands: false,
        },
    )
    .expect("kept");
    keep(
        &vault,
        "todoist",
        "tok-2",
        Terms {
            hosts: &hosts(&["todoist.com"]).expect("hosts"),
            id: None,
            commands: false,
        },
    )
    .expect("kept");
    assert_eq!(
        replaced(&vault, "todoist"),
        Ok(Some(vec![String::from("todoist.com")]))
    );
    assert_eq!(
        named(&vault).expect("listed"),
        vec![Named {
            name: String::from("todoist"),
            hosts: vec![String::from("todoist.com")],
            id: None,
            commands: false
        }]
    );
    assert!(
        keep(
            &vault,
            "empty",
            "  ",
            Terms {
                hosts: &api,
                id: None,
                commands: false
            }
        )
        .is_err()
    );

    forget(&vault, "todoist").expect("forgotten");
    assert_eq!(named(&vault).expect("listed"), Vec::new());
}

#[test]
fn a_secret_keeps_the_id_of_its_account_and_opens_with_it() {
    let folder = folder();
    let vault = Vault::without_keychain(&folder);
    let mail = hosts(&["imap.mail.example", "smtp.mail.example"]).expect("hosts");
    let id = || open(&vault, "mail", None).expect("opened").id;
    vault
        .set(
            "secret:mail",
            r#"{"value":"pw-0","hosts":["imap.mail.example","smtp.mail.example"]}"#,
            now_ms(),
        )
        .expect("kept by a version that knew no id");
    assert_eq!(id(), None);

    change(&vault, "mail", "", &mail, Some(" me@mail.example ")).expect("changed");
    assert_eq!(id().as_deref(), Some("me@mail.example"));
    assert_eq!(
        open(&vault, "mail", None).expect("opened").value.expose(),
        "pw-0",
        "adding the id needs no value again"
    );

    keep(
        &vault,
        "mail",
        "pw-1",
        Terms {
            hosts: &mail,
            id: None,
            commands: false,
        },
    )
    .expect("kept");
    change(&vault, "mail", "", &mail, None).expect("changed");
    assert_eq!(id().as_deref(), Some("me@mail.example"));

    assert!(
        keep_pair(
            &vault,
            "mail",
            "you",
            " ",
            Terms {
                hosts: &mail,
                id: None,
                commands: false
            }
        )
        .is_err()
    );
    keep_pair(
        &vault,
        "mail",
        "you",
        "pw-2",
        Terms {
            hosts: &mail,
            id: None,
            commands: false,
        },
    )
    .expect("kept");
    let opened = open(&vault, "mail", None).expect("opened");
    assert_eq!(opened.id.as_deref(), Some("you"));
    assert_eq!(opened.value.expose(), "pw-2");
    assert_eq!(opened.hosts, mail);

    change(&vault, "mail", "", &mail, Some("")).expect("changed");
    assert_eq!(id(), None);
}

#[test]
fn an_id_and_password_become_a_linked_account_of_the_one_site() {
    let folder = folder();
    let vault = Arc::new(Vault::without_keychain(&folder));
    assert!(keep_login(&vault, "shop", "www.shop.com", "me", " ").is_err());

    keep_login(&vault, "shop", "www.shop.com", "me", "pw").expect("kept");
    assert_eq!(replaced(&vault, "shop"), Ok(None));
    assert_eq!(
        hosts_for(&vault, "www.shop.com"),
        Ok(Some(vec![String::from("www.shop.com")]))
    );
    assert_eq!(hosts_for(&vault, "shop"), Ok(None));
    assert_eq!(
        open(&vault, "www.shop.com", None)
            .expect("opened")
            .id
            .as_deref(),
        Some("me")
    );
    let sites = crate::accounts::sites(&vault).expect("sites");
    assert_eq!(sites.len(), 1);
    assert_eq!(sites[0].origin, "https://www.shop.com");
    assert_eq!(sites[0].id.as_deref(), Some("me"));
    assert_eq!(named(&vault).expect("listed"), Vec::new());
}

#[test]
fn a_kept_value_goes_only_where_it_went_and_a_new_host_needs_the_value_again() {
    let folder = folder();
    let vault = Vault::without_keychain(&folder);
    keep(
        &vault,
        "todoist",
        "tok-1",
        Terms {
            hosts: &hosts(&["api.todoist.com", "todoist.com"]).expect("hosts"),
            id: None,
            commands: false,
        },
    )
    .expect("kept");
    let narrower = vec![String::from("API.todoist.com")];
    let wider = vec![
        String::from("api.todoist.com"),
        String::from("evil.example"),
    ];

    change(&vault, "todoist", "  ", &narrower, None).expect("changed");
    let opened = open(&vault, "todoist", None).expect("opened");
    assert_eq!(opened.value.expose(), "tok-1");
    assert_eq!(opened.hosts, ["api.todoist.com"]);

    assert!(
        change(&vault, "todoist", "", &wider, None).is_err(),
        "the kept value never goes on to a host it was not given for"
    );
    assert_eq!(
        open(&vault, "todoist", None).expect("opened").hosts,
        ["api.todoist.com"]
    );

    change(&vault, "todoist", "tok-2", &wider, None).expect("changed");
    let opened = open(&vault, "todoist", None).expect("opened");
    assert_eq!(opened.value.expose(), "tok-2");
    assert_eq!(opened.hosts, ["api.todoist.com", "evil.example"]);
    assert!(
        change(
            &vault,
            "todoist",
            "",
            &[String::from("*.todoist.com")],
            None
        )
        .is_err()
    );
    assert!(change(&vault, "todoist", "", &[], None).is_err());
    assert!(change(&vault, "gone", "tok", &narrower, None).is_err());
}

#[test]
fn a_host_may_be_an_address_or_a_name_inside_the_owners_network() {
    assert_eq!(
        hosts(&["10.0.0.8", "NAS", "FD00::2", "fd00:0::2"]),
        Ok(vec![
            String::from("10.0.0.8"),
            String::from("nas"),
            String::from("fd00::2")
        ])
    );
    assert_eq!(hosts_of(&[], true), Ok(Vec::new()));
    assert_eq!(
        hosts_of(&[String::from("localhost")], true),
        Ok(vec![String::from("localhost")])
    );
}

#[test]
fn a_command_gets_only_what_the_owner_gave_for_commands() {
    let vault = Vault::without_keychain(&folder());
    let api = hosts(&["api.todoist.com"]).expect("hosts");
    vault
        .set(
            "secret:old",
            r#"{"value":"tok-1","hosts":["api.todoist.com"]}"#,
            1,
        )
        .expect("kept by a dotori without this");
    let refused = lend(&vault, "old")
        .expect_err("promised to its hosts")
        .text();
    assert!(refused.contains("api.todoist.com"), "{refused}");
    assert!(!refused.contains("tok-1"), "{refused}");
    assert!(lend(&vault, "nothing").is_err());

    let terms = Terms {
        hosts: &[],
        id: Some("mina"),
        commands: true,
    };
    keep(&vault, "server", "pw-1", terms).expect("kept");
    let lent = lend(&vault, "server").expect("lent");
    assert_eq!(lent.value.expose(), "pw-1");
    assert_eq!(lent.id.as_deref(), Some("mina"));

    change(&vault, "server", "", &[], None).expect("a change in the settings keeps what it is for");
    assert!(for_commands(&vault, "server"));

    let terms = Terms {
        hosts: &api,
        id: None,
        commands: false,
    };
    keep(&vault, "server", "pw-2", terms).expect("kept");
    assert!(
        lend(&vault, "server").is_err(),
        "a card that promises the hosts alone takes it back from commands"
    );
}
