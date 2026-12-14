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
