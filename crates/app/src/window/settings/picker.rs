//! The pickers of the model: a field that opens a list of choices below it, for the model and
//! how hard it thinks. A Claude API key offers the Claude models; an OpenAI compatible server
//! offers the models it lists.

use dotori_connectors::llm::anthropic::DEFAULT_MODEL;
use dotori_connectors::llm::anthropic::DEFAULT_SUMMARY_MODEL;
use gpui::App;
use gpui::Div;
use gpui::Entity;
use gpui::Focusable;
use gpui::SharedString;
use gpui::Window;
use gpui::prelude::*;

use super::SettingsView;
use super::usage::span_label;
use crate::language::Language;
use crate::provider_status;
use crate::settings::Ask;
use crate::settings::RunnerKind;
use crate::usage::Span;
use crate::window::input::TextInput;
use crate::window::skeleton::Awaited;
use crate::window::theme::Theme;
use crate::words::words;
pub(super) use menu::Action;
pub(super) use menu::Drawn;
pub(super) use served::Asked;
pub(super) use served::LIST;
pub(super) use served::List;
pub(super) use served::Served;

mod menu;
mod served;

const CLAUDE_MODELS: [(&str, &str); 4] = [
    ("claude-fable-5-2", "Claude Fable 5.2"),
    ("claude-opus-5-5", "Claude Opus 5.5"),
    (DEFAULT_MODEL, "Claude Sonnet 5.5"),
    (DEFAULT_SUMMARY_MODEL, "Claude Haiku 5.5"),
];

/// The name a runner's model goes by: the agent's own name for it, the words for the agent's
/// default when none is set, or the value as the owner typed it when the agent does not list it.
pub(super) fn runner_model_name(models: &[provider_status::Model], value: &str) -> SharedString {
    let value = value.trim();
    if value.is_empty() {
        return SharedString::new_static(words().settings.provider_default_model);
    }
    models
        .iter()
        .find(|model| model.value == value)
        .map_or_else(
            || SharedString::from(value.to_owned()),
            |model| SharedString::from(model.label.clone()),
        )
}

/// The name a runner's model goes by once its agent's names are read. The default needs no
/// names; any other model waits for them, so the value never shows in place of its name.
pub(super) fn runner_model_shown(
    models: Awaited<&[provider_status::Model]>,
    value: &str,
) -> Awaited<SharedString> {
    match models {
        Awaited::Reading if !value.trim().is_empty() => Awaited::Reading,
        models => Awaited::Known(runner_model_name(models.known().unwrap_or_default(), value)),
    }
}

const EFFORTS: [&str; 5] = ["low", "medium", "high", "xhigh", "max"];

fn default_effort(model: &str) -> &'static str {
    match model {
        "claude-opus-5-5" | "claude-haiku-5-5" => "medium",
        _ => "high",
    }
}

const ROWS_SHOWN: usize = 8;

pub(super) const MODEL_PICKER: &str = "model-picker";
pub(super) const SUMMARY_PICKER: &str = "summary-model-picker";
pub(super) const EFFORT_PICKER: &str = "effort-picker";

fn names_models(id: &str) -> bool {
    matches!(id, MODEL_PICKER | SUMMARY_PICKER | RUNNER_MODEL_PICKER)
}

pub(super) struct Pick {
    pub(super) value: String,
    pub(super) label: SharedString,
    default: bool,
}

/// How a picker sits: on the surface of the settings, or raised on the canvas of the onboarding.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Sits {
    Settings,
    Onboarding { alarm: bool },
}

struct Picker {
    id: &'static str,
    sits: Sits,
    shown: Awaited<SharedString>,
    chosen: String,
    picks: Vec<Pick>,
    searchable: bool,
    prefix: Option<&'static str>,
    input: Option<Entity<TextInput>>,
}

pub(super) const LANGUAGE_PICKER: &str = "language-picker";
pub(super) const ZONE_PICKER: &str = "zone-picker";
pub(super) const SPAN_PICKER: &str = "usage-span-picker";
pub(super) const RUNNER_MODEL_PICKER: &str = "runner-model-picker";
pub(super) const CHAT_PICKER: &str = "chat-picker";
pub(super) const CONNECTOR_ASK_PICKER: &str = "connector-ask";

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

fn matches(query: &str, value: &str, label: &str) -> bool {
    let query = query.trim().to_lowercase().replace(' ', "_");
    if query.is_empty() {
        return true;
    }
    let korean = KOREAN_ZONES
        .iter()
        .find(|(zone, _)| *zone == value)
        .map_or("", |(_, names)| names);
    let loose = |text: &str| {
        text.to_lowercase()
            .chars()
            .filter(|character| character.is_alphanumeric())
            .collect::<String>()
    };
    let loose_query = loose(&query);
    label.to_lowercase().replace(' ', "_").contains(&query)
        || value.to_lowercase().contains(&query)
        || korean.replace(' ', "_").contains(&query)
        || loose(label).contains(&loose_query)
        || loose(value).contains(&loose_query)
}

impl SettingsView {
    fn model_part_input(&self, id: &str) -> Option<&Entity<TextInput>> {
        match id {
            MODEL_PICKER => Some(&self.model),
            SUMMARY_PICKER => Some(&self.summary_model),
            EFFORT_PICKER => Some(&self.effort),
            _ => None,
        }
    }

    fn model_picks(&self, id: &'static str, cx: &App) -> Picker {
        let summary = id == SUMMARY_PICKER;
        let typed = self
            .model_part_input(id)
            .map(|input| input.read(cx).text().trim().to_owned())
            .unwrap_or_default();
        let said = &words().settings;
        let claude = self.provider.knows_models();
        let usual = if summary {
            DEFAULT_SUMMARY_MODEL
        } else {
            DEFAULT_MODEL
        };
        let pick = |model: &str, name: &str| {
            let default = claude && model == usual;
            Pick {
                value: if default {
                    String::new()
                } else {
                    model.to_owned()
                },
                label: SharedString::from(name.to_owned()),
                default,
            }
        };
        let same_as_chat = (summary && !claude).then(|| Pick {
            value: String::new(),
            label: SharedString::new_static(said.same_as_chat),
            default: true,
        });
        let mut picks: Vec<Pick> = same_as_chat
            .into_iter()
            .chain(match &self.served {
                Served::Found(names) if !names.is_empty() || !claude => names
                    .iter()
                    .map(|(model, name)| pick(model, name))
                    .collect(),
                _ if claude => CLAUDE_MODELS
                    .iter()
                    .map(|(model, name)| pick(model, name))
                    .collect(),
                _ => Vec::new(),
            })
            .collect();
        let chosen = if claude && typed == usual {
            String::new()
        } else {
            typed.clone()
        };
        let unnamed = !chosen.is_empty() && !picks.iter().any(|pick| pick.value == chosen);
        let naming = match self.served {
            Served::Asking => true,
            Served::Unasked => self.can_ask_served(cx),
            Served::NoKey | Served::Found(_) | Served::Failed(_) => false,
        };
        let at = usize::from(summary && !claude);
        if unnamed {
            picks.insert(
                at,
                Pick {
                    value: chosen.clone(),
                    label: SharedString::from(chosen.clone()),
                    default: false,
                },
            );
        }
        let shown = if unnamed && naming {
            Awaited::Reading
        } else {
            Awaited::Known(picks.iter().find(|pick| pick.value == chosen).map_or_else(
                || SharedString::new_static(said.choose_model),
                |pick| pick.label.clone(),
            ))
        };
        let searchable = picks.len() > ROWS_SHOWN;
        Picker {
            id,
            sits: Sits::Settings,
            shown,
            chosen,
            picks,
            searchable,
            prefix: None,
            input: None,
        }
    }

    fn effort_picks(&self, cx: &App) -> Picker {
        let said = &words().settings;
        let model = self.model.read(cx).text().trim().to_owned();
        let model = if model.is_empty() {
            DEFAULT_MODEL
        } else {
            model.as_str()
        };
        let usual = default_effort(model);
        let typed = self.effort.read(cx).text().trim().to_owned();
        let chosen = if typed == usual { String::new() } else { typed };
        let mut picks: Vec<Pick> = EFFORTS
            .iter()
            .zip(said.efforts)
            .map(|(level, label)| Pick {
                value: if *level == usual {
                    String::new()
                } else {
                    (*level).to_owned()
                },
                label: SharedString::new_static(label),
                default: *level == usual,
            })
            .collect();
        if !chosen.is_empty() && !picks.iter().any(|pick| pick.value == chosen) {
            picks.insert(
                0,
                Pick {
                    value: chosen.clone(),
                    label: SharedString::from(chosen.clone()),
                    default: false,
                },
            );
        }
        let shown = picks
            .iter()
            .find(|pick| pick.value == chosen)
            .map_or_else(SharedString::default, |pick| pick.label.clone());
        Picker {
            id: EFFORT_PICKER,
            sits: Sits::Settings,
            shown: shown.into(),
            chosen,
            picks,
            searchable: false,
            prefix: None,
            input: None,
        }
    }

    pub(super) fn chat_picker(
        &self,
        theme: &Theme,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Div {
        let picker = self.chat_picks();
        self.picker(theme, window, cx, picker, Sits::Settings)
    }

    fn chat_picks(&self) -> Picker {
        let mut picks = vec![Pick {
            value: String::new(),
            label: SharedString::new_static(words().settings.chat_by_model),
            default: true,
        }];
        picks.extend(self.chat_kinds().into_iter().map(|kind| Pick {
            value: String::from(kind.code()),
            label: SharedString::from(kind.default_label()),
            default: false,
        }));
        let chosen = self
            .chat_kind()
            .map(|kind| String::from(kind.code()))
            .unwrap_or_default();
        let shown = picks
            .iter()
            .find(|pick| pick.value == chosen)
            .map_or_else(SharedString::default, |pick| pick.label.clone());
        Picker {
            id: CHAT_PICKER,
            sits: Sits::Settings,
            shown: shown.into(),
            chosen,
            picks,
            searchable: false,
            prefix: None,
            input: None,
        }
    }

    fn runner_model_picks(&self, cx: &App) -> Picker {
        let idle = Picker {
            id: RUNNER_MODEL_PICKER,
            sits: Sits::Settings,
            shown: Awaited::Known(SharedString::default()),
            chosen: String::new(),
            picks: Vec::new(),
            searchable: false,
            prefix: None,
            input: None,
        };
        let Some(form) = self.provider_form.get() else {
            return idle;
        };
        let typed = form.model.read(cx).text().trim().to_owned();
        let awaited = self.form_models(cx);
        let models = awaited.known().unwrap_or_default();
        let mut picks: Vec<Pick> = vec![Pick {
            value: String::new(),
            label: SharedString::new_static(words().settings.provider_default_model),
            default: true,
        }];
        if !typed.is_empty() && !models.iter().any(|model| model.value == typed) {
            picks.push(Pick {
                value: typed.clone(),
                label: SharedString::from(typed.clone()),
                default: false,
            });
        }
        picks.extend(models.iter().map(|model| Pick {
            value: model.value.clone(),
            label: SharedString::from(model.label.clone()),
            default: false,
        }));
        let shown = runner_model_shown(awaited, &typed);
        let searchable = picks.len() > ROWS_SHOWN;
        Picker {
            id: RUNNER_MODEL_PICKER,
            sits: Sits::Settings,
            shown,
            chosen: typed,
            picks,
            searchable,
            prefix: None,
            input: Some(form.model.clone()),
        }
    }

    fn language_picks(&self) -> Picker {
        let picks: Vec<Pick> = Language::ALL
            .iter()
            .map(|language| Pick {
                value: language.code().to_owned(),
                label: SharedString::new_static(language.name()),
                default: false,
            })
            .collect();
        let chosen = crate::language::chosen().code().to_owned();
        let shown = picks
            .iter()
            .find(|pick| pick.value == chosen)
            .map_or_else(SharedString::default, |pick| pick.label.clone());
        Picker {
            id: LANGUAGE_PICKER,
            sits: Sits::Settings,
            shown: shown.into(),
            chosen,
            picks,
            searchable: false,
            prefix: None,
            input: None,
        }
    }

    fn span_picks(&self) -> Picker {
        let picks: Vec<Pick> = Span::ALL
            .iter()
            .map(|span| Pick {
                value: span.name().to_owned(),
                label: SharedString::new_static(span_label(*span)),
                default: false,
            })
            .collect();
        Picker {
            id: SPAN_PICKER,
            sits: Sits::Settings,
            shown: SharedString::new_static(span_label(self.usage_span)).into(),
            chosen: self.usage_span.name().to_owned(),
            picks,
            searchable: false,
            prefix: None,
            input: None,
        }
    }

    pub(super) fn span_picker(
        &self,
        theme: &Theme,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Div {
        let picker = self.span_picks();
        self.picker(theme, window, cx, picker, Sits::Settings)
    }

    fn connector_ask_picks(chosen: Ask) -> Picker {
        let picks: Vec<Pick> = Ask::ALL
            .iter()
            .map(|ask| Pick {
                value: ask.id().to_owned(),
                label: SharedString::new_static(ask.word()),
                default: false,
            })
            .collect();
        Picker {
            id: CONNECTOR_ASK_PICKER,
            sits: Sits::Settings,
            shown: SharedString::new_static(chosen.word()).into(),
            chosen: chosen.id().to_owned(),
            picks,
            searchable: false,
            prefix: None,
            input: None,
        }
    }

    /// Which calls to the connector whose form this is wait for the owner's approval.
    pub(super) fn connector_ask_picker(
        &self,
        theme: &Theme,
        window: &Window,
        cx: &mut Context<Self>,
        chosen: Ask,
    ) -> Div {
        let picker = Self::connector_ask_picks(chosen);
        self.picker(theme, window, cx, picker, Sits::Settings)
    }

    fn zone_picks(&self) -> Picker {
        let system = jiff::tz::TimeZone::system().iana_name().map(str::to_owned);
        let follow = match &system {
            Some(here) => format!("{} ({here})", words().common.follow_system),
            None => words().common.follow_system.to_owned(),
        };
        let mut picks = vec![Pick {
            value: String::new(),
            label: SharedString::from(follow),
            default: true,
        }];
        picks.extend(zone_names().iter().map(|name| Pick {
            value: name.clone(),
            label: SharedString::from(name.clone()),
            default: false,
        }));
        let chosen = self.zone.clone().unwrap_or_default();
        let shown = picks.iter().find(|pick| pick.value == chosen).map_or_else(
            || SharedString::from(chosen.clone()),
            |pick| pick.label.clone(),
        );
        Picker {
            id: ZONE_PICKER,
            sits: Sits::Settings,
            shown: shown.into(),
            chosen,
            picks,
            searchable: true,
            prefix: None,
            input: None,
        }
    }

    pub(super) fn language_picker(
        &self,
        theme: &Theme,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Div {
        let picker = self.language_picks();
        self.picker(theme, window, cx, picker, Sits::Settings)
    }

    pub(super) fn zone_picker(
        &self,
        theme: &Theme,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Div {
        let picker = self.zone_picks();
        self.picker(theme, window, cx, picker, Sits::Settings)
    }

    pub(super) fn model_picker(
        &self,
        theme: &Theme,
        window: &Window,
        cx: &mut Context<Self>,
        sits: Sits,
    ) -> Div {
        let picker = self.model_picks(MODEL_PICKER, cx);
        self.picker(theme, window, cx, picker, sits)
    }

    /// The model that does the work behind the conversation.
    pub(super) fn summary_model_picker(
        &self,
        theme: &Theme,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Div {
        let picker = self.model_picks(SUMMARY_PICKER, cx);
        self.picker(theme, window, cx, picker, Sits::Settings)
    }

    /// The model of the runner whose form is open: its agent's names, with the words the owner
    /// types kept as they are.
    pub(super) fn runner_model_picker(
        &self,
        theme: &Theme,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Div {
        let picker = self.runner_model_picks(cx);
        self.picker(theme, window, cx, picker, Sits::Settings)
    }

    pub(super) fn effort_picker(
        &self,
        theme: &Theme,
        window: &Window,
        cx: &mut Context<Self>,
        sits: Sits,
    ) -> Div {
        let picker = self.effort_picks(cx);
        self.picker(theme, window, cx, picker, sits)
    }

    fn picks_of(&self, id: &'static str, cx: &App) -> Option<Picker> {
        match id {
            MODEL_PICKER | SUMMARY_PICKER => Some(self.model_picks(id, cx)),
            EFFORT_PICKER => Some(self.effort_picks(cx)),
            RUNNER_MODEL_PICKER => Some(self.runner_model_picks(cx)),
            CHAT_PICKER => Some(self.chat_picks()),
            LANGUAGE_PICKER => Some(self.language_picks()),
            ZONE_PICKER => Some(self.zone_picks()),
            SPAN_PICKER => Some(self.span_picks()),
            CONNECTOR_ASK_PICKER => self
                .connector_form
                .get()
                .map(|form| Self::connector_ask_picks(form.ask)),
            _ => None,
        }
    }

    fn matching(&self, searchable: bool, picks: Vec<Pick>, cx: &App) -> Vec<Pick> {
        if !searchable {
            return picks;
        }
        let query = self.search.read(cx).text().to_owned();
        picks
            .into_iter()
            .filter(|pick| matches(&query, &pick.value, &pick.label))
            .collect()
    }

    pub(super) fn shown_picks(&self, cx: &App) -> Option<(&'static str, Vec<Pick>)> {
        let id = self.open_picker?;
        let picker = self.picks_of(id, cx)?;
        Some((id, self.matching(picker.searchable, picker.picks, cx)))
    }

    fn toggle_picker(&mut self, id: &'static str, window: &mut Window, cx: &mut Context<Self>) {
        if self.open_picker == Some(id) {
            self.open_picker = None;
            cx.notify();
            return;
        }
        let Some(picker) = self.picks_of(id, cx) else {
            return;
        };
        if picker.picks.is_empty() {
            return;
        }
        self.open_picker = Some(id);
        self.highlight = picker
            .picks
            .iter()
            .position(|pick| pick.value == picker.chosen)
            .unwrap_or(0);
        self.picker_scroll.scroll_to_item(self.highlight);
        if picker.searchable {
            self.search.update(cx, |input, cx| input.set_text("", cx));
            window.focus(&self.search.focus_handle(cx));
        } else {
            window.focus(&self.picker_focus);
        }
        self.highlight_sought = self.search.read(cx).text().to_owned();
        cx.notify();
    }

    pub(super) fn highlighted(&self, shown: usize, cx: &App) -> usize {
        let kept = self.search.read(cx).text() == self.highlight_sought;
        let highlight = if kept { self.highlight } else { 0 };
        highlight.min(shown.saturating_sub(1))
    }

    fn step_highlight(&mut self, by: isize, cx: &mut Context<Self>) {
        let Some((_, picks)) = self.shown_picks(cx) else {
            return;
        };
        let Some(last) = picks.len().checked_sub(1) else {
            return;
        };
        self.highlight = self
            .highlighted(picks.len(), cx)
            .saturating_add_signed(by)
            .min(last);
        self.highlight_sought = self.search.read(cx).text().to_owned();
        self.picker_scroll.scroll_to_item(self.highlight);
        cx.notify();
    }

    fn choose_highlighted(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some((id, picks)) = self.shown_picks(cx) else {
            return;
        };
        let Some(pick) = picks.get(self.highlighted(picks.len(), cx)) else {
            return;
        };
        self.pick(id, pick.value.clone(), cx);
        window.blur();
    }

    fn close_picker(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.open_picker = None;
        window.blur();
        cx.notify();
    }

    fn pick(&mut self, id: &'static str, value: String, cx: &mut Context<Self>) {
        self.open_picker = None;
        match id {
            LANGUAGE_PICKER => {
                if let Some(language) = Language::ALL
                    .into_iter()
                    .find(|language| language.code() == value)
                {
                    self.set_language(language, cx);
                }
            }
            ZONE_PICKER => self.set_zone((!value.is_empty()).then_some(value), cx),
            SPAN_PICKER => {
                if let Some(span) = Span::ALL.into_iter().find(|span| span.name() == value) {
                    self.show_span(span);
                }
            }
            CONNECTOR_ASK_PICKER => {
                if let Some(ask) = Ask::ALL.into_iter().find(|ask| ask.id() == value)
                    && let Some(form) = self.connector_form.get_mut()
                {
                    form.ask = ask;
                }
            }
            CHAT_PICKER => {
                self.chat = RunnerKind::ALL
                    .into_iter()
                    .find(|kind| kind.code() == value);
                self.save_part("chat_agent", false, cx);
                cx.notify();
            }
            RUNNER_MODEL_PICKER => {
                if let Some(form) = self.provider_form.get() {
                    form.model
                        .update(cx, |input, cx| input.set_text(&value, cx));
                }
            }
            _ => {
                if let Some(input) = self.model_part_input(id) {
                    input.update(cx, |input, cx| input.set_text(&value, cx));
                    if self.walk.is_none() {
                        self.save_part("model", false, cx);
                    }
                }
            }
        }
        cx.notify();
    }
}
