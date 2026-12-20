//! What may leave for the web without the owner's OK. While the model carries private local
//! content, such as a file it read or the screen, an address it composed itself could carry that
//! content out, so a call that sends one waits for the owner. An address the model saw whole from
//! someone else, or a site's bare front page it saw named, carries nothing of its own.

use std::collections::HashMap;
use std::collections::HashSet;
use std::sync::Mutex;

use dotori_connectors::tool::basic::READ_FILE;
use dotori_connectors::tool::document::READ_DOCUMENT;
use dotori_core::conversation::Action;
use dotori_core::conversation::Entry;
use dotori_core::sub_session::SubSessionOutcome;
use dotori_core::tool::ToolCall;
use dotori_mcp::browser::READ;
use dotori_mcp::browser::RUN;
use dotori_mcp::fetch::Url;
use serde_json::Value;

use crate::desktop::READ_DESKTOP;
use crate::desktop::SCREENSHOT_DESKTOP;

pub(crate) const FETCH_URL: &str = "fetch_url";
/// The tools that read what is on this PC, such as a file or the screen.
pub(crate) const PRIVATE: [&str; 4] = [READ_FILE, READ_DOCUMENT, READ_DESKTOP, SCREENSHOT_DESKTOP];

#[derive(Debug, Default)]
struct Carrying {
    private: bool,
    seen: HashSet<String>,
    hosts: HashSet<String>,
}

/// What the main session's model carries now, as it last read the conversation.
#[derive(Debug, Default)]
pub(crate) struct Egress(Mutex<Carrying>);

impl Egress {
    /// Takes what the model carries from `conversation`, as it is about to read it.
    pub(crate) fn heard(&self, conversation: &[Entry]) {
        let carrying = carrying(conversation);
        *self
            .0
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner()) = carrying;
    }

    /// Whether `call` sends something to the web that the owner must allow first.
    pub(crate) fn waits(&self, call: &ToolCall) -> bool {
        let carrying = self
            .0
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        if !carrying.private {
            return false;
        }
        match call.name.as_str() {
            RUN => true,
            FETCH_URL | READ => serde_json::from_str::<Value>(&call.input)
                .ok()
                .and_then(|input| input.get("url").and_then(Value::as_str).map(str::to_owned))
                .is_some_and(|url| !carrying.free(&url)),
            _ => false,
        }
    }
}

impl Carrying {
    fn free(&self, url: &str) -> bool {
        let url = url.trim();
        self.seen.contains(url) || bare(url, &self.hosts)
    }

    fn saw(&mut self, text: &str, asked: &str) {
        for url in addresses(text) {
            if asked.contains(url) {
                continue;
            }
            if let Ok(parsed) = Url::parse(url)
                && let Some(host) = parsed.host_str()
            {
                self.hosts.insert(host.to_ascii_lowercase());
            }
            self.seen.insert(url.to_owned());
        }
    }
}

fn bare(address: &str, hosts: &HashSet<String>) -> bool {
    let Ok(url) = Url::parse(address) else {
        return false;
    };
    matches!(url.scheme(), "http" | "https")
        && url.username().is_empty()
        && url.password().is_none()
        && url.port().is_none()
        && url.query().is_none()
        && url.fragment().is_none()
        && matches!(url.path(), "" | "/")
        && url
            .host_str()
            .is_some_and(|host| hosts.contains(&host.to_ascii_lowercase()))
}

fn addresses(text: &str) -> impl Iterator<Item = &str> {
    let mut rest = text;
    std::iter::from_fn(move || {
        let start = ["http://", "https://"]
            .into_iter()
            .filter_map(|scheme| rest.find(scheme))
            .min()?;
        let from = &rest[start..];
        let end = from
            .find(|c: char| c.is_whitespace() || "<>\"'`()[]{}|\\^".contains(c))
            .unwrap_or(from.len());
        rest = &from[end..];
        Some(from[..end].trim_end_matches(['.', ',', ';', ':', '!', '?', '*', '_', '~']))
    })
}

fn carrying(conversation: &[Entry]) -> Carrying {
    let mut calls: HashMap<&str, &ToolCall> = HashMap::new();
    let mut carrying = Carrying::default();
    for entry in conversation {
        match entry {
            Entry::Acted { actions, .. } => {
                for action in actions {
                    if let Action::UseTool(call) = action {
                        calls.insert(call.id.as_str(), call);
                    }
                }
            }
            Entry::Heard { message, .. } => carrying.saw(message.content.as_str(), ""),
            Entry::ToolReturned {
                call,
                result: Ok(output),
            } => {
                let asked = calls.get(call.as_str());
                if asked.is_some_and(|asked| PRIVATE.contains(&asked.name.as_str())) {
                    carrying.private = true;
                }
                carrying.saw(&output.text, asked.map_or("", |asked| asked.input.as_str()));
            }
            Entry::SubSessionReturned { spec, outcome } => {
                let (SubSessionOutcome::Finished(text) | SubSessionOutcome::Failed(text)) = outcome;
                carrying.saw(text, &spec.brief);
            }
            _ => {}
        }
    }
    carrying
}

#[cfg(test)]
#[path = "egress.test.rs"]
mod tests;
