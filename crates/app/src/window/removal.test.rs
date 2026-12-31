use gpui::Render;
use gpui::TestAppContext;
use gpui::VisualTestContext;
use gpui::div;
use gpui::px;
use gpui::size;

use super::*;

struct Host {
    ask: Option<Modal>,
    ready: bool,
    kept: Vec<&'static str>,
    answers: usize,
}

impl Asks for Host {
    fn question(&mut self) -> &mut Option<Modal> {
        &mut self.ask
    }

    fn ready(&mut self, _: &mut Context<Self>) -> bool {
        self.ready
    }

    fn answered(&mut self, _: &mut Window, _: &mut Context<Self>) {
        self.answers += 1;
    }
}

impl Render for Host {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = Theme::of(window);
        let button = div()
            .id("remove")
            .debug_selector(|| String::from("remove"))
            .size(px(20.));
        let remove = asks(
            button,
            &theme,
            &words().removals.connector,
            "Notion",
            cx,
            |view: &mut Self, _| view.kept.clear(),
        );
        div()
            .size_full()
            .child(remove.into_button())
            .children(self.ask.as_ref().map(|ask| ask.render(window, &theme)))
    }
}

fn host(cx: &mut TestAppContext, ready: bool) -> (gpui::Entity<Host>, &mut VisualTestContext) {
    let (view, cx) = cx.add_window_view(|_, _| Host {
        ask: None,
        ready,
        kept: vec!["Notion"],
        answers: 0,
    });
    cx.simulate_resize(size(px(880.), px(640.)));
    cx.run_until_parked();
    (view, cx)
}

fn click(cx: &mut VisualTestContext, name: &'static str) {
    let at = cx.debug_bounds(name).expect(name).center();
    cx.simulate_click(at, gpui::Modifiers::none());
    cx.run_until_parked();
}

#[gpui::test]
fn a_press_asks_and_only_a_yes_removes(cx: &mut TestAppContext) {
    let (view, cx) = host(cx, true);

    click(cx, "remove");
    view.read_with(cx, |view, _| {
        assert!(view.ask.is_some(), "the press asks");
        assert_eq!(view.kept, ["Notion"], "and removes nothing");
    });

    click(cx, "modal-decline");
    view.read_with(cx, |view, _| {
        assert!(view.ask.is_none());
        assert_eq!(view.kept, ["Notion"], "a no keeps it");
        assert_eq!(view.answers, 1);
    });

    click(cx, "remove");
    click(cx, "modal-allow");
    view.read_with(cx, |view, _| {
        assert!(view.ask.is_none());
        assert!(view.kept.is_empty(), "a yes removes it");
        assert_eq!(view.answers, 2);
    });
}

#[gpui::test]
fn a_view_that_cannot_ask_removes_nothing(cx: &mut TestAppContext) {
    let (view, cx) = host(cx, false);

    click(cx, "remove");

    view.read_with(cx, |view, _| {
        assert!(view.ask.is_none());
        assert_eq!(view.kept, ["Notion"]);
    });
}

#[gpui::test]
fn the_keyboard_goes_back_to_the_button_after_a_no(cx: &mut TestAppContext) {
    let (view, cx) = host(cx, true);
    cx.update(|window, cx| window.focus_next(cx));
    let button = cx.update(|window, cx| window.focused(cx));
    assert!(button.is_some(), "the button takes the keyboard");

    cx.simulate_keystrokes("enter");
    cx.simulate_event(gpui::KeyUpEvent {
        keystroke: gpui::Keystroke::parse("enter").expect("a key"),
    });
    cx.run_until_parked();
    assert!(view.read_with(cx, |view, _| view.ask.is_some()));
    assert_ne!(cx.update(|window, cx| window.focused(cx)), button);

    cx.simulate_keystrokes("escape");
    cx.run_until_parked();
    assert!(view.read_with(cx, |view, _| view.ask.is_none()));
    assert_eq!(cx.update(|window, cx| window.focused(cx)), button);
}
