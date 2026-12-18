use serde::Deserialize;
use serde::Serialize;

/// A window on a PC, as its operating system reports it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Window {
    /// What names the window to the operating system that shows it, to read it with later. Only
    /// that PC's helper makes sense of it.
    pub id: String,
    /// The name of the app the window belongs to, as the operating system reports it.
    pub app: String,
    /// The program that shows the window: its bundle id on macOS, the file it runs from
    /// elsewhere, or empty when the operating system does not tell.
    pub program: String,
    pub pid: u32,
    pub title: String,
    /// Whether the window is the one the owner works in now.
    pub focused: bool,
}

/// What an element of a window is, in the few kinds every operating system has.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Role {
    Button,
    Link,
    TextField,
    CheckBox,
    RadioButton,
    ComboBox,
    MenuItem,
    Tab,
    ListItem,
    TreeItem,
    Cell,
    Slider,
    Heading,
    Text,
    Image,
    Group,
    Other,
}

impl Role {
    /// Whether the owner can act on an element of this kind, such as press or type into it.
    #[must_use]
    pub fn interactive(self) -> bool {
        !matches!(
            self,
            Self::Heading | Self::Text | Self::Image | Self::Group | Self::Other
        )
    }

    /// The role as the model reads it.
    #[must_use]
    pub fn label(self) -> &'static str {
        match self {
            Self::Button => "button",
            Self::Link => "link",
            Self::TextField => "text field",
            Self::CheckBox => "check box",
            Self::RadioButton => "radio button",
            Self::ComboBox => "combo box",
            Self::MenuItem => "menu item",
            Self::Tab => "tab",
            Self::ListItem => "list item",
            Self::TreeItem => "tree item",
            Self::Cell => "cell",
            Self::Slider => "slider",
            Self::Heading => "heading",
            Self::Text => "text",
            Self::Image => "image",
            Self::Group => "group",
            Self::Other => "other",
        }
    }
}

/// The states of an element that the owner can see.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct States {
    pub focused: bool,
    pub disabled: bool,
    pub selected: bool,
    /// Whether it is checked, for an element that can be.
    pub checked: Option<bool>,
    /// Whether it is open, for an element that opens and closes.
    pub expanded: Option<bool>,
    /// Whether it takes a password, whose value is never read.
    pub secret: bool,
}

/// An element of a window and the elements inside it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Node {
    pub role: Role,
    pub name: String,
    pub value: Option<String>,
    pub states: States,
    pub children: Vec<Node>,
}

/// A limit that cut a window's reading short.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Limit {
    /// The window has more elements than a reading takes.
    Nodes,
    /// Elements sit deeper than a reading goes.
    Depth,
    /// Reading the window took all the time it may.
    Time,
}

/// A window read as its tree of elements.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Tree {
    pub window: Window,
    pub root: Node,
    /// The limits that left elements out, each once.
    pub cut: Vec<Limit>,
}

/// An element a reading numbered, as the reading saw it: enough to find it again and to tell
/// whether what sits there now is still the same element.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Target {
    /// The index of each child on the way down from the window.
    pub path: Vec<u32>,
    /// Each element on the way down, from the window to the one holding this element, one for
    /// each index of the path.
    pub steps: Vec<Step>,
    pub role: Role,
    /// The element's own name as the reading kept it, which may be empty.
    pub name: String,
    /// What the summary calls it: its name, or the text inside it when it has none.
    pub label: String,
    /// The text around the element that tells it from others like it, as the row it sits in.
    pub near: Option<Near>,
}

/// An element on the way down to a numbered one, as the reading saw it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Step {
    pub role: Role,
    /// Its own name as the reading kept it, which may be empty.
    pub name: String,
}

/// The nearest element holding a numbered one that shows more text than the numbered one, and
/// that text.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Near {
    /// How many of the steps lead to it: the holder at `steps[depth]`.
    pub depth: u32,
    pub text: String,
}

/// What to do to an element of another app's window.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Action {
    /// Press it as the owner would click it: a button, link, check box, tab or menu item.
    Press,
    /// Double-click it, as to open a chat, file or row in a list that a press only selects:
    /// through the app's own open action where it has one, and otherwise with the mouse.
    DoubleClick,
    /// Put this text in it in place of what it holds.
    SetText(String),
    /// Move the keyboard to it.
    Focus,
    /// Move the keyboard to it and press this key once, with no other key held.
    PressKey(Key),
}

/// A key pressed on its own. Keys held together, such as Ctrl with another, are left out, since
/// they reach commands an element does not show.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Key {
    Enter,
    Tab,
    Escape,
    Backspace,
    Delete,
    Space,
    Up,
    Down,
    Left,
    Right,
    Home,
    End,
    PageUp,
    PageDown,
}
