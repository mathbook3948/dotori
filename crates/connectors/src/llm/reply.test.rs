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
        vec!["say", "delegate", "read_file", "list_providers"]
    );
    assert_eq!(undelegating, vec!["say", "read_file"]);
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
fn say_sends_files_by_their_paths_and_needs_text_or_files() {
    let folder = std::env::temp_dir().join(format!("dotori-say-{}", std::process::id()));
    std::fs::create_dir_all(&folder).expect("made");
    let report = folder.join("report.pdf");
    std::fs::write(&report, b"%PDF report").expect("written");
    let report = report.to_string_lossy().into_owned();
    let input = |text: &str, files: &[&str]| {
        serde_json::json!({ "thread": 1, "text": text, "files": files, "done": true }).to_string()
    };
    let gone = folder.join("gone.pdf").to_string_lossy().into_owned();
    let many = vec![report.as_str(); 11];

    let decided = decide(vec![
        call("a", SAY, &input("", &[&report])),
        call("b", SAY, &input("", &[])),
        call("c", SAY, &input("hi", &[&gone])),
        call("d", SAY, &input("hi", &["relative.pdf"])),
        call("e", SAY, &input("hi", &many)),
    ]);

    match decided.actions.as_slice() {
        [Action::Say { content, .. }] => {
            assert_eq!(content.as_str(), "");
            assert_eq!(content.attachments()[0].path, report);
            assert_eq!(content.attachments()[0].size, 11);
        }
        other => panic!("expected one say, got {other:?}"),
    }
    let reasons: Vec<(&str, &str)> = decided
        .rejected
        .iter()
        .map(|r| (r.id.as_str(), r.detail.as_str()))
        .collect();
    assert_eq!(reasons[0], ("b", "`text` and `files` are both empty"));
    assert!(reasons[1].1.starts_with(&format!("cannot send {gone}: ")));
    assert_eq!(
        reasons[2],
        ("d", "cannot send relative.pdf: not an absolute path")
    );
    assert_eq!(reasons[3], ("e", "send at most 10 files at once"));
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
