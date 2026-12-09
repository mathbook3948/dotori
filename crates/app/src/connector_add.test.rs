use super::*;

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
