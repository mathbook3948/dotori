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

#[derive(Clone, Copy, PartialEq, Eq)]
enum Effort {
    None,
    Minimal,
    Low,
    Medium,
    High,
    Xhigh,
    Max,
}

impl Effort {
    fn value(self) -> &'static str {
        match self {
            Self::None => "none",
            Self::Minimal => "minimal",
            Self::Low => "low",
            Self::Medium => "medium",
            Self::High => "high",
            Self::Xhigh => "xhigh",
            Self::Max => "max",
        }
    }

    fn label(self) -> &'static str {
        let efforts = &words().settings.efforts;
        match self {
            Self::None => efforts.none,
            Self::Minimal => efforts.minimal,
            Self::Low => efforts.low,
            Self::Medium => efforts.medium,
            Self::High => efforts.high,
            Self::Xhigh => efforts.xhigh,
            Self::Max => efforts.max,
        }
    }
}

const ANTHROPIC_EFFORTS: [Effort; 5] = [
    Effort::Low,
    Effort::Medium,
    Effort::High,
    Effort::Xhigh,
    Effort::Max,
];

const OPENAI_EFFORTS: [Effort; 6] = [
    Effort::None,
    Effort::Minimal,
    Effort::Low,
    Effort::Medium,
    Effort::High,
    Effort::Xhigh,
];

const OPENAI_COMPATIBLE_EFFORTS: [Effort; 7] = [
    Effort::None,
    Effort::Minimal,
    Effort::Low,
    Effort::Medium,
    Effort::High,
    Effort::Xhigh,
    Effort::Max,
];

fn default_effort(model: &str) -> Effort {
    match model {
        "claude-opus-5-6" | "claude-opus-5-5" | "claude-sonnet-5-6" | "claude-haiku-5-5" => {
            Effort::Medium
        }
        _ => Effort::High,
    }
}

fn server_efforts(levels: &[Effort], typed: &str) -> Choices {
    let mut all = vec![Choice::new("", words().settings.server_chooses)];
    all.extend(
        levels
            .iter()
            .map(|effort| Choice::new(effort.value(), effort.label())),
    );
    Choices::of(typed.trim().to_owned(), all, 1)
}

pub(crate) fn efforts(provider: Provider, model: &str, typed: &str) -> Choices {
    match provider {
        Provider::Anthropic => {
            let model = model.trim();
            let usual = default_effort(if model.is_empty() {
                DEFAULT_MODEL
            } else {
                model
            });
            let all = ANTHROPIC_EFFORTS
                .into_iter()
                .map(|effort| {
                    if effort == usual {
                        Choice::default(effort.label())
                    } else {
                        Choice::new(effort.value(), effort.label())
                    }
                })
                .collect();
            let typed = typed.trim();
            let chosen = if typed == usual.value() { "" } else { typed };
            Choices::of(chosen.to_owned(), all, 0)
        }
        Provider::Openai => server_efforts(&OPENAI_EFFORTS, typed),
        Provider::OpenaiCompatible => server_efforts(&OPENAI_COMPATIBLE_EFFORTS, typed),
    }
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
