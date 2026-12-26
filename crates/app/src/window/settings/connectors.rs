//! The connectors section of the settings: the connector list with each one's state and site icon,
//! the form that adds or edits one, and signing in to it.

use dotori_http::WebAddress;
use dotori_mcp::relay::State;
use gpui::App;
use gpui::Context;
use gpui::Div;
use gpui::Entity;
use gpui::FontWeight;
use gpui::SharedString;
use gpui::Window;
use gpui::div;
use gpui::prelude::*;

use super::SettingsView;
use super::fields::field_ringed;
use super::fields::text_button;
use crate::connector_add;
use crate::connector_add::Draft;
use crate::settings::Ask;
use crate::settings::RelaySettings;
use crate::window::focus::TabStopExt;
use crate::window::fold::Folded;
use crate::window::form;
use crate::window::input::TextInput;
use crate::window::pages::finds;
use crate::window::parts::spinner;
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
                                14.,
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
                if let Some(url) = login.and_then(|login| login.url.as_ref()) {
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
        let mut mine_rows = mine_rows;
        for item in &self.script_listing.connectors {
            let name = item.name.clone();
            let key = format!("script-connector-{name}");
            let folded = self.script_fold.find(&key, cx);
            let open = folded.as_ref().is_some_and(Folded::opens);
            let mark = table::Mark::picture_or_letter(None, &item.name);
            let under = item.meta.hosts.join(", ");
            let conflict = connector_add::taken_by_mcp(&self.connectors, &item.name);
            let approved = self.kept.contains(&item.grant_name);
            let status_line = if conflict {
                Some(
                    div()
                        .text_xs()
                        .text_color(theme.danger)
                        .child(said.connector_conflict),
                )
            } else if !approved {
                Some(
                    div()
                        .text_xs()
                        .text_color(theme.warn)
                        .child(said.connector_needs_approval),
                )
            } else {
                None
            };
            let current_ask = crate::script_connectors::clamp_ask(item.ask);
            let forget = table::remove(
                theme,
                SharedString::from(format!("forget-script-connector-{name}")),
                said.connector_remove,
            )
            .in_tab_order(theme)
            .on_click(cx.listener({
                let name = name.clone();
                move |view, _, _, cx| {
                    view.remove_script_connector(&name, cx);
                    cx.stop_propagation();
                }
            }));
            mine_rows.push(
                Row::new(
                    key.clone(),
                    vec![
                        table::named(theme, &mark, &item.name, item.meta.description.as_str()),
                        table::said(under, theme.muted),
                    ],
                )
                .removed_by(forget)
                .opens(cx.listener(move |view, _, _, cx| {
                    view.slides.remove(SCRIPT_CONNECTOR_ASK);
                    if open {
                        view.script_fold.close_all(cx);
                    } else {
                        view.connector_form.close_all(cx);
                        view.script_fold.open_only(
                            key.clone(),
                            ScriptFold {
                                name: name.clone(),
                                ask: current_ask,
                            },
                            cx,
                        );
                    }
                    cx.notify();
                }))
                .below(status_line.map(|line| line.into_any_element()))
                .folds(folded, |fold| {
                    self.script_connector_fold(theme, window, cx, fold)
                }),
            );
        }
        for broken in &self.script_listing.broken {
            let name = broken.name.clone();
            let key = format!("script-connector-broken-{name}");
            let mark = table::Mark::picture_or_letter(None, &broken.name);
            let forget = table::remove(
                theme,
                SharedString::from(format!("forget-script-connector-{name}")),
                said.connector_remove,
            )
            .in_tab_order(theme)
            .on_click(cx.listener({
                let name = name.clone();
                move |view, _, _, cx| {
                    view.remove_script_connector(&name, cx);
                    cx.stop_propagation();
                }
            }));
            mine_rows.push(
                Row::new(
                    key,
                    vec![
                        table::named(theme, &mark, &broken.name, ""),
                        table::said(said.connector_broken, theme.danger),
                    ],
                )
                .removed_by(forget),
            );
        }
        let mine = (!mine_rows.is_empty()).then(|| {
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

    fn script_connector_fold(
        &self,
        theme: &Theme,
        window: &Window,
        cx: &mut Context<Self>,
        fold: &ScriptFold,
    ) -> Div {
        let said = &words().settings;
        let current_ask = self
            .script_listing
            .connectors
            .iter()
            .find(|item| item.name == fold.name)
            .map_or(fold.ask, |item| {
                crate::script_connectors::clamp_ask(item.ask)
            });
        let choices = [Ask::Auto, Ask::Changes, Ask::Every];
        let chosen = choices
            .iter()
            .position(|choice| *choice == current_ask)
            .unwrap_or(1);
        let options = choices
            .into_iter()
            .map(|choice| {
                let picked = choice == current_ask;
                let target = fold.name.clone();
                let label: SharedString = choice.word().into();
                let button = super::fields::segment(
                    theme,
                    format!("script-ask-{}-{}", fold.name, choice.id()),
                    label.clone(),
                    picked,
                )
                .in_tab_order(theme)
                .on_click(cx.listener(move |view, _, _, cx| {
                    if choice != current_ask {
                        view.slid(SCRIPT_CONNECTOR_ASK, chosen);
                        view.set_script_connector_ask(&target, choice, cx);
                    }
                    cx.stop_propagation();
                }));
                (label, button)
            })
            .collect();
        div().flex().flex_col().gap_4().child(form::row_track(
            theme,
            said.connector_ask,
            self.track(theme, window, SCRIPT_CONNECTOR_ASK, chosen, options),
        ))
    }

    fn set_script_connector_ask(&mut self, name: &str, ask: Ask, cx: &mut Context<Self>) {
        self.connector_note =
            match self
                .script_connectors
                .set_ask(name, ask, dotori_core::clock::now_ms())
            {
                Ok(saved_ask) => {
                    if let Ok(listing) = self.script_connectors.list() {
                        self.script_listing = listing;
                    }
                    if let Some(fold) = self.script_fold.get_mut()
                        && fold.name == name
                    {
                        fold.ask = saved_ask;
                    }
                    None
                }
                Err(error) => Some(SharedString::from(error)),
            };
        cx.notify();
    }

    fn remove_script_connector(&mut self, name: &str, cx: &mut Context<Self>) {
        self.connector_note = match self
            .script_connectors
            .remove(name, dotori_core::clock::now_ms())
        {
            Ok(prior_grant) => {
                if let Ok(listing) = self.script_connectors.list() {
                    self.script_listing = listing;
                }
                if let Some(old_key) = prior_grant {
                    let still_used = self
                        .script_listing
                        .connectors
                        .iter()
                        .any(|item| item.grant_name == old_key);
                    if !still_used {
                        let _ = crate::grants::remove_connector_grant(&self.vault, &old_key);
                    }
                }
                self.script_fold
                    .close(&format!("script-connector-{name}"), cx);
                self.slides.remove(SCRIPT_CONNECTOR_ASK);
                if let Ok(kept) = self.vault.names() {
                    self.kept = kept;
                }
                None
            }
            Err(error) => Some(SharedString::from(error)),
        };
        cx.notify();
    }
}

pub(super) struct ScriptFold {
    pub(super) name: String,
    pub(super) ask: Ask,
}

struct ClientFields {
    id: Entity<TextInput>,
    secret: Entity<TextInput>,
}

pub(super) struct ConnectorLogin {
    name: String,
    asks_client: Option<ClientFields>,
    url: Option<WebAddress>,
    _run: Option<sign_in::Run>,
}

pub(super) struct FormSignIn {
    pub(super) draft: Draft,
    pub(super) url: Option<WebAddress>,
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
    pub(super) ask: Ask,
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
    PRESETS
        .iter()
        .enumerate()
        .filter(|(_, preset)| !connectors.iter().any(|server| server.name == preset.name))
        .filter(|(at, preset)| finds(query, &[preset.title, preset.name, words().connectors[*at]]))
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
const SCRIPT_CONNECTOR_ASK: &str = "script-connector-ask";
