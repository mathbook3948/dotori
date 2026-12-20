use dotori_mcp::skills::Trouble;
use gpui::Modifiers;
use gpui::TestAppContext;
use gpui::VisualTestContext;

use super::*;

fn no_icons(_: &Path, _: &[Source]) -> bool {
    false
}

fn a_home(name: &str) -> (Home, PathBuf) {
    let root = std::env::temp_dir().join(format!("dotori-skills-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    std::fs::create_dir_all(&root).expect("a home");
    (Home { root: root.clone() }, root)
}

fn write(home: &Home, name: &str, file: &str, text: &str) {
    let path = home.skill_files().join(name).join(file);
    std::fs::create_dir_all(path.parent().expect("a folder")).expect("made");
    std::fs::write(path, text).expect("written");
}

fn skill_text(name: &str, description: &str, origin: Option<&str>, body: &str) -> String {
    let site = origin
        .map(|origin| format!("metadata:\n  dotori-origin: {origin}\n"))
        .unwrap_or_default();
    format!("---\nname: {name}\ndescription: {description}\n{site}---\n\n{body}\n")
}

fn seeded(name: &str) -> (Home, PathBuf) {
    let (home, root) = a_home(name);
    write(
        &home,
        "expense-report",
        "SKILL.md",
        &skill_text(
            "expense-report",
            "경비 보고서를 올려요.",
            None,
            "# 경비\n\n영수증을 붙여요.",
        ),
    );
    write(
        &home,
        "expense-report",
        "references/steps.md",
        "1. 포털을 열어요.",
    );
    write(
        &home,
        "meeting-notes",
        "SKILL.md",
        &skill_text(
            "meeting-notes",
            "회의록을 정리해요.",
            None,
            "결정과 할 일로 나눠요.",
        ),
    );
    write(
        &home,
        "coupang-com",
        "SKILL.md",
        &skill_text(
            "coupang-com",
            "쿠팡 주문 내역을 찾아요.",
            Some("https://www.coupang.com"),
            "주문 목록을 열어요.",
        ),
    );
    write(&home, "draft-notes", "README.md", "# memo");
    (home, root)
}

fn opened<'a>(
    cx: &'a mut TestAppContext,
    home: &Home,
) -> (Entity<SkillsView>, &'a mut VisualTestContext) {
    let home = home.clone();
    let (view, cx) = cx.add_window_view(move |_, cx| {
        SkillsView::with(&home, gpui::ScrollHandle::new(), no_icons, cx)
    });
    cx.simulate_resize(gpui::size(px(880.), px(1400.)));
    cx.run_until_parked();
    (view, cx)
}

fn click(cx: &mut VisualTestContext, selector: &'static str) {
    let bounds = cx
        .debug_bounds(selector)
        .unwrap_or_else(|| panic!("{selector} is drawn"));
    cx.simulate_click(bounds.center(), Modifiers::none());
    cx.run_until_parked();
}

fn refused_text(view: &Entity<SkillsView>, cx: &mut VisualTestContext) -> String {
    view.read_with(cx, |view, _| {
        view.open
            .as_ref()
            .and_then(|detail| detail.edit.as_ref())
            .and_then(|edit| edit.refused.clone())
            .expect("a refusal is shown")
    })
}

fn type_into_editor(view: &Entity<SkillsView>, cx: &mut VisualTestContext, text: String) {
    let field = view.read_with(cx, |view, _| {
        view.open
            .as_ref()
            .and_then(|detail| detail.edit.as_ref())
            .map(|edit| edit.field.clone())
            .expect("an editor")
    });
    field.update(cx, |field, cx| field.set_text(&text, cx));
}

#[gpui::test]
fn the_list_is_searched_by_every_word_typed(cx: &mut TestAppContext) {
    let (home, root) = seeded("search");
    let (view, cx) = opened(cx, &home);
    let shown = |query: &str, cx: &mut VisualTestContext| {
        let field = view.read_with(cx, |view, _| view.query.clone());
        field.update(cx, |field, cx| field.set_text(query, cx));
        cx.run_until_parked();
        let mut rows = view.read_with(cx, |view, cx| view.rows(cx));
        rows.sort();
        rows
    };

    assert_eq!(shown("", cx).len(), 4, "an empty search shows everything");
    assert_eq!(
        shown("MEETING", cx),
        ["meeting-notes"],
        "a skill by its name"
    );
    assert_eq!(
        shown("경비", cx),
        ["expense-report"],
        "a skill by what it is for"
    );
    assert_eq!(
        shown("coupang.com 주문", cx),
        ["coupang-com"],
        "by its site and what it is for"
    );
    assert_eq!(
        shown("draft", cx),
        ["draft-notes"],
        "a broken folder by its name"
    );
    assert!(shown("없는것", cx).is_empty());
    assert!(
        cx.debug_bounds("skills-no-match").is_some(),
        "a search that finds nothing says so"
    );

    let _ = std::fs::remove_dir_all(&root);
}

#[gpui::test]
fn the_list_is_one_table_of_every_skill_and_the_broken_folder(cx: &mut TestAppContext) {
    let (home, root) = seeded("one-table");
    let (view, cx) = opened(cx, &home);

    let mut rows = view.read_with(cx, |view, cx| view.rows(cx));
    rows.sort();
    assert_eq!(
        rows,
        [
            "coupang-com",
            "draft-notes",
            "expense-report",
            "meeting-notes"
        ]
    );
    assert!(cx.debug_bounds("skills-table").is_some());
    for row in [
        "skill-expense-report",
        "skill-meeting-notes",
        "skill-coupang-com",
    ] {
        assert!(cx.debug_bounds(row).is_some(), "{row}");
    }
    let _ = std::fs::remove_dir_all(&root);
}

#[gpui::test]
fn a_folder_with_no_skills_shows_the_empty_state(cx: &mut TestAppContext) {
    let (home, root) = a_home("empty");
    let (view, cx) = opened(cx, &home);

    assert!(view.read_with(cx, |view, _| view.holds_nothing()));
    assert!(cx.debug_bounds("skills-empty").is_some());
    assert!(cx.debug_bounds("skills-table").is_none());
    let _ = std::fs::remove_dir_all(&root);
}

#[gpui::test]
fn a_row_opens_the_skill_and_a_file_row_shows_its_text(cx: &mut TestAppContext) {
    let (home, root) = seeded("detail");
    let (view, cx) = opened(cx, &home);

    click(cx, "skill-expense-report");
    assert_eq!(
        view.read_with(cx, |view, _| view.open_name().map(str::to_owned)),
        Some(String::from("expense-report"))
    );
    assert!(cx.debug_bounds("skill-body").is_some());
    assert!(cx.debug_bounds("skill-file-text-1").is_none());
    click(cx, "skill-file-1");
    assert!(view.read_with(cx, |view, _| {
        view.open
            .as_ref()
            .is_some_and(|detail| detail.viewing.opens("references/steps.md"))
    }));
    assert!(cx.debug_bounds("skill-file-text-1").is_some());
    click(cx, "skill-file-1");
    assert!(view.read_with(cx, |view, _| {
        view.open
            .as_ref()
            .is_some_and(|detail| !detail.viewing.opens("references/steps.md"))
    }));
    cx.executor()
        .advance_clock(crate::window::motion::EXPAND.duration * 2);
    cx.update(|window, _| window.refresh());
    cx.run_until_parked();
    assert!(view.read_with(cx, |view, cx| {
        view.open
            .as_ref()
            .is_some_and(|detail| detail.viewing.find("references/steps.md", cx).is_none())
    }));

    view.update(cx, |view, cx| view.go_back(cx));
    assert!(view.read_with(cx, |view, _| view.open_name().is_none()));
    let _ = std::fs::remove_dir_all(&root);
}

#[gpui::test]
fn a_skill_with_an_origin_shows_its_site(cx: &mut TestAppContext) {
    let (home, root) = seeded("site");
    let (_view, cx) = opened(cx, &home);

    click(cx, "skill-coupang-com");
    assert!(cx.debug_bounds("skill-site").is_some());
    let _ = std::fs::remove_dir_all(&root);
}

#[gpui::test]
fn an_edited_body_is_saved_through_the_store_against_the_shown_fingerprint(
    cx: &mut TestAppContext,
) {
    let (home, root) = seeded("edit");
    let (view, cx) = opened(cx, &home);

    click(cx, "skill-expense-report");
    click(cx, "skill-edit");
    assert!(view.read_with(cx, |view, _| view.is_editing()));
    let field = view.read_with(cx, |view, _| {
        view.open
            .as_ref()
            .and_then(|detail| detail.edit.as_ref())
            .map(|edit| edit.field.clone())
            .expect("an editor")
    });
    field.update(cx, |field, cx| {
        field.set_text("# 경비\n\n영수증을 한 장씩 붙여요.", cx)
    });
    view.update(cx, |view, cx| view.save(cx));
    cx.run_until_parked();

    assert!(!view.read_with(cx, |view, _| view.is_editing()));
    let kept = skills::read(&home.skill_files(), "expense-report").expect("still a skill");
    assert_eq!(kept.body, "# 경비\n\n영수증을 한 장씩 붙여요.");
    assert_eq!(kept.description, "경비 보고서를 올려요.");
    let shown = view.read_with(cx, |view, _| {
        view.open.as_ref().map(|detail| detail.skill.body.clone())
    });
    assert_eq!(shown.as_deref(), Some("# 경비\n\n영수증을 한 장씩 붙여요."));
    let store = Skills::of(&home);
    let copies = store.scan(1).expect("scanned");
    assert!(
        copies
            .iter()
            .any(|copy| copy.name == "expense-report" && !copy.removed)
    );
    let _ = std::fs::remove_dir_all(&root);
}

#[gpui::test]
fn a_body_with_a_vault_secret_is_refused_and_nothing_is_written(cx: &mut TestAppContext) {
    let (home, root) = seeded("secret");
    Vault::new(&home)
        .set("service-key", "sk-test-1234567890abcdef", 1)
        .expect("kept");
    let (view, cx) = opened(cx, &home);

    click(cx, "skill-expense-report");
    click(cx, "skill-edit");
    let field = view.read_with(cx, |view, _| {
        view.open
            .as_ref()
            .and_then(|detail| detail.edit.as_ref())
            .map(|edit| edit.field.clone())
            .expect("an editor")
    });
    field.update(cx, |field, cx| {
        field.set_text("키는 sk-test-1234567890abcdef 예요.", cx)
    });
    view.update(cx, |view, cx| view.save(cx));
    cx.run_until_parked();

    assert!(view.read_with(cx, |view, _| view.is_editing()));
    assert!(cx.debug_bounds("skill-refused").is_some());
    assert_eq!(
        refused_text(&view, cx),
        (words().skills.save_failed)(Trouble::Secret)
    );
    let kept = skills::read(&home.skill_files(), "expense-report").expect("a skill");
    assert!(!kept.body.contains("sk-test"));
    let _ = std::fs::remove_dir_all(&root);
}

#[gpui::test]
fn a_skill_that_changed_since_it_was_shown_is_not_overwritten(cx: &mut TestAppContext) {
    let (home, root) = seeded("stale");
    let (view, cx) = opened(cx, &home);

    click(cx, "skill-expense-report");
    click(cx, "skill-edit");
    write(
        &home,
        "expense-report",
        "SKILL.md",
        &skill_text(
            "expense-report",
            "경비 보고서를 올려요.",
            None,
            "다른 PC에서 고쳤어요.",
        ),
    );
    let field = view.read_with(cx, |view, _| {
        view.open
            .as_ref()
            .and_then(|detail| detail.edit.as_ref())
            .map(|edit| edit.field.clone())
            .expect("an editor")
    });
    field.update(cx, |field, cx| field.set_text("내가 고쳤어요.", cx));
    view.update(cx, |view, cx| view.save(cx));
    cx.run_until_parked();

    assert!(cx.debug_bounds("skill-refused").is_some());
    assert_eq!(
        refused_text(&view, cx),
        (words().skills.save_failed)(Trouble::Changed)
    );
    let kept = skills::read(&home.skill_files(), "expense-report").expect("a skill");
    assert_eq!(kept.body, "다른 PC에서 고쳤어요.");
    let _ = std::fs::remove_dir_all(&root);
}

#[gpui::test]
fn a_body_that_breaks_the_skill_format_says_so_in_one_sentence_without_the_reason(
    cx: &mut TestAppContext,
) {
    let (home, root) = seeded("format");
    let (view, cx) = opened(cx, &home);

    click(cx, "skill-expense-report");
    click(cx, "skill-edit");
    type_into_editor(&view, cx, "가".repeat(skills::MAX_SKILL_MD));
    view.update(cx, |view, cx| view.save(cx));
    cx.run_until_parked();

    let shown = refused_text(&view, cx);
    assert_eq!(shown, (words().skills.save_failed)(Trouble::Format));
    assert!(
        !shown.contains("bytes") && !shown.contains("SKILL.md"),
        "{shown}"
    );
    let _ = std::fs::remove_dir_all(&root);
}

#[gpui::test]
fn a_save_that_fails_for_another_reason_says_so_without_the_reason(cx: &mut TestAppContext) {
    let (home, root) = seeded("other");
    let (view, cx) = opened(cx, &home);
    click(cx, "skill-expense-report");
    click(cx, "skill-edit");
    let _ = std::fs::remove_file(home.skills());
    std::fs::create_dir_all(home.skills()).expect("a folder where the file belongs");
    type_into_editor(&view, cx, String::from("새 본문이에요."));
    view.update(cx, |view, cx| view.save(cx));
    cx.run_until_parked();

    let shown = refused_text(&view, cx);
    assert_eq!(shown, (words().skills.save_failed)(Trouble::Other));
    let _ = std::fs::remove_dir_all(&root);
}

#[gpui::test]
fn removing_a_skill_that_changed_since_the_owner_saw_it_is_refused(cx: &mut TestAppContext) {
    let (home, root) = seeded("remove-changed");
    let (view, cx) = opened(cx, &home);

    click(cx, "skill-meeting-notes");
    let base = view
        .read_with(cx, |view, _| view.open_base().map(str::to_owned))
        .expect("a base");
    write(
        &home,
        "meeting-notes",
        "SKILL.md",
        &skill_text(
            "meeting-notes",
            "회의록을 정리해요.",
            None,
            "다른 PC에서 고쳤어요.",
        ),
    );
    view.update(cx, |view, cx| view.remove("meeting-notes", &base, cx));
    cx.run_until_parked();

    assert!(
        home.skill_files().join("meeting-notes").exists(),
        "a version nobody saw is never removed"
    );
    let failed = view.read_with(cx, |view, _| view.failed.clone());
    assert_eq!(
        failed.as_deref(),
        Some((words().skills.remove_failed)(Trouble::Changed))
    );
    assert!(cx.debug_bounds("skills-failed").is_some());
    let _ = std::fs::remove_dir_all(&root);
}

#[gpui::test]
fn a_skill_written_from_a_site_is_confirmed_only_by_the_owner(cx: &mut TestAppContext) {
    let (home, root) = seeded("confirm");
    write(
        &home,
        "shop-example",
        "SKILL.md",
        "---\nname: shop-example\ndescription: Order on the shop.\nmetadata:\n  dotori-origin: https://shop.example\n  dotori-unconfirmed: 'true'\n---\n\nOpen Orders.\n",
    );
    let (view, cx) = opened(cx, &home);

    click(cx, "skill-shop-example");
    assert!(cx.debug_bounds("skill-confirm").is_some());
    let store = Skills::of(&home);
    store.scan(1).expect("scanned");
    assert!(
        !store
            .index()
            .is_some_and(|index| index.contains("shop-example"))
    );

    click(cx, "skill-confirm");

    let kept = skills::read(&home.skill_files(), "shop-example").expect("still a skill");
    assert!(kept.confirmed);
    assert_eq!(kept.body, "Open Orders.");
    assert_eq!(
        view.read_with(cx, |view, _| view
            .open
            .as_ref()
            .map(|detail| (detail.skill.name.clone(), detail.skill.confirmed))),
        Some((String::from("shop-example"), true))
    );
    assert!(
        Skills::of(&home)
            .index()
            .is_some_and(|index| index.contains("shop-example"))
    );
    let _ = std::fs::remove_dir_all(&root);
}

#[gpui::test]
fn removing_a_skill_deletes_its_folder_and_leaves_the_page(cx: &mut TestAppContext) {
    let (home, root) = seeded("remove");
    let (view, cx) = opened(cx, &home);

    click(cx, "skill-meeting-notes");
    let base = view
        .read_with(cx, |view, _| view.open_base().map(str::to_owned))
        .expect("a base");
    view.update(cx, |view, cx| view.remove("meeting-notes", &base, cx));
    cx.run_until_parked();

    assert!(!home.skill_files().join("meeting-notes").exists());
    assert!(view.read_with(cx, |view, _| view.open_name().is_none()));
    let rows = view.read_with(cx, |view, cx| view.rows(cx));
    assert!(!rows.contains(&String::from("meeting-notes")));
    let _ = std::fs::remove_dir_all(&root);
}

#[gpui::test]
fn typing_after_the_edit_icon_goes_to_the_start_of_the_body(cx: &mut TestAppContext) {
    let (home, root) = seeded("typing");
    let (view, cx) = opened(cx, &home);

    click(cx, "skill-expense-report");
    click(cx, "skill-edit");
    cx.simulate_input(" 끝");
    let typed = view.read_with(cx, |view, cx| {
        view.open
            .as_ref()
            .and_then(|detail| detail.edit.as_ref())
            .map(|edit| edit.field.read(cx).text().to_owned())
            .expect("an editor")
    });
    assert!(typed.starts_with(" 끝"), "{typed}");
    let _ = std::fs::remove_dir_all(&root);
}

#[gpui::test]
fn editing_keeps_the_body_where_it_was_and_as_tall_as_its_text(cx: &mut TestAppContext) {
    let (home, root) = a_home("in-place");
    let body: String = (1..=30).map(|n| format!("줄 {n}\n")).collect();
    write(
        &home,
        "long",
        "SKILL.md",
        &skill_text("long", "긴 스킬이에요.", None, &body),
    );
    let (_view, cx) = opened(cx, &home);

    click(cx, "skill-long");
    let read = cx.debug_bounds("skill-body").expect("the body is drawn");
    click(cx, "skill-edit");
    cx.update(|window, _| window.refresh());
    cx.run_until_parked();
    let edited = cx.debug_bounds("skill-field").expect("the field is drawn");

    assert_eq!(edited.origin, read.origin);
    assert_eq!(edited.size.width, read.size.width);
    let rows = edited.size.height / cx.update(|window, _| window.line_height());
    assert!(rows >= 30., "the field holds every line, {rows} rows");
    let _ = std::fs::remove_dir_all(&root);
}

#[gpui::test]
fn a_save_asked_while_one_runs_follows_it_with_what_was_typed_meanwhile(cx: &mut TestAppContext) {
    let (home, root) = seeded("saving");
    let (view, cx) = opened(cx, &home);

    click(cx, "skill-expense-report");
    click(cx, "skill-edit");
    type_into_editor(&view, cx, String::from("첫 줄"));
    view.update(cx, |view, cx| view.save(cx));
    type_into_editor(&view, cx, String::from("첫 줄 다음"));
    view.update(cx, |view, cx| view.save(cx));
    cx.run_until_parked();

    let kept = skills::read(&home.skill_files(), "expense-report").expect("still a skill");
    assert_eq!(kept.body, "첫 줄 다음");
    assert!(!view.read_with(cx, |view, _| view.is_editing()));
    assert!(view.read_with(cx, |view, _| view.failed.is_none()));
    let _ = std::fs::remove_dir_all(&root);
}

#[gpui::test]
fn typing_while_a_save_runs_keeps_the_editor_open(cx: &mut TestAppContext) {
    let (home, root) = seeded("typed-on");
    let (view, cx) = opened(cx, &home);

    click(cx, "skill-expense-report");
    click(cx, "skill-edit");
    type_into_editor(&view, cx, String::from("첫 줄"));
    view.update(cx, |view, cx| view.save(cx));
    type_into_editor(&view, cx, String::from("첫 줄 다음"));
    cx.run_until_parked();

    let kept = skills::read(&home.skill_files(), "expense-report").expect("still a skill");
    assert_eq!(kept.body, "첫 줄");
    assert_eq!(
        view.read_with(cx, |view, cx| view.typed(cx)).as_deref(),
        Some("첫 줄 다음")
    );
    let _ = std::fs::remove_dir_all(&root);
}

#[gpui::test]
fn a_save_that_comes_back_late_leaves_another_open_skill_alone(cx: &mut TestAppContext) {
    let (home, root) = seeded("late");
    let (view, cx) = opened(cx, &home);

    click(cx, "skill-expense-report");
    click(cx, "skill-edit");
    type_into_editor(&view, cx, String::from("고친 경비"));
    view.update(cx, |view, cx| {
        view.save(cx);
        view.discard(AfterEdit::List, cx);
        view.open_skill("coupang-com", cx);
    });
    let before = view.read_with(cx, |view, _| {
        view.open
            .as_ref()
            .map(|detail| (detail.skill.body.clone(), detail.base.clone()))
    });
    cx.run_until_parked();

    let after = view.read_with(cx, |view, _| {
        view.open
            .as_ref()
            .map(|detail| (detail.skill.body.clone(), detail.base.clone()))
    });
    assert_eq!(after, before);
    assert_eq!(
        view.read_with(cx, |view, _| view.open_name().map(str::to_owned))
            .as_deref(),
        Some("coupang-com")
    );
    let kept = skills::read(&home.skill_files(), "expense-report").expect("still a skill");
    assert_eq!(kept.body, "고친 경비");
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn a_shelf_read_again_keeps_the_icons_already_known_while_they_are_looked_up_again() {
    let earlier = Shelf {
        listing: Listing::default(),
        icons: HashMap::from([
            (String::from("https://none.example"), Awaited::Known(None)),
            (
                String::from("https://given.example"),
                Awaited::Known(Some(PathBuf::from("given.png"))),
            ),
        ]),
    };
    let again = Shelf {
        listing: Listing::default(),
        icons: HashMap::from([
            (String::from("https://none.example"), Awaited::Reading),
            (String::from("https://given.example"), Awaited::Reading),
            (String::from("https://new.example"), Awaited::Reading),
        ]),
    }
    .after(Some(&earlier));
    assert_eq!(
        again.icons,
        HashMap::from([
            (String::from("https://none.example"), Awaited::Known(None)),
            (
                String::from("https://given.example"),
                Awaited::Known(Some(PathBuf::from("given.png"))),
            ),
            (String::from("https://new.example"), Awaited::Reading),
        ])
    );
}
