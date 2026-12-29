use gpui::Modifiers;

use super::owner_input::bits;
use super::owner_input::dom_key;
use super::*;

#[test]
fn gpui_keys_become_dom_keys() {
    assert_eq!(
        dom_key("enter"),
        Some((String::from("Enter"), 13, Some(String::from("\r"))))
    );
    assert_eq!(dom_key("left"), Some((String::from("ArrowLeft"), 37, None)));
    assert_eq!(
        dom_key("a"),
        Some((String::from("a"), 65, Some(String::from("a"))))
    );
    assert_eq!(dom_key("f13"), None);
}

#[test]
fn a_wide_page_is_fitted_and_centered_in_a_tall_area() {
    let area = Bounds::new(point(px(10.), px(20.)), gpui::size(px(400.), px(400.)));

    let shown = fitted(area, (1280.0, 800.0));

    assert_eq!(shown.size.width, px(400.));
    assert_eq!(shown.size.height, px(250.));
    assert_eq!(shown.origin, point(px(10.), px(95.)));
}

#[test]
fn modifiers_use_devtools_bits() {
    let held = Modifiers {
        control: true,
        shift: true,
        ..Modifiers::default()
    };
    assert_eq!(bits(held), 2 | 8);
}

#[test]
fn the_browser_is_asked_for_each_new_size_of_the_page_once() {
    let fit = Cell::new(None);
    let size = gpui::size(px(1039.6), px(682.));

    assert_eq!(
        refit(&fit, size, 2.),
        Some(json!({ "kind": "size", "width": 1040, "height": 682, "scale": 2.0 }))
    );
    assert_eq!(refit(&fit, size, 2.), None);
    assert_eq!(
        refit(&fit, size, 1.),
        Some(json!({ "kind": "size", "width": 1040, "height": 682, "scale": 1.0 }))
    );
    assert_eq!(refit(&fit, gpui::size(px(0.), px(682.)), 1.), None);
}

#[gpui::test]
fn enter_reaches_the_page_the_owner_holds_and_a_letter_is_left_to_typing(
    cx: &mut gpui::TestAppContext,
) {
    crate::words::speak(crate::language::Language::Korean);
    cx.update(|cx| {
        cx.bind_keys(crate::window::input::bindings(cx));
        crate::window::focus::install(cx);
    });
    let (seen_tx, seen) = mpsc::unbounded_channel();
    let (send, mut sent) = mpsc::unbounded_channel();
    let (view, cx) = cx.add_window_view(|_, cx| ScreenView::new(ScreenLink { seen, send }, cx));
    seen_tx
        .send(Seen::State(json!({ "mode": "owner" })))
        .expect("sent");
    cx.run_until_parked();
    cx.update(|window, cx| window.focus(&view.read(cx).focus.clone(), cx));
    cx.run_until_parked();
    while sent.try_recv().is_ok() {}

    cx.simulate_keystrokes("a enter shift-enter");

    let mut keys = Vec::new();
    while let Ok(line) = sent.try_recv() {
        keys.push((
            line["event"].as_str().unwrap_or_default().to_owned(),
            line["key"].as_str().unwrap_or_default().to_owned(),
            line["text"].as_str().unwrap_or_default().to_owned(),
            line["modifiers"].as_i64().unwrap_or_default(),
        ));
    }
    let key = |event: &str, text: &str, modifiers| {
        (
            event.to_owned(),
            String::from("Enter"),
            text.to_owned(),
            modifiers,
        )
    };
    assert_eq!(
        keys,
        [
            (String::new(), String::new(), String::from("a"), 0),
            key("down", "\r", 0),
            key("up", "", 0),
            key("down", "\r", 8),
            key("up", "", 8),
        ]
    );
}
