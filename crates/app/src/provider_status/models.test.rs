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
}
