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
            &serde_json::json!({ "name": name, "schedule": { "at": at }, "description": "d", "task": "Say hi" }),
            0,
        )
        .expect("a routine");
    routines.save(&draft, 0).expect("saved");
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
        (words().routines.short_day)(jiff::civil::date(2027, 1, 2)),
        "a day in the coming year needs no year"
    );
    assert_eq!(
        coming_day(jiff::civil::date(2027, 12, 6), today),
        (words().routines.short_day)(jiff::civil::date(2027, 12, 6)),
        "the day before a year from today is still in the coming year"
    );
    assert_eq!(
        coming_day(jiff::civil::date(2027, 12, 7), today),
        "2027.12.07",
        "the same day a year on is written with its year"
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

#[gpui::test]
fn the_skills_come_by_name_newest_first_and_at_most_three(cx: &mut gpui::TestAppContext) {
    let (home, root) = home("skills");
    let store = Skills::of(&home);
    for (name, at) in [("delta", 1), ("alpha", 4), ("charlie", 2), ("bravo", 3)] {
        let folder = home.skill_files().join(name);
        std::fs::create_dir_all(&folder).expect("a folder");
        std::fs::write(
            folder.join("SKILL.md"),
            format!("---\nname: {name}\ndescription: Does {name}. And more.\n---\n\nBody\n"),
        )
        .expect("a skill");
        store.scan(at).expect("scanned");
    }
    let held = cx.update(|cx| Keeper::of(&home, cx)).read();

    assert_eq!(held.skills, ["alpha", "bravo", "charlie"]);
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn a_phone_reads_the_drawer_worded_as_the_pc_draws_it() {
    let today = jiff::civil::date(2026, 12, 7);
    let held = Held {
        today,
        routines: vec![
            Coming {
                stem: String::from("morning"),
                name: String::from("Morning brief"),
                at: today.at(8, 5, 0, 0),
            },
            Coming {
                stem: String::from("plants"),
                name: String::from("Plants"),
                at: jiff::civil::date(2026, 12, 8).at(19, 30, 0, 0),
            },
        ],
        remembered: vec![
            Learned {
                id: String::from("tea"),
                text: String::from("Mina likes tea"),
                on: today,
            },
            Learned {
                id: String::from("dentist"),
                text: String::from("The dentist is on Friday"),
                on: jiff::civil::date(2026, 12, 6),
            },
        ],
        skills: vec![String::from("receipts")],
    };
    let glance = worded(&held);
    let morning = (words().routines.clock_apart)(8, 5);
    assert_eq!(
        glance.routines[0],
        link::Coming {
            name: String::from("Morning brief"),
            before: String::from(morning.before),
            time: morning.face,
            after: String::from(morning.after),
            day: None,
        }
    );
    assert_eq!(
        glance.routines[1].day.as_deref(),
        Some(words().routines.tomorrow)
    );
    assert_eq!(glance.facts[0].day, None);
    assert_eq!(
        glance.facts[1].day,
        Some(day_name(jiff::civil::date(2026, 12, 6), today))
    );
    assert_eq!(glance.skills, ["receipts"]);
}

#[gpui::test]
fn a_phone_turns_a_routine_off_and_removes_it_as_the_routines_page_does(
    cx: &mut gpui::TestAppContext,
) {
    let (home, root) = home("phone-routines");
    add(&home, "Morning", "08:00");
    let keeper = cx.update(|cx| Keeper::of(&home, cx));

    let listed = Keeping::routines(&keeper);
    assert_eq!(listed.routines.len(), 1);
    let row = &listed.routines[0];
    assert_eq!((row.id.as_str(), row.name.as_str()), ("morning", "Morning"));
    assert!(row.on && row.next.is_some() && row.app.is_none());
    assert_eq!(listed.empty.title, words().routines.empty);

    let off = keeper.turn_routine("morning", false);
    assert!(!off.routines[0].on);
    assert_eq!(off.routines[0].next, None, "an off routine has no next run");
    assert!(
        !Routines::of(&home).list().expect("listed").routines[0]
            .meta
            .enabled
    );

    let gone = keeper.remove_routine("morning");
    assert!(gone.routines.is_empty() && gone.failed.is_none());
    let missing = keeper.turn_routine("morning", true);
    assert!(
        missing.failed.is_some(),
        "a change that did not take says why"
    );
    let _ = std::fs::remove_dir_all(&root);
}

#[gpui::test]
fn a_phone_sees_a_site_note_unconfirmed_and_confirms_only_what_it_saw(
    cx: &mut gpui::TestAppContext,
) {
    let (home, root) = home("phone-unconfirmed");
    let store = Skills::of(&home);
    let folder = home.skill_files().join("receipts");
    std::fs::create_dir_all(&folder).expect("a folder");
    std::fs::write(
        folder.join("SKILL.md"),
        "---\nname: receipts\ndescription: Files receipts.\nmetadata:\n  dotori-origin: https://shop.example.com\n  dotori-unconfirmed: 'true'\n---\n\n# Steps\n",
    )
    .expect("a skill");
    store.scan(1).expect("scanned");
    let keeper = cx.update(|cx| Keeper::of(&home, cx));

    let listed = Keeping::skills(&keeper);
    assert_eq!(listed.skills[0].summary, words().skills.unconfirmed);
    let page = keeper.skill("receipts").expect("the skill");
    assert!(!page.confirmed);

    let stale = keeper.confirm_skill("receipts", "not what the owner saw");
    assert!(stale.failed.is_some());
    assert_eq!(stale.skills[0].summary, words().skills.unconfirmed);
    assert!(!keeper.skill("receipts").expect("the skill").confirmed);

    let confirmed = keeper.confirm_skill("receipts", &page.base);
    assert!(confirmed.failed.is_none(), "{:?}", confirmed.failed);
    assert_eq!(confirmed.skills[0].summary, "Files receipts.");
    assert!(keeper.skill("receipts").expect("the skill").confirmed);
    let _ = std::fs::remove_dir_all(&root);
}

#[gpui::test]
fn a_phone_opens_a_skill_and_removes_it_only_as_it_saw_it(cx: &mut gpui::TestAppContext) {
    let (home, root) = home("phone-skills");
    let store = Skills::of(&home);
    let folder = home.skill_files().join("receipts");
    std::fs::create_dir_all(folder.join("references")).expect("a folder");
    std::fs::write(
        folder.join("SKILL.md"),
        "---\nname: receipts\ndescription: Files receipts. Then more.\nmetadata:\n  dotori-origin: https://shop.example.com\n---\n\n# Steps\n",
    )
    .expect("a skill");
    std::fs::write(folder.join("references/form.md"), "Fill the form").expect("a file");
    store.scan(1).expect("scanned");
    let keeper = cx.update(|cx| Keeper::of(&home, cx));

    let listed = Keeping::skills(&keeper);
    assert_eq!(listed.skills.len(), 1);
    assert_eq!(listed.skills[0].name, "receipts");
    assert_eq!(listed.skills[0].files, 2);
    assert_eq!(listed.skills[0].site.as_deref(), Some("shop.example.com"));

    let page = keeper.skill("receipts").expect("the skill");
    assert_eq!(page.body.trim(), "# Steps");
    assert_eq!(page.files.len(), 1);
    assert_eq!(page.files[0].path, "references/form.md");
    assert_eq!(keeper.skill("nothing"), None);

    let stale = keeper.remove_skill("receipts", "not what the owner saw");
    assert_eq!(stale.skills.len(), 1, "a changed skill stays");
    assert!(stale.failed.is_some());
    let gone = keeper.remove_skill("receipts", &page.base);
    assert!(gone.skills.is_empty() && gone.failed.is_none());
    let _ = std::fs::remove_dir_all(&root);
}
