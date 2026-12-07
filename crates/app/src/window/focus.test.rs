use gpui::Context;
use gpui::Entity;
use gpui::Focusable;
use gpui::IntoElement;
use gpui::KeyUpEvent;
use gpui::Keystroke;
use gpui::ParentElement;
use gpui::Render;
use gpui::TestAppContext;
use gpui::VisualTestContext;
use gpui::div;

use super::*;
use crate::window::input::TextInput;

struct Form {
    fields: Vec<Entity<TextInput>>,
    pressed: bool,
}

impl Render for Form {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let ring = ring(&Theme::of(window), cx);
        div()
            .tabs_through()
            .children(self.fields.iter().cloned())
            .child(
                div()
                    .id("press")
                    .debug_selector(|| String::from("press"))
                    .in_tab_order(ring)
                    .child("press")
                    .on_click(cx.listener(|form, _, _, _| form.pressed = true)),
            )
    }
}

fn form(cx: &mut TestAppContext) -> (Entity<Form>, &mut VisualTestContext) {
    let (view, cx) = cx.add_window_view(|_, cx| Form {
        fields: (0..3)
            .map(|_| cx.new(|cx| TextInput::new("", cx)))
            .collect(),
        pressed: false,
    });
    cx.update(|window, cx| {
        window.activate_window();
        let first = view.read(cx).fields[0].focus_handle(cx);
        window.focus(&first);
    });
    cx.run_until_parked();
    (view, cx)
}

fn on_field(view: &Entity<Form>, cx: &mut VisualTestContext) -> Option<usize> {
    cx.update(|window, cx| {
        view.read(cx)
            .fields
            .iter()
            .position(|field| field.focus_handle(cx).is_focused(window))
    })
}

#[gpui::test]
fn tab_walks_the_fields_in_order_and_shift_tab_walks_back(cx: &mut TestAppContext) {
    let (view, cx) = form(cx);

    cx.simulate_keystrokes("tab");
    assert_eq!(on_field(&view, cx), Some(1));
    cx.simulate_keystrokes("tab");
    assert_eq!(on_field(&view, cx), Some(2));
    cx.simulate_keystrokes("shift-tab");
    assert_eq!(on_field(&view, cx), Some(1));
    cx.simulate_keystrokes("shift-tab");
    assert_eq!(on_field(&view, cx), Some(0));
}

#[gpui::test]
fn tab_types_nothing_into_the_field_it_leaves(cx: &mut TestAppContext) {
    let (view, cx) = form(cx);
    cx.simulate_input("me");

    cx.simulate_keystrokes("tab");

    let first = view.read_with(cx, |view, cx| view.fields[0].read(cx).text().to_owned());
    assert_eq!(first, "me");
}

#[gpui::test]
fn tab_reaches_a_marked_control_and_enter_presses_it(cx: &mut TestAppContext) {
    let (view, cx) = form(cx);
    cx.simulate_keystrokes("tab tab tab");
    assert_eq!(on_field(&view, cx), None, "past the last field");

    cx.simulate_keystrokes("enter");
    cx.simulate_event(KeyUpEvent {
        keystroke: Keystroke::parse("enter").expect("a key"),
    });

    assert!(view.read_with(cx, |view, _| view.pressed));
    cx.simulate_keystrokes("tab");
    assert_eq!(on_field(&view, cx), Some(0), "Tab comes back around");
}

#[gpui::test]
fn a_ring_shows_only_while_the_keys_moved_the_focus(cx: &mut TestAppContext) {
    let (_view, cx) = form(cx);
    let shown = |cx: &mut VisualTestContext| {
        cx.update(|window, cx| ring(&Theme::of(window), cx).0.is_some())
    };
    assert!(!shown(cx));

    cx.simulate_keystrokes("tab");
    assert!(shown(cx));

    let press = cx.debug_bounds("press").expect("drawn");
    cx.simulate_click(press.center(), gpui::Modifiers::none());
    assert!(!shown(cx), "a click puts the ring away");
}
