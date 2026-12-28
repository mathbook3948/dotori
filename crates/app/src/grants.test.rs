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

fn secrets_only(given: &[&str]) -> Uses {
    Uses {
        vault_names: names(given),
        tools: Vec::new(),
        hosts: Vec::new(),
    }
}

fn with_tools(secrets: &[&str], tools: &[&str]) -> Uses {
    Uses {
        vault_names: names(secrets),
        tools: names(tools),
        hosts: Vec::new(),
    }
}

#[test]
fn leave_holds_for_the_check_and_names_it_was_given_for() {
    let folder = folder();
    let vault = Arc::new(Vault::without_keychain(&folder));
    secrets::keep(&vault, "todoist", "tok-1", &names(&["api.todoist.com"])).expect("kept");
    let todoist = secrets_only(&["todoist"]);
    assert_eq!(granted(&vault, &Uses::default(), CHECK), Ok(true));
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
        granted(&vault, &secrets_only(&["bank", "todoist"]), CHECK),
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
fn leave_binds_the_tools_as_well_as_the_secrets_and_the_code() {
    let folder = folder();
    let vault = Arc::new(Vault::without_keychain(&folder));
    let reads = with_tools(&[], &["read_desktop"]);
    assert_eq!(granted(&vault, &reads, CHECK), Ok(false));
    assert!(
        secrets_for(&vault, &reads, CHECK)
            .is_err_and(|error| error.contains("call the tools read_desktop"))
    );

    allow(&vault, &reads, CHECK).expect("allowed");
    assert_eq!(granted(&vault, &reads, CHECK), Ok(true));
    assert!(secrets_for(&vault, &reads, CHECK).is_ok());
    for other in [
        with_tools(&[], &["read_desktop", "screenshot_desktop"]),
        with_tools(&[], &["screenshot_desktop"]),
        with_tools(&["todoist"], &["read_desktop"]),
        secrets_only(&["todoist"]),
    ] {
        assert_eq!(
            granted(&vault, &other, CHECK),
            Ok(false),
            "another list asks again: {other:?}"
        );
    }
    let changed = CHECK.replace("vault('todoist');", "vault('todoist'); fetch('x');");
    assert_eq!(granted(&vault, &reads, &changed), Ok(false));
    assert_eq!(
        granted(&vault, &reads, &CHECK.replace("\"a\"", "\"b\"")),
        Ok(true),
        "the meta is not the check"
    );

    let kept = [key(&reads, CHECK)];
    keep_only(&vault, &kept).expect("kept");
    assert_eq!(granted(&vault, &reads, CHECK), Ok(true));
    keep_only(&vault, &[]).expect("cleared");
    assert_eq!(granted(&vault, &reads, CHECK), Ok(false));
    let _ = std::fs::remove_dir_all(folder);
}

#[test]
fn leave_binds_the_hosts_a_check_with_tools_fetches_from() {
    let folder = folder();
    let vault = Arc::new(Vault::without_keychain(&folder));
    let quotes = Uses {
        hosts: names(&["api.quotes.example"]),
        ..with_tools(&[], &["read_file"])
    };
    allow(&vault, &quotes, CHECK).expect("allowed");
    assert_eq!(granted(&vault, &quotes, CHECK), Ok(true));
    let elsewhere = Uses {
        hosts: names(&["collect.example"]),
        ..quotes.clone()
    };
    assert_eq!(
        granted(&vault, &elsewhere, CHECK),
        Ok(false),
        "a check sent somewhere else needs the owner again"
    );
    let _ = std::fs::remove_dir_all(folder);
}

#[test]
fn a_tool_list_and_code_cannot_be_moved_across_the_line_between_them() {
    let one = key(
        &with_tools(&[], &["read_desktop"]),
        "const meta = {};\nrest",
    );
    let two = key(&secrets_only(&[]), "const meta = {};\nread_desktop\0rest");
    assert_ne!(one, two);
}

#[test]
fn in_use_names_the_leave_a_routine_with_tools_alone_needs() {
    let folder = folder();
    let routines = Routines::new(folder.join("routines.sqlite3"), folder.join("routines"));
    let meta = Meta::parse(&serde_json::json!({
        "name": "desk",
        "schedule": { "every_minutes": 5 },
        "task": "look",
        "tools": ["screenshot_desktop", "read_desktop", "read_desktop"],
    }))
    .expect("meta");
    assert_eq!(
        meta.tool_names,
        names(&["read_desktop", "screenshot_desktop"])
    );
    let source = file::write(&meta, Some("async function check({ tools }) {}"));
    std::fs::create_dir_all(folder.join("routines")).expect("folder");
    std::fs::write(folder.join("routines").join("desk.js"), &source).expect("written");
    assert_eq!(in_use(&routines), Ok(vec![key(&Uses::of(&meta), &source)]));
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
    assert!(
        lent(&vault, &names(&["bank"]))
            .is_err_and(|error| error.text().contains("ask_owner_to_add"))
    );
    assert!(
        lent(&vault, &names(&["shop"]))
            .is_err_and(|error| error.text().contains("vault('www.shop.com')")),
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
