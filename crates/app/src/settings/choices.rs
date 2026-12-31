//! What the owner can pick for the model settings, worded once for the settings window and for a
//! phone, so both offer the same choices.

use std::path::Path;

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

/// The time zones the owner can keep routine times in: each PC's own first, then every one by its
/// name.
pub(crate) fn zones() -> Vec<Choice> {
    let follow = words().common.follow_system;
    let follow = match jiff::tz::TimeZone::system().iana_name() {
        Some(here) => format!("{follow} ({here})"),
        None => follow.to_owned(),
    };
    let mut zones = vec![Choice::default(&follow)];
    zones.extend(zone_names().iter().map(|name| Choice::new(name, name)));
    zones
}

const KOREAN_ZONES: [(&str, &str); 32] = [
    ("Asia/Seoul", "서울 한국"),
    ("Asia/Tokyo", "도쿄 일본"),
    ("Asia/Shanghai", "상하이 베이징 중국"),
    ("Asia/Hong_Kong", "홍콩"),
    ("Asia/Taipei", "타이베이 대만"),
    ("Asia/Singapore", "싱가포르"),
    ("Asia/Bangkok", "방콕 태국"),
    ("Asia/Ho_Chi_Minh", "호찌민 베트남"),
    ("Asia/Jakarta", "자카르타 인도네시아"),
    ("Asia/Manila", "마닐라 필리핀"),
    ("Asia/Kolkata", "콜카타 뭄바이 인도"),
    ("Asia/Dubai", "두바이 아랍에미리트"),
    ("Europe/London", "런던 영국"),
    ("Europe/Paris", "파리 프랑스"),
    ("Europe/Berlin", "베를린 독일"),
    ("Europe/Madrid", "마드리드 스페인"),
    ("Europe/Rome", "로마 이탈리아"),
    ("Europe/Amsterdam", "암스테르담 네덜란드"),
    ("Europe/Moscow", "모스크바 러시아"),
    ("Europe/Istanbul", "이스탄불 튀르키예"),
    ("America/New_York", "뉴욕 미국 동부"),
    ("America/Chicago", "시카고 미국 중부"),
    ("America/Denver", "덴버 미국 산악"),
    ("America/Los_Angeles", "로스앤젤레스 샌프란시스코 미국 서부"),
    ("America/Toronto", "토론토 캐나다"),
    ("America/Vancouver", "밴쿠버 캐나다"),
    ("America/Mexico_City", "멕시코시티 멕시코"),
    ("America/Sao_Paulo", "상파울루 브라질"),
    ("Australia/Sydney", "시드니 호주"),
    ("Australia/Melbourne", "멜버른 호주"),
    ("Pacific/Auckland", "오클랜드 뉴질랜드"),
    ("Pacific/Honolulu", "호놀룰루 하와이"),
];

/// What Koreans call the cities of the time zone `name`, or nothing for one without such names.
pub(crate) fn zone_cities(name: &str) -> &'static str {
    KOREAN_ZONES
        .iter()
        .find(|(zone, _)| *zone == name)
        .map_or("", |(_, cities)| cities)
}

fn zone_names() -> &'static [String] {
    static NAMES: std::sync::OnceLock<Vec<String>> = std::sync::OnceLock::new();
    NAMES.get_or_init(|| {
        let mut names: Vec<String> = jiff::tz::db()
            .available()
            .map(|name| name.as_str().to_owned())
            .filter(|name| name.contains('/'))
            .collect();
        names.sort();
        names
    })
}

/// The program a typed browser path names: without quotes around it, and inside the bundle when it
/// names a macOS app.
pub(crate) fn browser_file(typed: &str) -> String {
    let mut text = typed.trim();
    for quote in ['"', '\''] {
        if let Some(inner) = text
            .strip_prefix(quote)
            .and_then(|rest| rest.strip_suffix(quote))
        {
            text = inner.trim();
            break;
        }
    }
    let path = Path::new(text);
    let bundle = path
        .extension()
        .is_some_and(|extension| extension.eq_ignore_ascii_case("app"));
    if bundle
        && path.is_dir()
        && let Some(stem) = path.file_stem()
    {
        return path
            .join("Contents")
            .join("MacOS")
            .join(stem)
            .display()
            .to_string();
    }
    text.to_owned()
}

#[cfg(test)]
#[path = "choices.test.rs"]
mod tests;
