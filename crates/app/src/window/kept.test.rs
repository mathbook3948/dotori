use gpui::Modifiers;
use gpui::TestAppContext;
use gpui::VisualTestContext;
use serde_json::json;

use gpui::px;

use super::*;

fn click(cx: &mut VisualTestContext, selector: &'static str) {
    let bounds = cx
        .debug_bounds(selector)
        .unwrap_or_else(|| panic!("{selector} is drawn"));
    cx.simulate_click(bounds.center(), Modifiers::none());
    cx.run_until_parked();
}

fn moved_while(
    cx: &mut VisualTestContext,
    act: impl FnOnce(&mut VisualTestContext),
) -> Vec<&'static str> {
    cx.executor()
        .advance_clock(crate::window::motion::STEP.duration * 2);
    cx.update(|window, _| window.refresh());
    cx.run_until_parked();
    let _ = crate::window::motion::seen::take();
    act(cx);
    cx.update(|window, _| window.refresh());
    cx.run_until_parked();
    crate::window::motion::seen::take()
}

fn a_home(name: &str) -> (Home, std::path::PathBuf) {
    let root = std::env::temp_dir().join(format!("dotori-kept-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    std::fs::create_dir_all(&root).expect("a home");
    (Home { root: root.clone() }, root)
}

type Said = mpsc::UnboundedReceiver<FromWindow>;

fn opened(
    cx: &mut TestAppContext,
    home: Home,
    opening: impl Into<Opening>,
) -> (Entity<KeptView>, &mut VisualTestContext, Said) {
    let (say, said) = mpsc::unbounded_channel();
    let opening = opening.into();
    let (view, cx) = cx.add_window_view(|_, cx| KeptView::new(home, say, opening, cx));
    cx.simulate_resize(gpui::size(px(880.), px(640.)));
    cx.run_until_parked();
    (view, cx, said)
}

#[gpui::test]
fn the_memory_page_shows_the_facts_with_no_list_of_sections(cx: &mut TestAppContext) {
    let (home, root) = a_home("memory-open");
    let (view, cx, _said) = opened(cx, home, Kept::Memory);

    assert!(view.read_with(cx, |view, _| view.memory.is_some()));
    assert!(cx.debug_bounds("page-memory").is_some());
    assert!(cx.debug_bounds("kept-close").is_some());
    assert!(
        cx.debug_bounds("section-general").is_none(),
        "the page lists no settings"
    );
    let _ = std::fs::remove_dir_all(&root);
}

#[gpui::test]
fn the_close_button_sits_as_far_from_the_cards_right_edge_as_the_name_from_its_left(
    cx: &mut TestAppContext,
) {
    for (name, page) in [
        ("close-memory", Kept::Memory),
        ("close-routines", Kept::Routines),
    ] {
        let (home, root) = a_home(name);
        let (_view, cx, _said) = opened(cx, home, page);

        let card = cx.debug_bounds("kept-card").expect("the card is drawn");
        let head = cx.debug_bounds("section-title").expect("the head is drawn");
        let close = cx
            .debug_bounds("kept-close")
            .expect("the close button is drawn");
        let inset = px((ICON_BUTTON_SIDE - ICON_BUTTON_ICON) / 2.);
        assert_eq!(head.left(), card.left(), "{name}: the head spans the card");
        assert_eq!(
            card.right() - (close.right() - inset),
            px(PANE_EDGE),
            "{name}: the close mark keeps the same edge as the name"
        );
        let _ = std::fs::remove_dir_all(&root);
    }
}

#[gpui::test]
fn a_press_outside_the_card_or_escape_closes_it(cx: &mut TestAppContext) {
    let (home, root) = a_home("close-outside");
    let (view, cx, _said) = opened(cx, home, Kept::Routines);
    let closed = std::rc::Rc::new(std::cell::Cell::new(0));
    let seen = closed.clone();
    cx.update(|_, cx| {
        cx.subscribe(&view, move |_, _: &BackToChat, _| seen.set(seen.get() + 1))
            .detach();
    });

    let card = cx.debug_bounds("kept-card").expect("the card is drawn");
    cx.simulate_click(card.center(), Modifiers::none());
    cx.run_until_parked();
    assert_eq!(closed.get(), 0, "a press on the card keeps it open");

    cx.simulate_click(
        gpui::point(card.left() / 2., card.center().y),
        Modifiers::none(),
    );
    cx.run_until_parked();
    assert_eq!(closed.get(), 1, "a press outside the card closes it");

    cx.simulate_keystrokes("escape");
    cx.run_until_parked();
    assert_eq!(closed.get(), 2, "Escape closes it");
    let _ = std::fs::remove_dir_all(&root);
}

#[gpui::test]
fn escape_on_the_erase_modal_turns_down_only_the_modal(cx: &mut TestAppContext) {
    let (home, root) = a_home("close-nested");
    let (view, cx, _said) = opened(cx, home, Kept::Memory);
    let closed = std::rc::Rc::new(std::cell::Cell::new(false));
    let seen = closed.clone();
    cx.update(|_, cx| {
        cx.subscribe(&view, move |_, _: &BackToChat, _| seen.set(true))
            .detach();
    });
    view.update(cx, |view, cx| {
        view.ask_erase(String::from("f1"), String::from("민수는 부산에 살아요"), cx)
    });
    cx.run_until_parked();

    cx.simulate_keystrokes("escape");
    cx.run_until_parked();

    assert!(view.read_with(cx, |view, _| view.ask.is_none()));
    assert!(!closed.get(), "the card stays open");
    let _ = std::fs::remove_dir_all(&root);
}

#[gpui::test]
fn the_trash_opens_a_modal_on_the_page_and_allowing_it_sends_the_fact(cx: &mut TestAppContext) {
    let (home, root) = a_home("memory-modal");
    let (view, cx, mut said) = opened(cx, home, Kept::Memory);

    view.update(cx, |view, cx| {
        view.ask_erase(String::from("f1"), String::from("민수는 부산에 살아요"), cx)
    });
    cx.run_until_parked();
    assert!(cx.debug_bounds("modal-card").is_some());
    assert!(cx.debug_bounds("modal-allow").is_some());
    assert!(cx.debug_bounds("modal-decline").is_some());
    assert!(
        cx.debug_bounds("modal-scrim").is_some(),
        "the page stays under the modal, and nothing turns to the chat"
    );

    click(cx, "modal-allow");

    assert_eq!(
        said.try_recv().ok(),
        Some(FromWindow::ForgetFact {
            id: String::from("f1")
        })
    );
    assert!(said.try_recv().is_err());
    view.read_with(cx, |view, _| assert!(view.ask.is_none()));
    let _ = std::fs::remove_dir_all(&root);
}

#[gpui::test]
fn turning_the_modal_down_sends_nothing(cx: &mut TestAppContext) {
    let (home, root) = a_home("memory-decline");
    let (view, cx, mut said) = opened(cx, home, Kept::Memory);

    view.update(cx, |view, cx| {
        view.ask_erase(String::from("f1"), String::from("민수는 부산에 살아요"), cx)
    });
    cx.run_until_parked();

    click(cx, "modal-decline");

    assert!(said.try_recv().is_err());
    view.read_with(cx, |view, _| assert!(view.ask.is_none()));
    let _ = std::fs::remove_dir_all(&root);
}

#[gpui::test]
fn a_routine_turns_off_with_its_switch(cx: &mut TestAppContext) {
    let (home, root) = a_home("routine-switch");
    let routines = crate::routines::Routines::of(&home);
    let draft = routines
        .draft_add(
            &json!({ "name": "Morning", "schedule": { "at": "08:00" }, "description": "d", "task": "Say hi" }),
            0,
        )
        .expect("a routine");
    routines.save(&draft, 0).expect("saved");
    let (_, cx, _said) = opened(cx, home, Kept::Routines);

    let moved = moved_while(cx, |cx| click(cx, "routine-switch-morning"));

    assert_eq!(moved, ["switch"], "only the switch slides");
    let listed = routines.list().expect("listed");
    assert!(!listed.routines[0].meta.enabled, "the routine is off");
    assert!(
        cx.debug_bounds("routine-remove-morning").is_some(),
        "it can still be removed"
    );
    let _ = std::fs::remove_dir_all(&root);
}

#[gpui::test]
fn a_routine_asked_for_is_marked_and_scrolled_into_view(cx: &mut TestAppContext) {
    let (home, root) = a_home("routine-sought");
    let routines = crate::routines::Routines::of(&home);
    for n in 1..=14 {
        let draft = routines
            .draft_add(
                &json!({ "name": format!("Routine {n:02}"), "description": "Says hi.", "schedule": { "at": "08:00" }, "task": "Say hi" }),
                0,
            )
            .expect("a routine");
        routines.save(&draft, 0).expect("saved");
    }
    let last = routines
        .list()
        .expect("listed")
        .routines
        .last()
        .expect("a routine")
        .stem
        .clone();
    let (view, cx, _said) = opened(cx, home, Kept::Memory);
    view.update(cx, |view, cx| view.open(Opening::Routine(last.clone()), cx));
    cx.run_until_parked();

    let page = cx.debug_bounds("page-routines").expect("the page");
    let lead: &'static str = Box::leak(format!("routine-{last}-lead").into_boxed_str());
    let row = cx.debug_bounds(lead).expect("the routine's row");
    assert!(
        row.top() >= page.top() && row.bottom() <= page.bottom(),
        "{row:?} shows inside {page:?}"
    );
    assert_eq!(view.read_with(cx, |view, cx| view.opened(cx)), Some(last));

    view.update(cx, |view, cx| view.open(Kept::Routines, cx));
    assert_eq!(
        view.read_with(cx, |view, cx| view.opened(cx)),
        None,
        "the bare page marks none"
    );
    let _ = std::fs::remove_dir_all(&root);
}

#[gpui::test]
fn no_routines_say_so_the_way_an_empty_memory_does(cx: &mut TestAppContext) {
    let (home, root) = a_home("routines-empty");
    let (_, cx, _said) = opened(cx, home, Kept::Routines);

    assert!(cx.debug_bounds("routines-empty").is_some());
    let _ = std::fs::remove_dir_all(&root);
}

#[gpui::test]
fn the_routines_point_to_the_settings_for_the_time_zone(cx: &mut TestAppContext) {
    let (home, root) = a_home("zone-link");
    let (view, cx, _said) = opened(cx, home, Kept::Routines);
    let asked = std::rc::Rc::new(std::cell::Cell::new(None));
    let seen = asked.clone();
    cx.update(|_, cx| {
        cx.subscribe(&view, move |_, event: &OpenSettings, _| {
            seen.set(Some(event.0))
        })
        .detach();
    });

    click(cx, "zone-general");

    assert_eq!(asked.get(), Some(Part::Zone));
    let _ = std::fs::remove_dir_all(&root);
}

#[gpui::test]
fn turning_to_a_page_reads_the_memory_only_while_it_is_in_front(cx: &mut TestAppContext) {
    let (home, root) = a_home("memory-shown");
    let (view, cx, _said) = opened(cx, home, Kept::Memory);
    let shown = |view: &Entity<KeptView>, cx: &mut VisualTestContext| {
        view.read_with(cx, |view, cx| {
            view.memory
                .as_ref()
                .is_some_and(|memory| memory.read(cx).is_shown())
        })
    };
    assert!(shown(&view, cx));

    view.update(cx, |view, cx| view.open(Kept::Routines, cx));
    assert!(!shown(&view, cx), "the routines hide the memory");
    assert_eq!(view.read_with(cx, |view, _| view.page()), Kept::Routines);

    view.update(cx, |view, cx| view.open(Kept::Memory, cx));
    view.update(cx, |view, cx| view.set_visible(false, cx));
    assert!(!shown(&view, cx), "the conversation hides the memory");
    let _ = std::fs::remove_dir_all(&root);
}

#[gpui::test]
fn the_skills_page_lists_the_skills_and_opens_one_behind_a_back_arrow(cx: &mut TestAppContext) {
    let (home, root) = a_home("skills-open");
    let folder = home.skill_files().join("expense-report");
    std::fs::create_dir_all(&folder).expect("a folder");
    std::fs::write(
        folder.join("SKILL.md"),
        "---\nname: expense-report\ndescription: 경비 보고서를 올려요.\n---\n\n영수증을 붙여요.\n",
    )
    .expect("a skill");
    let (view, cx, _said) = opened(cx, home, Kept::Skills);

    assert!(cx.debug_bounds("page-skills").is_some());
    assert!(
        cx.debug_bounds("page-search").is_some(),
        "the list of skills has a search"
    );
    assert!(cx.debug_bounds("skill-back").is_none());
    click(cx, "skill-expense-report");
    assert!(cx.debug_bounds("skill-back").is_some());
    assert!(cx.debug_bounds("kept-close").is_some());
    click(cx, "skill-back");
    let open = view.read_with(cx, |view, cx| {
        view.skills
            .as_ref()
            .and_then(|skills| skills.read(cx).open_name().map(str::to_owned))
    });
    assert_eq!(open, None);
    let _ = std::fs::remove_dir_all(&root);
}

#[gpui::test]
fn removing_a_skill_asks_first_and_the_modal_decides(cx: &mut TestAppContext) {
    let (home, root) = a_home("skills-remove");
    let folder = home.skill_files().join("expense-report");
    std::fs::create_dir_all(&folder).expect("a folder");
    std::fs::write(
        folder.join("SKILL.md"),
        "---\nname: expense-report\ndescription: 경비 보고서를 올려요.\n---\n\n영수증을 붙여요.\n",
    )
    .expect("a skill");
    let (view, cx, _said) = opened(cx, home, Kept::Skills);

    click(cx, "skill-expense-report");
    click(cx, "skill-remove");
    assert!(view.read_with(cx, |view, _| view.ask.is_some()));
    assert!(
        folder.exists(),
        "nothing is removed before the owner answers"
    );

    click(cx, "modal-decline");
    assert!(view.read_with(cx, |view, _| view.ask.is_none()));
    assert!(folder.exists());

    click(cx, "skill-remove");
    click(cx, "modal-allow");
    assert!(view.read_with(cx, |view, _| view.ask.is_none()));
    assert!(!folder.exists());
    let open = view.read_with(cx, |view, cx| {
        view.skills
            .as_ref()
            .and_then(|skills| skills.read(cx).open_name().map(str::to_owned))
    });
    assert_eq!(open, None);
    let _ = std::fs::remove_dir_all(&root);
}

#[gpui::test]
fn the_body_editor_keeps_the_focus_inside_the_card(cx: &mut TestAppContext) {
    let (home, root) = a_home("skills-focus");
    let folder = home.skill_files().join("expense-report");
    std::fs::create_dir_all(&folder).expect("a folder");
    std::fs::write(
        folder.join("SKILL.md"),
        "---\nname: expense-report\ndescription: 경비 보고서를 올려요.\n---\n\n영수증을 붙여요.\n",
    )
    .expect("a skill");
    let (view, cx, _said) = opened(cx, home, Kept::Skills);

    click(cx, "skill-expense-report");
    click(cx, "skill-edit");
    cx.run_until_parked();
    cx.simulate_input(" 끝");
    let typed = view.read_with(cx, |view, cx| {
        view.skills
            .as_ref()
            .map(|skills| skills.read(cx).is_editing())
    });
    assert_eq!(typed, Some(true));
    let text = view.read_with(cx, |view, cx| {
        view.skills
            .as_ref()
            .and_then(|skills| skills.read(cx).typed(cx))
    });
    assert_eq!(text.as_deref(), Some(" 끝영수증을 붙여요."));
    let _ = std::fs::remove_dir_all(&root);
}

#[gpui::test]
fn removing_the_open_skill_refuses_a_version_the_owner_did_not_see(cx: &mut TestAppContext) {
    let (home, root) = a_home("skills-remove-stale");
    let folder = home.skill_files().join("expense-report");
    std::fs::create_dir_all(&folder).expect("a folder");
    let text = |body: &str| {
        format!("---\nname: expense-report\ndescription: 경비 보고서를 올려요.\n---\n\n{body}\n")
    };
    std::fs::write(folder.join("SKILL.md"), text("영수증을 붙여요.")).expect("a skill");
    let (view, cx, _said) = opened(cx, home, Kept::Skills);

    click(cx, "skill-expense-report");
    std::fs::write(folder.join("SKILL.md"), text("다른 PC에서 고쳤어요.")).expect("changed");
    click(cx, "skill-remove");
    click(cx, "modal-allow");

    assert!(folder.exists(), "the changed version is not removed unseen");
    assert!(view.read_with(cx, |view, _| view.ask.is_none()));
    assert!(cx.debug_bounds("skills-failed").is_some());
    let _ = std::fs::remove_dir_all(&root);
}

fn editing_skill<'a>(
    cx: &'a mut TestAppContext,
    name: &str,
) -> (
    Entity<KeptView>,
    &'a mut VisualTestContext,
    std::path::PathBuf,
    std::path::PathBuf,
) {
    let (home, root) = a_home(name);
    let folder = home.skill_files().join("expense-report");
    std::fs::create_dir_all(&folder).expect("a folder");
    std::fs::write(
        folder.join("SKILL.md"),
        "---\nname: expense-report\ndescription: 경비 보고서를 올려요.\n---\n\n영수증을 붙여요.\n",
    )
    .expect("a skill");
    let (view, cx, _said) = opened(cx, home, Kept::Skills);
    cx.update(|_, cx| {
        cx.bind_keys(crate::window::input::bindings_for(
            crate::window::input::Keys::Pc,
            cx,
        ))
    });
    click(cx, "skill-expense-report");
    click(cx, "skill-edit");
    (view, cx, folder, root)
}

fn skills_of(
    view: &Entity<KeptView>,
    cx: &mut VisualTestContext,
) -> (bool, Option<String>, Option<String>) {
    view.read_with(cx, |view, cx| {
        let skills = view.skills.as_ref().expect("the skills page").read(cx);
        (
            skills.is_editing(),
            skills.typed(cx),
            skills.open_name().map(str::to_owned),
        )
    })
}

#[gpui::test]
fn escape_in_an_unchanged_body_stops_editing_and_keeps_the_card(cx: &mut TestAppContext) {
    let (view, cx, _folder, root) = editing_skill(cx, "skills-escape");
    let closed = std::rc::Rc::new(std::cell::Cell::new(false));
    let seen = closed.clone();
    cx.update(|_, cx| {
        cx.subscribe(&view, move |_, _: &BackToChat, _| seen.set(true))
            .detach();
    });

    cx.simulate_keystrokes("escape");
    cx.run_until_parked();

    assert_eq!(
        skills_of(&view, cx),
        (false, None, Some(String::from("expense-report")))
    );
    assert!(view.read_with(cx, |view, _| view.ask.is_none()));
    assert!(!closed.get(), "the card stays open");
    let _ = std::fs::remove_dir_all(&root);
}

#[gpui::test]
fn leaving_a_changed_body_asks_before_letting_it_go(cx: &mut TestAppContext) {
    let (view, cx, folder, root) = editing_skill(cx, "skills-discard");
    cx.simulate_input("새 ");

    cx.simulate_keystrokes("escape");
    cx.run_until_parked();
    assert!(view.read_with(cx, |view, _| view.ask.is_some()));
    click(cx, "modal-decline");
    assert!(view.read_with(cx, |view, _| view.ask.is_none()));
    cx.simulate_input("글");
    assert_eq!(
        skills_of(&view, cx),
        (
            true,
            Some(String::from("새 글영수증을 붙여요.")),
            Some(String::from("expense-report"))
        ),
        "keeping on goes back into the text as it was"
    );

    click(cx, "skill-back");
    assert!(view.read_with(cx, |view, _| view.ask.is_some()));
    click(cx, "modal-allow");
    assert_eq!(skills_of(&view, cx), (false, None, None));
    let kept = std::fs::read_to_string(folder.join("SKILL.md")).expect("the skill");
    assert!(kept.contains("\n영수증을 붙여요.\n"), "{kept}");
    let _ = std::fs::remove_dir_all(&root);
}

#[gpui::test]
fn the_save_key_keeps_the_body(cx: &mut TestAppContext) {
    let (view, cx, folder, root) = editing_skill(cx, "skills-save-key");
    cx.simulate_input("새 ");

    cx.simulate_keystrokes("ctrl-s");
    cx.run_until_parked();

    assert_eq!(
        skills_of(&view, cx),
        (false, None, Some(String::from("expense-report")))
    );
    let kept = std::fs::read_to_string(folder.join("SKILL.md")).expect("the skill");
    assert!(kept.contains("새 영수증을 붙여요."), "{kept}");
    let _ = std::fs::remove_dir_all(&root);
}

#[gpui::test]
fn save_stays_in_view_above_a_long_body_scrolled_to_its_end(cx: &mut TestAppContext) {
    let (home, root) = a_home("skills-pinned-save");
    let folder = home.skill_files().join("long");
    std::fs::create_dir_all(&folder).expect("a folder");
    let body: String = (1..=80).map(|n| format!("줄 {n}\n")).collect();
    std::fs::write(
        folder.join("SKILL.md"),
        format!("---\nname: long\ndescription: 긴 스킬이에요.\n---\n\n{body}"),
    )
    .expect("a skill");
    let (view, cx, _said) = opened(cx, home, Kept::Skills);
    click(cx, "skill-long");
    let edit = cx.debug_bounds("skill-edit").expect("edit is drawn");
    click(cx, "skill-edit");
    let save = cx.debug_bounds("skill-save").expect("save is drawn");
    assert_eq!(save.top(), edit.top(), "save takes the place of edit");

    cx.simulate_input("새 ");
    view.update(cx, |view, _| {
        view.scroll.set_offset(gpui::point(px(0.), px(-100_000.)))
    });
    cx.update(|window, _| window.refresh());
    cx.run_until_parked();
    let page = cx.debug_bounds("page-skills").expect("the page is drawn");
    let save = cx.debug_bounds("skill-save").expect("save is drawn");
    assert!(
        view.read_with(cx, |view, _| view.scroll.offset().y) < px(-100.),
        "the page scrolled"
    );
    assert!(
        page.contains(&save.center()),
        "save stays in view: {save:?} in {page:?}"
    );

    let tools = cx.debug_bounds("skill-tools").expect("the tools are drawn");
    cx.simulate_click(
        gpui::point(tools.left() + px(1.), tools.center().y),
        Modifiers::none(),
    );
    cx.run_until_parked();
    cx.simulate_input("Z");
    let typed = view.read_with(cx, |view, cx| {
        view.skills
            .as_ref()
            .and_then(|skills| skills.read(cx).typed(cx))
    });
    assert!(
        typed
            .as_deref()
            .is_some_and(|typed| typed.starts_with("새 Z줄 1")),
        "a press on the tools leaves the caret alone: {typed:?}"
    );

    click(cx, "skill-save");
    let kept = std::fs::read_to_string(folder.join("SKILL.md")).expect("the skill");
    assert!(kept.contains("새 Z줄 1"), "{kept}");
    let _ = std::fs::remove_dir_all(&root);
}

#[gpui::test]
fn the_head_holds_neither_close_nor_remove_while_the_body_is_edited(cx: &mut TestAppContext) {
    let (home, root) = a_home("skills-head-editing");
    let folder = home.skill_files().join("expense-report");
    std::fs::create_dir_all(&folder).expect("a folder");
    std::fs::write(
        folder.join("SKILL.md"),
        "---\nname: expense-report\ndescription: 경비 보고서를 올려요.\n---\n\n영수증을 붙여요.\n",
    )
    .expect("a skill");
    let (view, cx, _said) = opened(cx, home, Kept::Skills);
    click(cx, "skill-expense-report");
    let close = cx.debug_bounds("kept-close").expect("close is drawn");
    let remove = cx.debug_bounds("skill-remove").expect("remove is drawn");
    click(cx, "skill-edit");
    let closed = std::rc::Rc::new(std::cell::Cell::new(false));
    let seen = closed.clone();
    cx.update(|_, cx| {
        cx.subscribe(&view, move |_, _: &BackToChat, _| seen.set(true))
            .detach();
    });

    for place in [close, remove] {
        cx.simulate_click(place.center(), Modifiers::none());
        cx.run_until_parked();
    }

    assert!(!closed.get(), "no close while the body is edited");
    assert!(
        view.read_with(cx, |view, _| view.ask.is_none()),
        "no remove while the body is edited"
    );
    assert!(folder.exists());
    let _ = std::fs::remove_dir_all(&root);
}

#[gpui::test]
fn leaving_the_card_with_a_changed_body_asks_first(cx: &mut TestAppContext) {
    let (view, cx, folder, root) = editing_skill(cx, "skills-leave-card");
    let closed = std::rc::Rc::new(std::cell::Cell::new(0));
    let seen = closed.clone();
    cx.update(|_, cx| {
        cx.subscribe(&view, move |_, _: &BackToChat, _| seen.set(seen.get() + 1))
            .detach();
    });
    cx.simulate_input("새 ");
    let card = cx.debug_bounds("kept-card").expect("the card is drawn");
    let outside = gpui::point(card.left() / 2., card.center().y);

    cx.simulate_click(outside, Modifiers::none());
    cx.run_until_parked();
    assert!(
        view.read_with(cx, |view, _| view.ask.is_some()),
        "a press outside asks"
    );
    click(cx, "modal-decline");
    assert_eq!(closed.get(), 0);

    view.update(cx, |view, cx| view.leave_to_chat(cx));
    cx.run_until_parked();
    assert!(
        view.read_with(cx, |view, _| view.ask.is_some()),
        "Escape on the card asks"
    );
    click(cx, "modal-allow");
    assert_eq!(
        closed.get(),
        1,
        "letting it go goes back to the conversation"
    );
    assert!(!skills_of(&view, cx).0);
    let kept = std::fs::read_to_string(folder.join("SKILL.md")).expect("the skill");
    assert!(kept.contains("\n영수증을 붙여요.\n"), "{kept}");
    let _ = std::fs::remove_dir_all(&root);
}

#[gpui::test]
fn leaving_the_card_with_an_unchanged_body_asks_nothing(cx: &mut TestAppContext) {
    let (view, cx, _folder, root) = editing_skill(cx, "skills-leave-unchanged");
    let closed = std::rc::Rc::new(std::cell::Cell::new(false));
    let seen = closed.clone();
    cx.update(|_, cx| {
        cx.subscribe(&view, move |_, _: &BackToChat, _| seen.set(true))
            .detach();
    });
    let card = cx.debug_bounds("kept-card").expect("the card is drawn");

    cx.simulate_click(
        gpui::point(card.left() / 2., card.center().y),
        Modifiers::none(),
    );
    cx.run_until_parked();

    assert!(closed.get());
    assert!(view.read_with(cx, |view, _| view.ask.is_none()));
    let _ = std::fs::remove_dir_all(&root);
}

fn modal_open(cx: &mut VisualTestContext) -> bool {
    cx.update(|window, _| window.refresh());
    cx.run_until_parked();
    cx.update(|window, _| crate::window::modal::is_open(window))
}

#[gpui::test]
fn a_modal_that_waits_silences_the_tooltips_until_it_is_answered(cx: &mut TestAppContext) {
    let (home, root) = a_home("tooltips-under-modal");
    let folder = home.skill_files().join("expense-report");
    std::fs::create_dir_all(&folder).expect("a folder");
    std::fs::write(
        folder.join("SKILL.md"),
        "---\nname: expense-report\ndescription: 경비 보고서를 올려요.\n---\n\n영수증을 붙여요.\n",
    )
    .expect("a skill");
    let (view, cx, _said) = opened(cx, home, Kept::Skills);
    assert!(!modal_open(cx));

    click(cx, "skill-expense-report");
    click(cx, "skill-remove");
    assert!(modal_open(cx));

    click(cx, "modal-decline");
    assert!(!modal_open(cx));

    view.update(cx, |view, cx| {
        view.ask_erase(String::from("f1"), String::from("민수는 부산에 살아요"), cx)
    });
    assert!(modal_open(cx), "the memory's erase modal silences them too");
    let _ = std::fs::remove_dir_all(&root);
}

#[gpui::test]
fn the_memory_search_sits_in_the_head_over_the_scrolling_facts(cx: &mut TestAppContext) {
    let (home, _, root) = crate::window::memory::tests::seeded("kept-search");
    let (_view, cx, _said) = opened(cx, home, Kept::Memory);

    let head = cx.debug_bounds("section-title").expect("the head is drawn");
    let search = cx.debug_bounds("page-search").expect("the search is drawn");
    let list = cx.debug_bounds("page-memory").expect("the list is drawn");
    assert!(
        head.top() <= search.top() && search.bottom() <= head.bottom(),
        "the search is part of the head: {search:?} in {head:?}"
    );
    assert!(
        search.bottom() <= list.top(),
        "the scrolling part starts under the search: {search:?} over {list:?}"
    );
    let _ = std::fs::remove_dir_all(&root);
}
