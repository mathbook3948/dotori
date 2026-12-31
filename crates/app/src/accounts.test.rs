use std::path::Path;
use std::path::PathBuf;

use dotori_secret::Secret;

use super::*;

fn folder() -> PathBuf {
    dotori_testing::place("accounts")
}

fn accounts(folder: &Path) -> VaultAccounts {
    VaultAccounts {
        vault: Arc::new(Vault::without_keychain(folder)),
    }
}

fn plain(found: Vec<Account>) -> Vec<Account> {
    found
        .into_iter()
        .map(|account| Account {
            kept_ms: 0,
            ..account
        })
        .collect()
}

fn coupang() -> Account {
    Account {
        site: String::from("쿠팡"),
        origin: String::from("https://www.coupang.com"),
        id_label: Some(String::from("아이디(이메일)")),
        id: Some(String::from("minji.example@example.net")),
        password_label: String::from("비밀번호"),
        password: Secret::from("hunter22!"),
        trusted: false,
        page: Some(String::from("/login")),
        kept_ms: 0,
    }
}

fn second() -> Account {
    Account {
        id: Some(String::from("family@example.net")),
        password: Secret::from("other-pass"),
        ..coupang()
    }
}

#[test]
fn an_account_is_found_only_by_the_origin_it_was_kept_for() {
    let folder = folder();
    let accounts = accounts(&folder);

    accounts.keep(&coupang()).expect("kept");

    assert_eq!(
        plain(accounts.find("https://www.coupang.com").expect("read")),
        vec![coupang()]
    );
    assert!(
        accounts
            .find("https://coupang.com")
            .expect("read")
            .is_empty()
    );
    assert!(
        accounts
            .find("http://www.coupang.com")
            .expect("read")
            .is_empty()
    );
    let names = accounts.vault.names().expect("names");
    assert!(
        names.iter().all(|name| !name.contains("minji")),
        "{names:?}"
    );
    let file = std::fs::read(
        crate::home::Home {
            root: folder.clone(),
        }
        .vault(),
    )
    .expect("the vault file");
    let file = String::from_utf8_lossy(&file);
    assert!(!file.contains("hunter22") && !file.contains("minji.example"));
}

#[test]
fn an_account_kept_over_http_is_told_apart_from_the_same_host_on_https() {
    let accounts = accounts(&folder());
    accounts.keep(&coupang()).expect("kept");
    accounts
        .keep(&Account {
            origin: String::from("http://www.coupang.com"),
            password: Secret::from("other-pass"),
            ..coupang()
        })
        .expect("kept");

    let opened = logins(&accounts.vault, "www.coupang.com").expect("read");

    assert_eq!(plain(opened), vec![coupang()]);
    assert!(
        logins(&accounts.vault, "http://www.coupang.com")
            .expect("read")
            .is_empty(),
        "a script sends a secret only over https"
    );
    assert_eq!(
        hosts_named(&accounts.vault, "쿠팡").expect("read"),
        ["www.coupang.com"]
    );
    let mut shown: Vec<String> = sites(&accounts.vault)
        .expect("read")
        .iter()
        .map(|site| host(&site.origin))
        .collect();
    shown.sort();
    assert_eq!(shown, ["http://www.coupang.com", "www.coupang.com"]);
}

#[test]
fn a_second_id_adds_an_account_and_the_same_id_replaces_it() {
    let accounts = accounts(&folder());
    accounts.keep(&coupang()).expect("kept");

    accounts.keep(&second()).expect("kept");
    accounts
        .keep(&Account {
            password: Secret::from("changed!"),
            ..coupang()
        })
        .expect("kept");

    let mut kept = plain(accounts.find("https://www.coupang.com").expect("read"));
    kept.sort_by(|a, b| a.id.cmp(&b.id));
    assert_eq!(
        kept,
        vec![
            second(),
            Account {
                password: Secret::from("changed!"),
                ..coupang()
            }
        ]
    );
    assert_eq!(accounts.vault.names().expect("names").len(), 2);
}

#[test]
fn the_model_sees_each_site_and_its_ids_and_never_a_password() {
    let folder = folder();
    let accounts = accounts(&folder);
    accounts.keep(&coupang()).expect("kept");
    accounts.keep(&second()).expect("kept");
    accounts
        .keep(&Account {
            site: String::from("네이버"),
            origin: String::from("https://nid.naver.com"),
            id: Some(String::from("minji_k")),
            ..coupang()
        })
        .expect("kept");
    accounts
        .vault
        .set("ANTHROPIC_API_KEY", "sk-ant-1234", now_ms())
        .expect("kept");
    secrets::keep(
        &accounts.vault,
        "todoist",
        "tok-xyz",
        crate::secrets::Terms {
            hosts: &[String::from("api.todoist.com")],
            id: None,
            commands: false,
        },
    )
    .expect("kept");
    secrets::keep_pair(
        &accounts.vault,
        "mail",
        "minji@mail.example",
        "mail-pass",
        crate::secrets::Terms {
            hosts: &[
                String::from("imap.mail.example"),
                String::from("smtp.mail.example"),
            ],
            id: None,
            commands: false,
        },
    )
    .expect("kept");

    let listed = sites(&accounts.vault).expect("listed");
    let told = VaultListing::new(Arc::clone(&accounts.vault))
        .listed()
        .text();

    let shown: Vec<(&str, Option<&str>)> = listed
        .iter()
        .map(|site| (site.site.as_str(), site.id.as_deref()))
        .collect();
    assert_eq!(
        shown,
        [
            ("네이버", Some("minji_k")),
            ("쿠팡", Some("family@example.net")),
            ("쿠팡", Some("minji.example@example.net"))
        ]
    );
    assert!(
        told.contains("- www.coupang.com (쿠팡): family@example.net, minji.example@example.net"),
        "{told}"
    );
    assert!(told.contains("- nid.naver.com (네이버): minji_k"), "{told}");
    assert!(
        told.contains("- todoist: api.todoist.com (no id)"),
        "{told}"
    );
    assert!(
        told.contains("- mail: imap.mail.example, smtp.mail.example (id minji@mail.example)"),
        "{told}"
    );
    for secret in ["hunter22", "other-pass", "sk-ant", "tok-xyz", "mail-pass"] {
        assert!(!told.contains(secret), "{told}");
    }
    assert!(listed.iter().all(|site| is_account(&site.name)));
    assert!(!is_account("ANTHROPIC_API_KEY"));
    assert!(forget(&accounts.vault, "ANTHROPIC_API_KEY").is_err());
}

#[test]
fn unlinking_one_of_two_accounts_leaves_the_other_on_every_linked_pc() {
    let here = accounts(&folder());
    let there = accounts(&folder());
    here.keep(&coupang()).expect("kept");
    here.keep(&second()).expect("kept");
    there
        .vault
        .take(&here.vault.copy().expect("copied"), now_ms())
        .expect("taken");
    assert_eq!(
        plain(there.find("https://www.coupang.com").expect("read")).len(),
        2
    );
    let told = VaultListing::new(Arc::clone(&there.vault));
    assert!(told.listed().text().contains("minji.example@example.net"));

    std::thread::sleep(std::time::Duration::from_millis(5));
    let first = sites(&here.vault)
        .expect("listed")
        .into_iter()
        .find(|site| site.id.as_deref() == Some("minji.example@example.net"))
        .expect("listed");
    forget(&here.vault, &first.name).expect("unlinked");
    there
        .vault
        .take(&here.vault.copy().expect("copied"), now_ms())
        .expect("taken");

    assert_eq!(
        plain(there.find("https://www.coupang.com").expect("read")),
        vec![second()]
    );
    let now = told.listed().text();
    assert!(
        !now.contains("minji.example") && now.contains("family"),
        "{now}"
    );
}

#[test]
fn unlinking_an_account_removes_every_copy_of_it() {
    let accounts = accounts(&folder());
    for (tag, kept_ms) in [("a", 10), ("b", 20)] {
        accounts
            .vault
            .set(
                &format!("site:https://www.coupang.com#{tag}"),
                &serde_json::to_string(&Account {
                    kept_ms,
                    ..coupang()
                })
                .expect("json"),
                now_ms(),
            )
            .expect("kept");
    }
    accounts.keep(&second()).expect("kept");
    let shown = sites(&accounts.vault).expect("listed");
    let chosen = shown
        .iter()
        .find(|site| site.id.as_deref() == Some("minji.example@example.net"))
        .expect("listed");

    forget(&accounts.vault, &chosen.name).expect("unlinked");

    assert_eq!(
        plain(accounts.find("https://www.coupang.com").expect("read")),
        vec![second()]
    );
}

#[test]
fn a_full_vault_keeps_no_new_account() {
    let folder = folder();
    let accounts = accounts(&folder);
    accounts.vault.fill("KEY_", now_ms()).expect("kept");

    let refused = accounts.keep(&coupang()).expect_err("refused");

    assert!(refused.contains("at most"), "{refused}");
}

#[test]
fn two_copies_of_one_account_read_as_the_later_one() {
    let accounts = accounts(&folder());
    let older = Account {
        password: Secret::from("older"),
        kept_ms: 10,
        ..coupang()
    };
    let newer = Account {
        password: Secret::from("newer"),
        kept_ms: 20,
        ..coupang()
    };
    for (tag, account) in [("a", &newer), ("b", &older)] {
        accounts
            .vault
            .set(
                &format!("site:https://www.coupang.com#{tag}"),
                &serde_json::to_string(account).expect("json"),
                now_ms(),
            )
            .expect("kept");
    }

    assert_eq!(
        accounts.find("https://www.coupang.com").expect("read"),
        vec![newer]
    );
    assert_eq!(sites(&accounts.vault).expect("listed").len(), 1);
}

#[test]
fn no_card_keeps_an_account_the_vault_has_no_room_or_name_for() {
    let accounts = accounts(&folder());
    let long = format!("https://{}.example", "a".repeat(120));

    assert!(accounts.room("https://www.coupang.com").is_ok());
    assert!(
        accounts
            .room(&long)
            .expect_err("too long")
            .contains("too long")
    );
    accounts.vault.fill("KEY_", now_ms()).expect("kept");
    assert!(
        accounts
            .room("https://www.coupang.com")
            .expect_err("full")
            .contains("full")
    );
}

#[test]
fn a_changed_account_keeps_its_password_unless_a_new_one_is_typed_and_stays_one_account() {
    let folder = folder();
    let accounts = accounts(&folder);
    accounts.keep(&coupang()).expect("kept");
    accounts
        .keep(&Account {
            trusted: true,
            ..second()
        })
        .expect("kept");
    let name = sites(&accounts.vault).expect("sites")[1].name.clone();
    assert_eq!(
        sites(&accounts.vault).expect("sites")[1].id.as_deref(),
        Some("minji.example@example.net")
    );

    change(
        &accounts.vault,
        &name,
        "쿠팡",
        "minji@example.net",
        "",
        true,
    )
    .expect("changed");

    let found = accounts.find("https://www.coupang.com").expect("found");
    let minji = found
        .iter()
        .find(|account| account.id.as_deref() == Some("minji@example.net"))
        .expect("the changed account");
    assert_eq!(minji.password.expose(), "hunter22!");
    assert!(minji.trusted);
    assert_eq!(found.len(), 2);
    assert!(
        found
            .iter()
            .all(|account| account.id.as_deref() != Some("minji.example@example.net"))
    );

    change(
        &accounts.vault,
        &name,
        "쿠팡",
        "minji@example.net",
        "new-pass",
        false,
    )
    .expect("changed");
    let found = accounts.find("https://www.coupang.com").expect("found");
    assert!(
        found
            .iter()
            .any(|account| account.password.expose() == "new-pass")
    );

    assert_eq!(
        change(
            &accounts.vault,
            &name,
            "쿠팡",
            "family@example.net",
            "",
            false
        ),
        Err(Unchanged::Taken)
    );
    assert_eq!(
        change(
            &accounts.vault,
            "site:https://gone.example#00",
            "쿠팡",
            "x",
            "",
            false
        ),
        Err(Unchanged::Gone)
    );
}

#[test]
fn trusting_one_account_of_a_site_leaves_the_others_trusted() {
    let folder = folder();
    let accounts = accounts(&folder);
    accounts
        .keep(&Account {
            trusted: true,
            ..coupang()
        })
        .expect("kept");
    accounts.keep(&second()).expect("kept");
    let family = sites(&accounts.vault)
        .expect("sites")
        .into_iter()
        .find(|site| site.id.as_deref() == Some("family@example.net"))
        .expect("the second account");

    change(
        &accounts.vault,
        &family.name,
        "쿠팡",
        "family@example.net",
        "",
        true,
    )
    .expect("changed");

    let trusted: Vec<Option<String>> = sites(&accounts.vault)
        .expect("sites")
        .into_iter()
        .filter(|site| site.trusted)
        .map(|site| site.id)
        .collect();
    assert_eq!(
        trusted,
        [
            Some(String::from("family@example.net")),
            Some(String::from("minji.example@example.net"))
        ]
    );
}

#[test]
fn an_account_kept_without_a_page_can_be_let_log_in_alone() {
    let folder = folder();
    let accounts = accounts(&folder);
    accounts
        .keep(&Account {
            page: None,
            ..coupang()
        })
        .expect("kept");
    let site = &sites(&accounts.vault).expect("sites")[0];
    assert!(!site.trusted);

    change(
        &accounts.vault,
        &site.name,
        "쿠팡",
        "minji.example@example.net",
        "",
        true,
    )
    .expect("changed");

    assert!(sites(&accounts.vault).expect("sites")[0].trusted);
}

#[test]
fn a_site_renamed_on_one_account_is_renamed_on_all_and_still_opens_by_its_host() {
    let folder = folder();
    let accounts = accounts(&folder);
    accounts.keep(&coupang()).expect("kept");
    accounts.keep(&second()).expect("kept");
    let name = sites(&accounts.vault).expect("sites")[0].name.clone();

    change(
        &accounts.vault,
        &name,
        "  장보기\n 쿠팡 ",
        "family@example.net",
        "",
        false,
    )
    .expect("changed");

    let named: Vec<String> = sites(&accounts.vault)
        .expect("sites")
        .into_iter()
        .map(|site| site.site)
        .collect();
    assert_eq!(named, ["장보기 쿠팡", "장보기 쿠팡"]);
    assert_eq!(
        logins(&accounts.vault, "www.coupang.com")
            .expect("logins")
            .len(),
        2
    );
    assert!(
        logins(&accounts.vault, "장보기 쿠팡")
            .expect("logins")
            .is_empty()
    );

    accounts
        .keep(&Account {
            site: String::from("www.coupang.com"),
            id: Some(String::from("third@example.net")),
            ..coupang()
        })
        .expect("kept");
    assert!(
        sites(&accounts.vault)
            .expect("sites")
            .iter()
            .all(|site| site.site == "장보기 쿠팡"),
        "an account kept later joins the site under the name the owner gave it"
    );
}

#[test]
fn a_site_name_left_empty_or_too_long_is_refused_and_nothing_changes() {
    let folder = folder();
    let accounts = accounts(&folder);
    accounts.keep(&coupang()).expect("kept");
    let name = sites(&accounts.vault).expect("sites")[0].name.clone();
    let long = "가".repeat(LONGEST_LABEL + 1);

    for label in [" \n ", long.as_str()] {
        assert_eq!(
            change(
                &accounts.vault,
                &name,
                label,
                "other@example.net",
                "",
                false
            ),
            Err(Unchanged::Label)
        );
    }

    let site = &sites(&accounts.vault).expect("sites")[0];
    assert_eq!(
        (site.site.as_str(), site.id.as_deref()),
        ("쿠팡", Some("minji.example@example.net"))
    );
}

#[test]
fn only_the_first_account_the_vault_holds_is_told_as_the_first() {
    let folder = folder();
    let accounts = accounts(&folder);

    assert_eq!(accounts.keep(&coupang()), Ok(Linked::First));
    assert_eq!(accounts.keep(&coupang()), Ok(Linked::More));
    assert_eq!(accounts.keep(&second()), Ok(Linked::More));
}

#[test]
fn a_site_has_an_account_that_logs_in_unasked_only_once_the_owner_trusts_one() {
    let folder = folder();
    let accounts = accounts(&folder);
    let kept = |unasked| kept_on(&accounts.vault, "coupang.com", unasked);

    assert!(!kept(false));
    accounts.keep(&coupang()).expect("kept");
    assert_eq!((kept(false), kept(true)), (true, false));
    accounts
        .keep(&Account {
            trusted: true,
            ..second()
        })
        .expect("kept");
    assert!(kept(true));
    assert!(!kept_on(&accounts.vault, "example.net", false));
}
