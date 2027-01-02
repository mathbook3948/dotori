use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::AtomicUsize;
use std::sync::atomic::Ordering;
use std::time::Duration;

use dotori_connectors::channel::app::AppChannel;
use dotori_connectors::peer::Peer;
use dotori_connectors::peer::hub::Heard;
use dotori_connectors::peer::hub::Hub;
use dotori_connectors::peer::hub::HubConfig;
use dotori_connectors::peer::hub::Keep;
use dotori_connectors::peer::hub::KeptInMemory;
use dotori_connectors::peer::lease::Keeper;
use dotori_connectors::tool::basic::BasicTools;
use dotori_connectors::tool::basic::Commands;
use dotori_core::BoxFuture;
use dotori_core::conversation::Entry;
use dotori_core::conversation::ThreadRef;
use dotori_core::id::ChannelId;
use dotori_core::id::ExternalMessageId;
use dotori_core::id::ExternalUserId;
use dotori_core::message::Address;
use dotori_core::message::Content;
use dotori_core::message::Message;
use dotori_core::message::Place;
use dotori_core::message::Role;
use dotori_core::message::Sender;
use dotori_core::tool::ToolCall;
use dotori_core::tool::ToolCallId;
use dotori_core::tool::ToolError;
use dotori_core::tool::ToolOutput;
use dotori_core::tool::ToolSpec;
use dotori_core::tool::Toolbox;
use dotori_link::Identity;
use dotori_mcp::fetch::WebAnswer;
use dotori_mcp::fetch::WebRequest;
use dotori_mcp::routine::Web;
use dotori_mcp::routine::WebFuture;
use dotori_mcp::tls::NoTls;
use dotori_reach::Reach;
use serde_json::Value;
use serde_json::json;

use crate::asked;
use crate::confirm::Asking;
use crate::grants;
use crate::home::Home;
use crate::judge::Ground;
use crate::main_session::Linked;
use crate::pc_store::PcStore;
use crate::pc_tools::PcTools;
use crate::pc_tools::tests::no_parser;
use crate::room_cards::RoomCards;
use crate::script_connectors::ScriptConnectors;
use crate::secrets;
use crate::settings::Ask;
use crate::settings::Asked;
use crate::settings::RelaySettings;
use crate::settings::Settings;
use crate::vault::Vault;

use super::ADD;
use super::ConnectorTools;
use super::EDIT;
use super::LIST;
use super::OwnerTurn;
use super::READ;
use super::REMOVE;
use super::ReloadScope;
use super::shown;

struct Nothing;

impl Toolbox for Nothing {
    fn specs(&self) -> Vec<ToolSpec> {
        Vec::new()
    }

    fn run(&self, _call: ToolCall) -> BoxFuture<'_, Result<ToolOutput, ToolError>> {
        Box::pin(async move { Ok(ToolOutput::from("ok")) })
    }
}

struct StaticWeb(String);

impl Web for StaticWeb {
    fn send(&self, _request: WebRequest) -> WebFuture<'_> {
        let body = self.0.clone();
        Box::pin(async move {
            Ok(WebAnswer {
                status: 200,
                headers: Vec::new(),
                body,
                elsewhere: None,
            })
        })
    }
}

struct Harness {
    home: Home,
    tools: ConnectorTools,
    vault: Arc<Vault>,
    asking: Arc<Asking>,
    reloads: Arc<AtomicUsize>,
    all_reloads: Arc<AtomicUsize>,
    lines: tokio::sync::broadcast::Receiver<dotori_connectors::channel::app::Published>,
    owner: OwnerTurn,
}

fn owner_entry(role: Role) -> Entry {
    Entry::Heard {
        thread: ThreadRef::new(0),
        message: Message {
            id: ExternalMessageId::new("m"),
            address: Address {
                channel: ChannelId::parse("app").expect("valid"),
                place: Place::new("main"),
            },
            sender: Sender {
                id: ExternalUserId::new("u"),
                name: String::from("owner"),
                role,
            },
            content: Content::parse("manage connectors").expect("non-empty"),
            audience: None,
            at: None,
            host: None,
            pc: None,
        },
    }
}

fn pc_tools(folder: &Path) -> PcTools {
    let basic = BasicTools {
        edits: Default::default(),
        documents: no_parser(),
        folder: folder.to_path_buf(),
        limit: Duration::from_secs(20),
        patience: Duration::from_secs(30),
        commands: Commands::default(),
        hidden_env: Vec::new(),
        reach: Reach::here(None),
        sandbox: None,
        vault: None,
    };
    let ground = Ground::new(Reach::here(None), folder.to_path_buf());
    PcTools::new(basic, ground, String::from("desk"))
}

async fn attic_has_notes(tools: &Arc<PcTools>) {
    let keep = Arc::new(KeptInMemory::default());
    let attic = "ab".repeat(32);
    keep.edit_book(&mut |book| {
        book.approve(Peer {
            device: String::from("attic"),
            name: String::from("Attic"),
            public_key: attic.clone(),
            address: None,
            since: 1,
            heard: 1,
            window: false,
        })
    })
    .expect("approved");
    let (hub, _) = Hub::start(HubConfig {
        identity: Identity::generate().expect("key"),
        device: String::from("desk"),
        name: String::from("desk"),
        address: None,
        listen: None,
        keep,
    })
    .await
    .expect("started");
    let own = hub.own().to_owned();
    let keeper = Keeper::start(Arc::clone(&hub), own.clone(), &["main"]);
    tools.link(Linked { hub, keeper, own });
    tools.hear(&Heard {
        public_key: attic,
        device: String::from("attic"),
        line: 0,
        message: json!({ "kind": "pc_connectors", "pc_connectors": [{
            "name": "notes", "ask": "every", "made": "m",
            "tools": [{ "name": "notes__add", "description": "Adds.", "input_schema": "{}" }],
        }] }),
    });
}

fn harness(tag: &str) -> Harness {
    let dir = dotori_testing::folder(tag);
    let home = Home::closed(dir.clone()).expect("home");
    let vault = Arc::new(Vault::without_keychain(&dir));
    let connectors = ScriptConnectors::of(&home);
    let store = PcStore::new(&home);
    let (app, _) = AppChannel::bind().expect("bound");
    let app = Arc::new(app);
    let asking = Arc::new(Asking::new(
        Asked::default(),
        Arc::new(Nothing),
        Arc::clone(&app),
        RoomCards::new(Arc::clone(&app)).0,
    ));
    let reloads = Arc::new(AtomicUsize::new(0));
    let all_reloads = Arc::new(AtomicUsize::new(0));
    let reloads_ref = Arc::clone(&reloads);
    let all_reloads_ref = Arc::clone(&all_reloads);
    let reload = Arc::new(move |scope: ReloadScope| {
        reloads_ref.fetch_add(1, Ordering::SeqCst);
        if scope == ReloadScope::All {
            all_reloads_ref.fetch_add(1, Ordering::SeqCst);
        }
        Box::pin(async {}) as BoxFuture<'static, ()>
    });
    let tools = ConnectorTools {
        connectors,
        settings: home.settings(),
        vault: Arc::clone(&vault),
        store,
        asking: Arc::clone(&asking),
        web: Arc::new(StaticWeb(String::from(r#"{"status":"ok"}"#))),
        tls: Arc::new(NoTls),
        reload,
        pcs: Arc::new(pc_tools(&dir)),
    };
    let owner = OwnerTurn::default();
    owner.heard(None, &[owner_entry(Role::Owner)]);
    Harness {
        home,
        tools,
        vault,
        asking,
        reloads,
        all_reloads,
        lines: app.published(),
        owner,
    }
}

fn call(name: &str, input: Value) -> ToolCall {
    ToolCall {
        id: ToolCallId::new("c"),
        name: String::from(name),
        input: input.to_string(),
    }
}

impl Harness {
    async fn ask(&mut self, name: &str, input: Value) -> (u64, Value) {
        let waits = self
            .tools
            .run(&self.owner, call(name, input))
            .await
            .expect("card opens");
        assert!(waits.waits_for_owner, "{}", waits.text);
        loop {
            let published = tokio::time::timeout(Duration::from_secs(5), self.lines.recv())
                .await
                .expect("in time")
                .expect("published");
            if let Ok(dotori_link::window::ToWindow::Ask { id, input, .. }) =
                serde_json::from_str(&published.line)
            {
                return (id, serde_json::from_str(&input).expect("card fields"));
            }
        }
    }

    async fn decide(&self, id: u64, ok: bool) -> String {
        self.asking.decide(id, ok).await.expect("waiting").text
    }
}

#[tokio::test]
async fn add_edit_list_read_and_remove_script_connector_through_approval_cards() {
    let mut h = harness("sc-chat-flow");
    secrets::keep(
        &h.vault,
        "mail_pw",
        "super-secret-value-123",
        crate::secrets::Terms {
            hosts: &[String::from("api.mail.example")],
            id: None,
            commands: false,
        },
    )
    .expect("secret kept");

    let non_owner = OwnerTurn::default();
    non_owner.heard(None, &[owner_entry(Role::Other)]);
    let err = h
        .tools
        .run(
            &non_owner,
            call(
                ADD,
                json!({
                    "name": "mail",
                    "description": "Mail API",
                    "hosts": ["api.mail.example"],
                    "tools": [{ "name": "inbox", "description": "Read inbox", "readOnly": true }],
                    "code": "async function call() { return {}; }"
                }),
            ),
        )
        .await
        .expect_err("non-owner cannot add connector");
    assert!(!err.detail.is_empty());

    let write_test_err = h
        .tools
        .run(
            &h.owner,
            call(
                ADD,
                json!({
                    "name": "mail",
                    "description": "Mail API",
                    "hosts": ["api.mail.example"],
                    "tools": [{ "name": "send", "description": "Send mail", "readOnly": false }],
                    "code": "async function call() { return {}; }",
                    "test": { "tool": "send", "input": {} }
                }),
            ),
        )
        .await
        .expect_err("write tool trial must be rejected");
    assert!(write_test_err.detail.contains("readOnly: true"));

    let (id, fields) = h
        .ask(
            ADD,
            json!({
                "name": "mail",
                "description": "Mail API",
                "hosts": ["api.mail.example"],
                "secrets": ["mail_pw"],
                "tools": [
                    { "name": "inbox", "description": "Read inbox", "readOnly": true },
                    { "name": "send", "description": "Send mail", "readOnly": false }
                ],
                "code": "async function call(t, i, { fetch, vault }) { const r = await fetch('https://api.mail.example/inbox', { headers: { Authorization: 'Bearer ' + vault('mail_pw').secret() } }); return await r.json(); }",
                "test": { "tool": "inbox", "input": {} }
            }),
        )
        .await;
    assert_eq!(fields[shown::NAME], "mail");
    assert_eq!(fields[shown::ACCESS], super::access::READ_WRITE);
    assert_eq!(fields[shown::SECRETS], json!(["mail_pw"]));
    assert!(fields.get("connector_test").is_none());
    assert!(fields.get("connector_tools").is_none());
    let (shown_pairs, _) = asked::asked_fields(ADD, &fields.to_string(), true);
    assert!(
        shown_pairs.iter().all(|(_, value)| {
            !value.contains("async function call")
                && !value.contains("Read inbox")
                && !value.contains("Send mail")
        }),
        "hidden card fields and LLM tool docstrings must stay off the card: {shown_pairs:?}"
    );
    assert!(h.tools.connectors.get("mail").expect("get").is_none());

    let added = h.decide(id, true).await;
    assert!(added.contains("Added script connector `mail`"), "{added}");
    assert!(added.contains("\"status\": \"ok\""), "{added}");
    assert_eq!(h.reloads.load(Ordering::SeqCst), 1);

    let first_connector = h.tools.connectors.get("mail").expect("get").expect("saved");
    let first_grant = first_connector.grant_name.clone();
    assert!(grants::connector_granted(&h.vault, &first_grant).expect("granted"));

    let listed = h
        .tools
        .run(&h.owner, call(LIST, json!({})))
        .await
        .expect("list")
        .text;
    assert!(
        listed.contains("mail [script, active, ask: auto]"),
        "{listed}"
    );
    assert!(listed.contains("mail__inbox (read-only)"), "{listed}");
    assert!(listed.contains("mail__send (write)"), "{listed}");

    let source = h
        .tools
        .run(&h.owner, call(READ, json!({ "name": "mail" })))
        .await
        .expect("read")
        .text;
    assert!(source.contains("const meta ="), "{source}");

    let (edit_id, _) = h
        .ask(
            EDIT,
            json!({
                "name": "mail",
                "description": "Updated Mail API"
            }),
        )
        .await;
    let edited = h.decide(edit_id, true).await;
    assert!(
        edited.contains("Updated script connector `mail`"),
        "{edited}"
    );
    assert_eq!(h.reloads.load(Ordering::SeqCst), 2);
    let updated = h.tools.connectors.get("mail").expect("get").expect("saved");
    assert_eq!(updated.meta.description, "Updated Mail API");
    assert_eq!(updated.meta.tools.len(), 2);
    assert!(grants::connector_granted(&h.vault, &updated.grant_name).expect("new grant"));
    assert!(
        !grants::connector_granted(&h.vault, &first_grant).expect("old grant removed"),
        "superseded grant key should be cleaned up"
    );

    let (stale_edit_id, _) = h
        .ask(
            EDIT,
            json!({
                "name": "mail",
                "description": "Stale edit"
            }),
        )
        .await;
    let path = h.home.connector_files().join("mail.js");
    let original_disk = std::fs::read_to_string(&path).expect("disk");
    std::fs::write(&path, format!("{original_disk}\n/* changed */")).expect("tamper");
    let stale_result = h.decide(stale_edit_id, true).await;
    assert!(
        stale_result.contains("not what the owner saw"),
        "anti-TOCTOU must reject stale edit: {stale_result}"
    );
    std::fs::write(&path, &original_disk).expect("restore");

    let (remove_id, remove_fields) = h.ask(REMOVE, json!({ "name": "mail" })).await;
    assert_eq!(remove_fields[shown::NAME], "mail");
    let removed = h.decide(remove_id, true).await;
    assert!(
        removed.contains("Removed script connector `mail`"),
        "{removed}"
    );
    assert!(h.tools.connectors.get("mail").expect("get").is_none());
    assert!(!grants::connector_granted(&h.vault, &updated.grant_name).expect("grant gone"));
}

#[tokio::test]
async fn remove_connector_removes_mcp_connector_and_its_vault_secrets() {
    let mut h = harness("mcp-chat-remove");
    h.vault
        .set("connector:linear#1", "lin_secret", 1)
        .expect("token");
    h.vault
        .set("connector:other#1", "keep_me", 1)
        .expect("other token");
    Settings::change_part(&h.home.settings(), "mcp", |settings| {
        settings.mcp = vec![
            RelaySettings {
                name: String::from("linear"),
                url: Some(String::from("https://mcp.linear.example")),
                token_name: Some(String::from("connector:linear#1")),
                ask: Ask::Changes,
                ..RelaySettings::default()
            },
            RelaySettings {
                name: String::from("other"),
                url: Some(String::from("https://mcp.other.example")),
                token_name: Some(String::from("connector:other#1")),
                ask: Ask::Auto,
                ..RelaySettings::default()
            },
        ];
    })
    .expect("saved settings");

    let conflict_err = h
        .tools
        .run(
            &h.owner,
            call(
                ADD,
                json!({
                    "name": "linear",
                    "description": "Duplicate",
                    "hosts": ["api.linear.example"],
                    "tools": [{ "name": "list", "description": "List", "readOnly": true }],
                    "code": "async function call() { return {}; }"
                }),
            ),
        )
        .await
        .expect_err("MCP name conflict must be rejected");
    assert!(conflict_err.detail.contains("already exists"));

    let (id, fields) = h.ask(REMOVE, json!({ "name": "linear" })).await;
    assert_eq!(fields[shown::NAME], "linear");
    let out = h.decide(id, true).await;
    assert!(out.contains("Removed MCP connector `linear`"), "{out}");
    assert_eq!(
        h.all_reloads.load(Ordering::SeqCst),
        1,
        "removing an MCP connector must trigger synchronous ReloadScope::All"
    );

    let settings = Settings::load(&h.home.settings()).expect("settings");
    assert_eq!(settings.mcp.len(), 1);
    assert_eq!(settings.mcp[0].name, "other");
    assert_eq!(h.vault.get("connector:linear#1").expect("read"), None);
    assert!(h.vault.get("connector:other#1").expect("read").is_some());
}

#[tokio::test]
async fn full_field_edit_connector_card_rejects_concurrent_disk_change() {
    let mut h = harness("sc-full-edit-toctou");
    let (add_id, _) = h
        .ask(
            ADD,
            json!({
                "name": "notes",
                "description": "Notes v1",
                "hosts": ["api.notes.example"],
                "tools": [{ "name": "list", "description": "List notes", "readOnly": true }],
                "code": "async function call() { return { v: 1 }; }"
            }),
        )
        .await;
    let added = h.decide(add_id, true).await;
    assert!(added.contains("Added script connector `notes`"), "{added}");

    let (edit_id, fields) = h
        .ask(
            EDIT,
            json!({
                "name": "notes",
                "description": "Notes v2",
                "hosts": ["api.notes.example"],
                "secrets": [],
                "tools": [{ "name": "list", "description": "List notes v2", "readOnly": true }],
                "code": "async function call() { return { v: 2 }; }"
            }),
        )
        .await;
    assert!(
        fields
            .get(shown::BASE_HASH)
            .and_then(Value::as_str)
            .is_some(),
        "edit card must embed base_hash for anti-TOCTOU verification"
    );
    let (visible, _) = asked::asked_fields(EDIT, &fields.to_string(), false);
    assert!(
        visible.iter().all(|(key, _)| key != shown::BASE_HASH),
        "connector_base_hash must stay hidden from the visible card"
    );

    let concurrent = crate::script_connectors::file::format(
        &crate::script_connectors::ConnectorMeta {
            name: String::from("notes"),
            description: String::from("Concurrent edit"),
            hosts: vec![String::from("api.notes.example")],
            vault_names: Vec::new(),
            tools: vec![crate::script_connectors::file::ToolDef {
                name: String::from("list"),
                description: String::from("Concurrent"),
                read_only: true,
                input: json!({ "type": "object", "properties": {} }),
            }],
        },
        "async function call() { return { v: 99 }; }",
    );
    std::fs::write(h.tools.connectors.folder().join("notes.js"), &concurrent)
        .expect("concurrent edit written");

    let rejected = h.decide(edit_id, true).await;
    assert!(
        rejected.contains("nothing was saved"),
        "expected TOCTOU rejection, got: {rejected}"
    );
    let on_disk =
        std::fs::read_to_string(h.tools.connectors.folder().join("notes.js")).expect("read");
    assert_eq!(
        on_disk, concurrent,
        "concurrent disk edit must be preserved"
    );
}

#[tokio::test]
async fn edit_connector_rejects_non_string_code() {
    let mut h = harness("sc-non-string-code");
    let (add_id, _) = h
        .ask(
            ADD,
            json!({
                "name": "ping",
                "description": "Ping API",
                "hosts": ["api.ping.example"],
                "tools": [{ "name": "check", "description": "Check", "readOnly": true }],
                "code": "async function call() { return { ok: true }; }"
            }),
        )
        .await;
    let _ = h.decide(add_id, true).await;

    for bad_code in [json!(null), json!(123), json!({})] {
        let err = h
            .tools
            .run(
                &h.owner,
                call(EDIT, json!({ "name": "ping", "code": bad_code })),
            )
            .await
            .expect_err("non-string code must be rejected");
        assert!(
            err.next
                .as_deref()
                .is_some_and(|next| next.contains("`code`")),
            "unexpected error: {err:?}"
        );
    }

    let renamed = json!({ "name": "ping", "new_name": "pong", "description": "Pong API" });
    let err = h
        .tools
        .run(&h.owner, call(EDIT, renamed))
        .await
        .expect_err("a connector keeps its name");
    assert!(err.detail.contains("keeps its name"), "{err:?}");
}

#[cfg(unix)]
#[tokio::test]
async fn read_connector_rejects_symlink() {
    let h = harness("sc-read-symlink");
    std::fs::create_dir_all(h.tools.connectors.folder()).expect("dir");
    let secret_outside = h.home.root.join("vault.key");
    std::fs::write(&secret_outside, "SECRET_KEY_BYTES").expect("write");
    std::os::unix::fs::symlink(&secret_outside, h.tools.connectors.folder().join("leak.js"))
        .expect("symlink");

    let err = h
        .tools
        .run(&h.owner, call(READ, json!({ "name": "leak" })))
        .await
        .expect_err("read_connector must reject symlink");
    assert!(
        !err.detail.contains("SECRET_KEY_BYTES"),
        "symlink target must never leak: {}",
        err.detail
    );
}

#[tokio::test]
async fn a_program_connector_of_another_pc_is_listed_and_says_where_the_owner_removes_it() {
    let h = harness("connector-elsewhere");
    let list = || h.tools.run(&h.owner, call(LIST, json!({})));
    let alone = list().await.expect("listed").text;
    assert_eq!(alone, "No connectors are configured.");

    attic_has_notes(&h.tools.pcs).await;

    assert_eq!(
        list().await.expect("listed").text,
        "MCP connectors that work on the owner's PC Attic alone:\n- notes [mcp, ask: every]: 1 tools"
    );
    let refused = h
        .tools
        .run(&h.owner, call(REMOVE, json!({ "name": "notes" })))
        .await
        .expect_err("it is not this PC's to remove");
    assert!(refused.detail.contains("works on Attic alone"), "{refused}");
}
