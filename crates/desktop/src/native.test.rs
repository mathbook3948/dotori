use super::*;

fn info(kind: Kind) -> ElementInfo {
    ElementInfo {
        kind,
        name: String::from("OK"),
        value: None,
        focused: false,
        enabled: true,
        selected: false,
        checked: None,
        expanded: None,
        secret: false,
    }
}

fn ax(role: &str, subrole: Option<&str>) -> Role {
    node(info(Kind::Ax {
        role: role.to_owned(),
        subrole: subrole.map(str::to_owned),
    }))
    .role
}

#[test]
fn ui_automation_control_types_become_roles() {
    let uia = |control_type| node(info(Kind::Uia(control_type))).role;
    assert_eq!(uia(50000), Role::Button, "Button");
    assert_eq!(uia(50004), Role::TextField, "Edit");
    assert_eq!(uia(50002), Role::CheckBox, "CheckBox");
    assert_eq!(uia(50005), Role::Link, "Hyperlink");
    assert_eq!(uia(50019), Role::Tab, "TabItem");
    assert_eq!(uia(50020), Role::Text, "Text");
    assert_eq!(uia(50033), Role::Group, "Pane");
    assert_eq!(uia(50032), Role::Group, "Window");
    assert_eq!(uia(50014), Role::Other, "ScrollBar");
    assert_eq!(uia(1), Role::Group, "an id no table knows");
}

#[test]
fn accessibility_roles_become_roles_with_their_subroles() {
    assert_eq!(ax("AXButton", None), Role::Button);
    assert_eq!(ax("AXTextArea", None), Role::TextField);
    assert_eq!(
        ax("AXTextField", Some("AXSecureTextField")),
        Role::TextField
    );
    assert_eq!(ax("AXRadioButton", Some("AXTabButton")), Role::Tab);
    assert_eq!(ax("AXRadioButton", None), Role::RadioButton);
    assert_eq!(ax("AXRow", Some("AXOutlineRow")), Role::TreeItem);
    assert_eq!(ax("AXRow", Some("AXTableRow")), Role::ListItem);
    assert_eq!(ax("AXStaticText", None), Role::Text);
    assert_eq!(ax("AXWebArea", None), Role::Group);
    assert_eq!(ax("AXScrollBar", None), Role::Other);
}

#[test]
fn an_element_keeps_what_the_system_says_of_its_states() {
    let mut disabled = info(Kind::Uia(50000));
    disabled.enabled = false;
    disabled.focused = true;
    disabled.checked = Some(true);
    let read = node(disabled);
    assert!(read.states.disabled);
    assert!(read.states.focused);
    assert_eq!(read.states.checked, Some(true));
}
