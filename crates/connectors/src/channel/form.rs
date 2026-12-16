//! A card that asks the owner to type something dotori keeps, such as a secret. What the owner
//! types goes from the window to the daemon that keeps it, never to the model.

use serde::Deserialize;
use serde::Serialize;

/// The key of a token's value.
pub const VALUE: &str = "value";
/// The key of a login's id.
pub const ID: &str = "id";
/// The key of a login's password.
pub const PASSWORD: &str = "password";
/// The key of what a connector signed in with in the browser, which the window that signed in
/// sends in place of a typed value.
pub const SIGNED_IN: &str = "signed_in";

/// What a form card asks the owner for.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "form", rename_all = "snake_case")]
pub enum Form {
    /// A secret kept under `name` and sent only to `hosts`: a token, or an id and password when
    /// `login` is set. `replaces` holds the hosts the value the vault already keeps under that
    /// name goes to, when it keeps one, so the owner sees where the old one went.
    Secret {
        name: String,
        hosts: Vec<String>,
        login: bool,
        replaces: Option<Vec<String>>,
    },
    /// Whether the routine named `routine` may open `secrets` from the vault and call `tools` in
    /// its check. The owner allows or declines it, and types nothing.
    Grant {
        routine: String,
        secrets: Vec<Lent>,
        #[serde(default)]
        tools: Vec<String>,
    },
    /// A connector named `name` whose server is at `address`. With `token` the owner types its
    /// token; otherwise the window that took the card signs in to it in the browser, when the
    /// server asks for that.
    Connector {
        name: String,
        address: String,
        token: bool,
    },
}

/// A secret a routine asks to use, with the hosts it goes to.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Lent {
    pub name: String,
    pub hosts: Vec<String>,
}

/// What a field of a form card takes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Entry {
    Text,
    Hidden,
}

impl Form {
    /// The fields the owner fills, by key, in the order the card shows them.
    pub fn fields(&self) -> &'static [(&'static str, Entry)] {
        match self {
            Self::Secret { login: false, .. } => &[(VALUE, Entry::Hidden)],
            Self::Secret { login: true, .. } => &[(ID, Entry::Text), (PASSWORD, Entry::Hidden)],
            Self::Connector { token: true, .. } => &[(VALUE, Entry::Hidden)],
            Self::Grant { .. } | Self::Connector { token: false, .. } => &[],
        }
    }
}

/// How a form card ended.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "closed", rename_all = "snake_case")]
pub enum Closed {
    /// dotori kept what the owner typed, or what the owner allowed.
    Kept,
    /// The owner put the card off, or declined it.
    Later,
    /// The card waited too long, or dotori stopped before the owner answered.
    Lapsed,
    /// dotori could not keep it, for this reason.
    Failed { why: String },
}

/// What came of the form card `id`. It heads what the model is told, as JSON on the first line,
/// so every window that shows the conversation draws it the same way, after a restart too.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Came {
    pub id: u64,
    pub form: Form,
    pub closed: Closed,
}

impl Came {
    /// `said` for the model, headed by what the windows draw.
    pub fn told(&self, said: &str) -> String {
        format!(
            "{}\n{said}",
            serde_json::to_string(self).unwrap_or_default()
        )
    }

    /// What a text from a form card says came of it, and the rest of the text.
    pub fn read(text: &str) -> Option<(Self, &str)> {
        let (head, rest) = text.split_once('\n').unwrap_or((text, ""));
        Some((serde_json::from_str(head).ok()?, rest))
    }
}

#[cfg(test)]
#[path = "form.test.rs"]
mod tests;
