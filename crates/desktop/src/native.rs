#![cfg_attr(
    not(any(target_os = "windows", target_os = "macos")),
    allow(dead_code, reason = "Linux reads its windows through AT-SPI instead")
)]

use dotori_native::desktop::Act;
use dotori_native::desktop::Element;
use dotori_native::desktop::ElementInfo;
use dotori_native::desktop::Ends;
use dotori_native::desktop::Key as NativeKey;
use dotori_native::desktop::Kind;
use dotori_native::desktop::Pixels;
use dotori_native::desktop::Reader;
use dotori_native::desktop::Unread;

use crate::Desktop;
use crate::act;
use crate::blocked::Program;
use crate::model::Action;
use crate::model::Frame;
use crate::model::Key;
use crate::model::Limit;
use crate::model::Node;
use crate::model::Role;
use crate::model::States;
use crate::model::Target;
use crate::model::Window;
use crate::protocol::Failure;
use crate::walk;
use crate::walk::Budget;
use crate::walk::Hands;
use crate::walk::Source;
use crate::walk::Wall;

const UIA_BUTTON: i32 = 50000;
const UIA_CHECK_BOX: i32 = 50002;
const UIA_COMBO_BOX: i32 = 50003;
const UIA_EDIT: i32 = 50004;
const UIA_HYPERLINK: i32 = 50005;
const UIA_IMAGE: i32 = 50006;
const UIA_LIST_ITEM: i32 = 50007;
const UIA_MENU_ITEM: i32 = 50011;
const UIA_PROGRESS_BAR: i32 = 50012;
const UIA_RADIO_BUTTON: i32 = 50013;
const UIA_SCROLL_BAR: i32 = 50014;
const UIA_SLIDER: i32 = 50015;
const UIA_SPINNER: i32 = 50016;
const UIA_TAB_ITEM: i32 = 50019;
const UIA_TEXT: i32 = 50020;
const UIA_TOOL_TIP: i32 = 50022;
const UIA_TREE_ITEM: i32 = 50024;
const UIA_THUMB: i32 = 50027;
const UIA_DATA_ITEM: i32 = 50029;
const UIA_SPLIT_BUTTON: i32 = 50031;
const UIA_HEADER_ITEM: i32 = 50035;
const UIA_SEPARATOR: i32 = 50038;
const UIA_ROLES: &[(i32, Role)] = &[
    (UIA_BUTTON, Role::Button),
    (UIA_SPLIT_BUTTON, Role::Button),
    (UIA_HEADER_ITEM, Role::Button),
    (UIA_CHECK_BOX, Role::CheckBox),
    (UIA_COMBO_BOX, Role::ComboBox),
    (UIA_EDIT, Role::TextField),
    (UIA_HYPERLINK, Role::Link),
    (UIA_IMAGE, Role::Image),
    (UIA_LIST_ITEM, Role::ListItem),
    (UIA_DATA_ITEM, Role::ListItem),
    (UIA_MENU_ITEM, Role::MenuItem),
    (UIA_RADIO_BUTTON, Role::RadioButton),
    (UIA_SLIDER, Role::Slider),
    (UIA_SPINNER, Role::Slider),
    (UIA_TAB_ITEM, Role::Tab),
    (UIA_TEXT, Role::Text),
    (UIA_TOOL_TIP, Role::Text),
    (UIA_TREE_ITEM, Role::TreeItem),
    (UIA_PROGRESS_BAR, Role::Other),
    (UIA_SCROLL_BAR, Role::Other),
    (UIA_THUMB, Role::Other),
    (UIA_SEPARATOR, Role::Other),
];

/// The windows on Windows and macOS, read through the calls `dotori-native` makes.
#[derive(Default)]
pub(crate) struct Native;

impl Desktop for Native {
    fn windows(&mut self) -> Result<Vec<(Window, Program)>, Failure> {
        let found = dotori_native::desktop::windows().map_err(failure)?;
        Ok(found
            .into_iter()
            .map(|found| {
                let program = Program {
                    executable: found.executable,
                    bundle: found.bundle,
                };
                (
                    Window {
                        id: found.id,
                        app: found.app,
                        program: program.name(),
                        pid: found.pid,
                        title: found.title,
                        focused: found.focused,
                    },
                    program,
                )
            })
            .collect())
    }

    fn read(&mut self, id: &str, budget: Budget) -> Result<(Node, Vec<Limit>), Failure> {
        let mut clock = Wall::start();
        let reader = Reader::open(id).map_err(failure)?;
        let root = reader.root().ok_or(Failure::Gone)?;
        let mut source = Opened(&reader);
        walk::read(&mut source, &root, budget, &mut clock)
    }

    fn capture(&mut self, window: &Window) -> Result<Pixels, Failure> {
        dotori_native::desktop::capture(&window.id).map_err(failure)
    }

    fn owner_using(&mut self) -> bool {
        dotori_native::desktop::owner_using()
    }

    fn runs_above(&mut self, window: &Window) -> bool {
        dotori_native::desktop::runs_above(window.pid)
    }

    fn act(&mut self, id: &str, target: &Target, action: &Action) -> Result<(), Failure> {
        let reader = Reader::open(id).map_err(failure)?;
        let root = reader.root().ok_or(Failure::Gone)?;
        act::act(&mut Opened(&reader), &root, target, action)?;
        std::thread::sleep(act::AFTER);
        Ok(())
    }

    fn frame(&mut self, window: &Window) -> Result<Frame, Failure> {
        dotori_native::desktop::frame(&window.id)
            .map(Frame::from)
            .map_err(failure)
    }

    fn click(&mut self, window: &Window, at: (i32, i32), times: usize) -> Result<(), Failure> {
        dotori_native::desktop::click_at(&window.id, at.0, at.1, times).map_err(failure)?;
        std::thread::sleep(act::AFTER);
        Ok(())
    }
}

struct Opened<'r>(&'r Reader);

impl<'r> Source for Opened<'r> {
    type Element = Element<'r>;
    type Error = Failure;

    fn node(&mut self, element: &Element<'r>, keep: Ends) -> Result<Node, Failure> {
        self.0.info(element, keep).map(node).map_err(failure)
    }

    fn children(
        &mut self,
        element: &Element<'r>,
        most: usize,
    ) -> Result<Vec<Element<'r>>, Failure> {
        self.0.children(element, most).map_err(failure)
    }
}

impl<'r> Hands for Opened<'r> {
    fn act(&mut self, element: &Element<'r>, action: &Action) -> Result<(), Failure> {
        let act = match action {
            Action::Press => Act::Press,
            Action::DoubleClick => Act::DoubleClick,
            Action::SetText(text) => Act::SetText(text),
            Action::Focus => Act::Focus,
            Action::PressKey(key) => Act::PressKey(native_key(*key)),
        };
        self.0.act(element, act).map_err(failure)
    }
}

fn native_key(key: Key) -> NativeKey {
    match key {
        Key::Enter => NativeKey::Enter,
        Key::Tab => NativeKey::Tab,
        Key::Escape => NativeKey::Escape,
        Key::Backspace => NativeKey::Backspace,
        Key::Delete => NativeKey::Delete,
        Key::Space => NativeKey::Space,
        Key::Up => NativeKey::Up,
        Key::Down => NativeKey::Down,
        Key::Left => NativeKey::Left,
        Key::Right => NativeKey::Right,
        Key::Home => NativeKey::Home,
        Key::End => NativeKey::End,
        Key::PageUp => NativeKey::PageUp,
        Key::PageDown => NativeKey::PageDown,
    }
}

fn failure(unread: Unread) -> Failure {
    match unread {
        Unread::NotAllowed => Failure::NotAllowed,
        Unread::Gone => Failure::Gone,
        Unread::ScreenNotAllowed => Failure::ScreenNotAllowed,
        Unread::Unsupported => Failure::Unsupported,
        Unread::NoCapture => Failure::NoCapture,
        Unread::NoAction(why) => Failure::NoAction(why),
        Unread::Unanswered => Failure::Unanswered,
        Unread::Busy => Failure::Busy,
        Unread::Failed(why) => Failure::Other(why),
    }
}

pub(crate) fn node(info: ElementInfo) -> Node {
    let role = match &info.kind {
        Kind::Uia(control_type) => uia_role(*control_type),
        Kind::Ax { role, subrole } => ax_role(role, subrole.as_deref()),
    };
    Node {
        role,
        name: info.name,
        value: info.value.map(walk::shown),
        states: States {
            focused: info.focused,
            disabled: !info.enabled,
            selected: info.selected,
            checked: info.checked,
            expanded: info.expanded,
            secret: info.secret,
        },
        children: Vec::new(),
    }
}

fn uia_role(control_type: i32) -> Role {
    UIA_ROLES
        .iter()
        .find(|(id, _)| *id == control_type)
        .map_or(Role::Group, |(_, role)| *role)
}

fn ax_role(role: &str, subrole: Option<&str>) -> Role {
    match (role, subrole) {
        ("AXRadioButton", Some("AXTabButton")) => Role::Tab,
        ("AXCheckBox", _) => Role::CheckBox,
        ("AXRadioButton", _) => Role::RadioButton,
        ("AXRow", Some("AXOutlineRow")) => Role::TreeItem,
        ("AXRow", _) => Role::ListItem,
        (
            "AXButton" | "AXMenuButton" | "AXDisclosureTriangle" | "AXColorWell" | "AXDockItem",
            _,
        ) => Role::Button,
        ("AXPopUpButton" | "AXComboBox", _) => Role::ComboBox,
        ("AXTextField" | "AXTextArea" | "AXDateField" | "AXSearchField", _) => Role::TextField,
        ("AXLink", _) => Role::Link,
        ("AXMenuItem" | "AXMenuBarItem", _) => Role::MenuItem,
        ("AXCell", _) => Role::Cell,
        ("AXSlider" | "AXIncrementor" | "AXStepper", _) => Role::Slider,
        ("AXHeading", _) => Role::Heading,
        ("AXStaticText", _) => Role::Text,
        ("AXImage", _) => Role::Image,
        (
            "AXScrollBar"
            | "AXSplitter"
            | "AXValueIndicator"
            | "AXProgressIndicator"
            | "AXBusyIndicator"
            | "AXRuler",
            _,
        ) => Role::Other,
        _ => Role::Group,
    }
}

#[cfg(test)]
#[path = "native.test.rs"]
mod tests;
