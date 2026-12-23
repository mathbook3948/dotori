//! What the owner can pick for the model settings, worded once for the settings window and for a
//! phone, so both offer the same choices.

use dotori_connectors::llm::anthropic::DEFAULT_MODEL;
use dotori_connectors::llm::anthropic::DEFAULT_SUMMARY_MODEL;

use crate::words::words;

use super::Provider;
use super::served::Served;

const CLAUDE_MODELS: [(&str, &str); 4] = [
    ("claude-fable-5-2", "Claude Fable 5.2"),
    ("claude-opus-5-5", "Claude Opus 5.5"),
    (DEFAULT_MODEL, "Claude Sonnet 5.6"),
    (DEFAULT_SUMMARY_MODEL, "Claude Haiku 5.5"),
];

const EFFORTS: [&str; 5] = ["low", "medium", "high", "xhigh", "max"];

/// One thing the owner can pick: the value the settings keep, empty for the default, and its
/// words.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Choice {
    pub(crate) value: String,
    pub(crate) label: String,
    pub(crate) default: bool,
}

impl Choice {
    fn new(value: &str, label: &str) -> Self {
        Self {
            value: value.to_owned(),
            label: label.to_owned(),
            default: false,
        }
    }

    fn default(label: &str) -> Self {
        Self {
            value: String::new(),
            label: label.to_owned(),
            default: true,
        }
    }
}

/// What the owner can pick and which of it the settings hold.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct Choices {
    pub(crate) chosen: String,
    pub(crate) all: Vec<Choice>,
    /// Whether no list names what is chosen, so its value stands in for its name.
    pub(crate) unnamed: bool,
}

impl Choices {
    /// The words of what is chosen, or `None` when nothing is.
    pub(crate) fn shown(&self) -> Option<&str> {
        self.all
            .iter()
            .find(|choice| choice.value == self.chosen)
            .map(|choice| choice.label.as_str())
    }

    fn of(chosen: String, mut all: Vec<Choice>, unnamed_at: usize) -> Self {
        let unnamed = !chosen.is_empty() && !all.iter().any(|choice| choice.value == chosen);
        if unnamed {
            all.insert(unnamed_at, Choice::new(&chosen, &chosen));
        }
        Self {
            chosen,
            all,
            unnamed,
        }
    }
}

/// The model that replies in the conversation, `typed` in the settings.
pub(crate) fn chat_models(provider: Provider, typed: &str, served: &Served) -> Choices {
    models(provider, DEFAULT_MODEL, typed, served, None)
}

/// The model that does the work behind the conversation, `typed` in the settings.
pub(crate) fn summary_models(provider: Provider, typed: &str, served: &Served) -> Choices {
    let same_as_chat =
        (!provider.knows_models()).then(|| Choice::default(words().settings.same_as_chat));
    models(provider, DEFAULT_SUMMARY_MODEL, typed, served, same_as_chat)
}

fn models(
    provider: Provider,
    usual: &str,
    typed: &str,
    served: &Served,
    first: Option<Choice>,
) -> Choices {
    let claude = provider.knows_models();
    let named = |model: &str, name: &str| {
        if claude && model == usual {
            Choice::default(name)
        } else {
            Choice::new(model, name)
        }
    };
    let at = usize::from(first.is_some());
    let mut all: Vec<Choice> = first.into_iter().collect();
    match served {
        Served::Found(names) if !names.is_empty() || !claude => {
            all.extend(names.iter().map(|(model, name)| named(model, name)));
        }
        _ if claude => all.extend(CLAUDE_MODELS.map(|(model, name)| named(model, name))),
        _ => {}
    }
    let typed = typed.trim();
    let chosen = if claude && typed == usual { "" } else { typed };
    Choices::of(chosen.to_owned(), all, at)
}

fn default_effort(model: &str) -> &'static str {
    match model {
        "claude-opus-5-6" | "claude-opus-5-5" | "claude-sonnet-5-6" | "claude-haiku-5-5" => {
            "medium"
        }
        _ => "high",
    }
}

/// How hard the chat model `model` thinks, `typed` in the settings.
pub(crate) fn efforts(model: &str, typed: &str) -> Choices {
    let model = model.trim();
    let usual = default_effort(if model.is_empty() {
        DEFAULT_MODEL
    } else {
        model
    });
    let all = EFFORTS
        .iter()
        .zip(words().settings.efforts)
        .map(|(level, label)| {
            if *level == usual {
                Choice::default(label)
            } else {
                Choice::new(level, label)
            }
        })
        .collect();
    let typed = typed.trim();
    let chosen = if typed == usual { "" } else { typed };
    Choices::of(chosen.to_owned(), all, 0)
}

/// `typed` as a whole number of 1 to `largest`, or `None` when nothing is typed.
pub(crate) fn typed_count(typed: &str, largest: u32) -> Result<Option<u32>, ()> {
    let typed = typed.trim();
    if typed.is_empty() {
        return Ok(None);
    }
    typed
        .parse::<u32>()
        .ok()
        .filter(|count| (1..=largest).contains(count))
        .map(Some)
        .ok_or(())
}

#[cfg(test)]
#[path = "choices.test.rs"]
mod tests;
