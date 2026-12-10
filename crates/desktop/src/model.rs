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
