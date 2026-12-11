//! The pickers of the model: a field that opens a list of choices below it, for the model and
//! how hard it thinks. A Claude API key offers the Claude models; an OpenAI compatible server
//! offers the models it lists.

use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;
use std::thread;

use dotori_connectors::llm::anthropic::Anthropic;
use dotori_connectors::llm::anthropic::AnthropicConfig;
use dotori_connectors::llm::anthropic::DEFAULT_MODEL;
use dotori_connectors::llm::anthropic::DEFAULT_SUMMARY_MODEL;
use dotori_connectors::llm::openai::DEFAULT_BASE_URL as OPENAI_ADDRESS;
use dotori_connectors::llm::openai::OpenAi;
use dotori_connectors::llm::openai::OpenAiConfig;
use dotori_connectors::llm::openai_compatible::OpenAiCompatible;
use dotori_connectors::llm::openai_compatible::OpenAiCompatibleConfig;
use dotori_core::llm::CheckError;
use dotori_secret::Secret;
use gpui::AnyElement;
use gpui::App;
use gpui::Bounds;
use gpui::Corner;
use gpui::Div;
use gpui::Entity;
use gpui::Focusable;
use gpui::FontWeight;
use gpui::KeyDownEvent;
use gpui::MouseButton;
use gpui::MouseDownEvent;
use gpui::Pixels;
use gpui::SharedString;
use gpui::Window;
use gpui::anchored;
use gpui::canvas;
use gpui::deferred;
use gpui::div;
use gpui::point;
use gpui::prelude::*;
use gpui::px;
use gpui::svg;
use tokio::sync::oneshot;

use super::SettingsView;
use crate::language::Language;
use crate::provider_status;
use crate::settings::Provider;
use crate::window::focus::TabStopExt;
use crate::window::input::Down;
use crate::window::input::Submit;
use crate::window::input::TextInput;
use crate::window::input::Up;
use crate::window::line::line;
use crate::window::parts::CHECK_ICON;
use crate::window::parts::CHEVRON_ICON;
use crate::window::parts::SEARCH_ICON;
use crate::window::parts::tip;
use crate::window::skeleton::Awaited;
use crate::window::skeleton::Skeleton;
use crate::window::surface::SurfaceExt;
use crate::window::surface::framed;
use crate::window::surface::hairline;
use crate::window::theme::Theme;
use crate::words::words;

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

const CLAUDE_ADDRESS: &str = "https://api.anthropic.com";

const EFFORTS: [&str; 5] = ["low", "medium", "high", "xhigh", "max"];

fn default_effort(model: &str) -> &'static str {
    match model {
        "claude-opus-5-5" | "claude-haiku-5-5" => "medium",
        _ => "high",
    }
}

const ROW: f32 = 38.;

const SHOWN_SKELETON: f32 = 96.;
const DETAILED_ROW: f32 = 56.;
const DETAILED_WIDTH: f32 = 320.;
const ROWS_SHOWN: usize = 8;
const MENU_EDGE: f32 = 4.;
const GAP: f32 = 4.;
const WINDOW_EDGE: f32 = 8.;

pub(super) const MODEL_PICKER: &str = "model-picker";
pub(super) const SUMMARY_PICKER: &str = "summary-model-picker";
pub(super) const EFFORT_PICKER: &str = "effort-picker";

fn names_models(id: &str) -> bool {
    matches!(id, MODEL_PICKER | SUMMARY_PICKER | RUNNER_MODEL_PICKER)
}

/// What the provider answered when asked for its models, as ids and the names to show.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(super) enum Served {
    #[default]
    Unasked,
    /// The key is not there yet, so the models offered are the ones dotori knows, if any.
    NoKey,
    Asking,
    Found(Vec<(String, String)>),
    Failed(CheckError),
}

/// Where to ask for models: the provider, its address and the key, if any.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Asked {
    pub(super) provider: Provider,
    pub(super) address: String,
    pub(super) key: Option<Secret<String>>,
}

type Listed = Result<Vec<(String, String)>, CheckError>;

/// Asks a provider for the models it lists.
pub(super) type List = fn(Asked) -> oneshot::Receiver<Listed>;

/// How the window asks for models: over the network, or never in tests, which set their own.
pub(super) const LIST: List = if cfg!(test) { unasked } else { list_models };

fn unasked(_: Asked) -> oneshot::Receiver<Listed> {
    oneshot::channel().1
}

fn list_models(asked: Asked) -> oneshot::Receiver<Listed> {
    let (tell, told) = oneshot::channel();
    thread::spawn(move || {
        let listed = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .map_err(|error| error.to_string())
            .and_then(|runtime| {
                let named = |names: Vec<String>| {
                    names.into_iter().map(|name| (name.clone(), name)).collect()
                };
                match asked.provider {
                    Provider::Anthropic => {
                        let mut config = AnthropicConfig::new(asked.key.unwrap_or_default());
                        config.base_url = asked.address;
                        let claude = Anthropic::new(config).map_err(|error| error.to_string())?;
                        Ok(runtime.block_on(claude.models()))
                    }
                    Provider::Openai => {
                        let mut config = OpenAiConfig::new(asked.key.unwrap_or_default(), "");
                        config.base_url = asked.address;
                        let openai = OpenAi::new(config).map_err(|error| error.to_string())?;
                        Ok(runtime.block_on(openai.models()).map(named))
                    }
                    Provider::OpenaiCompatible => {
                        let mut config = OpenAiCompatibleConfig::new(asked.address, "");
                        config.api_key = asked.key;
                        let server =
                            OpenAiCompatible::new(config).map_err(|error| error.to_string())?;
                        Ok(runtime.block_on(server.models()).map(named))
                    }
                }
            });
        let _ = tell.send(listed.unwrap_or_else(|error| {
            eprintln!("dotori: the models could not be asked for: {error}");
            Err(CheckError::NoAnswer)
        }));
    });
    told
}

/// Where each picker was drawn last, so its list opens next to it.
#[derive(Clone, Default)]
pub(super) struct Drawn(Rc<RefCell<HashMap<&'static str, Bounds<Pixels>>>>);

impl Drawn {
    pub(super) fn at(&self, id: &'static str) -> Option<Bounds<Pixels>> {
        self.0.borrow().get(id).copied()
    }

    /// A canvas over the element it sits in, which notes where that element was drawn.
    pub(super) fn note(&self, id: &'static str) -> impl IntoElement {
        let drawn = self.clone();
        canvas(
            move |bounds, _, _| {
                drawn.0.borrow_mut().insert(id, bounds);
            },
            |_, _, _, _| {},
        )
        .absolute()
        .inset_0()
    }
}

/// One thing to do in a menu of actions: its id, its words, a line that says what it is, the mark
/// it shows and what it does.
pub(super) struct Action {
    id: &'static str,
    label: &'static str,
    detail: Option<&'static str>,
    icon: Option<&'static str>,
    act: fn(&mut SettingsView, &mut Context<SettingsView>),
}

impl Action {
    pub(super) fn new(
        id: &'static str,
        label: &'static str,
        act: fn(&mut SettingsView, &mut Context<SettingsView>),
    ) -> Self {
        Self {
            id,
            label,
            detail: None,
            icon: None,
            act,
        }
    }

    pub(super) fn with_detail(mut self, detail: &'static str) -> Self {
        self.detail = Some(detail);
        self
    }

    pub(super) fn with_icon(mut self, icon: &'static str) -> Self {
        self.icon = Some(icon);
        self
    }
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

fn shown_line(theme: &Theme, picker: &Picker) -> AnyElement {
    match &picker.shown {
        Awaited::Known(shown) => line(shown.clone()).into_any_element(),
        Awaited::Reading => {
            let id = picker.id;
            div()
                .debug_selector(move || format!("{id}-skeleton"))
                .child(Skeleton::words(
                    theme,
                    SharedString::from(format!("{id}-skeleton")),
                    SHOWN_SKELETON,
                ))
                .into_any_element()
        }
    }
}

fn tip_lines(label: &SharedString, value: &str) -> Vec<SharedString> {
    if value.is_empty() || value == label.as_str() {
        vec![label.clone()]
    } else {
        vec![label.clone(), SharedString::from(value.to_owned())]
    }
}

pub(super) const LANGUAGE_PICKER: &str = "language-picker";
pub(super) const ZONE_PICKER: &str = "zone-picker";
pub(super) const RUNNER_MODEL_PICKER: &str = "runner-model-picker";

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
        let input = if summary {
            &self.summary_model
        } else {
            &self.model
        };
        let typed = input.read(cx).text().trim().to_owned();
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

    /// The line under the model picker of a provider whose models dotori does not know, while
    /// they are not there to pick.
    pub(super) fn served_line(&self, cx: &App) -> Option<(&'static str, bool)> {
        if self.provider.knows_models() {
            return None;
        }
        let said = &words().settings;
        let no_address = self.base_url.read(cx).text().trim().is_empty();
        match &self.served {
            Served::Unasked if no_address => Some((said.models_need_address, false)),
            Served::NoKey => Some((said.models_need_key, false)),
            Served::Unasked | Served::Asking => Some((said.models_asking, false)),
            Served::Found(names) if names.is_empty() => Some((said.models_none, true)),
            Served::Found(_) => None,
            Served::Failed(CheckError::KeyRefused) => Some((words().onboarding.key_refused, true)),
            Served::Failed(CheckError::NoAnswer) => Some((said.models_failed, true)),
        }
    }

    fn picker(
        &self,
        theme: &Theme,
        window: &Window,
        cx: &mut Context<Self>,
        mut picker: Picker,
        sits: Sits,
    ) -> Div {
        let id = picker.id;
        let open = self.open_picker == Some(id);
        let width = hairline(window);
        let (radius, alarm) = match sits {
            Sits::Settings => (super::FIELD_RADIUS, false),
            Sits::Onboarding { alarm } => (super::onboarding::FIELD, alarm),
        };
        picker.sits = sits;
        let empty = picker.picks.is_empty();
        let unchosen = picker.chosen.is_empty() && !picker.picks.iter().any(|pick| pick.default);
        let drawn = self.drawn.clone();
        let input = picker.input.clone();
        let editable = input.is_some();
        let editing = input.as_ref().is_some_and(|input| {
            input.focus_handle(cx).is_focused(window) && window.is_window_active()
        });
        let ring = if alarm {
            Some(theme.danger.into())
        } else {
            (open || editing).then(|| theme.primary.into())
        };
        let text = match &input {
            Some(input)
                if editing
                    || (picker.chosen.is_empty()
                        && !picker.picks.iter().any(|pick| pick.default)) =>
            {
                div()
                    .flex_1()
                    .min_w_0()
                    .child(input.clone())
                    .into_any_element()
            }
            Some(_) => {
                let focus = input
                    .as_ref()
                    .map(|input| input.focus_handle(cx))
                    .expect("an editable picker has a field");
                div()
                    .flex_1()
                    .min_w_0()
                    .cursor_text()
                    .when(picker.chosen.is_empty(), |text| {
                        text.text_color(theme.muted)
                    })
                    .child(shown_line(theme, &picker))
                    .on_mouse_down(MouseButton::Left, move |_, window, cx| {
                        window.focus(&focus);
                        cx.stop_propagation();
                    })
                    .into_any_element()
            }
            None => div()
                .flex_1()
                .min_w_0()
                .when(unchosen, |text| text.text_color(theme.muted))
                .child(shown_line(theme, &picker))
                .into_any_element(),
        };
        let chevron = div()
            .id(SharedString::from(format!("{id}-toggle")))
            .debug_selector(move || format!("{id}-toggle"))
            .flex_none()
            .when(editable && !empty, |chevron| chevron.cursor_pointer())
            .when(editable, |chevron| {
                chevron.in_tab_order(theme).on_click(
                    cx.listener(move |view, _, window, cx| view.toggle_picker(id, window, cx)),
                )
            })
            .child(
                svg()
                    .path(CHEVRON_ICON)
                    .flex_none()
                    .size(px(14.))
                    .text_color(theme.muted),
            );
        let trigger = div()
            .id(id)
            .debug_selector(move || id.to_owned())
            .relative()
            .flex()
            .items_center()
            .gap_2()
            .rounded(px(radius - width))
            .bg(theme.canvas)
            .when_some(
                names_models(id)
                    .then_some(&picker.shown)
                    .and_then(|shown| shown.as_ref().known())
                    .map(|shown| tip_lines(shown, &picker.chosen)),
                |trigger, lines| trigger.tooltip(tip(lines)),
            )
            .when(sits == Sits::Settings, |trigger| trigger.px_3().py_2())
            .when(sits != Sits::Settings, |trigger| {
                trigger.h(px(42. - 2. * width)).px_3p5()
            })
            .when(!empty && !editable, |trigger| trigger.cursor_pointer())
            .when_some(picker.prefix, |trigger, prefix| {
                trigger.child(
                    div()
                        .flex_none()
                        .text_xs()
                        .text_color(theme.muted)
                        .child(prefix),
                )
            })
            .child(text)
            .child(chevron)
            .when(!editable, |trigger| {
                trigger.in_tab_order(theme).on_click(
                    cx.listener(move |view, _, window, cx| view.toggle_picker(id, window, cx)),
                )
            });
        let holder = div()
            .relative()
            .child(framed(ring, radius - width, width, trigger))
            .child(drawn.note(id));
        match (open, self.drawn.at(id)) {
            (true, Some(bounds)) => holder.child(self.menu(theme, window, cx, picker, bounds)),
            _ => holder,
        }
    }

    fn menu(
        &self,
        theme: &Theme,
        window: &Window,
        cx: &mut Context<Self>,
        picker: Picker,
        bounds: Bounds<Pixels>,
    ) -> impl IntoElement {
        let Picker {
            id,
            sits,
            chosen,
            picks,
            searchable,
            input,
            ..
        } = picker;
        let show_default = input.is_none();
        let picks = self.matching(searchable, picks, cx);
        let highlight = self.highlight.min(picks.len().saturating_sub(1));
        let nothing = picks.is_empty();
        let radius = match sits {
            Sits::Settings => super::FIELD_RADIUS,
            Sits::Onboarding { .. } => super::onboarding::FIELD,
        };
        let rows_tall = px(ROW * picks.len().clamp(1, ROWS_SHOWN) as f32 + 2. * MENU_EDGE);
        let tall = if searchable {
            rows_tall + px(ROW + 1.)
        } else {
            rows_tall
        };
        let below =
            bounds.bottom() + px(GAP) + tall <= window.viewport_size().height - px(WINDOW_EDGE);
        let (corner, at) = if below {
            (
                Corner::TopLeft,
                point(bounds.left(), bounds.bottom() + px(GAP)),
            )
        } else {
            (
                Corner::BottomLeft,
                point(bounds.left(), bounds.top() - px(GAP)),
            )
        };
        let drawn = self.drawn.clone();
        let rows =
            picks.into_iter().enumerate().map(|(n, pick)| {
                let is_chosen = pick.value == *chosen;
                let name = if pick.value.is_empty() {
                    String::from("default")
                } else {
                    pick.value.clone()
                };
                let tip_text = names_models(id).then(|| tip_lines(&pick.label, &pick.value));
                let value = pick.value.clone();
                div()
                    .id(SharedString::from(format!("{id}-{name}")))
                    .debug_selector(move || format!("{id}-{name}"))
                    .flex_none()
                    .h(px(ROW))
                    .px_3()
                    .flex()
                    .items_center()
                    .gap_2()
                    .rounded_md()
                    .cursor_pointer()
                    .when_some(tip_text, |row, lines| row.tooltip(tip(lines)))
                    .when(n == highlight, |row| row.bg(theme.bubble))
                    .hover(|row| row.bg(theme.bubble))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .when(is_chosen, |text| text.font_weight(FontWeight::SEMIBOLD))
                            .child(line(pick.label)),
                    )
                    .when(pick.default && show_default, |row| {
                        row.child(
                            div()
                                .flex_none()
                                .text_xs()
                                .text_color(theme.muted)
                                .child(words().settings.default_pick),
                        )
                    })
                    .child(svg().path(CHECK_ICON).flex_none().size(px(13.)).text_color(
                        if is_chosen {
                            theme.text
                        } else {
                            gpui::transparent_black().into()
                        },
                    ))
                    .in_tab_order(theme)
                    .on_click(cx.listener(move |view, _, _, cx| view.pick(id, value.clone(), cx)))
            });
        deferred(
            anchored()
                .anchor(corner)
                .position(at)
                .snap_to_window_with_margin(px(WINDOW_EDGE))
                .child(
                    div()
                        .occlude()
                        .w(bounds.size.width)
                        .flex()
                        .flex_col()
                        .rounded(px(radius))
                        .bg(theme.canvas)
                        .lifted(theme)
                        .text_color(theme.text)
                        .when(!searchable, |list| list.track_focus(&self.picker_focus))
                        .capture_action(cx.listener(|view, _: &Up, _, cx| {
                            view.step_highlight(-1, cx);
                            cx.stop_propagation();
                        }))
                        .capture_action(cx.listener(|view, _: &Down, _, cx| {
                            view.step_highlight(1, cx);
                            cx.stop_propagation();
                        }))
                        .capture_action(cx.listener(|view, _: &Submit, window, cx| {
                            view.choose_highlighted(window, cx);
                            cx.stop_propagation();
                        }))
                        .on_key_down(cx.listener(|view, event: &KeyDownEvent, window, cx| {
                            match event.keystroke.key.as_str() {
                                "up" => view.step_highlight(-1, cx),
                                "down" => view.step_highlight(1, cx),
                                "enter" => view.choose_highlighted(window, cx),
                                "escape" => view.close_picker(window, cx),
                                _ => return,
                            }
                            cx.stop_propagation();
                        }))
                        .when(searchable, |list| {
                            list.child(
                                div()
                                    .id(SharedString::from(format!("{id}-search")))
                                    .debug_selector(move || format!("{id}-search"))
                                    .flex_none()
                                    .h(px(ROW))
                                    .px(px(MENU_EDGE + 12.))
                                    .flex()
                                    .items_center()
                                    .gap_2()
                                    .border_b_1()
                                    .border_color(theme.line)
                                    .child(
                                        svg()
                                            .path(SEARCH_ICON)
                                            .flex_none()
                                            .size(px(14.))
                                            .text_color(theme.muted),
                                    )
                                    .child(div().flex_1().min_w_0().child(self.search.clone())),
                            )
                        })
                        .child(
                            div()
                                .id(SharedString::from(format!("{id}-list")))
                                .max_h(rows_tall)
                                .overflow_y_scroll()
                                .track_scroll(&self.picker_scroll)
                                .p(px(MENU_EDGE))
                                .children(rows)
                                .when(nothing, |list| {
                                    list.child(
                                        div()
                                            .id(SharedString::from(format!("{id}-nothing")))
                                            .debug_selector(move || format!("{id}-nothing"))
                                            .h(px(ROW))
                                            .px_3()
                                            .flex()
                                            .items_center()
                                            .text_color(theme.muted)
                                            .child(words().settings.no_match),
                                    )
                                }),
                        )
                        .on_mouse_down_out(cx.listener(
                            move |view, event: &MouseDownEvent, _, cx| {
                                let on_trigger = drawn
                                    .at(id)
                                    .is_some_and(|bounds| bounds.contains(&event.position));
                                if !on_trigger && view.open_picker == Some(id) {
                                    view.open_picker = None;
                                    cx.notify();
                                }
                            },
                        )),
                ),
        )
        .with_priority(1)
    }

    /// A menu of actions under the element drawn as `id`, shown while `open_picker` is `id`. It
    /// closes on a click outside it or on one of its actions.
    pub(super) fn actions_menu(
        &self,
        theme: &Theme,
        window: &Window,
        cx: &mut Context<Self>,
        id: &'static str,
        actions: Vec<Action>,
    ) -> Option<impl IntoElement + use<>> {
        let bounds = self.drawn.at(id)?;
        let detailed = actions.iter().any(|action| action.detail.is_some());
        let row = if detailed { DETAILED_ROW } else { ROW };
        let wide = if detailed {
            bounds.size.width.max(px(DETAILED_WIDTH))
        } else {
            bounds.size.width
        };
        let tall = px(row * actions.len() as f32 + 2. * MENU_EDGE);
        let below =
            bounds.bottom() + px(GAP) + tall <= window.viewport_size().height - px(WINDOW_EDGE);
        let (corner, at) = if below {
            (
                Corner::TopLeft,
                point(bounds.left(), bounds.bottom() + px(GAP)),
            )
        } else {
            (
                Corner::BottomLeft,
                point(bounds.left(), bounds.top() - px(GAP)),
            )
        };
        let radius = if self.walk.is_some() {
            super::onboarding::FIELD
        } else {
            super::FIELD_RADIUS
        };
        let drawn = self.drawn.clone();
        let rows = actions.into_iter().map(|action| {
            let name = action.id;
            div()
                .id(name)
                .debug_selector(move || name.to_owned())
                .flex_none()
                .h(px(row))
                .px_3()
                .flex()
                .items_center()
                .gap_2p5()
                .rounded_md()
                .whitespace_nowrap()
                .cursor_pointer()
                .hover(|row| row.bg(theme.bubble))
                .when_some(action.icon, |row, icon| {
                    row.child(
                        div()
                            .flex_none()
                            .flex()
                            .items_center()
                            .justify_center()
                            .size(px(if detailed { 30. } else { 24. }))
                            .rounded_md()
                            .bg(theme.bubble)
                            .child(
                                svg()
                                    .path(icon)
                                    .size(px(if detailed { 18. } else { 14. }))
                                    .text_color(theme.text),
                            ),
                    )
                })
                .child(match action.detail {
                    Some(detail) => div()
                        .flex_1()
                        .min_w_0()
                        .flex()
                        .flex_col()
                        .child(
                            div()
                                .font_weight(FontWeight::MEDIUM)
                                .child(line(action.label)),
                        )
                        .child(div().text_xs().text_color(theme.muted).child(line(detail)))
                        .into_any_element(),
                    None => div().child(action.label).into_any_element(),
                })
                .in_tab_order(theme)
                .on_click(cx.listener(move |view, _, _, cx| {
                    view.open_picker = None;
                    (action.act)(view, cx);
                    cx.notify();
                }))
        });
        Some(
            deferred(
                anchored()
                    .anchor(corner)
                    .position(at)
                    .snap_to_window_with_margin(px(WINDOW_EDGE))
                    .child(
                        div()
                            .occlude()
                            .w(wide)
                            .flex()
                            .flex_col()
                            .p(px(MENU_EDGE))
                            .rounded(px(radius))
                            .bg(theme.canvas)
                            .lifted(theme)
                            .text_color(theme.text)
                            .children(rows)
                            .on_mouse_down_out(cx.listener(
                                move |view, event: &MouseDownEvent, _, cx| {
                                    let on_trigger = drawn
                                        .at(id)
                                        .is_some_and(|bounds| bounds.contains(&event.position));
                                    if !on_trigger && view.open_picker == Some(id) {
                                        view.open_picker = None;
                                        cx.notify();
                                    }
                                },
                            )),
                    ),
            )
            .with_priority(1),
        )
    }

    fn picks_of(&self, id: &'static str, cx: &App) -> Option<Picker> {
        match id {
            MODEL_PICKER | SUMMARY_PICKER => Some(self.model_picks(id, cx)),
            EFFORT_PICKER => Some(self.effort_picks(cx)),
            RUNNER_MODEL_PICKER => Some(self.runner_model_picks(cx)),
            LANGUAGE_PICKER => Some(self.language_picks()),
            ZONE_PICKER => Some(self.zone_picks()),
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
        cx.notify();
    }

    fn step_highlight(&mut self, by: isize, cx: &mut Context<Self>) {
        let Some((_, picks)) = self.shown_picks(cx) else {
            return;
        };
        let Some(last) = picks.len().checked_sub(1) else {
            return;
        };
        self.highlight = self.highlight.min(last).saturating_add_signed(by).min(last);
        self.picker_scroll.scroll_to_item(self.highlight);
        cx.notify();
    }

    fn choose_highlighted(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some((id, picks)) = self.shown_picks(cx) else {
            return;
        };
        let Some(pick) = picks.get(self.highlight.min(picks.len().saturating_sub(1))) else {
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

    /// Asks the provider for its models, unless it was already asked with the same address and
    /// key. A Claude key that is not there yet leaves the models dotori knows.
    pub(super) fn ask_served(&mut self, cx: &mut Context<Self>) {
        let provider = self.provider;
        let typed = self.base_url.read(cx).text().trim().to_owned();
        let address = match (typed.is_empty(), provider) {
            (false, _) => typed,
            (true, Provider::Anthropic) => String::from(CLAUDE_ADDRESS),
            (true, Provider::Openai) => String::from(OPENAI_ADDRESS),
            (true, Provider::OpenaiCompatible) => {
                self.served = Served::Unasked;
                self.served_for = None;
                cx.notify();
                return;
            }
        };
        let typed_key = self.api_key.read(cx).text().trim().to_owned();
        let key = if typed_key.is_empty() {
            crate::vault::lookup(&self.vault)(self.api_key_name())
        } else {
            Some(Secret::new(typed_key))
        };
        if provider.needs_key() && key.is_none() {
            self.served = Served::NoKey;
            self.served_for = None;
            cx.notify();
            return;
        }
        let asked = Asked {
            provider,
            address,
            key,
        };
        let settled = !matches!(self.served, Served::Unasked | Served::NoKey);
        if self.served_for.as_ref() == Some(&asked) && settled {
            return;
        }
        self.served_for = Some(asked.clone());
        self.served = Served::Asking;
        let told = (self.list)(asked.clone());
        self.asking = Some(cx.spawn(async move |view, cx| {
            let found = told.await.unwrap_or(Err(CheckError::NoAnswer));
            let _ = view.update(cx, |view, cx| {
                if view.served_for.as_ref() == Some(&asked) {
                    view.served = match found {
                        Ok(names) => Served::Found(names),
                        Err(error) => Served::Failed(error),
                    };
                    cx.notify();
                }
            });
        }));
        cx.notify();
    }

    /// Asks for the server's models once the model fields are shown and nothing was asked yet.
    pub(super) fn ask_served_once(&mut self, cx: &mut Context<Self>) {
        if self.served == Served::Unasked && self.can_ask_served(cx) {
            self.ask_served(cx);
        }
    }

    fn can_ask_served(&self, cx: &App) -> bool {
        !(self.provider.needs_address() && self.base_url.read(cx).text().trim().is_empty())
    }
}
