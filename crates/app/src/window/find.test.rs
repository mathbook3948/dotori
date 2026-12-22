use gpui::Modifiers;
use gpui::TestAppContext;
use gpui::VisualTestContext;

use super::*;
use crate::language::Language;
use crate::past::tests::heard;
use crate::past::tests::keep;
use crate::past::tests::said;
use crate::past::tests::scratch;
use crate::words::speak;

fn owner(text: &str) -> ToWindow {
    ToWindow::Owner {
        text: text.to_owned(),
        files: Vec::new(),
        quote: None,
        at: 1,
    }
}

fn open(record: PathBuf, cx: &mut TestAppContext) -> (Entity<FindView>, &mut VisualTestContext) {
    speak(Language::Korean);
    cx.update(|cx| {
        cx.bind_keys(crate::window::input::bindings());
        crate::window::focus::install(cx);
    });
    cx.add_window_view(|_, cx| FindView::new(record, cx))
}

fn search(cx: &mut VisualTestContext, typed: &str) {
    cx.simulate_input(typed);
    cx.run_until_parked();
}

#[test]
fn a_word_far_into_a_message_is_brought_near_the_start_of_its_row() {
    let text = format!("{} 치과 이야기", "아주 긴 말 ".repeat(20));

    let (shown, places) = snippet(&owner(&text), &Query::of("치과"));

    assert!(shown.starts_with('…'), "{shown}");
    assert_eq!(&shown[places[0].clone()], "치과");
    assert!(shown[..places[0].start].graphemes(true).count() <= LEAD + 1);
}

#[test]
fn a_word_near_the_start_leaves_the_message_as_it_is() {
    let (shown, places) = snippet(&owner("내일\n치과 가기"), &Query::of("치과"));

    assert_eq!(shown, "내일 치과 가기");
    assert_eq!(&shown[places[0].clone()], "치과");
}

#[gpui::test]
fn typing_lists_what_was_said_and_the_keys_pick_a_line(cx: &mut TestAppContext) {
    let record = scratch();
    keep(
        &record,
        vec![
            heard(0, "app", "산책 갈까"),
            said(1, "app", &["산책하기 좋은 날이에요"]),
            heard(2, "app", "그래"),
        ],
    );
    let (view, cx) = open(record, cx);
    let picked = std::rc::Rc::new(std::cell::RefCell::new(Vec::new()));
    let kept = picked.clone();
    cx.update(|_, cx| {
        cx.subscribe(&view, move |_, event: &Picked, _| {
            kept.borrow_mut().push(event.0.line.clone())
        })
        .detach();
    });
    assert!(cx.debug_bounds("find-note").is_none(), "nothing typed yet");

    search(cx, "산책");
    assert!(cx.debug_bounds("found-1").is_some());
    assert!(cx.debug_bounds("found-2").is_none());
    cx.simulate_keystrokes("down down enter");
    cx.run_until_parked();

    assert_eq!(picked.borrow().len(), 1);
    assert_eq!(past::text_of(&picked.borrow()[0]), Some("산책 갈까"));
}

#[gpui::test]
fn a_search_that_finds_nothing_says_so_and_escape_leaves(cx: &mut TestAppContext) {
    let record = scratch();
    keep(&record, vec![heard(0, "app", "산책 갈까")]);
    let (view, cx) = open(record, cx);
    let closed = std::rc::Rc::new(std::cell::Cell::new(0));
    let counted = closed.clone();
    cx.update(|_, cx| {
        cx.subscribe(&view, move |_, _: &Closed, _| {
            counted.set(counted.get() + 1)
        })
        .detach();
    });

    search(cx, "수영");
    assert!(cx.debug_bounds("find-note").is_some());
    cx.simulate_keystrokes("escape");
    let scrim = cx.debug_bounds("find-scrim").expect("drawn");
    cx.simulate_click(
        scrim.bottom_left() + gpui::point(px(4.), px(-4.)),
        Modifiers::none(),
    );

    assert_eq!(closed.get(), 2);
}

#[gpui::test]
fn a_long_list_draws_only_what_is_in_sight_and_reads_on_near_its_end(cx: &mut TestAppContext) {
    let record = scratch();
    keep(
        &record,
        (0..130)
            .map(|n| heard(n, "app", &format!("산책 {n}")))
            .collect(),
    );
    let (view, cx) = open(record, cx);

    search(cx, "산책");
    let loaded = |cx: &mut VisualTestContext| cx.update(|_, cx| view.read(cx).found.len());
    assert_eq!(loaded(cx), PAGE);
    assert!(cx.debug_bounds("found-40").is_none());
    for _ in 0..129 {
        cx.simulate_keystrokes("down");
        cx.run_until_parked();
    }

    assert_eq!(loaded(cx), 130);
    assert_eq!(cx.update(|_, cx| view.read(cx).chosen), 129);
    assert!(cx.debug_bounds("found-129").is_some());
}
