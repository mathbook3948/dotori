use std::path::PathBuf;
use std::sync::Arc;

use dotori_connectors::channel::app::AddConnector;
use dotori_connectors::channel::app::ChangeConnector;
use dotori_link::window::ConnectorField;
use dotori_link::window::ConnectorItem;
use dotori_link::window::ConnectorTone;
use dotori_mcp::oauth::Credential;
use dotori_mcp::relay::State;
use dotori_mcp::relay::Trouble;
use dotori_secret::Secret;

use super::*;
use crate::home::Home;
use crate::pc_store::PcStore;
use crate::pc_store::Relayer;
use crate::script_connectors::ConnectorMeta;
use crate::script_connectors::Draft as ScriptDraft;
use crate::script_connectors::ScriptConnectors;
use crate::script_connectors::file;
use crate::settings::RelayPart;
use crate::settings::RelaySettings;
use crate::vault::Vault;

struct TestEnv {
    settings: PathBuf,
    vault: Arc<Vault>,
    store: PcStore,
    scripts: Arc<ScriptConnectors>,
    icons: PathBuf,
    logins: Logins,
}

fn env() -> TestEnv {
    let root = dotori_testing::folder("worded-connectors");
    let home = Home { root: root.clone() };
    let settings = home.settings();
    let vault = Arc::new(Vault::without_keychain(&root.join("vault")));
    let store = PcStore::new(&home);
    let scripts = ScriptConnectors::of(&home);
    let icons = home.connector_icons();
    TestEnv {
        settings,
        vault,
        store,
        scripts,
        icons,
        logins: Logins::new(&crate::settings::pages::Pages::new(&home)),
    }
}

fn save_script(env: &TestEnv, name: &str, code: &str, approve: bool) -> String {
    let meta = ConnectorMeta {
        name: name.to_owned(),
        description: format!("{name} helper"),
        hosts: vec![format!("api.{name}.example")],
        vault_names: Vec::new(),
        tools: vec![file::ToolDef {
            name: String::from("list"),
            description: String::from("List items"),
            read_only: true,
            input: serde_json::json!({ "type": "object", "properties": {} }),
        }],
    };
    let source = file::format(&meta, code);
    let draft = ScriptDraft {
        name: name.to_owned(),
        meta,
        source,
        base_hash: None,
    };
    let grant = draft.grant_name();
    env.scripts.save(&draft, 1000).expect("script saved");
    if approve {
        grants::allow_connector(&env.vault, &grant).expect("granted");
    }
    grant
}

fn sample_login(token: &str) -> Credential {
    Credential {
        issuer: String::from("https://auth.example.com"),
        token_endpoint: dotori_http::WebAddress::parse("https://auth.example.com/token")
            .expect("web address"),
        client_id: String::from("dotori"),
        client_secret: None,
        resources: vec![String::from("https://mcp.notion.com/mcp")],
        scope: None,
        access_token: Secret::from(token),
        refresh_token: None,
        expires_at_ms: None,
    }
}

#[test]
fn lists_mcp_script_broken_and_filters_taken_presets() {
    let env = env();
    Settings::change_part(&env.settings, "mcp", |settings| {
        settings.mcp = vec![
            RelaySettings {
                name: String::from("github"),
                url: Some(String::from("https://api.githubcopilot.com/mcp/")),
                ask: Ask::Auto,
                token_name: Some(String::from("connector:github#1")),
                ..RelaySettings::default()
            },
            RelaySettings {
                name: String::from("local"),
                command: Some(String::from("npx")),
                args: vec![String::from("-y"), String::from("@acme/mcp")],
                ask: Ask::Every,
                ..RelaySettings::default()
            },
            RelaySettings {
                name: String::from("suite"),
                parts: vec![
                    RelayPart {
                        name: String::from("docs"),
                        url: String::from("https://suite.example.com/docs"),
                    },
                    RelayPart {
                        name: String::from("mail"),
                        url: String::from("https://suite.example.com/mail"),
                    },
                ],
                ask: Ask::Changes,
                ..RelaySettings::default()
            },
        ];
    })
    .expect("settings saved");

    connector_states::write(
        &env.store,
        Relayer::Daemon,
        &[
            (String::from("github"), State::Failed(Trouble::Refused(401))),
            (String::from("suite_docs"), State::Failed(Trouble::Late)),
            (String::from("suite_mail"), State::NeedsLogin),
        ],
    );

    save_script(&env, "gmail", "async function call() { return 1; }", true);
    save_script(&env, "linear", "async function call() { return 2; }", false);
    save_script(&env, "github", "async function call() { return 3; }", true);
    let broken_dir = env.scripts.folder();
    std::fs::create_dir_all(broken_dir).expect("connectors dir");
    std::fs::write(broken_dir.join("exa.js"), "not valid metadata").expect("broken script");

    let list = listed(&env.settings, &env.vault, &env.store, &env.scripts, None);
    assert_eq!(list.mcp_asks.len(), 4);
    assert_eq!(list.script_asks.len(), 3);
    assert_eq!(list.empty, words().settings.connectors_empty);
    assert_eq!(list.no_match, words().settings.no_match);
    assert!(list.note.is_none());

    let github = list
        .items
        .iter()
        .find(|item| matches!(item, ConnectorItem::Mcp { name, .. } if name == "github"))
        .expect("github mcp");
    assert!(matches!(
        github,
        ConnectorItem::Mcp {
            id,
            location,
            by_program: false,
            has_token: true,
            asks_token: true,
            token_page: Some(page),
            icon: Some(icon),
            status: Some(ConnectorStatus { tone: ConnectorTone::Danger, needs_login: false, .. }),
            ..
        } if id == "mcp:github"
            && location == "https://api.githubcopilot.com/mcp/"
            && page == "https://github.com/settings/tokens"
            && icon == "connector:github"
    ));

    let local = list
        .items
        .iter()
        .find(|item| matches!(item, ConnectorItem::Mcp { name, .. } if name == "local"))
        .expect("local mcp");
    assert!(matches!(
        local,
        ConnectorItem::Mcp {
            location,
            by_program: true,
            program,
            args,
            icon: None,
            status: None,
            ..
        } if location == "npx -y @acme/mcp" && program == "npx" && args == "-y @acme/mcp"
    ));

    let suite = list
        .items
        .iter()
        .find(|item| matches!(item, ConnectorItem::Mcp { name, .. } if name == "suite"))
        .expect("suite mcp");
    assert!(matches!(
        suite,
        ConnectorItem::Mcp {
            location,
            multi_part: true,
            status: Some(ConnectorStatus { tone: ConnectorTone::Warn, needs_login: true, .. }),
            ..
        } if location == "docs, mail"
    ));

    let gmail = list
        .items
        .iter()
        .find(|item| matches!(item, ConnectorItem::Script { name, .. } if name == "gmail"))
        .expect("gmail script");
    assert!(matches!(
        gmail,
        ConnectorItem::Script {
            id,
            hosts,
            status: None,
            ..
        } if id == "script:gmail" && hosts == "api.gmail.example"
    ));

    let linear = list
        .items
        .iter()
        .find(|item| matches!(item, ConnectorItem::Script { name, .. } if name == "linear"))
        .expect("linear script");
    assert!(matches!(
        linear,
        ConnectorItem::Script {
            status: Some(ConnectorStatus {
                tone: ConnectorTone::Warn,
                needs_login: false,
                ..
            }),
            ..
        }
    ));

    let conflict = list
        .items
        .iter()
        .find(|item| matches!(item, ConnectorItem::Script { name, .. } if name == "github"))
        .expect("conflicting script");
    assert!(matches!(
        conflict,
        ConnectorItem::Script {
            status: Some(ConnectorStatus {
                tone: ConnectorTone::Danger,
                needs_login: false,
                ..
            }),
            ..
        }
    ));

    let broken = list
        .items
        .iter()
        .find(|item| matches!(item, ConnectorItem::Broken { name, .. } if name == "exa"))
        .expect("broken script");
    assert!(matches!(
        broken,
        ConnectorItem::Broken { id, status, .. }
            if id == "broken:exa" && status == words().settings.connector_broken
    ));

    let preset_ids: Vec<&str> = list
        .presets
        .iter()
        .map(|preset| preset.id.as_str())
        .collect();
    assert!(!preset_ids.contains(&"github"), "taken by mcp");
    assert!(!preset_ids.contains(&"linear"), "taken by script");
    assert!(!preset_ids.contains(&"exa"), "taken by broken script");
    assert!(preset_ids.contains(&"notion"));
    assert!(preset_ids.contains(&"context7"));

    let notion = list
        .presets
        .iter()
        .find(|preset| preset.id == "notion")
        .expect("notion preset");
    assert!(notion.pc_only);
    assert_eq!(notion.token_page, None);
    assert_eq!(notion.ask, "auto");

    let context7 = list
        .presets
        .iter()
        .find(|preset| preset.id == "context7")
        .expect("context7 preset");
    assert!(!context7.pc_only);
    assert_eq!(
        context7.token_page.as_deref(),
        Some("https://context7.com/dashboard")
    );
    assert_eq!(context7.ask, "never");
}

#[test]
fn adds_token_preset_custom_url_and_program_and_refuses_invalid_or_oauth_presets() {
    let env = env();

    let oauth_refused = add_mcp(
        &env.settings,
        &env.vault,
        &env.store,
        &env.scripts,
        &env.logins,
        &AddConnector {
            preset: Some(String::from("notion")),
            name: String::from("notion"),
            by_program: false,
            address: String::from("https://mcp.notion.com/mcp"),
            program: String::new(),
            args: String::new(),
            token: Secret::new(String::new()),
            ask: String::from("auto"),
            client_id: String::new(),
            client_secret: Secret::default(),
            signs_in: false,
        },
    );
    assert_eq!(
        oauth_refused.note,
        Some(ConnectorNote {
            item: Some(String::from(ADD_ITEM)),
            field: None,
            text: String::from(words().settings.connector_login_on_pc),
        })
    );
    assert!(oauth_refused.items.is_empty());

    let missing_token = add_mcp(
        &env.settings,
        &env.vault,
        &env.store,
        &env.scripts,
        &env.logins,
        &AddConnector {
            preset: Some(String::from("github")),
            name: String::from("github"),
            by_program: false,
            address: String::from("https://api.githubcopilot.com/mcp/"),
            program: String::new(),
            args: String::new(),
            token: Secret::new(String::from("   ")),
            ask: String::from("auto"),
            client_id: String::new(),
            client_secret: Secret::default(),
            signs_in: false,
        },
    );
    assert_eq!(
        missing_token.note.as_ref().and_then(|note| note.field),
        Some(ConnectorField::Token)
    );

    let added_preset = add_mcp(
        &env.settings,
        &env.vault,
        &env.store,
        &env.scripts,
        &env.logins,
        &AddConnector {
            preset: Some(String::from("github")),
            name: String::from(" GitHub "),
            by_program: false,
            address: String::from("https://api.githubcopilot.com/mcp/"),
            program: String::new(),
            args: String::new(),
            token: Secret::new(String::from("ghp-123")),
            ask: String::from("auto"),
            client_id: String::new(),
            client_secret: Secret::default(),
            signs_in: false,
        },
    );
    assert!(added_preset.note.is_none());
    assert_eq!(added_preset.items.len(), 1);

    let dup = add_mcp(
        &env.settings,
        &env.vault,
        &env.store,
        &env.scripts,
        &env.logins,
        &AddConnector {
            preset: None,
            name: String::from("github"),
            by_program: false,
            address: String::from("https://other.example.com/mcp"),
            program: String::new(),
            args: String::new(),
            token: Secret::new(String::new()),
            ask: String::from("never"),
            client_id: String::new(),
            client_secret: Secret::default(),
            signs_in: false,
        },
    );
    assert_eq!(
        dup.note.as_ref().and_then(|note| note.field),
        Some(ConnectorField::Name)
    );

    let bad_name = add_mcp(
        &env.settings,
        &env.vault,
        &env.store,
        &env.scripts,
        &env.logins,
        &AddConnector {
            preset: None,
            name: String::from("bad name!"),
            by_program: false,
            address: String::from("https://other.example.com/mcp"),
            program: String::new(),
            args: String::new(),
            token: Secret::new(String::new()),
            ask: String::from("never"),
            client_id: String::new(),
            client_secret: Secret::default(),
            signs_in: false,
        },
    );
    assert_eq!(
        bad_name.note.as_ref().and_then(|note| note.field),
        Some(ConnectorField::Name)
    );

    let bad_address = add_mcp(
        &env.settings,
        &env.vault,
        &env.store,
        &env.scripts,
        &env.logins,
        &AddConnector {
            preset: None,
            name: String::from("custom"),
            by_program: false,
            address: String::from("mcp.example.com"),
            program: String::new(),
            args: String::new(),
            token: Secret::new(String::new()),
            ask: String::from("never"),
            client_id: String::new(),
            client_secret: Secret::default(),
            signs_in: false,
        },
    );
    assert_eq!(
        bad_address.note.as_ref().and_then(|note| note.field),
        Some(ConnectorField::Where)
    );

    let added_url = add_mcp(
        &env.settings,
        &env.vault,
        &env.store,
        &env.scripts,
        &env.logins,
        &AddConnector {
            preset: None,
            name: String::from("custom"),
            by_program: false,
            address: String::from("https://mcp.example.com/mcp"),
            program: String::new(),
            args: String::new(),
            token: Secret::new(String::new()),
            ask: String::from("changes"),
            client_id: String::new(),
            client_secret: Secret::default(),
            signs_in: false,
        },
    );
    assert!(added_url.note.is_none());

    let added_prog = add_mcp(
        &env.settings,
        &env.vault,
        &env.store,
        &env.scripts,
        &env.logins,
        &AddConnector {
            preset: None,
            name: String::from("cli"),
            by_program: true,
            address: String::new(),
            program: String::from("npx"),
            args: String::from("-y mcp-server"),
            token: Secret::new(String::from("cli-tok")),
            ask: String::from("every"),
            client_id: String::new(),
            client_secret: Secret::default(),
            signs_in: false,
        },
    );
    assert!(added_prog.note.is_none());
    assert_eq!(added_prog.items.len(), 3);
}

#[test]
fn edits_mcp_connectors_and_protects_active_oauth_logins_and_multi_part_servers() {
    let env = env();

    let added = add_mcp(
        &env.settings,
        &env.vault,
        &env.store,
        &env.scripts,
        &env.logins,
        &AddConnector {
            preset: Some(String::from("github")),
            name: String::from("github"),
            by_program: false,
            address: String::from("https://api.githubcopilot.com/mcp/"),
            program: String::new(),
            args: String::new(),
            token: Secret::new(String::from("tok-1")),
            ask: String::from("auto"),
            client_id: String::new(),
            client_secret: Secret::default(),
            signs_in: false,
        },
    );
    assert!(added.note.is_none());
    let first_token = Settings::load(&env.settings).expect("loaded").mcp[0]
        .token_name
        .clone()
        .expect("token name");

    let kept_token = change_mcp(
        &env.settings,
        &env.vault,
        &env.store,
        &env.scripts,
        &env.logins,
        &ChangeConnector {
            was: String::from("github"),
            name: String::from("github"),
            by_program: false,
            address: String::from("https://api.githubcopilot.com/mcp/v2"),
            program: String::new(),
            args: String::new(),
            token: Secret::new(String::new()),
            client_id: String::new(),
            client_secret: Secret::new(String::new()),
            ask: String::from("every"),
            signs_in: false,
        },
    );
    assert!(kept_token.note.is_none());
    assert_eq!(
        Settings::load(&env.settings).expect("loaded").mcp[0]
            .token_name
            .as_deref(),
        Some(first_token.as_str())
    );

    let replaced_token = change_mcp(
        &env.settings,
        &env.vault,
        &env.store,
        &env.scripts,
        &env.logins,
        &ChangeConnector {
            was: String::from("github"),
            name: String::from("gh"),
            by_program: false,
            address: String::from("https://api.githubcopilot.com/mcp/v2"),
            program: String::new(),
            args: String::new(),
            token: Secret::new(String::from("tok-2")),
            client_id: String::new(),
            client_secret: Secret::new(String::new()),
            ask: String::from("changes"),
            signs_in: false,
        },
    );
    assert!(replaced_token.note.is_none());
    let second_token = Settings::load(&env.settings).expect("loaded").mcp[0]
        .token_name
        .clone()
        .expect("new token");
    assert_ne!(second_token, first_token);
    assert_eq!(
        env.vault
            .get(&second_token)
            .expect("read")
            .map(|v| v.expose().clone()),
        Some(String::from("tok-2"))
    );
    assert_eq!(env.vault.get(&first_token).expect("old removed"), None);

    connector_add::keep(
        &env.settings,
        &env.vault,
        Draft {
            server: RelaySettings {
                name: String::from("notion"),
                url: Some(String::from("https://mcp.notion.com/mcp")),
                ask: Ask::Auto,
                ..RelaySettings::default()
            },
            token: None,
            client_secret: None,
        },
        Some(sample_login("oauth-1")),
    )
    .expect("oauth kept");

    let wiped_login = change_mcp(
        &env.settings,
        &env.vault,
        &env.store,
        &env.scripts,
        &env.logins,
        &ChangeConnector {
            was: String::from("notion"),
            name: String::from("notion"),
            by_program: false,
            address: String::from("https://other.example.com/mcp"),
            program: String::new(),
            args: String::new(),
            token: Secret::new(String::new()),
            client_id: String::new(),
            client_secret: Secret::new(String::new()),
            ask: String::from("auto"),
            signs_in: false,
        },
    );
    assert_eq!(
        wiped_login.note,
        Some(ConnectorNote {
            item: Some(mcp_id("notion")),
            field: None,
            text: String::from(words().settings.connector_login_on_pc),
        })
    );
    let notion_after = Settings::load(&env.settings)
        .expect("loaded")
        .mcp
        .into_iter()
        .find(|s| s.name == "notion")
        .expect("notion kept");
    assert!(notion_after.login.is_some());
    assert_eq!(
        notion_after.url.as_deref(),
        Some("https://mcp.notion.com/mcp")
    );

    connector_add::keep(
        &env.settings,
        &env.vault,
        Draft {
            server: RelaySettings {
                name: String::from("suite"),
                parts: vec![
                    RelayPart {
                        name: String::from("docs"),
                        url: String::from("https://suite.example.com/docs"),
                    },
                    RelayPart {
                        name: String::from("mail"),
                        url: String::from("https://suite.example.com/mail"),
                    },
                ],
                ask: Ask::Auto,
                ..RelaySettings::default()
            },
            token: None,
            client_secret: None,
        },
        Some(sample_login("suite-oauth")),
    )
    .expect("suite kept");

    let edited_suite = change_mcp(
        &env.settings,
        &env.vault,
        &env.store,
        &env.scripts,
        &env.logins,
        &ChangeConnector {
            was: String::from("suite"),
            name: String::from("work-suite"),
            by_program: false,
            address: String::new(),
            program: String::new(),
            args: String::new(),
            token: Secret::new(String::new()),
            client_id: String::new(),
            client_secret: Secret::new(String::new()),
            ask: String::from("every"),
            signs_in: false,
        },
    );
    assert!(edited_suite.note.is_none());
    let suite_after = Settings::load(&env.settings)
        .expect("loaded")
        .mcp
        .into_iter()
        .find(|s| s.name == "work-suite")
        .expect("renamed suite");
    assert_eq!(suite_after.parts.len(), 2);
    assert!(suite_after.login.is_some());
    assert_eq!(suite_after.ask, Ask::Every);
}

#[test]
fn removes_mcp_and_script_connectors_and_cleans_up_grants_properly() {
    let env = env();

    add_mcp(
        &env.settings,
        &env.vault,
        &env.store,
        &env.scripts,
        &env.logins,
        &AddConnector {
            preset: None,
            name: String::from("custom"),
            by_program: false,
            address: String::from("https://mcp.example.com/mcp"),
            program: String::new(),
            args: String::new(),
            token: Secret::new(String::from("tok-1")),
            ask: String::from("auto"),
            client_id: String::new(),
            client_secret: Secret::default(),
            signs_in: false,
        },
    );
    let token_name = Settings::load(&env.settings).expect("loaded").mcp[0]
        .token_name
        .clone()
        .expect("token name");

    let after_remove = remove_mcp(
        &env.settings,
        &env.vault,
        &env.store,
        &env.scripts,
        "custom",
    );
    assert!(after_remove.note.is_none());
    assert!(after_remove.items.is_empty());
    assert_eq!(env.vault.get(&token_name).expect("read"), None);

    let solo_grant = save_script(
        &env,
        "solo",
        "async function call() { return 'solo'; }",
        true,
    );
    assert!(grants::connector_granted(&env.vault, &solo_grant).expect("check"));

    let rejected_ask = set_script_ask(
        &env.settings,
        &env.vault,
        &env.store,
        &env.scripts,
        "solo",
        "never",
    );
    assert!(rejected_ask.note.is_some());

    let updated_ask = set_script_ask(
        &env.settings,
        &env.vault,
        &env.store,
        &env.scripts,
        "solo",
        "every",
    );
    assert!(updated_ask.note.is_none());
    assert!(matches!(
        &updated_ask.items[0],
        ConnectorItem::Script { name, ask, .. } if name == "solo" && ask == "every"
    ));

    let after_solo = remove_script(&env.settings, &env.vault, &env.store, &env.scripts, "solo");
    assert!(after_solo.note.is_none());
    assert!(after_solo.items.is_empty());
    assert!(!grants::connector_granted(&env.vault, &solo_grant).expect("grant removed"));

    let shared_code = "async function call() { return 'shared'; }";
    let grant_a = save_script(&env, "alpha", shared_code, true);
    let grant_b = save_script(&env, "beta", shared_code, true);
    assert!(grants::connector_granted(&env.vault, &grant_a).expect("a granted"));
    assert!(grants::connector_granted(&env.vault, &grant_b).expect("b granted"));
    remove_script(&env.settings, &env.vault, &env.store, &env.scripts, "alpha");
    assert!(!grants::connector_granted(&env.vault, &grant_a).expect("a removed"));
    assert!(grants::connector_granted(&env.vault, &grant_b).expect("b kept"));

    let broken_dir = env.scripts.folder();
    std::fs::write(broken_dir.join("broken_one.js"), "not valid").expect("broken");
    let after_broken = remove_script(
        &env.settings,
        &env.vault,
        &env.store,
        &env.scripts,
        "broken_one",
    );
    assert!(after_broken.note.is_none());
    assert!(!after_broken.items.iter().any(|item| matches!(
        item,
        ConnectorItem::Broken { name, .. } if name == "broken_one"
    )));
}

#[test]
fn resolves_connector_icons_with_picture_precedence_and_due_state() {
    let env = env();
    Settings::change_part(&env.settings, "mcp", |settings| {
        settings.mcp = vec![
            RelaySettings {
                name: String::from("both"),
                url: Some(String::from("https://both.example.com/mcp")),
                ..RelaySettings::default()
            },
            RelaySettings {
                name: String::from("due"),
                url: Some(String::from("https://due.example.com/mcp")),
                ..RelaySettings::default()
            },
            RelaySettings {
                name: String::from("prog"),
                command: Some(String::from("my-mcp")),
                ..RelaySettings::default()
            },
        ];
    })
    .expect("settings saved");

    let picture_url = String::from("https://cdn.example.com/both.png");
    connector_states::write(
        &env.store,
        Relayer::Daemon,
        &[(
            String::from("both"),
            State::Connected {
                tools: 2,
                icon: Some(picture_url.clone()),
            },
        )],
    );

    std::fs::create_dir_all(&env.icons).expect("icons dir");
    let pic_source = Source::Picture(picture_url.clone());
    let site_source = Source::Site(String::from("https://both.example.com"));
    std::fs::write(
        site_icons::path(&env.icons, &pic_source).expect("pic path"),
        b"PIC-PNG",
    )
    .expect("pic written");
    std::fs::write(
        site_icons::path(&env.icons, &site_source).expect("site path"),
        b"SITE-PNG",
    )
    .expect("site written");

    let resolved = icons(&env.settings, &env.store, &env.icons);
    assert_eq!(resolved.len(), 2);

    let both = resolved
        .iter()
        .find(|icon| icon.site == "connector:both")
        .expect("both icon");
    assert!(!both.reading);
    assert_eq!(
        both.picture.as_deref(),
        Some(STANDARD.encode(b"PIC-PNG").as_str())
    );

    let due = resolved
        .iter()
        .find(|icon| icon.site == "connector:due")
        .expect("due icon");
    assert!(due.reading);
    assert_eq!(due.picture, None);

    let srcs = sources(&env.settings, &env.store);
    assert!(srcs.contains(&pic_source));
    assert!(srcs.contains(&site_source));
    assert!(srcs.contains(&Source::Site(String::from("https://due.example.com"))));
}
