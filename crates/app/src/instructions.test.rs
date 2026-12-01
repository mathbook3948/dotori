use std::sync::atomic::AtomicUsize;
use std::sync::atomic::Ordering;

use serde_json::json;

use super::*;
use crate::settings::UNCHOSEN_MS;

static NEXT: AtomicUsize = AtomicUsize::new(0);

fn settings_path() -> PathBuf {
    let n = NEXT.fetch_add(1, Ordering::SeqCst);
    let folder =
        std::env::temp_dir().join(format!("dotori-instructions-{}-{n}", std::process::id()));
    let _ = std::fs::remove_dir_all(&folder);
    std::fs::create_dir_all(&folder).expect("a folder");
    folder.join("settings.sqlite3")
}

fn kept(path: &Path) -> Vec<String> {
    read(path).expect("read")
}

#[test]
fn instructions_are_kept_one_per_line_in_the_order_given() {
    let path = settings_path();

    add(&path, "존댓말로 답해 줘").expect("added");
    add(&path, "  나를\n민수 님이라고\u{2028}불러 줘\t").expect("added");
    add(&path, "존댓말로 답해 줘").expect("the same one again");

    assert_eq!(
        kept(&path),
        ["존댓말로 답해 줘", "나를 민수 님이라고 불러 줘"]
    );
}

#[test]
fn an_empty_too_long_or_one_too_many_instruction_is_refused_and_nothing_changes() {
    let path = settings_path();

    assert_eq!(add(&path, " \n "), Err(Refused::Empty));
    assert_eq!(
        add(&path, &"가".repeat(MAX_LENGTH + 1)),
        Err(Refused::TooLong)
    );
    add(&path, &"가".repeat(MAX_LENGTH)).expect("the longest fits");
    for n in 1..MAX_LINES {
        add(&path, &format!("규칙 {n}")).expect("added");
    }
    let before = settings::changes(&path);

    assert_eq!(add(&path, "하나 더"), Err(Refused::Full));
    assert_eq!(kept(&path).len(), MAX_LINES);
    assert_eq!(settings::changes(&path), before, "a refusal writes nothing");
}

#[test]
fn a_change_goes_through_the_settings_with_its_time_and_leaves_the_other_parts_alone() {
    let path = settings_path();
    settings::kept_at(&path, json!({"assistant": {"name": "별"}}));
    let before = settings::changes(&path).expect("counted");

    add(&path, "답은 짧게 해 줘").expect("added");

    let (settings, times) = Settings::load_timed(&path).expect("loaded");
    assert_eq!(settings.instructions, ["답은 짧게 해 줘"]);
    assert_eq!(
        settings
            .assistant
            .and_then(|assistant| assistant.name)
            .as_deref(),
        Some("별")
    );
    assert!(times[PART] > UNCHOSEN_MS, "kept with the time it changed");
    assert!(settings::changes(&path).expect("counted") > before);

    assert!(remove(&path, "답은 짧게 해 줘").expect("removed"));
    let (settings, times) = Settings::load_timed(&path).expect("loaded");
    assert!(settings.instructions.is_empty());
    assert!(
        times.contains_key(PART),
        "removing the last one is a change too, for the other PCs"
    );
}

#[test]
fn a_line_is_changed_in_place_and_emptying_it_removes_it() {
    let path = settings_path();
    for line in ["하나", "둘", "셋"] {
        add(&path, line).expect("added");
    }

    replace(&path, "둘", "두울").expect("changed");
    assert_eq!(kept(&path), ["하나", "두울", "셋"]);

    replace(&path, "하나", "셋").expect("changed");
    assert_eq!(
        kept(&path),
        ["두울", "셋"],
        "a line made like another is one"
    );

    replace(&path, "두울", "  ").expect("emptied");
    assert_eq!(kept(&path), ["셋"]);

    replace(&path, "지워진 줄", "넷").expect("added");
    assert_eq!(
        kept(&path),
        ["셋", "넷"],
        "a line removed elsewhere meanwhile is kept as written"
    );
}

#[test]
fn removing_says_whether_a_line_read_so() {
    let path = settings_path();
    add(&path, "반말로 해 줘").expect("added");

    assert!(!remove(&path, "존댓말로 해 줘").expect("looked"));
    assert!(remove(&path, " 반말로 해 줘\n").expect("removed"));
    assert!(kept(&path).is_empty());
}

#[test]
fn the_model_is_told_which_lines_there_are_when_it_names_none_of_them() {
    let path = settings_path();
    add(&path, "답은 짧게 해 줘").expect("added");

    let refused = remove_told(&path, &json!({"text": "짧게"})).expect_err("no line reads so");
    assert!(refused.contains("- 답은 짧게 해 줘"), "{refused}");

    let done = remove_told(&path, &json!({"text": "답은 짧게 해 줘"})).expect("removed");
    assert_eq!(done, "Removed the instruction.");
    assert!(
        remove_told(&path, &json!({"text": "답은 짧게 해 줘"}))
            .expect_err("none left")
            .contains("no instructions")
    );
    assert!(add_told(&path, &json!({})).is_err());
}

#[test]
fn the_instructions_follow_the_system_prompt_as_the_owners_words_on_one_line_each() {
    assert_eq!(attached(&[]), None);
    assert_eq!(attached(&[String::from(" \n")]), None);

    let told = attached(&[
        String::from("나를 민수 님이라고 불러 줘"),
        String::from("답은\n짧게"),
    ])
    .expect("told");

    assert!(told.contains("in the owner's own words"), "{told}");
    assert!(
        told.ends_with("\n- 나를 민수 님이라고 불러 줘\n- 답은 짧게"),
        "{told}"
    );
}

#[test]
fn each_request_carries_the_same_words_until_the_instructions_change() {
    let path = settings_path();
    let attach = Attach::new(path.clone());
    assert_eq!(attach.context(), None);

    add(&path, "존댓말로 답해 줘").expect("added");
    let first = attach.context().expect("told");
    assert!(first.contains("- 존댓말로 답해 줘"));
    assert_eq!(attach.context(), Some(first.clone()));

    add(&path, "답은 짧게 해 줘").expect("added");
    let second = attach.context().expect("told");
    assert!(
        second.starts_with(&first),
        "earlier lines stay as they were"
    );
    assert!(second.ends_with("- 답은 짧게 해 줘"));
}
