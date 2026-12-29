use std::cell::Cell;

use gpui::Bounds;
use gpui::Focusable;
use gpui::Pixels;
use gpui::Render;
use gpui::TestAppContext;
use gpui::VisualTestContext;
use gpui::px;
use gpui::size;

use super::*;

struct Host {
    modal: Modal,
    turned: std::rc::Rc<Cell<bool>>,
}

impl Render for Host {
    fn render(&mut self, window: &mut Window, _cx: &mut Context<Self>) -> impl IntoElement {
        let theme = Theme::of(window);
        div()
            .size_full()
            .text_color(theme.text)
            .text_sm()
            .line_height(px(21.))
            .child(self.modal.render(window, &theme))
    }
}

impl Focusable for Host {
    fn focus_handle(&self, _cx: &App) -> gpui::FocusHandle {
        self.modal.focus_handle()
    }
}

fn host(text: String, cx: &mut gpui::App) -> Host {
    let turned = Rc::new(Cell::new(false));
    let spy = Rc::clone(&turned);
    let modal = Modal::new(
        SharedString::from("지울까요?"),
        (
            SharedString::from("지우기"),
            Rc::new(|_: &ClickEvent, _, _| {}),
        ),
        cx,
    )
    .line(SharedString::from(text))
    .decline((
        SharedString::from("취소"),
        Rc::new(move |_, _, _| spy.set(true)),
    ));
    Host { modal, turned }
}

fn holds(outer: Bounds<Pixels>, inner: Bounds<Pixels>) -> bool {
    outer.left() <= inner.left()
        && outer.top() <= inner.top()
        && outer.right() >= inner.right()
        && outer.bottom() >= inner.bottom()
}

fn settled(cx: &mut VisualTestContext) {
    for _ in 0..6 {
        cx.update(|window, _| window.refresh());
        cx.executor()
            .advance_clock(MESSAGE_ENTER.duration / 2 + std::time::Duration::from_millis(16));
        cx.run_until_parked();
    }
}

#[gpui::test]
fn the_card_holds_everything_it_shows(cx: &mut TestAppContext) {
    let (_view, cx) = cx.add_window_view(|_, cx| {
        host(
            String::from(
                "유노의 사내포털은 https://works.sailingstone.io (Sailingworks)이고 Microsoft \
                 로그인(yhjung@sailingstone.io)을 쓰고, 회의실 예약은 /meeting-room에서 확인한다.",
            ),
            cx,
        )
    });
    cx.simulate_resize(size(px(880.), px(640.)));
    cx.run_until_parked();
    settled(cx);
    let card = cx.debug_bounds("modal-card").expect("card");
    let allow = cx.debug_bounds("modal-allow").expect("allow");
    let decline = cx.debug_bounds("modal-decline").expect("decline");
    let scrim = cx.debug_bounds("modal-scrim").expect("scrim");
    assert!(holds(card, allow), "card {card:?} allow {allow:?}");
    assert!(holds(card, decline), "card {card:?} decline {decline:?}");
    assert!(holds(scrim, card), "scrim {scrim:?} card {card:?}");
    assert_eq!(card.size.width, px(FORM), "card {card:?}");
}

#[gpui::test]
fn a_title_alone_holds_its_button(cx: &mut TestAppContext) {
    let (_view, cx) = cx.add_window_view(|_, cx| host(String::from("한 줄"), cx));
    cx.simulate_resize(size(px(880.), px(640.)));
    cx.run_until_parked();
    settled(cx);
    let card = cx.debug_bounds("modal-card").expect("card");
    let allow = cx.debug_bounds("modal-allow").expect("allow");
    assert!(holds(card, allow), "card {card:?} allow {allow:?}");
}

#[gpui::test]
fn escape_turns_the_modal_down(cx: &mut TestAppContext) {
    let (view, cx) = cx.add_window_view(|_, cx| host(String::from("한 줄"), cx));
    cx.simulate_resize(size(px(880.), px(640.)));
    cx.run_until_parked();
    cx.update(|window, cx| {
        window.activate_window();
        let focus = view.read(cx).modal.focus_handle();
        window.focus(&focus, cx);
    });
    cx.run_until_parked();

    cx.simulate_keystrokes("escape");

    assert!(view.read_with(cx, |view, _| view.turned.get()));
}

#[gpui::test]
fn tab_stays_on_the_modal_buttons(cx: &mut TestAppContext) {
    let (view, cx) = cx.add_window_view(|_, cx| host(String::from("한 줄"), cx));
    cx.simulate_resize(size(px(880.), px(640.)));
    cx.run_until_parked();
    cx.update(|window, cx| {
        window.activate_window();
        let focus = view.read(cx).modal.focus_handle();
        window.focus(&focus, cx);
    });
    cx.run_until_parked();

    let mut reached = Vec::new();
    for _ in 0..3 {
        cx.simulate_keystrokes("tab");
        cx.run_until_parked();
        let inside = cx.update(|window, cx| {
            view.read(cx)
                .modal
                .focus_handle()
                .contains_focused(window, cx)
        });
        assert!(inside, "the focus stays on the modal");
        reached.push(cx.update(|window, cx| window.focused(cx)));
    }
    assert_ne!(reached[0], reached[1], "Tab moves between the two buttons");
    assert_eq!(reached[0], reached[2], "and comes back around");

    cx.simulate_keystrokes("enter");
    cx.simulate_event(gpui::KeyUpEvent {
        keystroke: gpui::Keystroke::parse("enter").expect("a key"),
    });
    cx.run_until_parked();
    assert!(
        view.read_with(cx, |view, _| view.turned.get()),
        "Enter presses the focused button, here the decline"
    );
}
