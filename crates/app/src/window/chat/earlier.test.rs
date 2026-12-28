use std::path::PathBuf;

use dotori_link::window::FromWindow;
use gpui::Entity;
use gpui::Modifiers;
use gpui::ScrollDelta;
use gpui::ScrollWheelEvent;
use gpui::TestAppContext;
use gpui::VisualTestContext;
use gpui::point;
use tokio::sync::mpsc;

use super::*;
use crate::language::Language;
use crate::link::Link;
use crate::link::Update;
use crate::past::tests::START;
use crate::past::tests::heard;
use crate::past::tests::keep;
use crate::past::tests::said;
use crate::past::tests::scratch;
use crate::screen_link::ScreenLink;
use crate::words::speak;

const KEPT: u64 = 300;

struct Wired {
    updates: mpsc::UnboundedSender<Update>,
    said: mpsc::UnboundedReceiver<FromWindow>,
}

fn open(
    root: PathBuf,
    cx: &mut TestAppContext,
) -> (Entity<ChatView>, &mut VisualTestContext, Wired) {
    speak(Language::Korean);
    let (updates_tx, updates) = mpsc::unbounded_channel();
    let (say, said) = mpsc::unbounded_channel();
    let (_, seen) = mpsc::unbounded_channel();
    let (send, _) = mpsc::unbounded_channel();
    cx.update(|cx| {
        cx.bind_keys(crate::window::input::bindings());
        cx.bind_keys(super::super::bindings());
        crate::window::focus::install(cx);
    });
    let home = Home::closed(root).expect("home");
    let (view, cx) = cx.add_window_view(|window, cx| {
        ChatView::new(
            Link { updates, say },
            ScreenLink { seen, send },
            Some(home),
            false,
            window,
            cx,
        )
    });
    let wired = Wired {
        updates: updates_tx,
        said,
    };
    (view, cx, wired)
}

fn talk(cx: &mut TestAppContext) -> (Entity<ChatView>, &mut VisualTestContext, Wired) {
    let root = scratch();
    let record = Home::closed(root.clone()).expect("home").record();
    keep(
        &record,
        (0..KEPT)
            .map(|n| {
                if n % 2 == 0 {
                    heard(n, "app", &format!("질문 {n}번"))
                } else {
                    said(n, "app", &[&format!("대답 {n}번")])
                }
            })
            .collect(),
    );
    let (view, cx, wired) = open(root, cx);
    wired.updates.send(Update::Connected).expect("sent");
    for n in KEPT - 40..KEPT {
        let at = i64::try_from(START + n * 60).expect("time") * 1000 + 700;
        let (text, files) = (String::new(), Vec::new());
        let line = if n % 2 == 0 {
            ToWindow::Owner {
                text: format!("질문 {n}번") + &text,
                files,
                quote: None,
                at,
            }
        } else {
            ToWindow::Reply {
                text: format!("대답 {n}번") + &text,
                files,
                at,
                before_card: false,
            }
        };
        wired.updates.send(Update::Event(line)).expect("sent");
    }
    wired
        .updates
        .send(Update::Event(ToWindow::Live { at: 0 }))
        .expect("sent");
    frames(cx);
    cx.update(|window, cx| window.focus(&view.read(cx).input.focus_handle(cx)));
    (view, cx, wired)
}

fn frames(cx: &mut VisualTestContext) {
    for _ in 0..4 {
        cx.executor()
            .advance_clock(crate::window::motion::GLIDE.duration);
        cx.update(|window, _| window.refresh());
        cx.run_until_parked();
    }
}

fn go_to(cx: &mut VisualTestContext, typed: &str) {
    cx.simulate_keystrokes("secondary-f");
    cx.run_until_parked();
    cx.simulate_input(typed);
    cx.run_until_parked();
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    frames(cx);
}

fn top_of(view: &Entity<ChatView>, cx: &mut VisualTestContext, text: &str) -> gpui::Pixels {
    let (at, top) = cx.update(|_, cx| {
        let view = view.read(cx);
        let lines = view
            .earlier
            .as_ref()
            .map_or(&view.lines, |earlier| &earlier.lines);
        let at = lines
            .iter()
            .position(|line| past::text_of(line) == Some(text))
            .expect("in the column");
        (at, view.feed().bounds().top())
    });
    cx.update(|_, cx| view.read(cx).feed().bounds_for_item(at + 1))
        .expect("in sight")
        .top()
        - top
}

fn turn(cx: &mut VisualTestContext, lines: f32) {
    cx.simulate_event(ScrollWheelEvent {
        position: point(px(900.), px(300.)),
        delta: ScrollDelta::Lines(point(0., lines)),
        ..ScrollWheelEvent::default()
    });
    frames(cx);
}

fn reads_earlier(view: &Entity<ChatView>, cx: &mut VisualTestContext) -> bool {
    cx.update(|_, cx| view.read(cx).earlier.is_some())
}

#[gpui::test]
fn picking_a_line_from_long_ago_shows_it_in_place_with_its_words_marked(cx: &mut TestAppContext) {
    let (view, cx, _wired) = talk(cx);

    go_to(cx, "100번");

    assert!(reads_earlier(&view, cx));
    assert!((top_of(&view, cx, "질문 100번") - px(HEAD + TURN_SPACE)).abs() <= px(1.));
    let sought = cx.update(|_, cx| view.read(cx).selection.sought());
    assert_eq!(sought, Query::of("100번"));
    assert!(cx.update(|_, cx| view.read(cx).showing == Showing::Chat));
    assert!(cx.debug_bounds("to-latest").is_some());
}

#[gpui::test]
fn picking_a_line_the_window_holds_goes_to_it_among_the_latest(cx: &mut TestAppContext) {
    let (view, cx, _wired) = talk(cx);

    go_to(cx, "270번");

    assert!(!reads_earlier(&view, cx));
    assert!((top_of(&view, cx, "질문 270번") - px(HEAD + TURN_SPACE)).abs() <= px(1.));
}

#[gpui::test]
fn reading_on_from_an_old_line_keeps_the_place_and_ends_at_the_latest(cx: &mut TestAppContext) {
    let (view, cx, _wired) = talk(cx);
    go_to(cx, "100번");
    let held = |cx: &mut VisualTestContext| {
        cx.update(|_, cx| {
            view.read(cx)
                .earlier
                .as_ref()
                .map_or((0, 0), |earlier| (earlier.first, earlier.lines.len()))
        })
    };
    let (first, count) = held(cx);

    for _ in 0..80 {
        turn(cx, 6.);
    }
    let (older, more) = held(cx);
    assert!(older < first && more > count);
    assert_eq!(
        first - older,
        60,
        "every line before the picked one's stretch"
    );
    assert!(top_of(&view, cx, "질문 0번") >= px(0.));

    for _ in 0..600 {
        if !reads_earlier(&view, cx) {
            break;
        }
        turn(cx, -6.);
    }
    assert!(
        !reads_earlier(&view, cx),
        "past the newest line are the latest"
    );
    assert!(cx.update(|_, cx| view.read(cx).at_bottom()));
}

#[gpui::test]
fn older_lines_read_in_leave_what_is_in_sight_where_it_is(cx: &mut TestAppContext) {
    let (view, cx, _wired) = talk(cx);
    go_to(cx, "100번");
    cx.update(|_, cx| {
        view.update(cx, |view, cx| {
            let earlier = view.earlier.as_mut().expect("earlier");
            earlier.reading = Some(gpui::Task::ready(()));
            earlier.scroll.show_line(3, px(20.));
            cx.notify();
        })
    });
    frames(cx);
    let text = "질문 64번";
    let before = top_of(&view, cx, text);

    cx.update(|_, cx| {
        view.update(cx, |view, cx| {
            view.earlier.as_mut().expect("earlier").reading = None;
            cx.notify();
        })
    });
    frames(cx);

    assert!(cx.update(|_, cx| view.read(cx).first_line()) < FAR, "read");
    assert!((top_of(&view, cx, text) - before).abs() <= px(1.));
}

#[gpui::test]
fn the_button_and_a_message_sent_bring_the_latest_back(cx: &mut TestAppContext) {
    let (view, cx, mut wired) = talk(cx);
    go_to(cx, "100번");

    let button = cx.debug_bounds("to-latest").expect("drawn");
    cx.simulate_click(button.center(), Modifiers::none());
    frames(cx);
    assert!(!reads_earlier(&view, cx));
    assert!(cx.update(|_, cx| view.read(cx).at_bottom()));

    go_to(cx, "102번");
    assert!(reads_earlier(&view, cx));
    cx.simulate_input("고마워");
    cx.simulate_keystrokes("enter");
    frames(cx);

    assert!(!reads_earlier(&view, cx));
    let mut told = Vec::new();
    while let Ok(line) = wired.said.try_recv() {
        if let FromWindow::Say { text, .. } = line {
            told.push(text);
        }
    }
    assert_eq!(told, ["고마워"]);
}

#[gpui::test]
fn a_line_that_arrives_meanwhile_waits_among_the_latest(cx: &mut TestAppContext) {
    let (view, cx, wired) = talk(cx);
    go_to(cx, "100번");

    wired
        .updates
        .send(Update::Event(ToWindow::Reply {
            text: String::from("새 소식"),
            files: Vec::new(),
            at: 1,
            before_card: false,
        }))
        .expect("sent");
    frames(cx);

    assert!(reads_earlier(&view, cx));
    assert!((top_of(&view, cx, "질문 100번") - px(HEAD + TURN_SPACE)).abs() <= px(1.));
}

#[gpui::test]
fn a_read_that_failed_is_tried_again_once_the_owner_scrolls_on(cx: &mut TestAppContext) {
    let (view, cx, _wired) = talk(cx);
    go_to(cx, "100번");
    cx.update(|_, cx| {
        view.update(cx, |view, _| {
            let earlier = view.earlier.as_mut().expect("earlier");
            let older = earlier.older.clone().expect("more");
            earlier.scroll.show_line(3, px(20.));
            earlier.take(
                &Side::Older(older),
                Err(RecordError {
                    detail: String::from("the record is busy"),
                }),
            );
            assert!(earlier.older.is_some());
            assert!(earlier.wanted().is_none(), "not over and over");

            earlier.scroll.show_line(2, px(20.));
            assert!(matches!(earlier.wanted(), Some(Side::Older(_))));
        })
    });
}
