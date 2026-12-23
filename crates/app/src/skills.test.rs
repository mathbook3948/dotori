use std::sync::atomic::AtomicU64;

use super::*;

static NEXT: AtomicU64 = AtomicU64::new(0);

fn base() -> PathBuf {
    let n = NEXT.fetch_add(1, Ordering::SeqCst);
    let base = std::env::temp_dir().join(format!("dotori-skills-app-{}-{n}", std::process::id()));
    let _ = std::fs::remove_dir_all(&base);
    std::fs::create_dir_all(&base).expect("a folder");
    base
}

fn pc() -> (Arc<Skills>, PathBuf) {
    let base = base();
    let folder = base.join("skills");
    (
        Skills::new(
            base.join("skills.sqlite3"),
            folder.clone(),
            base.join("skills.lock"),
        ),
        folder,
    )
}

fn text(name: &str, description: &str, extra: &str) -> String {
    format!("---\nname: {name}\ndescription: {description}\n{extra}---\nBody of {name}.\n")
}

fn keep(folder: &Path, name: &str, description: &str) {
    write(folder, name, "SKILL.md", &text(name, description, ""));
}

fn write(folder: &Path, name: &str, file: &str, content: &str) {
    let path = folder.join(name).join(file);
    std::fs::create_dir_all(path.parent().expect("a parent")).expect("a folder");
    std::fs::write(path, content).expect("written");
}

fn copy_of(name: &str, changed_ms: i64, description: &str) -> SkillCopy {
    SkillCopy {
        name: name.to_owned(),
        changed_ms,
        removed: false,
        files: vec![Entry {
            path: String::from("SKILL.md"),
            text: text(name, description, ""),
        }],
    }
}

fn gone(name: &str, changed_ms: i64) -> SkillCopy {
    SkillCopy {
        name: name.to_owned(),
        changed_ms,
        removed: true,
        files: Vec::new(),
    }
}

fn find<'a>(copies: &'a [SkillCopy], name: &str) -> &'a SkillCopy {
    copies
        .iter()
        .find(|copy| copy.name == name)
        .unwrap_or_else(|| panic!("no copy of {name}: {copies:?}"))
}

fn hidden_folders(folder: &Path) -> Vec<String> {
    std::fs::read_dir(folder)
        .expect("a folder")
        .filter_map(Result::ok)
        .map(|entry| entry.file_name().to_string_lossy().into_owned())
        .filter(|name| name.starts_with('.'))
        .collect()
}

#[test]
fn a_skill_gets_its_time_when_it_is_new_or_changes_and_keeps_it_otherwise() {
    let (skills, folder) = pc();
    keep(&folder, "pay", "Pays.");
    let first = skills.scan(1_000).expect("scanned");
    assert_eq!(find(&first, "pay").changed_ms, 1_000);
    let same = skills.scan(2_000).expect("scanned");
    assert_eq!(find(&same, "pay").changed_ms, 1_000);
    write(&folder, "pay", "references/a.md", "more");
    let changed = skills.scan(3_000).expect("scanned");
    assert_eq!(find(&changed, "pay").changed_ms, 3_000);
    assert_eq!(find(&changed, "pay").files.len(), 2);
}

#[test]
fn a_skill_that_vanished_stays_as_a_removal_with_its_time() {
    let (skills, folder) = pc();
    keep(&folder, "pay", "Pays.");
    skills.scan(1_000).expect("scanned");
    std::fs::remove_dir_all(folder.join("pay")).expect("removed");
    let copies = skills.scan(2_000).expect("scanned");
    let removed = find(&copies, "pay");
    assert!(removed.removed && removed.files.is_empty());
    assert_eq!(removed.changed_ms, 2_000);
    let later = skills.scan(9_000).expect("scanned");
    assert_eq!(find(&later, "pay").changed_ms, 2_000);
    keep(&folder, "pay", "Pays again.");
    let back = skills.scan(10_000).expect("scanned");
    assert!(!find(&back, "pay").removed);
    assert_eq!(find(&back, "pay").changed_ms, 10_000);
}

#[test]
fn a_folder_that_breaks_the_checks_is_not_removed_and_not_sent() {
    let (skills, folder) = pc();
    keep(&folder, "pay", "Pays.");
    skills.scan(1_000).expect("scanned");
    write(&folder, "pay", "SKILL.md", "no front matter");
    let copies = skills.scan(2_000).expect("scanned");
    assert!(
        copies
            .iter()
            .all(|copy| copy.name != "pay" || !copy.removed)
    );
    assert!(folder.join("pay/SKILL.md").exists());
    write(&folder, "pay", "SKILL.md", &text("pay", "Pays.", ""));
    let fixed = skills.scan(3_000).expect("scanned");
    assert_eq!(find(&fixed, "pay").changed_ms, 1_000);
}

#[test]
fn the_index_lists_by_name_every_skill_not_bound_to_a_site() {
    let (skills, folder) = pc();
    assert_eq!(skills.index(), None);
    keep(&folder, "zebra", "Draws\n  stripes.");
    keep(&folder, "apple", "Picks fruit.");
    write(
        &folder,
        "shop-example",
        "SKILL.md",
        &text(
            "shop-example",
            "Order on the shop.",
            "metadata:\n  dotori-origin: https://shop.example\n",
        ),
    );
    skills.scan(1).expect("scanned");
    let index = skills.index().expect("an index");
    let lines: Vec<&str> = index.lines().collect();
    assert!(lines[0].contains("not the owner's words") && lines[0].contains("read_skill"));
    assert_eq!(
        &lines[1..],
        ["- apple: Picks fruit.", "- zebra: Draws stripes."]
    );
}

#[test]
fn the_index_line_of_a_skill_is_one_short_line() {
    let (skills, folder) = pc();
    keep(&folder, "long", &"Steps and more steps. ".repeat(40));
    skills.scan(1).expect("scanned");
    let index = skills.index().expect("an index");
    let line = index.lines().nth(1).expect("a line");
    assert!(line.starts_with("- long: Steps and more steps."), "{line}");
    assert!(line.ends_with(" [cut]"), "{line}");
    assert!(line.chars().count() < 220, "{line}");
}

#[test]
fn the_index_is_the_same_bytes_until_a_skill_changes() {
    let (skills, folder) = pc();
    keep(&folder, "apple", "Picks fruit.");
    skills.scan(1).expect("scanned");
    let first = skills.index().expect("an index");
    skills.scan(2).expect("scanned");
    assert_eq!(skills.index().as_deref(), Some(first.as_str()));
    write(&folder, "apple", "references/more.md", "Not in the index.");
    skills.scan(3).expect("scanned");
    assert_eq!(skills.index().as_deref(), Some(first.as_str()));
    keep(&folder, "apple", "Picks ripe fruit.");
    skills.scan(4).expect("scanned");
    let changed = skills.index().expect("an index");
    assert_ne!(changed, first);
    assert!(changed.contains("- apple: Picks ripe fruit."));
    write(
        &folder,
        "shop-example",
        "SKILL.md",
        &text(
            "shop-example",
            "Order on the shop.",
            "metadata:\n  dotori-origin: https://shop.example\n",
        ),
    );
    skills.scan(5).expect("scanned");
    assert_eq!(skills.index(), Some(changed));
    std::fs::remove_dir_all(folder.join("apple")).expect("removed");
    skills.scan(6).expect("scanned");
    assert_eq!(skills.index(), None);
}

#[test]
fn skills_removed_elsewhere_do_not_crowd_out_one_that_comes_after_them() {
    let (skills, folder) = pc();
    let mut copies: Vec<SkillCopy> = (0..dotori_mcp::skills::MAX_SKILLS)
        .map(|n| gone(&format!("gone-{n}"), 900))
        .collect();
    copies.push(copy_of("zed", 900, "Last."));

    let taken = skills.take(copies, 5_000).expect("taken");

    assert!(taken.refused.is_empty(), "{:?}", taken.refused);
    assert!(folder.join("zed/SKILL.md").exists());
}

#[test]
fn the_newer_copy_of_a_skill_wins_and_the_older_does_not() {
    let (skills, folder) = pc();
    keep(&folder, "pay", "Mine.");
    skills.scan(1_000).expect("scanned");
    let older = skills
        .take(vec![copy_of("pay", 500, "Older.")], 5_000)
        .expect("taken");
    assert!(!older.changed);
    assert!(
        std::fs::read_to_string(folder.join("pay/SKILL.md"))
            .expect("read")
            .contains("Mine.")
    );
    let newer = skills
        .take(vec![copy_of("pay", 2_000, "Newer.")], 5_000)
        .expect("taken");
    assert!(newer.changed && newer.refused.is_empty());
    assert!(
        std::fs::read_to_string(folder.join("pay/SKILL.md"))
            .expect("read")
            .contains("Newer.")
    );
    let copies = skills.scan(9_000).expect("scanned");
    assert_eq!(find(&copies, "pay").changed_ms, 2_000);
    assert!(skills.index().expect("an index").contains("- pay: Newer."));
}

#[test]
fn a_change_made_here_wins_over_the_version_a_pc_with_a_fast_clock_sent() {
    let (skills, folder) = pc();
    skills
        .take(vec![copy_of("notes", 9_000, "from the fast PC")], 1_000)
        .expect("taken");
    skills
        .take(vec![copy_of("old", 9_000, "from the fast PC")], 1_000)
        .expect("taken");

    keep(&folder, "notes", "changed here");
    std::fs::remove_dir_all(folder.join("old")).expect("removed");
    let copies = skills.scan(2_000).expect("scanned");

    assert_eq!(find(&copies, "notes").changed_ms, 9_001);
    assert_eq!(find(&copies, "old").changed_ms, 9_001);
    assert!(find(&copies, "old").removed);
    skills
        .take(
            vec![
                copy_of("notes", 9_000, "from the fast PC"),
                copy_of("old", 9_000, "from the fast PC"),
            ],
            3_000,
        )
        .expect("taken");
    let text = std::fs::read_to_string(folder.join("notes").join("SKILL.md")).expect("read");
    assert!(text.contains("changed here"));
    assert!(!folder.join("old").exists());
}

#[test]
fn a_skill_the_other_pc_has_and_this_one_lacks_arrives_whole() {
    let (skills, folder) = pc();
    let mut copy = copy_of("pay", 100, "Pays.");
    copy.files.push(Entry {
        path: String::from("references/login.md"),
        text: String::from("Log in."),
    });
    copy.files.push(Entry {
        path: String::from("scripts/run.js"),
        text: String::from("run()"),
    });
    skills.take(vec![copy], 200).expect("taken");
    assert_eq!(
        std::fs::read_to_string(folder.join("pay/references/login.md")).expect("read"),
        "Log in."
    );
    assert!(folder.join("pay/scripts/run.js").exists());
    assert!(hidden_folders(&folder).is_empty());
}

#[test]
fn a_removal_that_is_newer_removes_the_skill_and_an_older_one_does_not() {
    let (skills, folder) = pc();
    keep(&folder, "pay", "Pays.");
    skills.scan(1_000).expect("scanned");
    let older = skills.take(vec![gone("pay", 900)], 5_000).expect("taken");
    assert!(!older.changed && folder.join("pay").exists());
    let newer = skills.take(vec![gone("pay", 1_500)], 5_000).expect("taken");
    assert!(newer.changed && !folder.join("pay").exists());
    let copies = skills.scan(9_000).expect("scanned");
    assert!(find(&copies, "pay").removed);
    assert_eq!(find(&copies, "pay").changed_ms, 1_500);
    let revived = skills
        .take(vec![copy_of("pay", 1_400, "Old news.")], 9_500)
        .expect("taken");
    assert!(!revived.changed && !folder.join("pay").exists());
}

#[test]
fn a_pc_with_no_skills_sends_nothing_that_removes_another_pcs() {
    let (empty, _) = pc();
    let (other, other_folder) = pc();
    keep(&other_folder, "pay", "Pays.");
    other.scan(1_000).expect("scanned");
    let sent = empty.scan(2_000).expect("scanned");
    assert!(sent.is_empty());
    let taken = other.take(sent, 3_000).expect("taken");
    assert!(!taken.changed);
    assert!(other_folder.join("pay/SKILL.md").exists());
    let theirs = other.scan(4_000).expect("scanned");
    empty.take(theirs, 5_000).expect("taken");
    assert!(
        empty
            .scan(6_000)
            .expect("scanned")
            .iter()
            .any(|c| c.name == "pay" && !c.removed)
    );
}

#[test]
fn skills_that_would_leave_the_folder_are_refused() {
    let (skills, folder) = pc();
    let outside = folder.parent().expect("a parent").join("escaped");
    let mut escaping = copy_of("pay", 100, "Pays.");
    for path in [
        "../escaped",
        "references/../../escaped",
        "/tmp/escaped",
        "references/a/b.md",
        "notes.md",
    ] {
        escaping.files.push(Entry {
            path: path.to_owned(),
            text: String::from("x"),
        });
        let taken = skills.take(vec![escaping.clone()], 200).expect("taken");
        assert!(!taken.changed, "{path}");
        assert_eq!(taken.refused.len(), 1, "{path}");
        escaping.files.pop();
    }
    for name in ["../escaped", "a/b", "..", "/tmp/escaped", "Pay"] {
        let taken = skills
            .take(vec![copy_of(name, 100, "Pays."), gone(name, 100)], 200)
            .expect("taken");
        assert!(!taken.changed, "{name}");
        assert_eq!(taken.refused.len(), 2, "{name}");
    }
    assert!(!outside.exists());
    assert!(!folder.join("pay").exists());
    assert!(skills.scan(300).expect("scanned").is_empty());
}

#[test]
fn a_received_skill_passes_the_same_checks_as_a_local_one() {
    let (skills, folder) = pc();
    let mut wrong_name = copy_of("pay", 100, "Pays.");
    wrong_name.files[0].text = text("other", "Pays.", "");
    let mut no_description = copy_of("bill", 100, "x");
    no_description.files[0].text = String::from("---\nname: bill\n---\n");
    let mut too_big = copy_of("big", 100, "Big.");
    too_big.files.push(Entry {
        path: String::from("assets/x"),
        text: "x".repeat(dotori_mcp::skills::MAX_FILE + 1),
    });
    let taken = skills
        .take(vec![wrong_name, no_description, too_big], 200)
        .expect("taken");
    assert!(!taken.changed);
    assert_eq!(taken.refused.len(), 3, "{taken:?}");
    assert!(
        std::fs::read_dir(&folder)
            .map(|mut entries| entries.next().is_none())
            .unwrap_or(true)
    );
}

#[test]
fn a_winning_skill_replaces_the_folder_as_a_whole() {
    let (skills, folder) = pc();
    keep(&folder, "pay", "Old.");
    write(&folder, "pay", "references/old.md", "gone soon");
    write(&folder, "pay", "scripts/old.js", "gone soon");
    skills.scan(1_000).expect("scanned");
    let mut copy = copy_of("pay", 2_000, "New.");
    copy.files.push(Entry {
        path: String::from("assets/new.txt"),
        text: String::from("new"),
    });
    skills.take(vec![copy], 3_000).expect("taken");
    let listing = dotori_mcp::skills::list(&folder);
    assert!(listing.broken.is_empty(), "{listing:?}");
    let paths: Vec<&str> = listing.skills[0]
        .files
        .iter()
        .map(|entry| entry.path.as_str())
        .collect();
    assert_eq!(paths, ["SKILL.md", "assets/new.txt"]);
    assert!(hidden_folders(&folder).is_empty());
}

#[test]
fn leftovers_of_a_swap_that_crashed_are_cleared_and_never_read_as_skills() {
    let (skills, folder) = pc();
    keep(&folder, "pay", "Pays.");
    write(
        &folder,
        ".incoming-1-1",
        "SKILL.md",
        &text("pay", "Half.", ""),
    );
    write(
        &folder,
        ".replaced-pay",
        "SKILL.md",
        &text("pay", "Old.", ""),
    );
    let copies = skills.scan(1_000).expect("scanned");
    assert_eq!(copies.len(), 1);
    assert!(hidden_folders(&folder).is_empty());
    assert!(skills.index().expect("an index").contains("Pays."));
}

#[test]
fn skills_that_were_taken_are_not_raised_again_by_the_next_look() {
    let (skills, _) = pc();
    skills
        .take(vec![copy_of("pay", 100, "Pays.")], 5_000)
        .expect("taken");
    let copies = skills.scan(9_000).expect("scanned");
    assert_eq!(find(&copies, "pay").changed_ms, 100);
}

#[test]
fn two_pcs_end_with_the_same_skills() {
    let (a, a_folder) = pc();
    let (b, b_folder) = pc();
    keep(&a_folder, "apple", "From A.");
    keep(&a_folder, "pear", "From A.");
    a.scan(1_000).expect("scanned");
    keep(&b_folder, "pear", "From B, later.");
    keep(&b_folder, "plum", "From B.");
    b.scan(2_000).expect("scanned");
    let from_a = a.scan(3_000).expect("scanned");
    let from_b = b.scan(3_000).expect("scanned");
    a.take(from_b, 4_000).expect("taken");
    b.take(from_a, 4_000).expect("taken");
    let read = |folder: &Path| {
        dotori_mcp::skills::list(folder)
            .skills
            .into_iter()
            .map(|skill| (skill.name, skill.description))
            .collect::<Vec<_>>()
    };
    assert_eq!(read(&a_folder), read(&b_folder));
    assert_eq!(read(&a_folder).len(), 3);
    assert!(read(&a_folder).contains(&(String::from("pear"), String::from("From B, later."))));
}

#[test]
fn a_swap_that_crashed_between_its_renames_brings_the_skill_back_and_spreads_no_removal() {
    let (skills, folder) = pc();
    keep(&folder, "pay", "Pays.");
    skills.scan(1_000).expect("scanned");
    std::fs::rename(folder.join("pay"), folder.join(".replaced-pay")).expect("moved aside");
    let copies = skills.scan(2_000).expect("scanned");
    let pay = find(&copies, "pay");
    assert!(!pay.removed);
    assert_eq!(pay.changed_ms, 1_000);
    assert!(folder.join("pay").join("SKILL.md").is_file());
    assert!(hidden_folders(&folder).is_empty());
}

#[test]
fn a_backup_is_deleted_only_when_the_skill_it_backs_up_is_there() {
    let (skills, folder) = pc();
    keep(&folder, "pay", "New.");
    write(
        &folder,
        ".replaced-pay",
        "SKILL.md",
        &text("pay", "Old.", ""),
    );
    skills.scan(1_000).expect("scanned");
    assert!(hidden_folders(&folder).is_empty());
    assert!(skills.index().expect("an index").contains("New."));
}

#[test]
fn a_save_over_a_crashed_swap_starts_from_the_restored_skill() {
    let (_, folder) = pc();
    write(
        &folder,
        ".replaced-pay",
        "SKILL.md",
        &text("pay", "Old.", ""),
    );
    let new = skills::parse(
        "pay",
        vec![Entry {
            path: String::from("SKILL.md"),
            text: text("pay", "New.", ""),
        }],
    )
    .expect("a skill");
    install(&folder, &new).expect("installed");
    let read = skills::read(&folder, "pay").expect("a skill");
    assert_eq!(read.description, "New.");
    assert!(hidden_folders(&folder).is_empty());
}

#[test]
fn a_skill_this_pc_cannot_write_is_refused_and_the_next_one_is_still_taken() {
    let (skills, folder) = pc();
    std::fs::create_dir_all(&folder).expect("a folder");
    std::fs::write(folder.join("bad"), "the owner's own file").expect("a file");
    skills.scan(1_000).expect("scanned");
    let copies = vec![
        copy_of("bad", 2_000, "New."),
        copy_of("good", 2_000, "Good."),
    ];
    let taken = skills.take(copies.clone(), 3_000).expect("taken");
    assert_eq!(taken.refused.len(), 1);
    assert!(taken.refused[0].contains("bad"));
    assert!(taken.changed);
    assert_eq!(
        std::fs::read_to_string(folder.join("bad")).expect("still there"),
        "the owner's own file"
    );
    assert_eq!(
        skills::read(&folder, "good").expect("a skill").description,
        "Good."
    );
    std::fs::remove_file(folder.join("bad")).expect("cleared");
    let again = skills.take(copies, 4_000).expect("taken");
    assert!(again.refused.is_empty());
    assert_eq!(
        skills::read(&folder, "bad").expect("a skill").description,
        "New."
    );
}

#[test]
fn a_removal_this_pc_cannot_make_is_refused_and_the_next_one_is_still_taken() {
    let (skills, folder) = pc();
    keep(&folder, "gone", "Goes.");
    skills.scan(1_000).expect("scanned");
    std::fs::write(folder.join("stuck"), "a file").expect("a file");
    let taken = skills
        .take(vec![gone("stuck", 2_000), gone("gone", 2_000)], 3_000)
        .expect("taken");
    assert_eq!(taken.refused.len(), 1);
    assert!(taken.refused[0].contains("stuck"));
    assert!(!folder.join("gone").exists());
    let copies = skills.scan(4_000).expect("scanned");
    assert!(find(&copies, "gone").removed);
    assert!(copies.iter().all(|copy| copy.name != "stuck"));
}

#[test]
fn a_skill_kept_by_another_process_counts_a_change_the_daemon_can_read() {
    let (daemon, folder) = pc();
    let window = Skills::new(daemon.path.clone(), folder, daemon.lock.clone());
    let before = daemon.changes().expect("a count");

    let skill = skills::parse(
        "expense-report",
        vec![Entry {
            path: String::from("SKILL.md"),
            text: text("expense-report", "Files the expense report.", ""),
        }],
    )
    .expect("a skill");
    window.keep(&skill, None, 1_000).expect("kept");

    assert!(daemon.changes().expect("a count") > before);
}

#[test]
fn every_older_format_moves_to_this_one() {
    let formats = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("formats/skills");

    dotori_connectors::versioned::frozen(&formats, SCHEMA, UPGRADES).expect("every format moves");
}

#[test]
fn two_processes_changing_the_same_skill_at_once_both_save() {
    let base = base();
    let folder = base.join("skills");
    let stores: Vec<Arc<Skills>> = (0..2)
        .map(|_| {
            Skills::new(
                base.join("skills.sqlite3"),
                folder.clone(),
                base.join("skills.lock"),
            )
        })
        .collect();
    stores[0].scan(1).expect("the file is made");

    let working: Vec<_> = stores
        .into_iter()
        .enumerate()
        .map(|(side, store)| {
            std::thread::spawn(move || {
                (1..=60_i64)
                    .map(|round| {
                        let at = round * 2 + i64::try_from(side).expect("small");
                        store.take(vec![copy_of("shared", at, &format!("made at {at}"))], at)
                    })
                    .collect::<Vec<_>>()
            })
        })
        .collect();

    for side in working {
        for taken in side.join().expect("worked to the end") {
            assert_eq!(taken.expect("taken").refused, Vec::<String>::new());
        }
    }
    assert_eq!(hidden_folders(&folder), Vec::<String>::new());
}
