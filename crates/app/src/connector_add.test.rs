use super::*;
use crate::settings::Ask;

fn folder(name: &str) -> std::path::PathBuf {
    let folder = std::env::temp_dir().join(format!(
        "dotori-connector-add-{name}-{}",
        std::process::id()
    ));
    let _ = std::fs::remove_dir_all(&folder);
    folder
}

fn draft(name: &str, token: Option<&str>) -> Draft {
    Draft {
        server: RelaySettings {
            name: name.to_owned(),
            url: Some(String::from("https://mcp.example.com/mcp")),
            ..RelaySettings::default()
        },
        token: token.map(Secret::from),
        client_secret: None,
    }
}

#[test]
fn a_kept_connector_joins_the_settings_and_its_token_the_vault() {
    let folder = folder("kept");
    let settings = folder.join("settings.sqlite3");
    let vault = Vault::without_keychain(&folder.join("vault"));

    let kept = keep(&settings, &vault, draft("tools", Some("tok-1")), None).expect("kept");

    assert_eq!(kept.len(), 1);
    assert_eq!(Settings::load(&settings).expect("loaded").mcp, kept);
    let token = kept[0].token_name.as_deref().expect("a token name");
    assert!(token.starts_with("connector:tools#"));
    assert_eq!(
        vault
            .get(token)
            .expect("read")
            .map(|token| token.expose().clone()),
        Some(String::from("tok-1"))
    );
    assert!(taken(&settings, "tools").expect("read"));
    assert!(!taken(&settings, "other").expect("read"));
    let _ = std::fs::remove_dir_all(folder);
}

#[test]
fn a_second_connector_of_the_same_name_is_refused_and_leaves_the_vault_as_it_was() {
    let folder = folder("taken");
    let settings = folder.join("settings.sqlite3");
    let vault = Vault::without_keychain(&folder.join("vault"));
    keep(&settings, &vault, draft("tools", Some("tok-1")), None).expect("kept");
    let names = vault.names().expect("names");

    assert_eq!(
        keep(&settings, &vault, draft("tools", Some("tok-2")), None),
        Err(Refused::Taken)
    );
    assert_eq!(vault.names().expect("names"), names);
    let _ = std::fs::remove_dir_all(folder);
}

#[test]
fn connectors_kept_at_the_same_moment_all_stay() {
    let folder = folder("together");
    let settings = folder.join("settings.sqlite3");
    let vault = Vault::without_keychain(&folder.join("vault"));
    keep(&settings, &vault, draft("first", Some("tok")), None).expect("kept");
    let names: Vec<String> = (0..8).map(|n| format!("tools-{n}")).collect();
    let together = std::sync::Barrier::new(names.len());

    std::thread::scope(|scope| {
        for name in &names {
            scope.spawn(|| {
                together.wait();
                keep(&settings, &vault, draft(name, Some("tok")), None).expect("kept");
            });
        }
    });

    let mut kept: Vec<String> = Settings::load(&settings)
        .expect("loaded")
        .mcp
        .into_iter()
        .map(|server| server.name)
        .collect();
    kept.sort();
    let mut all = names.clone();
    all.push(String::from("first"));
    all.sort();
    assert_eq!(kept, all);
    let _ = std::fs::remove_dir_all(folder);
}

#[test]
fn a_name_is_what_prefixes_tools_and_an_address_is_on_the_web() {
    for fits in ["github", "my-tools_2"] {
        assert!(name_fits(fits), "{fits}");
    }
    for refused in ["", "GitHub", "my tools", "a:b", &"a".repeat(33)] {
        assert!(!name_fits(refused), "{refused}");
    }
    assert!(address_fits("https://mcp.example.com/mcp"));
    assert!(address_fits("http://127.0.0.1:8080/mcp"));
    assert!(!address_fits("mcp.example.com"));
}

#[test]
fn a_card_offers_a_server_on_the_web_over_https_and_one_on_this_pc_over_http() {
    for fits in [
        "https://mcp.example.com/mcp",
        "http://localhost:8080/mcp",
        "http://127.0.0.1:9/mcp",
        "http://[::1]:9/mcp",
    ] {
        assert!(card_address_fits(fits), "{fits}");
    }
    for refused in [
        "http://mcp.example.com/mcp",
        "http://10.0.0.2/mcp",
        "ftp://mcp.example.com",
        "https://",
        "mcp.example.com",
    ] {
        assert!(!card_address_fits(refused), "{refused}");
    }
}

fn login(token: &str) -> Credential {
    Credential {
        issuer: String::from("https://auth.example.com"),
        token_endpoint: dotori_http::WebAddress::parse("https://auth.example.com/token")
            .expect("a web address"),
        client_id: String::from("dotori"),
        client_secret: None,
        resources: vec![String::from("https://mcp.example.com/mcp")],
        scope: None,
        access_token: Secret::from(token),
        refresh_token: None,
        expires_at_ms: None,
    }
}

fn value(vault: &Vault, name: Option<&str>) -> Option<String> {
    vault
        .get(name?)
        .expect("read")
        .map(|value| value.expose().clone())
}

#[test]
fn a_change_left_empty_keeps_the_token_and_a_typed_one_replaces_it_under_a_fresh_name() {
    let folder = folder("change-token");
    let settings = folder.join("settings.sqlite3");
    let vault = Vault::without_keychain(&folder.join("vault"));
    let kept = keep(&settings, &vault, draft("tools", Some("tok-1")), None).expect("kept");
    let first = kept[0].token_name.clone();

    let mut renamed = draft("kit", None);
    renamed.server.ask = Ask::Every;
    let changed = change(&settings, &vault, "tools", renamed, None).expect("changed");

    assert_eq!(changed.len(), 1);
    assert_eq!(changed[0].name, "kit");
    assert_eq!(changed[0].ask, Ask::Every);
    assert_eq!(changed[0].token_name, first);
    assert_eq!(value(&vault, first.as_deref()), Some(String::from("tok-1")));

    let changed =
        change(&settings, &vault, "kit", draft("kit", Some("tok-2")), None).expect("changed");

    let second = changed[0].token_name.clone();
    assert_ne!(second, first);
    assert_eq!(
        value(&vault, second.as_deref()),
        Some(String::from("tok-2"))
    );
    assert_eq!(value(&vault, first.as_deref()), None);
    assert_eq!(Settings::load(&settings).expect("loaded").mcp, changed);
    let _ = std::fs::remove_dir_all(folder);
}

#[test]
fn a_change_to_another_kept_name_or_of_a_connector_gone_meanwhile_is_refused() {
    let folder = folder("change-taken");
    let settings = folder.join("settings.sqlite3");
    let vault = Vault::without_keychain(&folder.join("vault"));
    keep(&settings, &vault, draft("tools", Some("tok-1")), None).expect("kept");
    keep(&settings, &vault, draft("kit", Some("tok-2")), None).expect("kept");
    let names = vault.names().expect("names");

    assert_eq!(
        change(
            &settings,
            &vault,
            "tools",
            draft("kit", Some("tok-3")),
            None
        ),
        Err(Refused::Taken)
    );
    assert_eq!(
        change(
            &settings,
            &vault,
            "gone",
            draft("gone", Some("tok-3")),
            None
        ),
        Err(Refused::Gone)
    );
    assert_eq!(vault.names().expect("names"), names);
    let _ = std::fs::remove_dir_all(folder);
}

#[test]
fn a_login_is_kept_while_the_addresses_and_client_stay_and_replaced_once_they_move() {
    let folder = folder("change-login");
    let settings = folder.join("settings.sqlite3");
    let vault = Vault::without_keychain(&folder.join("vault"));
    let kept = keep(&settings, &vault, draft("tools", None), Some(login("a-1"))).expect("kept");
    let first = kept[0].login.clone();
    assert!(first.is_some());

    let mut asks = draft("tools", None);
    asks.server.ask = Ask::Changes;
    assert!(!signs_in_again(&kept[0], &asks));
    let changed =
        change(&settings, &vault, "tools", asks, Some(login("ignored"))).expect("changed");
    assert_eq!(changed[0].login, first);

    let mut moved = draft("tools", None);
    moved.server.url = Some(String::from("https://other.example.com/mcp"));
    assert!(signs_in_again(&changed[0], &moved));
    let changed = change(&settings, &vault, "tools", moved, Some(login("a-2"))).expect("changed");

    let second = changed[0].login.clone();
    assert_ne!(second, first);
    assert!(value(&vault, second.as_deref()).is_some_and(|text| text.contains("a-2")));
    assert_eq!(value(&vault, first.as_deref()), None);

    let mut client = draft("tools", None);
    client.server.url = Some(String::from("https://other.example.com/mcp"));
    client.server.client_id = Some(String::from("mine"));
    assert!(signs_in_again(&changed[0], &client));
    let mut token = draft("tools", Some("tok"));
    token.server.url = Some(String::from("https://third.example.com/mcp"));
    assert!(!signs_in_again(&changed[0], &token));
    let _ = std::fs::remove_dir_all(folder);
}

#[test]
fn a_client_secret_stays_with_its_client_and_leaves_when_the_client_changes() {
    let folder = folder("change-client");
    let settings = folder.join("settings.sqlite3");
    let vault = Vault::without_keychain(&folder.join("vault"));
    let mut first = draft("tools", None);
    first.server.client_id = Some(String::from("one"));
    first.client_secret = Some(Secret::from("s-1"));
    let kept = keep(&settings, &vault, first, Some(login("a-1"))).expect("kept");
    let secret = kept[0].client_secret_name.clone();

    let mut same = draft("tools", None);
    same.server.client_id = Some(String::from("one"));
    let changed = change(&settings, &vault, "tools", same, None).expect("changed");
    assert_eq!(changed[0].client_secret_name, secret);

    let mut other = draft("tools", None);
    other.server.client_id = Some(String::from("two"));
    let changed = change(&settings, &vault, "tools", other, Some(login("a-2"))).expect("changed");
    assert_eq!(changed[0].client_secret_name, None);
    assert_eq!(value(&vault, secret.as_deref()), None);
    let _ = std::fs::remove_dir_all(folder);
}

#[test]
fn what_a_connector_kept_stays_with_its_place_and_is_dropped_once_it_moves() {
    let folder = folder("change-place");
    let settings = folder.join("settings.sqlite3");
    let vault = Vault::without_keychain(&folder.join("vault"));
    let kept = keep(&settings, &vault, draft("tools", Some("tok-1")), None).expect("kept");
    let first = kept[0].token_name.clone();

    let mut path = draft("tools", None);
    path.server.url = Some(String::from("https://mcp.example.com/v2/mcp"));
    assert!(same_place(&kept[0], &path.server));
    let changed = change(&settings, &vault, "tools", path, None).expect("changed");
    assert_eq!(
        changed[0].token_name, first,
        "another path on the same origin keeps it"
    );

    let mut moved = draft("tools", None);
    moved.server.url = Some(String::from("https://other.example.net/mcp"));
    assert!(!same_place(&changed[0], &moved.server));
    let changed = change(&settings, &vault, "tools", moved, None).expect("changed");
    assert_eq!(
        changed[0].token_name, None,
        "the token never follows to another host"
    );
    assert_eq!(value(&vault, first.as_deref()), None);

    let program = RelaySettings {
        name: String::from("tools"),
        command: Some(String::from("npx")),
        ..RelaySettings::default()
    };
    assert!(!same_place(&changed[0], &program));
    let _ = std::fs::remove_dir_all(folder);
}

#[test]
fn a_login_never_follows_a_connector_to_another_origin_and_a_new_token_takes_its_place() {
    let folder = folder("change-login-moves");
    let settings = folder.join("settings.sqlite3");
    let vault = Vault::without_keychain(&folder.join("vault"));
    let kept = keep(&settings, &vault, draft("tools", None), Some(login("a-1"))).expect("kept");
    let first = kept[0].login.clone();

    let mut moved = draft("tools", Some("tok-1"));
    moved.server.url = Some(String::from("https://elsewhere.example.net/mcp"));
    assert!(!signs_in_again(&kept[0], &moved));
    let changed = change(&settings, &vault, "tools", moved, None).expect("changed");
    assert_eq!(
        changed[0].login, None,
        "the old origin's login is not sent to the new one"
    );
    assert_eq!(value(&vault, first.as_deref()), None);
    assert!(changed[0].token_name.is_some());

    let kept = change(
        &settings,
        &vault,
        "tools",
        draft("tools", None),
        Some(login("a-2")),
    )
    .expect("changed");
    assert!(kept[0].login.is_some());
    let changed = change(
        &settings,
        &vault,
        "tools",
        draft("tools", Some("tok-2")),
        None,
    )
    .expect("changed");
    assert_eq!(
        changed[0].login, None,
        "a typed token is what the connector sends"
    );
    let _ = std::fs::remove_dir_all(folder);
}

#[test]
fn a_program_is_the_same_place_only_with_the_same_arguments() {
    let program = |args: &[&str]| RelaySettings {
        name: String::from("tools"),
        command: Some(String::from("npx")),
        args: args.iter().map(|arg| (*arg).to_owned()).collect(),
        ..RelaySettings::default()
    };
    assert!(same_place(
        &program(&["-y", "@a/server"]),
        &program(&["-y", "@a/server"])
    ));
    assert!(!same_place(
        &program(&["-y", "@a/server"]),
        &program(&["-y", "@b/other"])
    ));
}
