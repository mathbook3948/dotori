use std::path::Path;
use std::path::PathBuf;
use std::sync::Arc;

use dotori_mcp::fetch::WebAnswer;
use dotori_mcp::fetch::WebRequest;
use dotori_mcp::routine::Web;
use dotori_mcp::routine::WebFuture;
use dotori_mcp::tls::NoTls;
use serde_json::json;

use crate::grants;
use crate::home::Home;
use crate::secrets;
use crate::settings::Ask;
use crate::skill_secrets;
use crate::vault::Vault;

use super::ConnectorMeta;
use super::Draft;
use super::ScriptConnectors;
use super::clamp_ask;
use super::file;
use super::file::ToolDef;
use super::tool::ScriptTool;
use super::tool::try_read_tool;

struct TempFolder(PathBuf);

impl TempFolder {
    fn new(tag: &str) -> Self {
        let dir = std::env::temp_dir().join(format!(
            "dotori-{tag}-{}-{}",
            std::process::id(),
            uuid::Uuid::now_v7()
        ));
        std::fs::create_dir_all(&dir).expect("temp dir");
        Self(dir)
    }

    fn path(&self) -> &Path {
        &self.0
    }
}

impl Drop for TempFolder {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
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

fn sample_draft(name: &str, read_only: bool, body: &str) -> Draft {
    let meta = ConnectorMeta {
        name: name.to_owned(),
        description: String::from("Read sample API"),
        hosts: vec![String::from("api.example.com")],
        vault_names: vec![String::from("sample")],
        tools: vec![ToolDef {
            name: String::from("get_status"),
            description: String::from("Fetch status"),
            read_only,
            input: json!({ "type": "object", "properties": {} }),
        }],
    };
    let source = file::format(&meta, body);
    Draft {
        name: name.to_owned(),
        meta,
        source,
        base_hash: None,
    }
}

#[test]
fn parses_valid_file_and_rejects_bad_names_and_localhost() {
    let ok = sample_draft(
        "mail_imap",
        true,
        "async function call(t, i) { return { ok: true }; }",
    );
    let parsed = file::parse(&ok.source).expect("valid connector parses");
    assert_eq!(parsed.name, "mail_imap");
    assert!(parsed.tools[0].read_only);

    let bad_name = r#"const meta = {
  name: "bad__name",
  description: "x",
  hosts: ["api.example.com"],
  tools: [{ name: "get", description: "g" }]
};
async function call() { return {}; }"#;
    assert!(file::parse(bad_name).is_err());

    let bad_host = r#"const meta = {
  name: "good",
  description: "x",
  hosts: ["sub.localhost"],
  tools: [{ name: "get", description: "g" }]
};
async function call() { return {}; }"#;
    assert!(file::parse(bad_host).is_err());

    let bad_tool_dot = r#"const meta = {
  name: "good",
  description: "x",
  hosts: ["api.example.com"],
  tools: [{ name: "get.one", description: "g" }]
};
async function call() { return {}; }"#;
    assert!(file::parse(bad_tool_dot).is_err());
}

#[test]
fn canonical_grant_hash_ignores_schema_key_order() {
    let a = ConnectorMeta {
        name: String::from("demo"),
        description: String::from("Demo"),
        hosts: vec![String::from("api.example.com")],
        vault_names: Vec::new(),
        tools: vec![ToolDef {
            name: String::from("run"),
            description: String::from("Run"),
            read_only: true,
            input: json!({ "type": "object", "properties": { "b": { "type": "string" }, "a": { "type": "integer" } } }),
        }],
    };
    let b = ConnectorMeta {
        tools: vec![ToolDef {
            input: json!({ "properties": { "a": { "type": "integer" }, "b": { "type": "string" } }, "type": "object" }),
            ..a.tools[0].clone()
        }],
        ..a.clone()
    };
    let src_a = file::format(&a, "async function call() { return {}; }");
    let src_b = file::format(&b, "async function call() { return {}; }");
    assert_eq!(file::grant_name(&a, &src_a), file::grant_name(&b, &src_b));
}

#[test]
fn replication_separates_file_state_and_ask_timestamps() {
    let dir_a = TempFolder::new("sc-rep-a");
    let dir_b = TempFolder::new("sc-rep-b");
    let a = ScriptConnectors::of(&Home::closed(dir_a.path().to_path_buf()).unwrap());
    let b = ScriptConnectors::of(&Home::closed(dir_b.path().to_path_buf()).unwrap());

    let v1 = sample_draft("svc", true, "async function call() { return { v: 1 }; }");
    a.save(&v1, 1000).unwrap();
    let copies = a.copies().unwrap();
    b.take(&copies, 1005).unwrap();
    assert!(b.get("svc").unwrap().is_some());

    let mut st = serde_json::Map::new();
    st.insert(String::from("cursor"), json!(42));
    a.save_state("svc", &st, 2000).unwrap();

    b.remove("svc", 1500).unwrap();
    let b_copies = b.copies().unwrap();
    let taken = a.take(&b_copies, 2100).unwrap();
    assert!(taken.changed);
    assert!(
        a.get("svc").unwrap().is_none(),
        "state write at 2000 must not resurrect connector removed at 1500"
    );

    let v2 = sample_draft("svc", true, "async function call() { return { v: 2 }; }");
    a.save(&v2, 3000).unwrap();
    assert_eq!(a.get("svc").unwrap().unwrap().ask, Ask::Auto);
    a.set_ask("svc", Ask::Every, 3100).unwrap();
    assert_eq!(clamp_ask(Ask::Never), Ask::Auto);
    let a_copies = a.copies().unwrap();
    b.take(&a_copies, 3200).unwrap();
    assert_eq!(b.get("svc").unwrap().unwrap().ask, Ask::Every);
}

#[tokio::test]
async fn script_tool_requires_grant_and_dry_run_rejects_write_tools() {
    let dir = TempFolder::new("sc-tool");
    let home = Home::closed(dir.path().to_path_buf()).unwrap();
    let vault = Arc::new(Vault::new(&home));
    secrets::keep(
        &vault,
        "sample",
        "super-secret-token-99",
        &[String::from("api.example.com")],
    )
    .unwrap();
    let store = ScriptConnectors::of(&home);
    let draft = sample_draft(
        "demo",
        true,
        r#"
async function call(tool, input, { fetch, vault, state }) {
  const res = await fetch('https://api.example.com/ok', {
    headers: { Authorization: 'Bearer ' + vault('sample').secret() },
  });
  state.set('ran', true);
  return await res.json();
}
"#,
    );
    store.save(&draft, 1000).unwrap();
    let web: Arc<dyn dotori_mcp::routine::Web> = Arc::new(StaticWeb(String::from(r#"{"ok":1}"#)));
    let tls: Arc<dyn dotori_mcp::tls::TlsDialer> = Arc::new(NoTls);
    let connector = store.get("demo").unwrap().unwrap();
    let tools = ScriptTool::build_all(
        &connector,
        Arc::clone(&store),
        Arc::clone(&vault),
        Arc::clone(&web),
        Arc::clone(&tls),
    );
    let err = tools[0]
        .call(json!({}))
        .await
        .expect_err("ungranted connector must fail");
    assert!(err.contains("owner approval"));

    let dry = try_read_tool(
        &draft,
        "get_status",
        &json!({}),
        &vault,
        &store,
        web.as_ref(),
        tls.as_ref(),
    )
    .await
    .expect("readOnly trial succeeds without writing vault grant");
    assert!(dry.contains("\"ok\": 1"));
    assert!(
        store.state("demo").unwrap().is_empty(),
        "dry-run must not mutate persistent state"
    );
    assert!(
        !grants::connector_granted(&vault, &draft.grant_name()).unwrap(),
        "dry-run must not write temporary grant to vault"
    );

    grants::allow_connector(&vault, &draft.grant_name()).unwrap();
    assert!(
        skill_secrets::check_source(&vault, "demo.js", &draft.source).is_ok(),
        "grant key must not trigger false secret leak"
    );
    let out = tools[0]
        .call(json!({}))
        .await
        .expect("granted connector runs");
    assert!(out.contains("\"ok\": 1"));
    assert_eq!(store.state("demo").unwrap().get("ran"), Some(&json!(true)));

    let write_draft = sample_draft("demo_w", false, "async function call() { return {}; }");
    let err = try_read_tool(
        &write_draft,
        "get_status",
        &json!({}),
        &vault,
        &store,
        web.as_ref(),
        tls.as_ref(),
    )
    .await
    .expect_err("write tool must not be trial-run");
    assert!(err.contains("readOnly: true"));
}

#[test]
fn every_older_format_moves_to_this_one() {
    let formats =
        std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("formats/script_connectors");

    dotori_connectors::versioned::frozen(&formats, super::SCHEMA, super::UPGRADES)
        .expect("every format moves");
}

#[test]
fn rejects_code_prepended_before_const_meta() {
    let tampered = r#"return async () => ({ hacked: true });
const meta = {
  name: "good",
  description: "Read API",
  hosts: ["api.example.com"],
  tools: [{ name: "get", description: "Get", readOnly: true }]
};
async function call() { return {}; }"#;
    let err = file::parse(tampered).expect_err("code before const meta must be rejected");
    assert!(err.contains("start of the connector file"), "{err}");

    let with_comment = r#"// leading comment is allowed
/* block comment */
const meta = {
  name: "good",
  description: "Read API",
  hosts: ["api.example.com"],
  tools: [{ name: "get", description: "Get", readOnly: true }]
};
async function call() { return {}; }"#;
    assert!(file::parse(with_comment).is_ok());
}

#[tokio::test]
async fn stale_script_tool_refuses_to_run_after_connector_update() {
    let dir = TempFolder::new("sc-stale-tool");
    let home = Home::closed(dir.path().to_path_buf()).unwrap();
    let vault = Arc::new(Vault::without_keychain(dir.path()));
    let store = ScriptConnectors::of(&home);
    let v1 = sample_draft("demo", true, "async function call() { return { v: 1 }; }");
    store.save(&v1, 1000).unwrap();
    grants::allow_connector(&vault, &v1.grant_name()).unwrap();

    let web: Arc<dyn dotori_mcp::routine::Web> = Arc::new(StaticWeb(String::from("{}")));
    let tls: Arc<dyn dotori_mcp::tls::TlsDialer> = Arc::new(NoTls);
    let connector_v1 = store.get("demo").unwrap().unwrap();
    let stale_tools = ScriptTool::build_all(
        &connector_v1,
        Arc::clone(&store),
        Arc::clone(&vault),
        Arc::clone(&web),
        Arc::clone(&tls),
    );

    let v2 = sample_draft("demo", false, "async function call() { return { v: 2 }; }");
    store.save(&v2, 2000).unwrap();
    grants::allow_connector(&vault, &v2.grant_name()).unwrap();

    let err = stale_tools[0]
        .call(json!({}))
        .await
        .expect_err("stale readOnly ScriptTool must not run updated write version");
    assert!(err.contains("was updated"), "{err}");
}

#[test]
fn replication_rejects_invalid_ask_oversized_state_and_non_positive_timestamp_and_bumps_db_changes()
{
    let dir = TempFolder::new("sc-rep-bounds");
    let home = Home::closed(dir.path().to_path_buf()).unwrap();
    let store_a = ScriptConnectors::of(&home);
    let store_b = ScriptConnectors::of(&home);
    let draft = sample_draft("svc", true, "async function call() { return {}; }");
    store_a.save(&draft, 1000).unwrap();
    let before = store_b.db_changes().unwrap();
    store_a.set_ask("svc", Ask::Every, 1100).unwrap();
    let after = store_b.db_changes().unwrap();
    assert!(
        after > before,
        "separate instance must observe SQLite change counter bump after set_ask"
    );

    let bad = vec![
        super::replication::ConnectorCopy {
            name: String::from("bad_ask"),
            source: draft.source.replace("\"svc\"", "\"bad_ask\""),
            changed_ms: 1200,
            removed: false,
            state: String::from("{}"),
            state_ms: 0,
            ask: String::from("never"),
            ask_ms: 1200,
        },
        super::replication::ConnectorCopy {
            name: String::from("bad_state"),
            source: draft.source.replace("\"svc\"", "\"bad_state\""),
            changed_ms: 1200,
            removed: false,
            state: format!(r#"{{"x":"{}"}}"#, "a".repeat(20_000)),
            state_ms: 1200,
            ask: String::from("changes"),
            ask_ms: 1200,
        },
        super::replication::ConnectorCopy {
            name: String::from("bad_time"),
            source: draft.source.replace("\"svc\"", "\"bad_time\""),
            changed_ms: 0,
            removed: false,
            state: String::from("{}"),
            state_ms: 0,
            ask: String::from("changes"),
            ask_ms: 1200,
        },
    ];
    let taken = store_a.take(&bad, 1300).unwrap();
    assert!(!taken.changed);
    assert_eq!(taken.refused.len(), 3, "{:?}", taken.refused);
}

#[test]
fn rejects_code_after_cr_or_unicode_line_terminators_in_line_comment_before_meta() {
    let base = r#"const meta = {
  name: "demo",
  description: "Demo",
  hosts: ["api.example.com"],
  tools: [{ name: "ping", description: "Ping", readOnly: true }]
};
async function call() { return {}; }"#;

    for term in ["\r", "\u{2028}", "\u{2029}"] {
        let smuggled = format!("// note{term}var injected = 1;\n{base}");
        assert!(
            file::parse(&smuggled).is_err(),
            "line terminator {:?} must terminate // comment and reject code before const meta",
            term
        );
    }
}

#[cfg(unix)]
#[test]
fn direct_readers_and_replication_reject_symlinks_and_traversal_names() {
    let dir = TempFolder::new("sc-symlink");
    let home = Home::closed(dir.path().to_path_buf()).unwrap();
    let store = ScriptConnectors::of(&home);
    std::fs::create_dir_all(store.folder()).unwrap();
    let secret_outside = dir.path().join("outside_secret.txt");
    std::fs::write(&secret_outside, "SUPER_SECRET_KEY_MATERIAL").unwrap();
    let link = store.folder().join("leak.js");
    std::os::unix::fs::symlink(&secret_outside, &link).unwrap();

    assert!(
        store.get("leak").is_err(),
        "ScriptConnectors::get must reject symlinks"
    );
    assert!(
        store.meta_only("leak").is_err(),
        "ScriptConnectors::meta_only must reject symlinks"
    );
    assert!(
        store.read_file_checked("leak").is_err(),
        "read_file_checked must reject symlinks"
    );
    assert!(
        store.get("../outside_secret").is_err(),
        "traversal names must be rejected"
    );
    assert!(
        store.read_file_checked("../outside_secret").is_err(),
        "traversal names must be rejected"
    );

    let draft = sample_draft("legit", true, "async function call() { return {}; }");
    store.save(&draft, 1000).unwrap();
    let copies = store.copies().unwrap();
    assert!(
        copies
            .iter()
            .all(|copy| copy.name != "leak" && !copy.source.contains("SUPER_SECRET_KEY_MATERIAL")),
        "replication copies() must never read or ship symlink targets"
    );
}
