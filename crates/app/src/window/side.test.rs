use super::*;

fn home(name: &str) -> (Home, std::path::PathBuf) {
    let root = std::env::temp_dir().join(format!("dotori-side-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    std::fs::create_dir_all(&root).expect("a home");
    (Home { root: root.clone() }, root)
}

fn add(home: &Home, name: &str, at: &str) {
    let routines = Routines::of(home);
    let draft = routines
        .draft_add(
            &serde_json::json!({ "name": name, "schedule": { "at": at }, "task": "Say hi" }),
            0,
        )
        .expect("a routine");
    routines.save(&draft, 0).expect("saved");
}

#[test]
fn the_panel_shows_only_where_the_centered_column_leaves_room_for_it() {
    assert!(!fits(px(1239.)));
    assert!(fits(px(1240.)));
    assert!(!fits(px(980.)));
}

#[gpui::test]
fn the_routines_come_soonest_first_and_at_most_three(cx: &mut gpui::TestAppContext) {
    let (home, root) = home("routines");
    for (name, at) in [
        ("A", "01:00"),
        ("B", "06:00"),
        ("C", "12:00"),
        ("D", "18:00"),
    ] {
        add(&home, name, at);
    }
    let held = cx.update(|cx| Keeper::of(&home, cx)).read();

    assert_eq!(held.routines.len(), 3);
    let routines = Routines::of(&home);
    let now = Timestamp::now();
    let zone = routines.zone();
    let mut expected: Vec<_> = routines
        .list()
        .expect("listed")
        .routines
        .into_iter()
        .filter_map(|routine| Some((routine.next(&zone, now)?, routine.meta.name)))
        .collect();
    expected.sort();
    let expected: Vec<_> = expected.into_iter().take(3).map(|(_, name)| name).collect();
    let said: Vec<_> = held
        .routines
        .iter()
        .map(|coming| coming.name.clone())
        .collect();
    assert_eq!(said, expected);
    assert!(held.remembered.is_empty());
    let _ = std::fs::remove_dir_all(&root);
}

#[gpui::test]
fn a_paused_routine_is_not_listed(cx: &mut gpui::TestAppContext) {
    let (home, root) = home("paused");
    add(&home, "Morning", "08:00");
    Routines::of(&home)
        .set_enabled("morning", false, 1)
        .expect("paused");

    assert!(
        cx.update(|cx| Keeper::of(&home, cx))
            .read()
            .routines
            .is_empty()
    );
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn a_coming_run_is_named_by_its_day_from_today() {
    let today = jiff::civil::date(2026, 12, 7);

    assert_eq!(coming_day(today, today), words().routines.today);
    assert_eq!(
        coming_day(jiff::civil::date(2026, 12, 8), today),
        words().routines.tomorrow
    );
    assert_eq!(
        coming_day(jiff::civil::date(2026, 12, 24), today),
        (words().routines.short_day)(jiff::civil::date(2026, 12, 24))
    );
    assert_eq!(
        coming_day(jiff::civil::date(2027, 1, 2), today),
        "2027.01.02"
    );
}

#[gpui::test]
fn the_routines_are_read_with_the_day_they_are_read_on(cx: &mut gpui::TestAppContext) {
    let (home, root) = home("days");
    add(&home, "Soon", "08:00");
    let zone = Routines::of(&home).zone();
    let held = cx.update(|cx| Keeper::of(&home, cx)).read();

    assert_eq!(held.today, Timestamp::now().to_zoned_datetime(zone).date());
    let coming = &held.routines[0];
    assert_eq!(coming.name, "Soon");
    assert_eq!((coming.at.hour(), coming.at.minute()), (8, 0));
    assert!(coming.at.date() >= held.today);
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn a_long_fact_is_cut_after_a_whole_word_with_an_ellipsis() {
    assert_eq!(cut_at_word("짧은 글", 10), "짧은 글");
    let cut = cut_at_word("one two three four five six", 12);
    assert_eq!(cut, "one two…");
    assert!(cut.chars().count() <= 13);
}

#[test]
fn a_skill_is_listed_by_the_first_sentence_of_what_it_does() {
    assert_eq!(
        first_sentence("경비 보고서를 올려요. 영수증을 보내 주면 써요."),
        "경비 보고서를 올려요."
    );
    assert_eq!(first_sentence("Files the report."), "Files the report.");
    assert_eq!(first_sentence("v1.2 notes"), "v1.2 notes");
}

#[gpui::test]
fn the_skills_come_by_name_and_at_most_three(cx: &mut gpui::TestAppContext) {
    let (home, root) = home("skills");
    for name in ["delta", "alpha", "charlie", "bravo"] {
        let folder = home.skill_files().join(name);
        std::fs::create_dir_all(&folder).expect("a folder");
        std::fs::write(
            folder.join("SKILL.md"),
            format!("---\nname: {name}\ndescription: Does {name}. And more.\n---\n\nBody\n"),
        )
        .expect("a skill");
    }
    let held = cx.update(|cx| Keeper::of(&home, cx)).read();

    assert_eq!(held.skills, ["Does alpha.", "Does bravo.", "Does charlie."]);
    let _ = std::fs::remove_dir_all(&root);
}
