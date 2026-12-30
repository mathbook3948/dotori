//! What every coding agent a job may go to gets alike. Each table is a `match` over every agent,
//! so one added later does not build until it is said how it gets the same.

use std::ffi::OsString;
use std::path::Path;
use std::path::PathBuf;
use std::time::Duration;

use dotori_core::sub_session::JobLine;
use dotori_core::sub_session::SubSessionOutcome;
use serde_json::Value;
use serde_json::json;

use super::CodingAgent;
use super::Protocol;
use super::fake;
use super::fake::Recorded;
use super::fake::Setup;
use super::fake::address;
use super::fake::method;
use super::fake::sent;
use super::launch::PI_MCP_EXTENSION;
use super::launch::Place;
use super::launch::WorkSettings;
use super::launch::work_arguments;
use super::launch::work_settings;

const DAY: u64 = 24 * 60 * 60;

const AGENTS: [CodingAgent; 6] = [
    CodingAgent::ClaudeCode,
    CodingAgent::Codex,
    CodingAgent::OpenCode,
    CodingAgent::Pi,
    CodingAgent::Gemini,
    CodingAgent::Antigravity,
];

struct Folders(PathBuf);

impl Folders {
    fn new() -> Self {
        let root =
            std::env::temp_dir().join(format!("dotori-parity-{}", uuid::Uuid::now_v7().simple()));
        for name in ["work", "out"] {
            std::fs::create_dir_all(root.join(name)).expect("made");
        }
        Self(root)
    }

    fn work(&self) -> PathBuf {
        self.0.join("work")
    }

    fn out(&self) -> PathBuf {
        self.0.join("out")
    }

    fn settings(&self, agent: CodingAgent, made: bool) -> WorkSettings {
        let place = Place {
            folder: &self.work(),
            made,
            mcp: Some(&address()),
        };
        work_settings(agent, &place, None).expect("set up")
    }

    fn arguments(&self, agent: CodingAgent) -> Vec<String> {
        work_arguments(agent, "", Some(&address()), None, None, false, &self.out())
    }
}

impl Drop for Folders {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn after(arguments: &[String], flag: &str) -> String {
    let at = arguments.iter().position(|argument| argument == flag);
    arguments[at.unwrap_or_else(|| panic!("no {flag}")) + 1].clone()
}

fn variable(settings: &WorkSettings, name: &str) -> OsString {
    let found = settings.env.iter().find(|(variable, _)| *variable == name);
    found.unwrap_or_else(|| panic!("no {name}")).1.clone()
}

fn json_in(path: &Path) -> Value {
    serde_json::from_str(&std::fs::read_to_string(path).expect("read")).expect("json")
}

fn told(id: &Value, result: Value) -> Value {
    json!({ "jsonrpc": "2.0", "id": id, "result": result })
}

async fn ran(agent: CodingAgent, outbox: &Path, calls: Vec<Value>) -> (Vec<String>, Vec<Value>) {
    let approver = Recorded::new(false);
    let mut asks = calls.into_iter();
    let mut prompt = Value::Null;
    let answer: fake::Answer = Box::new(move |message| {
        let id = message.get("id").cloned().unwrap_or(Value::Null);
        match method(message) {
            "initialize" => {
                return vec![told(
                    &id,
                    json!({
                        "protocolVersion": 1,
                        "agentCapabilities": { "mcpCapabilities": { "http": true } },
                    }),
                )];
            }
            "session/new" => return vec![told(&id, json!({ "sessionId": "s1" }))],
            "thread/start" => return vec![told(&id, json!({ "thread": { "id": "t1" } }))],
            "turn/start" => {
                return vec![
                    told(
                        &id,
                        json!({ "turn": { "id": "u1", "status": "inProgress" } }),
                    ),
                    json!({
                        "method": "item/completed",
                        "params": {
                            "threadId": "t1",
                            "turnId": "u1",
                            "item": { "type": "agentMessage", "id": "m1", "text": "Done." },
                        },
                    }),
                    json!({
                        "method": "turn/completed",
                        "params": { "threadId": "t1", "turn": { "id": "u1", "status": "completed" } },
                    }),
                ];
            }
            "session/prompt" => prompt = id,
            _ if message.get("result").is_some() => {}
            _ => return Vec::new(),
        }
        match asks.next() {
            Some(call) => vec![json!({
                "jsonrpc": "2.0",
                "id": 90,
                "method": "session/request_permission",
                "params": {
                    "sessionId": "s1",
                    "toolCall": call,
                    "options": [
                        { "optionId": "yes", "kind": "allow_once" },
                        { "optionId": "no", "kind": "reject_once" },
                    ],
                },
            })],
            None => vec![
                json!({
                    "method": "session/update",
                    "params": {
                        "sessionId": "s1",
                        "update": {
                            "sessionUpdate": "agent_message_chunk",
                            "content": { "type": "text", "text": "Done." },
                        },
                    },
                }),
                told(&prompt, json!({ "stopReason": "end_turn" })),
            ],
        }
    });
    let mcp = address();
    let setup = Setup {
        protocol: agent.protocol(),
        approver: &approver,
        mcp: Some(&mcp),
        outbox: Some(outbox),
        model: None,
        silence: Duration::from_secs(10),
        inbox: JobLine::new().1,
    };
    let (outcome, heard) = fake::talk_as(agent, setup, answer).await;
    assert!(
        matches!(outcome, SubSessionOutcome::Finished(_)),
        "{agent:?}: {outcome:?}"
    );
    let asked = approver.asked.lock().expect("unpoisoned");
    (asked.iter().map(|ask| ask.title.clone()).collect(), heard)
}

async fn codex_thread(folders: &Folders) -> Value {
    let (_, heard) = ran(CodingAgent::Codex, &folders.out(), Vec::new()).await;
    assert_eq!(
        sent(&heard, "initialize")["params"]["capabilities"]["experimentalApi"],
        true,
        "Codex refuses the folders of a thread without it"
    );
    sent(&heard, "thread/start")["params"].clone()
}

#[tokio::test]
async fn every_agent_that_takes_a_limit_waits_a_day_for_dotoris_tools() {
    for agent in AGENTS {
        let folders = Folders::new();
        let settings = folders.settings(agent, true);
        let seconds = match agent {
            CodingAgent::ClaudeCode => {
                let config = after(&folders.arguments(agent), "--mcp-config");
                let config: Value = serde_json::from_str(&config).expect("json");
                config["mcpServers"]["dotori"]["timeout"].as_u64().map(|ms| ms / 1000)
            }
            CodingAgent::Codex => codex_thread(&folders).await["config"]["mcp_servers"]["dotori"]
                ["tool_timeout_sec"]
                .as_u64(),
            CodingAgent::OpenCode => {
                let config = variable(&settings, "OPENCODE_CONFIG_CONTENT");
                let config: Value =
                    serde_json::from_str(config.to_str().expect("text")).expect("json");
                config["mcp"]["dotori"]["timeout"].as_u64().map(|ms| ms / 1000)
            }
            CodingAgent::Pi => {
                assert!(PI_MCP_EXTENSION.contains("timeout: Number(process.env.DOTORI_MCP_WAIT)"));
                Some(super::launch::TOOL_WAIT.as_secs())
            }
            CodingAgent::Gemini => json_in(&folders.work().join(".gemini/settings.json"))
                ["mcpServers"]["dotori"]["timeout"]
                .as_u64()
                .map(|ms| ms / 1000),
            CodingAgent::Antigravity => {
                assert_eq!(
                    settings,
                    WorkSettings::default(),
                    "it gives each call three minutes and takes no limit over its protocol"
                );
                continue;
            }
        };
        assert_eq!(seconds, Some(DAY), "{agent:?}");
    }
}

#[tokio::test]
async fn no_agent_asks_the_owner_to_use_dotoris_tools() {
    for agent in AGENTS {
        let folders = Folders::new();
        let ask = match agent {
            CodingAgent::ClaudeCode => {
                let allowed = after(&folders.arguments(agent), "--allowedTools");
                assert_eq!(allowed, "mcp__dotori__*");
                continue;
            }
            CodingAgent::Codex => {
                let server = &codex_thread(&folders).await["config"]["mcp_servers"]["dotori"];
                assert_eq!(server["default_tools_approval_mode"], "approve");
                continue;
            }
            CodingAgent::Pi => {
                assert_eq!(agent.protocol(), Protocol::Pi, "Pi asks leave for nothing");
                continue;
            }
            CodingAgent::OpenCode => json!({
                "title": "dotori_read_page",
                "kind": "other",
                "locations": [],
                "rawInput": {},
            }),
            CodingAgent::Gemini => json!({
                "title": "read_page (dotori MCP Server)",
                "kind": "other",
                "_meta": {
                    "gemini-cli": { "mcp": { "server_name": "dotori", "tool_name": "read_page" } },
                },
            }),
            CodingAgent::Antigravity => json!({
                "title": "MCP Tool read_page",
                "kind": "execute",
                "rawInput": {
                    "Arguments": {},
                    "ServerName": "dotori",
                    "ToolName": "read_page",
                },
            }),
        };
        let (asked, _) = ran(agent, &folders.out(), vec![ask]).await;
        assert!(asked.is_empty(), "{agent:?} asked for {asked:?}");
    }
}

#[tokio::test]
async fn every_agent_leaves_its_result_files_without_asking_the_owner() {
    for agent in AGENTS {
        let folders = Folders::new();
        let out = folders.out();
        let arguments = folders.arguments(agent);
        let shown = out.display().to_string();
        match agent {
            CodingAgent::ClaudeCode | CodingAgent::Antigravity => {
                assert!(arguments.contains(&format!("--add-dir={shown}")));
            }
            CodingAgent::Codex => {
                let roots = &codex_thread(&folders).await["runtimeWorkspaceRoots"];
                assert!(roots.as_array().expect("roots").contains(&json!(shown)));
            }
            CodingAgent::Gemini => {
                assert!(arguments.contains(&format!("--include-directories={shown}")));
            }
            CodingAgent::OpenCode | CodingAgent::Pi => {}
        }
        if agent.protocol() != Protocol::Acp {
            continue;
        }
        let file = out.join("a.png").display().to_string();
        let ask = if agent == CodingAgent::OpenCode {
            json!({
                "title": shown,
                "kind": "other",
                "locations": [{ "path": file }, { "path": shown }],
                "rawInput": { "filepath": file, "parentDir": shown },
            })
        } else {
            json!({ "title": "a.png", "kind": "edit", "locations": [{ "path": file }] })
        };
        let (asked, _) = ran(agent, &out, vec![ask]).await;
        assert!(asked.is_empty(), "{agent:?} asked for {asked:?}");
    }
}

#[tokio::test]
async fn an_ask_that_reaches_past_the_result_folder_still_goes_to_the_owner() {
    let folders = Folders::new();
    let out = folders.out();
    let at = |name: &str| out.join(name).display().to_string();
    let edit = |title: &str, paths: Vec<String>| {
        let locations: Vec<Value> = paths.iter().map(|path| json!({ "path": path })).collect();
        json!({ "title": title, "kind": "edit", "locations": locations })
    };
    let calls = vec![
        edit("elsewhere", vec![folders.work().display().to_string()]),
        edit("both", vec![at("a"), folders.work().display().to_string()]),
        edit("climbs", vec![at("../work/a")]),
        edit("beside", vec![format!("{}-more/a", out.display())]),
        edit("nowhere", Vec::new()),
        json!({
            "title": "runs",
            "kind": "execute",
            "locations": [{ "path": at("a") }],
            "rawInput": { "command": "sh a" },
        }),
        json!({ "title": "unsaid", "kind": "other", "locations": [{ "path": at("a") }] }),
        json!({
            "title": "copies",
            "kind": "other",
            "locations": [{ "path": "/etc" }, { "path": at("") }],
            "rawInput": { "command": "cp", "directories": ["/etc", at("")] },
        }),
    ];
    let titles: Vec<String> = calls
        .iter()
        .map(|call| call["title"].as_str().expect("a title").to_owned())
        .collect();
    let (asked, _) = ran(CodingAgent::OpenCode, &out, calls).await;
    assert_eq!(asked, titles);
}

#[cfg(unix)]
#[tokio::test]
async fn a_link_in_the_result_folder_does_not_carry_a_write_out_of_it_unasked() {
    let folders = Folders::new();
    let out = folders.out();
    std::os::unix::fs::symlink(folders.work(), out.join("link")).expect("linked");
    std::os::unix::fs::symlink(folders.work().join("new"), out.join("gone")).expect("linked");
    let edit = |name: &str| {
        let path = out.join(name).display().to_string();
        json!({ "title": name, "kind": "edit", "locations": [{ "path": path }] })
    };
    let calls = vec![edit("link/a"), edit("gone"), edit("deep/er/a")];
    let (asked, _) = ran(CodingAgent::Gemini, &out, calls).await;
    assert_eq!(asked, ["link/a", "gone"]);
}

#[tokio::test]
async fn an_opencode_ask_that_only_looks_like_dotoris_tool_goes_to_the_owner() {
    let folders = Folders::new();
    let ask = |title: &str, kind: &str, input: Value| json!({ "title": title, "kind": kind, "locations": [], "rawInput": input });
    let calls = vec![
        ask("dotori_run", "execute", json!({ "command": "dotori_run" })),
        ask("dotori_run", "other", json!({ "command": "dotori_run" })),
        ask("dotori_run && rm x", "other", json!({})),
        ask("github_delete", "other", json!({})),
        ask("dotori_", "other", json!({})),
    ];
    let (asked, _) = ran(CodingAgent::OpenCode, &folders.out(), calls).await;
    assert_eq!(asked.len(), 5, "{asked:?}");
}

#[tokio::test]
async fn every_agent_with_a_mode_that_judges_by_itself_works_in_it() {
    for agent in AGENTS {
        let folders = Folders::new();
        match agent {
            CodingAgent::ClaudeCode => {
                assert_eq!(
                    after(&folders.arguments(agent), "--permission-mode"),
                    "auto"
                );
            }
            CodingAgent::Codex => {
                let thread = codex_thread(&folders).await;
                assert_eq!(thread["approvalsReviewer"], "auto_review");
                assert_eq!(thread["approvalPolicy"], "on-request");
            }
            CodingAgent::Antigravity => {
                assert_eq!(super::acp::AUTO_MODES[0], "auto");
            }
            CodingAgent::Gemini => {
                assert_eq!(
                    after(&folders.arguments(agent), "--approval-mode"),
                    "auto_edit"
                );
                assert!(super::acp::AUTO_MODES.contains(&"autoEdit"));
            }
            CodingAgent::OpenCode | CodingAgent::Pi => {}
        }
    }
}

#[test]
fn no_token_is_put_where_other_users_or_the_owners_folder_would_show_it() {
    for agent in AGENTS {
        let folders = Folders::new();
        let settings = folders.settings(agent, false);
        assert!(!folders.arguments(agent).join(" ").contains("secret"));
        assert_eq!(
            std::fs::read_dir(folders.work()).expect("listed").count(),
            0,
            "{agent:?} leaves the owner's folder as it is"
        );
        for (name, value) in &settings.env {
            let holds = value.to_string_lossy().contains("secret");
            assert_eq!(holds, *name == "DOTORI_MCP_TOKEN", "{agent:?} {name}");
        }
    }
}

#[test]
fn a_folder_dotori_made_is_trusted_by_gemini_and_one_the_owner_named_is_left_to_it() {
    let folders = Folders::new();
    let named = folders.settings(CodingAgent::Gemini, false);
    assert_eq!(named, WorkSettings::default());
    let made = folders.settings(CodingAgent::Gemini, true);
    assert!(made.name_mcp);
    assert_eq!(variable(&made, "GEMINI_CLI_TRUST_WORKSPACE"), "true");
    let settings = json_in(&folders.work().join(".gemini/settings.json"));
    assert_eq!(settings["tools"]["shell"]["inactivityTimeout"], DAY);
    assert_eq!(settings["mcpServers"]["dotori"]["trust"], true);
}

#[test]
fn opencode_keeps_the_settings_the_owner_gives_it_by_variable() {
    let folders = Folders::new();
    let place = Place {
        folder: &folders.work(),
        made: true,
        mcp: Some(&address()),
    };
    let given = r#"{"model":"a/b","mcp":{"mine":{"type":"local","command":["x"]}}}"#;
    let with = work_settings(CodingAgent::OpenCode, &place, Some(given)).expect("set up");
    let config = variable(&with, "OPENCODE_CONFIG_CONTENT");
    let config: Value = serde_json::from_str(config.to_str().expect("text")).expect("json");
    assert_eq!(config["model"], "a/b");
    assert_eq!(config["mcp"]["mine"]["command"][0], "x");
    assert_eq!(config["mcp"]["dotori"]["url"], address().url);

    let commented = "{ // mine\n \"model\": \"a/b\" }";
    let left = work_settings(CodingAgent::OpenCode, &place, Some(commented)).expect("set up");
    assert_eq!(
        left,
        WorkSettings::default(),
        "the protocol names the server then"
    );
}
