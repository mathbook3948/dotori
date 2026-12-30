use super::*;

fn answered(line: &str) -> Option<Vec<Model>> {
    claude_answer(&serde_json::from_str(line).expect("a JSON line"))
}

#[test]
fn the_agents_model_list_is_read_from_its_control_answer() {
    let models = answered(
        r#"{"type":"control_response","response":{"subtype":"success","request_id":"probe","response":{"models":[{"value":"default","resolvedModel":"claude-opus-5-5","displayName":"Default (recommended)"},{"value":"opus","displayName":"Opus 5.5"},{"value":"sonnet","displayName":"Sonnet 5.5"},{"value":"cc-update-required-1","displayName":"Update","disabled":true},{"value":"claude-haiku-4-5-20251001"},{"value":" "},{"value":null}]}}}"#,
    )
    .expect("a model list");
    let listed: Vec<(&str, &str)> = models
        .iter()
        .map(|model| (model.value.as_str(), model.label.as_str()))
        .collect();
    assert_eq!(
        listed,
        vec![
            ("opus", "Opus 5.5"),
            ("sonnet", "Sonnet 5.5"),
            ("claude-haiku-4-5-20251001", "claude-haiku-4-5-20251001"),
        ],
        "the default row, a disabled one and nameless ones stay out"
    );
}

#[test]
fn an_answer_without_a_model_list_gives_none() {
    assert!(answered(r#"{"type":"system","subtype":"hook_started"}"#).is_none());
    assert!(
        answered(
            r#"{"type":"control_response","response":{"subtype":"error","response":{"models":[]}}}"#
        )
        .is_none()
    );
}

#[test]
fn a_codex_model_page_is_read_with_its_names_and_cursor() {
    let page = serde_json::json!({
        "data": [
            {"model": "gpt-5.6-sol", "displayName": "GPT-5.6 Sol"},
            {"id": "gpt-5.5"},
            {"model": "gpt-5.5-codex", "displayName": "GPT-5.5 Codex", "hidden": true},
            {"model": "   "},
            {"model": "gpt-5.4-mini", "displayName": "  "}
        ],
        "nextCursor": "page-2"
    });

    let (models, cursor) = listed_codex_models(&page);
    assert_eq!(
        models,
        vec![
            Model {
                value: String::from("gpt-5.6-sol"),
                label: String::from("GPT-5.6 Sol"),
            },
            Model {
                value: String::from("gpt-5.5"),
                label: String::from("gpt-5.5"),
            },
            Model {
                value: String::from("gpt-5.4-mini"),
                label: String::from("gpt-5.4-mini"),
            },
        ],
        "a hidden row, a nameless one and a blank one stay out"
    );
    assert_eq!(cursor.as_deref(), Some("page-2"));

    let (none, cursor) = listed_codex_models(&serde_json::json!({}));
    assert!(none.is_empty());
    assert_eq!(cursor, None);
}

#[test]
fn an_acp_session_lists_its_model_config_options() {
    let opened = serde_json::json!({
        "sessionId": "s1",
        "configOptions": [
            {
                "id": "mode",
                "category": "mode",
                "type": "select",
                "options": [{ "value": "default", "name": "Default" }]
            },
            {
                "id": "model",
                "name": "Model",
                "category": "model",
                "type": "select",
                "currentValue": "gemini-3.8-flash",
                "options": [
                    { "value": "gemini-3.8-flash", "name": "Gemini 3.8 Flash" },
                    { "value": "gemini-3.8-flash", "name": "Duplicate" },
                    { "value": "   ", "name": "Blank" },
                    { "value": "gemini-3.1-pro", "name": "  " },
                    {
                        "name": "Grouped",
                        "options": [
                            { "value": "claude-sonnet-4-6", "name": "Claude Sonnet 4.6" },
                            { "value": "gpt-oss-120b" }
                        ]
                    }
                ]
            }
        ]
    });

    assert_eq!(
        listed_acp_models(&opened),
        vec![
            Model {
                value: String::from("gemini-3.8-flash"),
                label: String::from("Gemini 3.8 Flash"),
            },
            Model {
                value: String::from("gemini-3.1-pro"),
                label: String::from("gemini-3.1-pro"),
            },
            Model {
                value: String::from("claude-sonnet-4-6"),
                label: String::from("Claude Sonnet 4.6"),
            },
            Model {
                value: String::from("gpt-oss-120b"),
                label: String::from("gpt-oss-120b"),
            },
        ]
    );
    assert!(listed_acp_models(&serde_json::json!({})).is_empty());
    assert!(
        listed_acp_models(&serde_json::json!({
            "configOptions": [{ "id": "mode", "category": "mode", "options": [] }]
        }))
        .is_empty()
    );
}

#[cfg(unix)]
mod unix {
    use std::time::Duration;
    use std::time::Instant;

    use super::super::super::Status;
    use super::super::super::open_code;
    use super::*;

    #[test]
    fn opencode_reports_a_stored_login_and_lists_its_models() {
        let root = std::env::temp_dir().join(format!("dotori-opencode-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(&root).expect("made");
        let agent = root.join("opencode");
        dotori_testing::program(
            &agent,
            concat!(
                "#!/bin/sh\n",
                "case \"$2\" in\n",
                "  auth) echo 'OpenCode  Personal  stored';;\n",
                "  models) printf 'opencode-go/a\\nopencode-go/b\\nopencode-go/a\\n';;\n",
                "esac\n",
            ),
        );

        let status = open_code(&agent, None, &[], String::from("2.0"));
        assert_eq!(
            status,
            Status::Ready {
                version: String::from("2.0"),
                account: None,
                plan: None,
            }
        );
        assert_eq!(
            open_code_models(agent, None, &[]),
            vec![
                Model {
                    value: String::from("opencode-go/a"),
                    label: String::from("opencode-go/a"),
                },
                Model {
                    value: String::from("opencode-go/b"),
                    label: String::from("opencode-go/b"),
                },
            ]
        );
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn pi_lists_the_models_a_provider_registered() {
        let root = std::env::temp_dir().join(format!("dotori-pi-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(&root).expect("made");
        let agent = root.join("pi");
        dotori_testing::program(
            &agent,
            concat!(
                "#!/bin/sh\n",
                "printf 'provider  model        context  max-out  thinking  images\\n'\n",
                "printf 'vllm      qwen3.6-35b  128K     16.4K    no        no\\n'\n",
                "printf 'openai    gpt-5.6-sol  200K     32K      yes       yes\\n'\n",
            ),
        );

        assert_eq!(
            pi_models(agent, None, &[]),
            vec![
                Model {
                    value: String::from("vllm/qwen3.6-35b"),
                    label: String::from("vllm/qwen3.6-35b"),
                },
                Model {
                    value: String::from("openai/gpt-5.6-sol"),
                    label: String::from("openai/gpt-5.6-sol"),
                },
            ]
        );
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn the_model_list_is_taken_as_soon_as_the_agent_answers() {
        let root = std::env::temp_dir().join(format!("dotori-models-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(&root).expect("made");
        let agent = root.join("claude");
        dotori_testing::program(
            &agent,
            concat!(
                "#!/bin/sh\n",
                "read -r asked\n",
                "echo '{\"type\":\"system\",\"subtype\":\"init\"}'\n",
                "echo '{\"type\":\"control_response\",\"response\":{\"subtype\":\"success\",",
                "\"response\":{\"models\":[{\"value\":\"opus\",\"displayName\":\"Opus 5.5\"}]}}}'\n",
                "sleep 30\n",
            ),
        );

        let started = Instant::now();
        let models = claude_models(agent, None, &[]);
        assert_eq!(
            models,
            vec![Model {
                value: String::from("opus"),
                label: String::from("Opus 5.5"),
            }]
        );
        assert!(
            started.elapsed() < Duration::from_secs(5),
            "an agent that stays up after answering is not waited for"
        );
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn antigravity_lists_models_in_an_isolated_probe_folder_and_cleans_up() {
        let root =
            std::env::temp_dir().join(format!("dotori-agy-test-{}", uuid::Uuid::now_v7().simple()));
        let source_gemini = root.join("source-gemini");
        std::fs::create_dir_all(source_gemini.join("antigravity-cli").join("brain"))
            .expect("made brain");
        std::fs::create_dir_all(source_gemini.join("config")).expect("made config");
        std::fs::write(source_gemini.join("antigravity-unified-session"), "")
            .expect("wrote unified flag");
        std::fs::write(
            source_gemini.join("config").join("config.json"),
            "{\"gateway\":true}",
        )
        .expect("wrote config");
        std::fs::write(
            source_gemini.join("antigravity-cli").join("settings.json"),
            "{}",
        )
        .expect("wrote settings");
        std::fs::write(
            source_gemini
                .join("antigravity-cli")
                .join("installation_id"),
            "inst-123",
        )
        .expect("wrote install id");
        std::fs::write(
            source_gemini
                .join("antigravity-cli")
                .join("antigravity-oauth-token"),
            "tok",
        )
        .expect("wrote token");
        std::fs::write(
            source_gemini
                .join("antigravity-cli")
                .join("brain")
                .join("keep-me.txt"),
            "conversation",
        )
        .expect("wrote conversation");

        let record = root.join("record.txt");
        let agent = root.join("agy");
        let script = format!(
            concat!(
                "#!/bin/sh\n",
                "gemini_dir=\"$3\"\n",
                "printf 'args=%s|%s|%s|%s|%s\\n' \"$1\" \"$2\" \"$3\" \"$4\" \"$5\" > '{}'\n",
                "printf 'auto_update=%s\\n' \"$AGY_CLI_DISABLE_AUTO_UPDATE\" >> '{}'\n",
                "printf 'has_settings=%d\\n' \"$(test -f \"$gemini_dir/antigravity-cli/settings.json\" && echo 1 || echo 0)\" >> '{}'\n",
                "printf 'has_install=%s\\n' \"$(cat \"$gemini_dir/antigravity-cli/installation_id\" 2>/dev/null)\" >> '{}'\n",
                "printf 'has_token=%d\\n' \"$(test -f \"$gemini_dir/antigravity-cli/antigravity-oauth-token\" && echo 1 || echo 0)\" >> '{}'\n",
                "printf 'has_config=%d\\n' \"$(test -f \"$gemini_dir/config/config.json\" && echo 1 || echo 0)\" >> '{}'\n",
                "printf 'has_unified=%d\\n' \"$(test -f \"$gemini_dir/antigravity-unified-session\" && echo 1 || echo 0)\" >> '{}'\n",
                "printf 'has_brain=%d\\n' \"$(test -e \"$gemini_dir/antigravity-cli/brain/keep-me.txt\" && echo 1 || echo 0)\" >> '{}'\n",
                "read -r init_req\n",
                "printf 'init=%s\\n' \"$init_req\" >> '{}'\n",
                "echo 'startup banner'\n",
                "echo '{{\"jsonrpc\":\"2.0\",\"id\":1,\"result\":{{\"protocolVersion\":1}}}}'\n",
                "read -r new_req\n",
                "printf 'new=%s\\n' \"$new_req\" >> '{}'\n",
                "echo '{{\"jsonrpc\":\"2.0\",\"id\":2,\"method\":\"ping\",\"params\":{{}}}}'\n",
                "echo '{{\"jsonrpc\":\"2.0\",\"id\":2,\"result\":{{\"sessionId\":\"s1\",\"configOptions\":[{{\"id\":\"model\",\"category\":\"model\",\"type\":\"select\",\"options\":[{{\"value\":\"gemini-3.8-flash\",\"name\":\"Gemini 3.8 Flash\"}},{{\"value\":\"gemini-3.1-pro\",\"name\":\"Gemini 3.1 Pro\"}}]}}]}}}}'\n",
                "sleep 30\n",
            ),
            record.display(),
            record.display(),
            record.display(),
            record.display(),
            record.display(),
            record.display(),
            record.display(),
            record.display(),
            record.display(),
            record.display(),
        );
        dotori_testing::program(&agent, &script);

        let started = Instant::now();
        let models = antigravity_models_from(agent, None, &[], Some(&source_gemini));
        assert_eq!(
            models,
            vec![
                Model {
                    value: String::from("gemini-3.8-flash"),
                    label: String::from("Gemini 3.8 Flash"),
                },
                Model {
                    value: String::from("gemini-3.1-pro"),
                    label: String::from("Gemini 3.1 Pro"),
                },
            ]
        );
        assert!(
            started.elapsed() < Duration::from_secs(5),
            "an agent that stays up after answering is not waited for"
        );

        let recorded = std::fs::read_to_string(&record).expect("recorded");
        let args_line = recorded
            .lines()
            .find_map(|line| line.strip_prefix("args="))
            .expect("args line");
        let parts: Vec<&str> = args_line.split('|').collect();
        assert_eq!(parts[0], "acp");
        assert_eq!(parts[1], "--gemini-dir");
        assert_eq!(parts[3], "--app-data-dir");
        assert_eq!(parts[4], "antigravity-cli");
        let probe_gemini = PathBuf::from(parts[2]);
        assert!(
            !probe_gemini.exists(),
            "isolated probe directory is removed after reading models"
        );
        assert!(recorded.contains("auto_update=true\n"), "{recorded}");
        assert!(recorded.contains("has_settings=1\n"), "{recorded}");
        assert!(recorded.contains("has_install=inst-123\n"), "{recorded}");
        assert!(recorded.contains("has_token=1\n"), "{recorded}");
        assert!(recorded.contains("has_config=1\n"), "{recorded}");
        assert!(recorded.contains("has_unified=1\n"), "{recorded}");
        assert!(
            recorded.contains("has_brain=0\n"),
            "conversation history must not be copied into the probe home: {recorded}"
        );
        assert!(
            source_gemini
                .join("antigravity-cli")
                .join("brain")
                .join("keep-me.txt")
                .is_file()
        );
        let _ = std::fs::remove_dir_all(&root);
    }

    fn tells_a_model(kind: RunnerKind) -> &'static str {
        match kind {
            RunnerKind::ClaudeCode => concat!(
                "read -r asked\n",
                "echo '{\"type\":\"control_response\",\"response\":{\"subtype\":\"success\",",
                "\"response\":{\"models\":[{\"value\":\"one\"}]}}}'\n",
            ),
            RunnerKind::Codex => concat!(
                "read -r init\n",
                "echo '{\"id\":1,\"result\":{}}'\n",
                "read -r ready\nread -r list\n",
                "echo '{\"id\":2,\"result\":{\"data\":[{\"model\":\"one\"}]}}'\n",
            ),
            RunnerKind::OpenCode => "echo one\n",
            RunnerKind::Pi => "echo 'vllm one 128K'\n",
            RunnerKind::Gemini => concat!(
                "[ \"$1\" = --acp ] || exit 1\n",
                "read -r init\n",
                "echo '{\"jsonrpc\":\"2.0\",\"id\":1,\"result\":{\"protocolVersion\":1}}'\n",
                "read -r new\n",
                "echo '{\"jsonrpc\":\"2.0\",\"id\":2,\"result\":{\"sessionId\":\"s1\",",
                "\"models\":{\"currentModelId\":\"one\",\"availableModels\":[",
                "{\"modelId\":\"one\",\"name\":\"One\"}]}}}'\n",
            ),
            RunnerKind::Antigravity => concat!(
                "read -r init\n",
                "echo '{\"jsonrpc\":\"2.0\",\"id\":1,\"result\":{\"protocolVersion\":1}}'\n",
                "read -r new\n",
                "echo '{\"jsonrpc\":\"2.0\",\"id\":2,\"result\":{\"sessionId\":\"s1\",",
                "\"configOptions\":[{\"id\":\"model\",\"category\":\"model\",",
                "\"options\":[{\"value\":\"one\"}]}]}}'\n",
            ),
        }
    }

    #[test]
    fn every_agent_lists_the_models_its_login_offers() {
        let root = std::env::temp_dir().join(format!(
            "dotori-every-models-{}",
            uuid::Uuid::now_v7().simple()
        ));
        std::fs::create_dir_all(&root).expect("made");
        for kind in RunnerKind::ALL {
            let agent = root.join(format!("{kind:?}"));
            dotori_testing::program(&agent, &format!("#!/bin/sh\n{}", tells_a_model(kind)));
            let listed = models(kind, Some(&agent), None, &[]);
            assert_eq!(listed.len(), 1, "{kind:?}");
            assert!(listed[0].value.ends_with("one"), "{kind:?}");
        }
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn antigravity_returns_none_promptly_when_session_new_refuses() {
        let root =
            std::env::temp_dir().join(format!("dotori-agy-err-{}", uuid::Uuid::now_v7().simple()));
        std::fs::create_dir_all(&root).expect("made");
        let agent = root.join("agy");
        dotori_testing::program(
            &agent,
            concat!(
                "#!/bin/sh\n",
                "read -r init_req\n",
                "echo '{\"jsonrpc\":\"2.0\",\"id\":1,\"result\":{\"protocolVersion\":1}}'\n",
                "read -r new_req\n",
                "echo '{\"jsonrpc\":\"2.0\",\"id\":2,\"error\":{\"code\":-32000,\"message\":\"Authentication required\"}}'\n",
                "sleep 30\n",
            ),
        );

        let started = Instant::now();
        let models = antigravity_models_from(agent, None, &[], None);
        assert!(models.is_empty());
        assert!(
            started.elapsed() < Duration::from_secs(5),
            "an error answer ends the probe without waiting for the timeout"
        );
        let _ = std::fs::remove_dir_all(&root);
    }
}
