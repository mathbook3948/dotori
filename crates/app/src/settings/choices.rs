//! What the owner can pick for the model settings, worded once for the settings window and for a
//! phone, so both offer the same choices.

use dotori_connectors::llm::anthropic::DEFAULT_MODEL;
use dotori_connectors::llm::anthropic::DEFAULT_SUMMARY_MODEL;

use crate::provider_status;
use crate::words::words;

use super::Provider;
use super::RunnerKind;
use super::Settings;
use super::served::Served;

const CLAUDE_MODELS: [(&str, &str); 4] = [
    ("claude-fable-5-2", "Claude Fable 5.2"),
    ("claude-opus-5-5", "Claude Opus 5.5"),
    (DEFAULT_MODEL, "Claude Sonnet 5.5"),
    (DEFAULT_SUMMARY_MODEL, "Claude Haiku 5.5"),
];

const EFFORTS: [&str; 5] = ["low", "medium", "high", "xhigh", "max"];

/// The speech model that writes down what the owner dictates on this PC.
pub(crate) const LOCAL_DICTATION: &str = "SenseVoice Small";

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
        "claude-opus-5-5" | "claude-haiku-5-5" => "medium",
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

/// The coding agent that carries the conversation, if one does.
pub(crate) fn chat_agent(chosen: Option<RunnerKind>) -> Option<RunnerKind> {
    chosen.filter(|kind| kind.agent().chats())
}

/// What carries the conversation: the API model, one of the agents in `registered` that can, or
/// the one `chosen`, which every PC shares.
pub(crate) fn chat_by(
    chosen: Option<RunnerKind>,
    registered: impl IntoIterator<Item = RunnerKind>,
) -> Choices {
    let chosen = chat_agent(chosen);
    let registered: Vec<RunnerKind> = registered.into_iter().collect();
    let mut all = vec![Choice::default(words().settings.chat_by_model)];
    all.extend(
        RunnerKind::ALL
            .into_iter()
            .filter(|kind| kind.agent().chats())
            .filter(|kind| chosen == Some(*kind) || registered.contains(kind))
            .map(|kind| Choice::new(kind.code(), &kind.default_label())),
    );
    let chosen = chosen.map_or("", RunnerKind::code);
    Choices::of(chosen.to_owned(), all, 1)
}

/// The model of a runner whose agent offers `models`, `typed` in the settings.
pub(crate) fn runner_models(models: &[provider_status::Model], typed: &str) -> Choices {
    let mut all = vec![Choice::default(words().settings.provider_default_model)];
    all.extend(
        models
            .iter()
            .map(|model| Choice::new(&model.value, &model.label)),
    );
    Choices::of(typed.trim().to_owned(), all, 1)
}

/// A name for a new runner that none of `taken` goes by: `base`, or `base` with a number.
pub(crate) fn free_label(base: String, taken: &[&str]) -> String {
    let free = |label: &str| !taken.iter().any(|taken| taken.eq_ignore_ascii_case(label));
    if free(&base) {
        return base;
    }
    let mut n = 2;
    loop {
        let label = format!("{base} {n}");
        if free(&label) {
            return label;
        }
        n += 1;
    }
}

/// `typed` as the name of a runner beside those named `others`, or why it cannot be one.
pub(crate) fn runner_label<'a>(
    typed: &str,
    others: impl IntoIterator<Item = &'a str>,
) -> Result<String, &'static str> {
    let label = typed.trim();
    let taken = others
        .into_iter()
        .any(|other| other.to_lowercase() == label.to_lowercase());
    if label.is_empty() || taken {
        return Err(words().settings.provider_label_problem);
    }
    Ok(label.to_owned())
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

impl Settings {
    /// The kinds of runner this PC registered.
    pub(crate) fn runner_kinds(&self) -> impl Iterator<Item = RunnerKind> + '_ {
        self.sub_sessions
            .iter()
            .flat_map(|runners| &runners.providers)
            .map(|runner| runner.kind)
    }
}

#[cfg(test)]
#[path = "choices.test.rs"]
mod tests;
