//! The lines a chat window sends to the browser's screen while it shows the browser: what the
//! owner does there, and how they answer what dotori asked. Each line is a JSON object whose
//! `kind` names one of [`ScreenLine`], so the window and the browser cannot disagree on a name.

use serde_json::Value;

macro_rules! screen_lines {
    ($($(#[$doc:meta])* $kind:ident => $name:literal,)*) => {
        #[doc = "What a line from a chat window to the browser's screen is about."]
        #[derive(Clone, Copy, Debug, PartialEq, Eq)]
        pub enum ScreenLine {
            $($(#[$doc])* $kind,)*
        }

        impl ScreenLine {
            #[doc = "Every kind of line."]
            pub const ALL: &[Self] = &[$(Self::$kind,)*];

            #[doc = "The `kind` the line carries."]
            pub fn name(self) -> &'static str {
                match self {
                    $(Self::$kind => $name,)*
                }
            }
        }
    };
}

screen_lines! {
    #[doc = "The owner takes the browser over."]
    Take => "take",
    #[doc = "The owner hands the browser back."]
    Give => "give",
    #[doc = "The owner's mouse on the page."]
    Mouse => "mouse",
    #[doc = "The owner's scroll wheel on the page."]
    Wheel => "wheel",
    #[doc = "A key the owner pressed or let go."]
    Key => "key",
    #[doc = "Text the owner typed."]
    Text => "text",
    #[doc = "Text the owner's input method is still composing."]
    Compose => "compose",
    #[doc = "The owner picked from a chooser the page opened."]
    Pick => "pick",
    #[doc = "The owner answered a site's own sign-in prompt."]
    Auth => "auth",
    #[doc = "The owner answered a card that fills the page's fields."]
    Fill => "fill",
    #[doc = "The owner answered a card that asked them to take the browser over."]
    Ask => "ask",
    #[doc = "The size the window shows the browser at."]
    Size => "size",
}

impl ScreenLine {
    /// The kind a line names in its `kind`, if it is one.
    pub fn of(line: &Value) -> Option<Self> {
        let kind = line.get("kind")?.as_str()?;
        Self::ALL.iter().copied().find(|each| each.name() == kind)
    }

    /// `fields`, a JSON object, as a line of this kind.
    pub fn line(self, mut fields: Value) -> Value {
        debug_assert!(fields.is_object(), "a screen line is a JSON object");
        if let Some(object) = fields.as_object_mut() {
            object.insert(String::from("kind"), Value::from(self.name()));
        }
        fields
    }
}

#[cfg(test)]
#[path = "screen.test.rs"]
mod tests;
