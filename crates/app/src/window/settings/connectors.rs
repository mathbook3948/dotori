//! The connectors section of the settings: the connector list with each one's state and site icon,
//! the form that adds or edits one, and signing in to it.

use dotori_mcp::relay::State;
use gpui::Animation;
use gpui::AnimationExt;
use gpui::App;
use gpui::Context;
use gpui::Div;
use gpui::Entity;
use gpui::FontWeight;
use gpui::SharedString;
use gpui::Transformation;
use gpui::Window;
use gpui::div;
use gpui::prelude::*;
use gpui::px;
use gpui::radians;
use gpui::svg;

use super::SettingsView;
use super::fields::field_ringed;
use super::fields::text_button;
use crate::connector_add;
use crate::connector_add::Draft;
use crate::settings::RelaySettings;
use crate::window::focus::TabStopExt;
use crate::window::fold::Folded;
use crate::window::form;
use crate::window::input::TextInput;
use crate::window::motion::SPIN;
use crate::window::parts::SPINNER_ICON;
use crate::window::sign_in;
use crate::window::surface::SurfaceExt;
use crate::window::table;
use crate::window::table::Column;
use crate::window::table::Row;
use crate::window::table::Width;
use crate::window::table::table;
use crate::window::theme::Theme;
use crate::words::connectors::PRESETS;
use crate::words::connectors::Preset;
use crate::words::connectors::SignIn;
use crate::words::words;

mod editing;
mod entry;
mod icons;
mod signing;

impl SettingsView {
    pub(super) fn connectors_card(
        &self,
        theme: &Theme,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Div {
        let said = &words().settings;
        let mine_rows: Vec<Row> = self
            .connectors
            .iter()
            .map(|server| {
                let name = server.name.clone();
                let key = format!("connector-{name}");
                let editing = self.connector_form.find(&key, cx);
                let under = match (&server.command, &server.url) {
                    (Some(program), _) if !server.args.is_empty() => {
                        format!("{program} {}", server.args.join(" "))
                    }
                    (Some(program), _) => program.clone(),
                    (None, Some(url)) => url.clone(),
                    (None, None) => server
                        .parts
                        .iter()
                        .map(|part| part.name.as_str())
                        .collect::<Vec<_>>()
                        .join(", "),
                };
                let mark = self.connector_mark(server);
                let login = self
                    .connector_login
                    .as_ref()
                    .filter(|login| login.name == server.name);
                let waiting = login.is_some_and(|login| login.asks_client.is_none());
                let state = worst_state(
                    server
                        .servers()
                        .iter()
                        .filter_map(|(part, _)| self.connector_states.get(part)),
                );
                let state_line = if waiting {
                    Some(
                        div()
                            .flex()
                            .items_center()
                            .gap_1p5()
                            .debug_selector({
                                let name = name.clone();
                                move || format!("connector-logging-in-{name}")
                            })
                            .child(spinner(
                                theme,
                                SharedString::from(format!("connector-spin-{name}")),
                            ))
                            .child(
                                div()
                                    .text_xs()
                                    .text_color(theme.muted)
                                    .child(said.connector_logging_in),
                            ),
                    )
                } else {
                    match state {
                        Some(State::NeedsLogin) => Some(
                            div()
                                .text_xs()
                                .text_color(theme.warn)
                                .child(said.connector_needs_login),
                        ),
                        Some(State::Failed(why)) => Some(
                            div()
                                .text_xs()
                                .text_color(theme.danger)
                                .child((said.connector_failed)(*why)),
                        ),
                        _ => None,
                    }
                };
                let can_login = !server.addresses().is_empty()
                    && login.is_none()
                    && matches!(state, Some(State::NeedsLogin));
                let button = if waiting {
                    Some(
                        text_button(
                            theme,
                            format!("connector-login-cancel-{name}"),
                            said.connector_cancel,
                        )
                        .in_tab_order(theme)
                        .on_click(cx.listener(|view, _, _, cx| view.cancel_connector_login(cx))),
                    )
                } else if can_login {
                    let signing = name.clone();
                    Some(
                        text_button(
                            theme,
                            format!("connector-login-{name}"),
                            said.connector_login,
                        )
                        .in_tab_order(theme)
                        .on_click(cx.listener(move |view, _, _, cx| {
                            view.login_connector(&signing, cx);
                        })),
                    )
                } else {
                    None
                };
                let mut has_below = state_line.is_some() || button.is_some();
                let mut below = div().flex().flex_col().gap_2().when(has_below, |below| {
                    below.child(
                        div()
                            .flex()
                            .items_center()
                            .justify_between()
                            .gap_3()
                            .children(state_line)
                            .children(button),
                    )
                });
                if let Some(url) = login.and_then(|login| login.url.as_deref()) {
                    has_below = true;
                    below = below.child(self.login_url_box(theme, &format!("-{name}"), url, cx));
                }
                if let Some(fields) = login.and_then(|login| login.asks_client.as_ref()) {
                    has_below = true;
                    let signing = name.clone();
                    below = below
                        .child(field_ringed(
                            theme,
                            window,
                            cx,
                            said.connector_client_id,
                            [],
                            &fields.id,
                            false,
                        ))
                        .child(field_ringed(
                            theme,
                            window,
                            cx,
                            said.connector_client_secret,
                            [form::about(said.connector_client_secret_optional)],
                            &fields.secret,
                            false,
                        ))
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .justify_end()
                                .gap_2()
                                .child(
                                    text_button(
                                        theme,
                                        format!("connector-client-id-cancel-{name}"),
                                        said.connector_cancel,
                                    )
                                    .in_tab_order(theme)
                                    .on_click(cx.listener(
                                        |view, _, _, cx| {
                                            view.cancel_connector_login(cx);
                                        },
                                    )),
                                )
                                .child(
                                    div()
                                        .id(SharedString::from(format!(
                                            "connector-client-id-login-{name}"
                                        )))
                                        .debug_selector({
                                            let name = name.clone();
                                            move || format!("connector-client-id-login-{name}")
                                        })
                                        .px_3()
                                        .py_1p5()
                                        .rounded_md()
                                        .main_button(theme)
                                        .cursor_pointer()
                                        .text_sm()
                                        .font_weight(FontWeight::SEMIBOLD)
                                        .hover(|button| button.opacity(0.9))
                                        .child(said.connector_login)
                                        .in_tab_order(theme)
                                        .on_click(cx.listener(move |view, _, _, cx| {
                                            view.login_connector(&signing, cx);
                                        })),
                                ),
                        );
                }
                if let Some(note) = self
                    .connector_said
                    .as_ref()
                    .filter(|note| note.name == server.name)
                {
                    has_below = true;
                    below = below.child(
                        div()
                            .text_xs()
                            .text_color(if note.alarm {
                                theme.danger
                            } else {
                                theme.muted
                            })
                            .child(note.text.clone()),
                    );
                }
                let forget = table::remove(
                    theme,
                    SharedString::from(format!("forget-connector-{name}")),
                    said.connector_remove,
                )
                .in_tab_order(theme)
                .on_click(cx.listener({
                    let name = name.clone();
                    move |view, _, _, cx| {
                        view.remove_connector(&name, cx);
                        cx.stop_propagation();
                    }
                }));
                let open = editing.as_ref().is_some_and(Folded::opens);
                Row::new(
                    key,
                    vec![
                        table::named(theme, &mark, &server.name, ""),
                        table::said(under, theme.muted),
                    ],
                )
                .removed_by(forget)
                .opens(cx.listener(move |view, _, _, cx| {
                    if open {
                        view.cancel_connector(cx);
                    } else {
                        view.edit_connector(&name, cx);
                    }
                }))
                .below(has_below.then(|| below.into_any_element()))
                .folds(editing, |form| self.connector_form(theme, window, cx, form))
            })
            .collect();
        let mine = (!self.connectors.is_empty()).then(|| {
            table(
                theme,
                &[
                    Column {
                        name: said.connector_column,
                        width: Width::Share(0.4),
                    },
                    Column {
                        name: said.connector_where_column,
                        width: Width::Rest,
                    },
                ],
                mine_rows,
            )
        });
        if let Some(form) = self
            .connector_form
            .get()
            .filter(|form| form.editing.is_none())
        {
            return form::filled(theme, self.connector_form(theme, window, cx, form));
        }
        if self.picks_connector() {
            return self.connector_picker(theme, cx);
        }
        div().flex().flex_col().gap_2().children(mine).children(
            self.connector_note
                .clone()
                .map(|note| div().text_xs().text_color(theme.danger).child(note)),
        )
    }
}

struct ClientFields {
    id: Entity<TextInput>,
    secret: Entity<TextInput>,
}

pub(super) struct ConnectorLogin {
    name: String,
    asks_client: Option<ClientFields>,
    url: Option<String>,
    _run: Option<sign_in::Run>,
}

pub(super) struct FormSignIn {
    pub(super) draft: Draft,
    pub(super) url: Option<String>,
    pub(super) _run: Option<sign_in::Run>,
}

pub(super) struct ConnectorSaid {
    name: String,
    text: SharedString,
    alarm: bool,
}

pub(super) struct ConnectorForm {
    preset: Option<usize>,
    pub(super) name: Entity<TextInput>,
    pub(super) address: Entity<TextInput>,
    pub(super) program: Entity<TextInput>,
    args: Entity<TextInput>,
    pub(super) token: Entity<TextInput>,
    pub(super) client_id: Entity<TextInput>,
    pub(super) client_secret: Entity<TextInput>,
    pub(super) by_program: bool,
    pub(super) ask: bool,
    pub(super) asks_client: bool,
    pub(super) signing: Option<FormSignIn>,
    pub(super) editing: Option<RelaySettings>,
}

impl ConnectorForm {
    fn place(&self, cx: &App) -> RelaySettings {
        let parts = self
            .editing
            .as_ref()
            .is_some_and(|server| !server.parts.is_empty());
        let read = |input: &Entity<TextInput>| input.read(cx).text().trim().to_owned();
        RelaySettings {
            url: (!parts && !self.by_program).then(|| read(&self.address)),
            command: (!parts && self.by_program).then(|| read(&self.program)),
            args: if !parts && self.by_program {
                read(&self.args)
                    .split_whitespace()
                    .map(str::to_owned)
                    .collect()
            } else {
                Vec::new()
            },
            ..RelaySettings::default()
        }
    }

    pub(super) fn keeps_token(&self, cx: &App) -> bool {
        self.editing.as_ref().is_some_and(|was| {
            was.token_name.is_some() && connector_add::same_place(was, &self.place(cx))
        })
    }

    pub(super) fn keeps_client_secret(&self, cx: &App) -> bool {
        self.editing.as_ref().is_some_and(|was| {
            was.client_secret_name.is_some()
                && connector_add::same_place(was, &self.place(cx))
                && was.client_id.as_deref() == Some(self.client_id.read(cx).text().trim())
        })
    }

    pub(super) fn preset(&self) -> Option<&'static Preset> {
        self.preset.map(|at| &PRESETS[at])
    }

    fn sign_in(&self) -> Option<&'static SignIn> {
        self.preset().map(|preset| &preset.sign_in)
    }

    fn asks_token(&self) -> bool {
        matches!(self.sign_in(), None | Some(SignIn::Token { .. }))
    }

    pub(super) fn page(&self) -> Option<&'static str> {
        match self.sign_in()? {
            SignIn::Token { page } => Some(page),
            SignIn::Registers => None,
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum ConnectorBad {
    Name,
    Where,
    Token,
    Client,
}

fn origin_of(url: &str) -> Option<String> {
    let (scheme, rest) = url.split_once("://")?;
    if !matches!(scheme.to_ascii_lowercase().as_str(), "https" | "http") {
        return None;
    }
    let host = rest.split(['/', '?', '#']).next()?;
    (!host.is_empty() && !host.contains('@')).then(|| format!("{scheme}://{host}"))
}

pub(super) fn presets_left(connectors: &[RelaySettings], query: &str) -> Vec<usize> {
    let query = query.trim().to_lowercase();
    PRESETS
        .iter()
        .enumerate()
        .filter(|(_, preset)| !connectors.iter().any(|server| server.name == preset.name))
        .filter(|(at, preset)| {
            [preset.title, preset.name, words().connectors[*at]]
                .iter()
                .any(|text| text.to_lowercase().contains(&query))
        })
        .map(|(at, _)| at)
        .collect()
}

fn worst_state<'a>(states: impl Iterator<Item = &'a State>) -> Option<&'a State> {
    states.max_by_key(|state| match state {
        State::NeedsLogin => 2,
        State::Failed(_) => 1,
        State::Connected { .. } => 0,
    })
}

const CONNECTOR_KIND: &str = "connector-kind";

fn spinner(theme: &Theme, id: impl Into<gpui::ElementId>) -> impl IntoElement {
    svg()
        .path(SPINNER_ICON)
        .size(px(14.))
        .text_color(theme.muted)
        .with_animation(
            id,
            Animation::new(SPIN.duration)
                .repeat()
                .with_easing(|t| SPIN.curve.ease(t)),
            |icon, t| {
                icon.with_transformation(Transformation::rotate(radians(t * std::f32::consts::TAU)))
            },
        )
}
