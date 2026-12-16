use std::path::PathBuf;
use std::sync::atomic::AtomicUsize;
use std::sync::atomic::Ordering;

use super::*;

static NEXT: AtomicUsize = AtomicUsize::new(0);

fn folder() -> PathBuf {
    let n = NEXT.fetch_add(1, Ordering::SeqCst);
    let folder = std::env::temp_dir().join(format!("dotori-grants-{}-{n}", std::process::id()));
    let _ = std::fs::remove_dir_all(&folder);
    folder
}

const CHECK: &str =
    "const meta = {\"name\": \"a\"};\nasync function check() { vault('todoist'); }\n";

fn names(given: &[&str]) -> Vec<String> {
    given.iter().map(|name| (*name).to_owned()).collect()
}

#[test]
fn leave_holds_for_the_check_and_names_it_was_given_for() {
    let folder = folder();
    let vault = Arc::new(Vault::without_keychain(&folder));
    secrets::keep(&vault, "todoist", "tok-1", &names(&["api.todoist.com"])).expect("kept");
    let todoist = names(&["todoist"]);
    assert_eq!(granted(&vault, &[], CHECK), Ok(true));
    assert_eq!(granted(&vault, &todoist, CHECK), Ok(false));
    assert!(secrets_for(&vault, &todoist, CHECK).is_err());

    allow(&vault, &todoist, CHECK).expect("allowed");
    assert_eq!(granted(&vault, &todoist, CHECK), Ok(true));
    let renamed = CHECK.replace("\"a\"", "\"b\"");
    assert_eq!(
        granted(&vault, &todoist, &renamed),
        Ok(true),
        "the meta is not the check"
    );
    let changed = CHECK.replace("vault('todoist');", "vault('todoist'); fetch('x');");
    assert_eq!(granted(&vault, &todoist, &changed), Ok(false));
    let before_meta = format!("fetch('x');\n{CHECK}");
    assert_eq!(granted(&vault, &todoist, &before_meta), Ok(false));
    for end in ["\r", "\u{2028}", "\u{2029}"] {
        let ran = CHECK.replace("\"a\"", &format!("\"a\", // x{end} b: 1"));
        assert!(
            file::parse(&ran).is_err(),
            "a comment ends where JavaScript ends the line, so `b` is read: {end:?}"
        );
    }
    assert_eq!(
        granted(&vault, &names(&["bank", "todoist"]), CHECK),
        Ok(false)
    );

    let opens = secrets_for(&vault, &todoist, CHECK).expect("allowed");
    let opened = opens.open("todoist", None).expect("opened");
    assert_eq!(opened.value.expose(), "tok-1");
    assert_eq!(opened.hosts, names(&["api.todoist.com"]));
    assert!(opens.open("bank", None).is_err(), "only what meta lists");

    keep_only(&vault, &[]).expect("cleared");
    assert_eq!(granted(&vault, &todoist, CHECK), Ok(false));
    let _ = std::fs::remove_dir_all(folder);
}

#[test]
fn a_card_names_each_secret_with_its_hosts_and_refuses_one_the_vault_lacks() {
    let folder = folder();
    let vault = Arc::new(Vault::without_keychain(&folder));
    secrets::keep(&vault, "todoist", "tok-1", &names(&["api.todoist.com"])).expect("kept");
    secrets::keep_login(&vault, "shop", "www.shop.com", "me", "pw").expect("kept");
    assert_eq!(
        lent(&vault, &names(&["www.shop.com", "todoist"])),
        Ok(vec![
            Lent {
                name: String::from("www.shop.com"),
                hosts: names(&["www.shop.com"]),
            },
            Lent {
                name: String::from("todoist"),
                hosts: names(&["api.todoist.com"]),
            },
        ])
    );
    assert!(lent(&vault, &names(&["bank"])).is_err_and(|error| error.contains("ask_owner_to_add")));
    assert!(
        lent(&vault, &names(&["shop"])).is_err_and(|error| error.contains("vault('www.shop.com')")),
        "a routine that names the site opens nothing, and the model hears the host to use"
    );
    assert!(
        secrets::open(&vault, "shop", None)
            .is_err_and(|error| error.contains("vault('www.shop.com')"))
    );
    let login = secrets::open(&vault, "www.shop.com", None).expect("opened");
    assert_eq!(login.id.as_deref(), Some("me"));
    assert_eq!(login.value.expose(), "pw");
    assert_eq!(login.hosts, names(&["www.shop.com"]));
    let _ = std::fs::remove_dir_all(folder);
}
