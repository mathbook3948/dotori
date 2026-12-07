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
fn the_panel_needs_room_for_itself_and_a_whole_conversation_column() {
    assert!(!fits(px(979.)));
    assert!(fits(px(980.)));
    assert!(!fits(px(880.)));
}

#[test]
fn the_routines_come_soonest_first_and_at_most_three() {
    let (home, root) = home("routines");
    for (name, at) in [
        ("A", "01:00"),
        ("B", "06:00"),
        ("C", "12:00"),
        ("D", "18:00"),
    ] {
        add(&home, name, at);
    }
    let held = Keeper::of(&home).read();

    assert_eq!(held.routines.len(), 3);
    assert!(held.routines.iter().all(|row| row.clock.is_some()));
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
    let said: Vec<_> = held.routines.iter().map(|row| row.title.clone()).collect();
    assert_eq!(said, expected);
    assert!(held.remembered.is_empty());
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn a_paused_routine_is_not_listed() {
    let (home, root) = home("paused");
    add(&home, "Morning", "08:00");
    Routines::of(&home)
        .set_enabled("morning", false, 1)
        .expect("paused");

    assert!(Keeper::of(&home).read().routines.is_empty());
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn a_routine_of_today_names_no_day_and_a_later_one_does() {
    let (home, root) = home("days");
    let now = Timestamp::now();
    let zone = Routines::of(&home).zone();
    let hour = now.to_zoned_datetime(zone).hour();
    let later = format!("{:02}:30", (hour + 1) % 24);
    add(&home, "Soon", &later);
    let held = Keeper::of(&home).read();

    let row = &held.routines[0];
    assert_eq!(row.title, "Soon");
    assert!(row.clock.is_some());
    assert_eq!(
        row.day.is_some(),
        hour == 23,
        "only past midnight is another day"
    );
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn a_long_fact_is_cut_after_a_whole_word_with_an_ellipsis() {
    assert_eq!(cut_at_word("짧은 글", 10), "짧은 글");
    let cut = cut_at_word("one two three four five six", 12);
    assert_eq!(cut, "one two…");
    assert!(cut.chars().count() <= 13);
}
