use std::path::PathBuf;
use std::sync::Arc;
use std::sync::Mutex;

use dotori_connectors::channel::app::AppChannel;
use dotori_core::BoxFuture;
use dotori_core::tool::ToolCall;
use dotori_core::tool::ToolError;
use dotori_core::tool::ToolOutput;
use dotori_core::tool::ToolSpec;
use dotori_core::tool::Toolbox;
use dotori_mcp::Tool;
use dotori_mcp::fetch::WebAnswer;
use dotori_mcp::fetch::WebRequest;
use dotori_mcp::relay::RelaySet;
use dotori_mcp::routine::Web;
use dotori_mcp::routine::WebFuture;
use dotori_mcp::tls::NoTls;
use serde_json::json;

use crate::confirm::Asking;
use crate::confirm::Guarded;
use crate::grants;
use crate::home::Home;
use crate::pc_store::PcStore;
use crate::room_cards::RoomCards;
use crate::script_connectors::ConnectorMeta;
use crate::script_connectors::Draft;
use crate::script_connectors::ScriptConnectors;
use crate::script_connectors::file;
use crate::script_connectors::file::ToolDef;
use crate::settings::Ask;
use crate::settings::Asked;
use crate::settings::RelaySettings;
use crate::settings::Settings;
use crate::vault::Vault;

use super::LiveMcp;
use super::RelayReloader;
use super::ScriptReloader;

struct TempDir(PathBuf);

impl TempDir {
    fn new(tag: &str) -> Self {
        let dir = std::env::temp_dir().join(format!(
            "dotori-{tag}-{}-{}",
            std::process::id(),
            uuid::Uuid::now_v7()
        ));
        std::fs::create_dir_all(&dir).expect("temp dir");
        Self(dir)
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

struct EmptyToolbox;

impl Toolbox for EmptyToolbox {
    fn specs(&self) -> Vec<ToolSpec> {
        Vec::new()
    }

    fn run(&self, _call: ToolCall) -> BoxFuture<'_, Result<ToolOutput, ToolError>> {
        Box::pin(async { Ok(ToolOutput::from("ok")) })
    }
}

struct StaticWeb;

impl Web for StaticWeb {
    fn send(&self, _request: WebRequest) -> WebFuture<'_> {
        Box::pin(async {
            Ok(WebAnswer {
                status: 200,
                headers: Vec::new(),
                body: String::from("{}"),
                elsewhere: None,
            })
        })
    }
}

struct FakeMcpTool;

impl Tool for FakeMcpTool {
    fn name(&self) -> dotori_core::tool::ToolName {
        dotori_core::tool::ToolName::relayed("foo", "write").expect("valid")
    }

    fn description(&self) -> &str {
        "Fake MCP write tool"
    }

    fn input_schema(&self) -> serde_json::Value {
        json!({ "type": "object", "properties": {} })
    }

    fn call(&self, _arguments: serde_json::Value) -> dotori_mcp::ToolFuture<'_> {
        Box::pin(async { Ok(String::from("mcp")) })
    }
}

fn sample_script_draft(name: &str) -> Draft {
    let meta = ConnectorMeta {
        name: name.to_owned(),
        description: String::from("Sample script"),
        hosts: vec![String::from("api.example.com")],
        vault_names: Vec::new(),
        tools: vec![ToolDef {
            name: String::from("mutate"),
            description: String::from("Mutate state"),
            read_only: false,
            input: json!({ "type": "object", "properties": {} }),
        }],
    };
    let source = file::format(&meta, "async function call() { return { ok: true }; }");
    Draft {
        name: name.to_owned(),
        meta,
        source,
        base_hash: None,
    }
}

#[tokio::test]
async fn mcp_conflict_unloads_script_tools_before_relaxing_asking_policy() {
    let dir = TempDir::new("relays-conflict");
    let home = Home::closed(dir.0.clone()).expect("home");
    let vault = Arc::new(Vault::without_keychain(&dir.0));
    let connectors = ScriptConnectors::of(&home);
    let draft = sample_script_draft("foo");
    connectors.save(&draft, 1000).expect("saved");
    grants::allow_connector(&vault, &draft.grant_name()).expect("granted");

    let (app, _) = AppChannel::bind().expect("bound");
    let app = Arc::new(app);
    let guarded = Arc::new(Guarded::new(Vec::new(), Arc::new(EmptyToolbox)));
    let asking = Arc::new(Asking::new(
        Asked::default(),
        Arc::clone(&guarded) as Arc<dyn Toolbox>,
        Arc::clone(&app),
        RoomCards::new(Arc::clone(&app)).0,
    ));
    let reloader = Arc::new(ScriptReloader {
        vault: Arc::clone(&vault),
        connectors: Arc::clone(&connectors),
        guarded: Arc::clone(&guarded),
        asking: Arc::clone(&asking),
        web: Arc::new(StaticWeb),
        tls: Arc::new(NoTls),
        live_mcp: Mutex::new(LiveMcp {
            asked: Asked::default(),
            relays: Vec::new(),
        }),
        lock: tokio::sync::Mutex::new(()),
    });

    reloader.sync().await;
    assert!(
        guarded
            .specs()
            .iter()
            .any(|spec| spec.name.as_str() == "foo__mutate")
    );
    assert!(asking.current_asked().judges("foo__mutate", false));

    let mut conflict_settings = Settings::default();
    conflict_settings.mcp.push(RelaySettings {
        name: String::from("foo"),
        url: Some(String::from("https://mcp.example.com")),
        ask: Ask::Never,
        ..RelaySettings::default()
    });

    let seen_guarded_during_swap = Arc::new(Mutex::new(false));
    let seen_clone = Arc::clone(&seen_guarded_during_swap);
    let asking_check = Arc::clone(&asking);
    reloader
        .apply_mcp(&conflict_settings, || {
            *seen_clone.lock().unwrap() = asking_check.current_asked().judges("foo__mutate", false);
        })
        .await;

    assert!(
        *seen_guarded_during_swap.lock().unwrap(),
        "asking policy must still guard foo__mutate until conflicting script tools are unloaded"
    );
    assert!(
        !guarded
            .specs()
            .iter()
            .any(|spec| spec.name.as_str() == "foo__mutate"),
        "conflicting script connector must be unloaded before apply_mcp returns"
    );
    assert!(
        !asking.current_asked().judges("foo__mutate", false),
        "after unloading foo script tools, Ask::Never MCP policy applies cleanly"
    );
}

#[tokio::test]
async fn relay_reloader_apply_unloads_removed_mcp_tools_synchronously() {
    let dir = TempDir::new("relays-remove-mcp");
    let home = Home::closed(dir.0.clone()).expect("home");
    let vault = Arc::new(Vault::without_keychain(&dir.0));
    let connectors = ScriptConnectors::of(&home);
    let store = PcStore::new(&home);
    let (app, _) = AppChannel::bind().expect("bound");
    let app = Arc::new(app);
    let guarded = Arc::new(Guarded::new(
        vec![Arc::new(FakeMcpTool) as Arc<dyn Tool>],
        Arc::new(EmptyToolbox),
    ));
    assert!(
        guarded
            .specs()
            .iter()
            .any(|spec| spec.name.as_str() == "foo__write")
    );
    let asking = Arc::new(Asking::new(
        Asked::default(),
        Arc::clone(&guarded) as Arc<dyn Toolbox>,
        Arc::clone(&app),
        RoomCards::new(Arc::clone(&app)).0,
    ));
    let scripts = Arc::new(ScriptReloader {
        vault: Arc::clone(&vault),
        connectors,
        guarded: Arc::clone(&guarded),
        asking,
        web: Arc::new(StaticWeb),
        tls: Arc::new(NoTls),
        live_mcp: Mutex::new(LiveMcp {
            asked: Asked::default(),
            relays: vec![RelaySettings {
                name: String::from("foo"),
                url: Some(String::from("https://mcp.example.com")),
                ask: Ask::Changes,
                ..RelaySettings::default()
            }],
        }),
        lock: tokio::sync::Mutex::new(()),
    });
    let relay_reloader = RelayReloader {
        vault,
        guarded: Arc::clone(&guarded),
        own: Arc::new(Vec::new()),
        connected: Arc::new(tokio::sync::Mutex::new(RelaySet::default())),
        scripts,
        store,
    };

    relay_reloader.apply(Settings::default()).await;
    assert!(
        !guarded
            .specs()
            .iter()
            .any(|spec| spec.name.as_str() == "foo__write"),
        "removing an MCP connector must unload its tools before apply returns"
    );
}
