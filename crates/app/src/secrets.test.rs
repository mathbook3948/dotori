use std::path::PathBuf;
use std::sync::atomic::AtomicUsize;
use std::sync::atomic::Ordering;

use super::*;

static NEXT: AtomicUsize = AtomicUsize::new(0);

fn folder() -> PathBuf {
    let n = NEXT.fetch_add(1, Ordering::SeqCst);
    let folder = std::env::temp_dir().join(format!("dotori-secrets-{}-{n}", std::process::id()));
    let _ = std::fs::remove_dir_all(&folder);
    folder
}

fn hosts(given: &[&str]) -> Result<Vec<String>, String> {
    hosts_of(
        &given
            .iter()
            .map(|host| (*host).to_owned())
            .collect::<Vec<_>>(),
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
        "10.0.0.8",
        "[::1]",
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
    assert_eq!(replaced(&vault, "todoist", false), Ok(None));

    keep(&vault, "todoist", "tok-1", &api).expect("kept");
    keep(
        &vault,
        "todoist",
        "tok-2",
        &hosts(&["todoist.com"]).expect("hosts"),
    )
    .expect("kept");
    assert_eq!(
        replaced(&vault, "todoist", false),
        Ok(Some(vec![String::from("todoist.com")]))
    );
    assert_eq!(
        named(&vault).expect("listed"),
        vec![Named {
            name: String::from("todoist"),
            hosts: vec![String::from("todoist.com")],
        }]
    );
    assert!(keep(&vault, "empty", "  ", &api).is_err());

    forget(&vault, "todoist").expect("forgotten");
    assert_eq!(named(&vault).expect("listed"), Vec::new());
    let _ = std::fs::remove_dir_all(folder);
}

#[test]
fn an_id_and_password_become_a_linked_account_of_the_one_site() {
    let folder = folder();
    let vault = Arc::new(Vault::without_keychain(&folder));
    assert!(keep_login(&vault, "shop", "www.shop.com", "me", " ").is_err());

    keep_login(&vault, "shop", "www.shop.com", "me", "pw").expect("kept");
    assert_eq!(
        replaced(&vault, "shop", true),
        Ok(Some(vec![String::from("www.shop.com")]))
    );
    let sites = crate::accounts::sites(&vault).expect("sites");
    assert_eq!(sites.len(), 1);
    assert_eq!(sites[0].origin, "https://www.shop.com");
    assert_eq!(sites[0].id.as_deref(), Some("me"));
    assert_eq!(named(&vault).expect("listed"), Vec::new());
    let _ = std::fs::remove_dir_all(folder);
}

#[test]
fn a_change_moves_the_hosts_and_keeps_the_value_unless_a_new_one_is_typed() {
    let folder = folder();
    let vault = Vault::without_keychain(&folder);
    keep(
        &vault,
        "todoist",
        "tok-1",
        &hosts(&["api.todoist.com"]).expect("hosts"),
    )
    .expect("kept");
    let moved = vec![String::from("Todoist.com"), String::from("api.todoist.com")];

    change(&vault, "todoist", "  ", &moved).expect("changed");

    let opened = open(&vault, "todoist", None).expect("opened");
    assert_eq!(opened.value.expose(), "tok-1");
    assert_eq!(opened.hosts, ["todoist.com", "api.todoist.com"]);

    change(&vault, "todoist", "tok-2", &moved).expect("changed");
    assert_eq!(
        open(&vault, "todoist", None)
            .expect("opened")
            .value
            .expose(),
        "tok-2"
    );
    assert!(change(&vault, "todoist", "", &[String::from("*.todoist.com")]).is_err());
    assert!(change(&vault, "todoist", "", &[]).is_err());
    assert!(change(&vault, "gone", "tok", &moved).is_err());
    assert_eq!(
        open(&vault, "todoist", None).expect("opened").hosts,
        ["todoist.com", "api.todoist.com"]
    );
    let _ = std::fs::remove_dir_all(folder);
}
