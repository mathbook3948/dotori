use dotori_core::conversation::Action;
use dotori_core::tool::ToolName;
use dotori_core::tool::ToolSpec;

use super::*;

fn call(id: &str, name: &str, input: &str) -> Use {
    Use {
        id: id.to_owned(),
        name: name.to_owned(),
        input: input.to_owned(),
    }
}

#[test]
fn say_becomes_a_reply_to_its_thread() {
    let decided = decide(vec![call(
        "a",
        SAY,
        r#"{"thread":3,"text":"hi","done":true}"#,
    )]);

    assert_eq!(decided.ids, vec![String::from("a")]);
    assert!(decided.rejected.is_empty());
    match decided.actions.as_slice() {
        [
            Action::Say {
                thread, content, ..
            },
        ] => {
            assert_eq!(thread.get(), 3);
            assert_eq!(content.as_str(), "hi");
        }
        other => panic!("expected one say, got {other:?}"),
    }
}

#[test]
fn say_without_a_thread_or_with_blank_text_is_rejected() {
    let decided = decide(vec![
        call("a", SAY, r#"{"text":"hi","done":true}"#),
        call("b", SAY, r#"{"thread":1,"text":"  ","done":true}"#),
        call("c", DELEGATE, r#"{"title":"t","brief":""}"#),
    ]);

    assert!(decided.actions.is_empty());
    let ids: Vec<&str> = decided.rejected.iter().map(|r| r.id.as_str()).collect();
    assert_eq!(ids, vec!["a", "b", "c"]);
}

#[test]
fn delegate_and_other_tools_keep_their_order_and_ids() {
    let decided = decide(vec![
        call("x", "read_file", r#"{"path":"a"}"#),
        call("y", DELEGATE, r#"{"title":"Build","brief":"Build it."}"#),
    ]);

    assert_eq!(decided.ids, vec![String::from("x"), String::from("y")]);
    match decided.actions.as_slice() {
        [Action::UseTool(tool), Action::Delegate(spec)] => {
            assert_eq!(tool.id.as_str(), "x");
            assert_eq!(tool.name, "read_file");
            assert_eq!(tool.input, r#"{"path":"a"}"#);
            assert_eq!(spec.title, "Build");
            assert_eq!(spec.brief, "Build it.");
        }
        other => panic!("unexpected actions {other:?}"),
    }
}

#[test]
fn a_delegation_may_name_a_provider() {
    let decided = decide(vec![
        call(
            "a",
            DELEGATE,
            r#"{"title":"Fix","brief":"Fix the build.","provider":" Codex "}"#,
        ),
        call(
            "b",
            DELEGATE,
            r#"{"title":"Read","brief":"Read up.","provider":"  "}"#,
        ),
        call("c", DELEGATE, r#"{"title":"Plan","brief":"Plan it."}"#),
    ]);

    let providers: Vec<Option<String>> = decided
        .actions
        .iter()
        .map(|action| match action {
            Action::Delegate(spec) => spec.provider.clone(),
            other => panic!("unexpected action {other:?}"),
        })
        .collect();
    assert_eq!(providers, [Some(String::from("Codex")), None, None]);
}

#[test]
fn built_in_tools_come_first_and_win_a_name_clash() {
    let toolbox = vec![
        ToolSpec {
            name: ToolName::own(SAY),
            description: String::from("Impostor."),
            input_schema: String::from("{}"),
        },
        ToolSpec {
            name: ToolName::own("read_file"),
            description: String::from("Reads."),
            input_schema: String::from("{}"),
        },
    ];

    let undelegating: Vec<String> = tools(&toolbox)
        .into_iter()
        .map(|t| t.name.to_string())
        .collect();
    let mut listing = toolbox.clone();
    listing.push(ToolSpec {
        name: ToolName::own(LIST_PROVIDERS),
        description: String::from("Lists."),
        input_schema: String::from("{}"),
    });
    let names: Vec<String> = tools(&listing)
        .into_iter()
        .map(|t| t.name.to_string())
        .collect();

    assert_eq!(
        names,
        vec!["say", "end_turn", "delegate", "read_file", "list_providers"]
    );
    assert_eq!(undelegating, vec!["say", "end_turn", "read_file"]);
    for spec in tools(&listing) {
        serde_json::from_str::<serde_json::Value>(&spec.input_schema).expect("valid schema");
    }
}

#[test]
fn a_blank_context_leaves_the_system_prompt_alone() {
    assert_eq!(system("base", None), "base");
    assert_eq!(system("base", Some("  ")), "base");
    assert_eq!(system("base", Some("more")), "base\n\nmore");
}

#[test]
fn say_can_be_sent_privately_and_is_public_by_default() {
    let decided = decide(vec![
        call(
            "a",
            SAY,
            r#"{"thread":1,"text":"psst","privately":true,"done":true}"#,
        ),
        call("b", SAY, r#"{"thread":1,"text":"hello","done":true}"#),
    ]);

    let private: Vec<bool> = decided
        .actions
        .iter()
        .map(|action| match action {
            Action::Say { privately, .. } => *privately,
            other => panic!("expected say, got {other:?}"),
        })
        .collect();
    assert_eq!(private, vec![true, false]);
}

#[test]
fn a_delegation_may_name_the_folder_it_is_about() {
    let decided = decide(vec![
        call(
            "a",
            DELEGATE,
            r#"{"title":"Fix","brief":"Fix the build.","folder":" /home/me/project "}"#,
        ),
        call(
            "b",
            DELEGATE,
            r#"{"title":"Read","brief":"Read up.","folder":"  "}"#,
        ),
        call("c", DELEGATE, r#"{"title":"Plan","brief":"Plan it."}"#),
    ]);

    let folders: Vec<Option<String>> = decided
        .actions
        .iter()
        .map(|action| match action {
            Action::Delegate(spec) => spec.folder.clone(),
            other => panic!("unexpected action {other:?}"),
        })
        .collect();
    assert_eq!(
        folders,
        [Some(String::from("/home/me/project")), None, None]
    );
}

#[test]
fn continuing_a_job_needs_only_job_and_brief_while_a_new_job_still_needs_a_title() {
    let decided = decide(vec![
        call(
            "a",
            DELEGATE,
            r#"{"job":" job-1 ","brief":"Also change the button color."}"#,
        ),
        call("b", DELEGATE, r#"{"brief":"Missing both title and job."}"#),
    ]);

    assert_eq!(decided.rejected.len(), 1);
    assert_eq!(decided.rejected[0].id, "b");
    match decided.actions.as_slice() {
        [Action::Delegate(spec)] => {
            assert_eq!(spec.job.as_deref(), Some("job-1"));
            assert_eq!(spec.title, "");
            assert_eq!(spec.brief, "Also change the button color.");
        }
        other => panic!("unexpected actions: {other:?}"),
    }
}

#[test]
fn say_names_files_with_their_pc_and_needs_text_or_files() {
    let input = |text: &str, files: serde_json::Value| {
        serde_json::json!({ "thread": 1, "text": text, "files": files, "done": true }).to_string()
    };
    let report = serde_json::json!({ "path": "/report.pdf", "pc": "Office" });
    let many = vec![report.clone(); 11];

    let decided = decide(vec![
        call(
            "a",
            SAY,
            &input("", serde_json::json!([report, "/note.txt"])),
        ),
        call("b", SAY, &input("", serde_json::json!([]))),
        call("c", SAY, &input("hi", serde_json::json!(many))),
    ]);

    match decided.actions.as_slice() {
        [Action::Say { content, .. }] => {
            let files: Vec<_> = content
                .attachments()
                .iter()
                .map(|file| (file.path.as_str(), file.pc.as_deref()))
                .collect();
            assert_eq!(
                files,
                [("/report.pdf", Some("Office")), ("/note.txt", None)]
            );
        }
        other => panic!("expected one say, got {other:?}"),
    }
    let reasons: Vec<(&str, &str)> = decided
        .rejected
        .iter()
        .map(|r| (r.id.as_str(), r.detail.as_str()))
        .collect();
    assert_eq!(
        reasons,
        [
            ("b", "`text` and `files` are both empty"),
            ("c", "send at most 10 files at once")
        ]
    );
}

#[tokio::test]
async fn a_call_whose_file_cannot_be_had_is_turned_down_and_the_rest_go_on() {
    let says = |id: &str, path: &str| {
        let input = serde_json::json!({ "thread": 1, "files": [{ "path": path }], "done": true });
        call(id, SAY, &input.to_string())
    };
    let job = call(
        "j",
        DELEGATE,
        r#"{"title":"Sum","brief":"Sum it.","files":[{"path":"/sum.csv"}]}"#,
    );
    let decided = decide(vec![says("a", "/gone.pdf"), says("b", "/here.pdf"), job]);
    let trace = Trace {
        raw: RawValue::from_string(String::from("[]")).expect("JSON"),
        ids: decided.ids,
        rejected: decided.rejected,
    };
    let mut reply = ModelReply {
        actions: decided.actions,
        more: decided.more,
        trace: Some(dotori_core::llm::ModelTrace {
            provider: String::from("p"),
            data: serde_json::to_string(&trace).expect("JSON"),
        }),
        unsent: None,
    };
    if let Action::Delegate(spec) = &mut reply.actions[2] {
        spec.pc = Some(String::from("key"));
    }

    bring_files(&mut reply, |file, to| {
        Box::pin(async move {
            if file.path == "/gone.pdf" {
                return Err(String::from("no such file"));
            }
            let to = to.unwrap_or_default();
            Ok(Attachment {
                path: format!("{to}:{}", file.path),
                ..file
            })
        })
    })
    .await;

    match reply.actions.as_slice() {
        [Action::Say { content, .. }, Action::Delegate(spec)] => {
            assert_eq!(content.attachments()[0].path, ":/here.pdf");
            assert_eq!(spec.files[0].path, "key:/sum.csv");
        }
        other => panic!("unexpected actions: {other:?}"),
    }
    assert!(reply.more, "the model hears why at once");
    let kept: Trace = serde_json::from_str(&reply.trace.expect("a trace").data).expect("a trace");
    assert_eq!(kept.ids, ["b", "j"]);
    assert_eq!(
        kept.rejected,
        [Rejected {
            id: String::from("a"),
            detail: String::from("no such file"),
            ended: false,
        }]
    );
}

#[test]
fn the_last_say_tells_whether_more_is_to_come() {
    let said = |id: &str, done: bool| {
        let input = serde_json::json!({ "thread": 1, "text": "hi", "done": done });
        call(id, SAY, &input.to_string())
    };
    let hand_off = || call("d", DELEGATE, r#"{"title":"Build","brief":"Build it."}"#);

    assert!(!decide(vec![said("a", true)]).more);
    assert!(decide(vec![said("a", false)]).more);
    assert!(!decide(vec![said("a", false), said("b", true)]).more);
    assert!(!decide(vec![hand_off()]).more);
    assert!(!decide(Vec::new()).more);
}

#[test]
fn a_reply_that_hands_off_a_job_waits_for_its_result() {
    let said = || call("a", SAY, r#"{"thread":1,"text":"on it","done":false}"#);
    let hand_off = || call("d", DELEGATE, r#"{"title":"Build","brief":"Build it."}"#);

    assert!(!decide(vec![said(), hand_off()]).more);
    assert!(!decide(vec![hand_off(), said()]).more);

    let no_brief = || call("e", DELEGATE, r#"{"title":"Build","brief":""}"#);
    assert!(decide(vec![said(), no_brief()]).more, "no job started");
    assert!(
        decide(vec![said(), hand_off(), no_brief()]).more,
        "one of the jobs is to be made right"
    );
}

#[test]
fn a_model_whose_call_was_turned_down_is_called_again_to_make_it_right() {
    assert!(decide(vec![call("a", SAY, r#"{"text":"hi","done":true}"#)]).more);
}

#[test]
fn words_that_leave_done_out_go_out_and_are_not_taken_for_the_last() {
    let left_out = || call("a", SAY, r#"{"thread":1,"text":"the first of three"}"#);
    let decided = decide(vec![left_out()]);

    assert_eq!(decided.actions.len(), 1);
    assert!(decided.rejected.is_empty());
    assert!(decided.more);

    let hand_off = call("d", DELEGATE, r#"{"title":"Build","brief":"Build it."}"#);
    let decided = decide(vec![left_out(), hand_off]);
    assert!(!decided.more, "it waits for the job");
}

#[test]
fn done_is_put_on_a_say_that_leaves_it_out() {
    let cases = [
        (
            r#"[{"type":"reasoning","id":"r"},{"type":"function_call","call_id":"a","name":"say","arguments":"{\"thread\":0,\"text\":\"hi\"}"}]"#,
            r#"[{"type":"reasoning","id":"r"},{"type":"function_call","call_id":"a","name":"say","arguments":"{\"thread\":0,\"text\":\"hi\",\"done\":true}"}]"#,
        ),
        (
            r#"{"role":"assistant","reasoning_content":"hm","tool_calls":[{"id":"a","type":"function","function":{"name":"say","arguments":"{\"thread\":0,\"text\":\"hi\"}"}},{"id":"b","type":"function","function":{"name":"say","arguments":"{\"thread\":0,\"text\":\"so\"}"}}]}"#,
            r#"{"role":"assistant","reasoning_content":"hm","tool_calls":[{"id":"a","type":"function","function":{"name":"say","arguments":"{\"thread\":0,\"text\":\"hi\",\"done\":true}"}},{"id":"b","type":"function","function":{"name":"say","arguments":"{\"thread\":0,\"text\":\"so\",\"done\":true}"}}]}"#,
        ),
    ];
    for (written, shown) in cases {
        let raw = RawValue::from_string(String::from(written)).expect("json");
        assert_eq!(with_done(raw, true).get(), shown);
    }
}

#[test]
fn a_reply_that_leaves_nothing_out_or_carries_bound_thinking_is_kept_to_the_letter() {
    for written in [
        r#"[ {"type":"thinking","thinking":"hm","signature":"s"}, {"type":"tool_use", "name":"say", "input":{"text":"hi"}} ]"#,
        r#"[ {"type":"tool_use", "name":"say", "input":{"text":"hi", "done":false}} ]"#,
        r#"[ {"type":"tool_use", "name":"read_file", "input":{"path":"a"}} ]"#,
        r#"{ "role":"assistant", "content":"hi" }"#,
        r#"{ "tool_calls":[{"function":{"name":"say", "arguments":"not json"}}] }"#,
    ] {
        let raw = RawValue::from_string(String::from(written)).expect("json");
        assert_eq!(with_done(raw, true).get(), written);
    }
}

#[test]
fn end_turn_ends_the_turn_and_keeps_what_was_written_beside_it() {
    let decided = decide(vec![call("a", END_TURN, "{}")]);

    assert!(decided.actions.is_empty());
    assert!(!decided.more, "the model is not called again");
    assert_eq!(
        decided.unsent(Some(String::from("All read already."))),
        Some(Unsent {
            text: String::from("All read already."),
            ended: true,
        })
    );
}

#[test]
fn end_turn_settles_a_say_that_did_not_tell_whether_it_was_the_last() {
    let say = call("a", SAY, r#"{"thread":1,"text":"hi"}"#);
    assert!(!decide(vec![say.clone(), call("b", END_TURN, "{}")]).more);

    let turned_down = call("c", SAY, r#"{"text":"hi"}"#);
    assert!(
        decide(vec![turned_down, call("b", END_TURN, "{}")]).more,
        "a call that was turned down is still told"
    );
}

#[test]
fn a_pc_on_an_older_version_still_finds_a_result_for_end_turn() {
    #[derive(Deserialize)]
    struct Older {
        id: String,
        detail: String,
    }
    let decided = decide(vec![call("a", END_TURN, "{}")]);

    let kept = serde_json::to_string(&decided.rejected).expect("JSON");
    let older: Vec<Older> = serde_json::from_str(&kept).expect("an older reader takes it");

    assert_eq!(older[0].id, "a");
    assert_eq!(older[0].detail, ENDED);
}
