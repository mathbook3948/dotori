//! The lines a chat window sends to the browser's screen while it shows the browser: what the
//! owner does there, and how they answer what dotori asked. Each line is a JSON object whose
//! `kind` names one of [`ScreenLine`], so the window and the browser cannot disagree on a name.

use serde_json::Value;

/// What a line from a chat window to the browser's screen is about.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ScreenLine {
    /// The owner takes the browser over.
    Take,
    /// The owner hands the browser back.
    Give,
    Mouse,
    Wheel,
    Key,
    Text,
    Compose,
    /// The owner picked from a chooser the page opened.
    Pick,
    /// The owner answered a site's own sign-in prompt.
    Auth,
    /// The owner answered a card that fills the page's fields.
    Fill,
    /// The owner answered a card that asked them to take the browser over.
    Ask,
    /// The size the window shows the browser at.
    Size,
}

impl ScreenLine {
    /// Every kind of line.
    pub const ALL: [Self; 12] = [
        Self::Take,
        Self::Give,
        Self::Mouse,
        Self::Wheel,
        Self::Key,
        Self::Text,
        Self::Compose,
        Self::Pick,
        Self::Auth,
        Self::Fill,
        Self::Ask,
        Self::Size,
    ];

    /// The `kind` the line carries.
    pub fn name(self) -> &'static str {
        match self {
            Self::Take => "take",
            Self::Give => "give",
            Self::Mouse => "mouse",
            Self::Wheel => "wheel",
            Self::Key => "key",
            Self::Text => "text",
            Self::Compose => "compose",
            Self::Pick => "pick",
            Self::Auth => "auth",
            Self::Fill => "fill",
            Self::Ask => "ask",
            Self::Size => "size",
        }
    }

    /// The kind a line names in its `kind`, if it is one.
    pub fn of(line: &Value) -> Option<Self> {
        let kind = line.get("kind")?.as_str()?;
        Self::ALL.into_iter().find(|each| each.name() == kind)
    }

    /// `fields`, a JSON object, as a line of this kind.
    pub fn line(self, mut fields: Value) -> Value {
        if let Some(object) = fields.as_object_mut() {
            object.insert(String::from("kind"), Value::from(self.name()));
        }
        fields
    }
}

#[cfg(test)]
#[path = "screen.test.rs"]
mod tests;
