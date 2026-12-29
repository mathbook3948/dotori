use std::sync::atomic::AtomicUsize;
use std::sync::atomic::Ordering;

use rusqlite::Connection;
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

fn save(path: &Path, text: &str) -> Result<String, Refused> {
    save_from(path, &read(path).expect("read"), text)
}

fn kept(path: &Path) -> String {
    read(path).expect("read")
}

#[test]
fn the_instructions_are_kept_as_the_owner_wrote_them() {
    let path = settings_path();

    save(
        &path,
        "  존댓말로 답해 줘\n\n나를 민수 님이라고 불러 줘\r\n",
    )
    .expect("saved");

    assert_eq!(
        kept(&path),
        "존댓말로 답해 줘\n\n나를 민수 님이라고 불러 줘"
    );
}

#[test]
fn instructions_too_long_are_refused_and_nothing_changes() {
    let path = settings_path();
    save(&path, "그대로").expect("saved");
    let before = settings::changes(&path);

    assert_eq!(
        save(&path, &"가".repeat(MAX_LENGTH + 1)),
        Err(Refused::TooLong)
    );
    assert_eq!(settings::changes(&path), before, "a refusal writes nothing");
    assert_eq!(kept(&path), "그대로");
}

#[test]
fn a_part_is_changed_in_place_or_removed() {
    let path = settings_path();
    save(&path, "하나\n둘\n셋").expect("saved");

    edit(&path, "둘", "두울").expect("changed");
    assert_eq!(kept(&path), "하나\n두울\n셋");

    edit(&path, "두울\n", "").expect("removed");
    assert_eq!(kept(&path), "하나\n셋");
    edit(&path, "셋", "").expect("removed with its line");
    assert_eq!(kept(&path), "하나");
    save(&path, "하나\n둘\n셋").expect("saved");
    edit(&path, "둘", "").expect("removed with its line");
    assert_eq!(kept(&path), "하나\n셋", "no empty line is left");
    edit(&path, "하나", "하").expect("changed");
    edit(&path, "하", "").expect("part removed");
    assert_eq!(kept(&path), "셋", "a part alone on its line takes the line");
}

#[test]
fn an_empty_part_adds_the_words_after_what_is_there() {
    let path = settings_path();

    edit(&path, "", "하나").expect("added");
    assert_eq!(kept(&path), "하나");

    edit(&path, "", "둘").expect("added");
    assert_eq!(kept(&path), "하나\n둘");

    assert_eq!(edit(&path, "  ", " "), Err(Refused::Empty));
    assert_eq!(kept(&path), "하나\n둘");
}

#[test]
fn a_part_that_is_not_there_or_is_there_twice_is_refused_and_nothing_changes() {
    let path = settings_path();
    save(&path, "같은 말\n다른 말\n같은 말").expect("saved");
    let before = settings::changes(&path);

    assert_eq!(
        edit(&path, "없는 말", "바꾼 말"),
        Err(Refused::NotFound),
        "no part reads so"
    );
    assert_eq!(
        edit(&path, "같은 말", "바꾼 말"),
        Err(Refused::Ambiguous),
        "the part is not the only one"
    );
    assert_eq!(settings::changes(&path), before, "a refusal writes nothing");
    assert_eq!(kept(&path), "같은 말\n다른 말\n같은 말");
}

#[test]
fn the_model_is_told_what_the_instructions_read_when_its_part_is_not_there() {
    let path = settings_path();
    save(&path, "답은 짧게 해 줘\n반말로 해 줘").expect("saved");

    let refused = edit_told(&path, &json!({"from": "짧게만", "to": "더 짧게"}))
        .expect_err("no part reads so");
    assert!(refused.contains("답은 짧게 해 줘"), "{refused}");
    assert!(refused.contains("반말로 해 줘"), "{refused}");

    let twice = edit_told(&path, &json!({"from": "해 줘", "to": "해 주세요"}))
        .expect_err("more than one part");
    assert!(twice.contains("more than once"), "{twice}");

    let done = edit_told(&path, &json!({"from": "", "to": "존댓말로 해 줘"})).expect("added");
    assert_eq!(done, "Kept as the owner's instructions.");

    assert!(
        edit_told(&path, &json!({"to": "  "}))
            .expect_err("nothing to add")
            .contains("`to` is required")
    );
}

#[test]
fn the_instructions_follow_the_system_prompt_as_lasting_words_not_a_line_for_every_reply() {
    assert_eq!(attached(""), None);
    assert_eq!(attached(" \n "), None);

    let told = attached("나를 민수 님이라고 불러 줘\n답은 짧게").expect("told");

    assert!(told.contains("in the owner's own words"), "{told}");
    assert!(told.contains("hold until the owner changes them"), "{told}");
    assert!(!told.contains("every reply"), "{told}");
    assert!(
        told.ends_with("\n나를 민수 님이라고 불러 줘\n답은 짧게"),
        "{told}"
    );
}

#[test]
fn each_request_carries_the_same_words_until_the_instructions_change() {
    let path = settings_path();
    let topics = Topics::new(path.with_file_name("topics.sqlite3"));
    let attach = Attach::new(path.clone(), topics);
    assert_eq!(attach.context(None), None);

    edit(&path, "", "존댓말로 답해 줘").expect("added");
    let first = attach.context(None).expect("told");
    assert!(first.ends_with("\n존댓말로 답해 줘"));
    assert_eq!(attach.context(None), Some(first.clone()));

    edit(&path, "", "답은 짧게 해 줘").expect("added");
    let second = attach.context(None).expect("told");
    assert!(
        second.starts_with(&first),
        "earlier words stay as they were"
    );
    assert!(second.ends_with("\n답은 짧게 해 줘"));
}

#[test]
fn a_topics_own_instructions_follow_the_ones_for_every_topic_and_reach_no_other() {
    let path = settings_path();
    let topics = Topics::new(path.with_file_name("topics.sqlite3"));
    let dev = topics.add("개발", 1).expect("added").id;
    let trip = topics.add("여행", 2).expect("added").id;
    let attach = Attach::new(path.clone(), Arc::clone(&topics));

    topics
        .instruct(Some(&dev), "영어로 답해 줘", 3)
        .expect("kept");
    let alone = attach.context(Some(&dev)).expect("told");
    assert!(alone.ends_with("\n영어로 답해 줘"));
    assert_eq!(attach.context(None), None);
    assert_eq!(attach.context(Some(&trip)), None);

    edit(&path, "", "존댓말로 답해 줘").expect("added");
    let everywhere = attach.context(None).expect("told");
    assert_eq!(attach.context(Some(&trip)), Some(everywhere.clone()));
    assert_eq!(
        attach.context(Some(&dev)),
        Some(format!("{everywhere}\n\n{alone}"))
    );

    topics.instruct(None, "짧게", 4).expect("kept");
    let main = attach.context(None).expect("told");
    assert!(main.starts_with(&everywhere) && main.ends_with("\n짧게"));
    assert_eq!(attach.context(Some(&trip)), Some(everywhere));
}

#[test]
fn a_change_goes_through_the_settings_with_its_time_and_leaves_the_other_parts_alone() {
    let path = settings_path();
    settings::kept_at(&path, json!({"assistant": {"name": "별"}}));
    let before = settings::changes(&path).expect("counted");

    save(&path, "답은 짧게 해 줘").expect("saved");

    let (settings, times) = Settings::load_timed(&path).expect("loaded");
    assert_eq!(settings.instructions, "답은 짧게 해 줘");
    assert_eq!(
        settings
            .assistant
            .and_then(|assistant| assistant.name)
            .as_deref(),
        Some("별")
    );
    assert!(times[PART] > UNCHOSEN_MS, "kept with the time it changed");
    assert!(settings::changes(&path).expect("counted") > before);

    save(&path, "").expect("emptied");
    let (settings, times) = Settings::load_timed(&path).expect("loaded");
    assert!(settings.instructions.is_empty());
    assert!(
        times.contains_key(PART),
        "removing the last words is a change too, for the other PCs"
    );
}

#[test]
fn instructions_kept_by_an_older_dotori_read_as_one_block_and_are_kept_as_one_now() {
    let path = settings_path();
    save(&path, "지금").expect("saved");
    let connection = Connection::open(&path).expect("open");
    connection
        .execute(
            "INSERT OR REPLACE INTO parts (name, value) VALUES ('instructions', ?1)",
            [r#"["하나","둘"]"#],
        )
        .expect("kept as lines");

    assert_eq!(kept(&path), "하나\n둘");

    save(&path, "하나\n둘").expect("saved");
    let stored: String = connection
        .query_row(
            "SELECT value FROM parts WHERE name = 'instructions'",
            [],
            |row| row.get(0),
        )
        .expect("read");
    assert_eq!(stored, "\"하나\\n둘\"", "kept as one block");
}

#[test]
fn the_owners_writing_keeps_what_changed_elsewhere_since_it_started() {
    let path = settings_path();
    save(&path, "하나\n둘\n셋").expect("saved");
    edit(&path, "", "넷").expect("added elsewhere");
    edit(&path, "둘", "").expect("removed elsewhere");

    let saved = save_from(&path, "하나\n둘\n셋", "하나!\n둘\n셋").expect("saved");

    assert_eq!(saved, "하나!\n셋\n넷");
    assert_eq!(kept(&path), saved);
    assert_eq!(
        save_from(&path, &saved, "그냥 덮어쓰기").expect("saved"),
        "그냥 덮어쓰기",
        "nothing changed elsewhere, so the writing is kept as it is"
    );
}
