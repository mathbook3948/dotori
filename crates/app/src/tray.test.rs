use super::*;

#[test]
fn the_tray_takes_the_assistants_picture_at_its_size() {
    assert_eq!(
        app_icon::rgba(ICON_SIZE).len(),
        (ICON_SIZE * ICON_SIZE * 4) as usize
    );
    assert!(tray_picture().is_ok());
}

fn click(button: MouseButton, button_state: MouseButtonState) -> TrayIconEvent {
    TrayIconEvent::Click {
        id: tray_icon::TrayIconId::new("dotori"),
        position: tray_icon::dpi::PhysicalPosition::new(0., 0.),
        rect: tray_icon::Rect::default(),
        button,
        button_state,
    }
}

#[test]
fn only_a_left_click_let_go_opens_the_chat() {
    assert!(opens_chat(&click(MouseButton::Left, MouseButtonState::Up)));
    assert!(!opens_chat(&click(
        MouseButton::Left,
        MouseButtonState::Down
    )));
    assert!(!opens_chat(&click(
        MouseButton::Right,
        MouseButtonState::Up
    )));
    assert!(!opens_chat(&click(
        MouseButton::Middle,
        MouseButtonState::Up
    )));
}

#[test]
fn a_person_sees_the_chat_and_a_start_in_the_tray_sees_nothing() {
    assert_eq!(Start::Person.window(false), Some("window"));
    assert_eq!(Start::InTray.window(false), None);
}

#[test]
fn whoever_starts_dotori_before_first_run_sees_the_onboarding() {
    assert_eq!(Start::Person.window(true), Some("onboarding"));
    assert_eq!(Start::InTray.window(true), Some("onboarding"));
}

#[test]
fn the_mac_app_bundle_starts_every_process_outside_the_dock() {
    let bundle: String = include_str!("../../../.github/assets/Info.plist")
        .split_whitespace()
        .collect();

    assert!(bundle.contains("<key>LSUIElement</key><true/>"));
}
