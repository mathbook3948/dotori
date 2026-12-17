//! The card in the conversation that asks the owner to type something dotori keeps, such as a
//! token a routine sends, or to add a connector. What they type goes to the daemon and on to the
//! vault, never to the model, and the card's fields are emptied once it is sent. A connector
//! that signs in through the browser signs in from the window the owner pressed it in, which
//! sends the daemon what it signed in with.

use std::collections::BTreeMap;

use dotori_connectors::channel::form::Closed;
use dotori_connectors::channel::form::Entry;
use dotori_connectors::channel::form::Form;
use dotori_mcp::oauth::Credential;
use dotori_mcp::oauth::NotStarted;
use dotori_secret::Secret;

use dotori_connectors::channel::form;

use super::page_card::card_field;
use super::*;
use crate::window::parts::PLUG_ICON;
use crate::window::parts::Value;
use crate::window::parts::outcome;
use crate::window::parts::short_url;
use crate::window::parts::value_field;
use crate::window::sign_in;
use gpui::px;

/// A form card as this window holds it: what it asks, the fields the owner types into, and how
/// far it got.
pub(super) struct FormCard {
    pub(super) form: Form,
    pub(super) inputs: Vec<(&'static str, Entity<TextInput>)>,
    sent: bool,
    signing: Option<Signing>,
    pub(super) note: Option<SharedString>,
    pub(super) closed: Option<Closed>,
}

struct Signing {
    url: Option<String>,
    _run: Option<sign_in::Run>,
}

impl FormCard {
    pub(super) fn new(form: Form, cx: &mut App) -> Self {
        let inputs = form
            .fields()
            .iter()
            .map(|(key, entry)| {
                let input = match entry {
                    Entry::Hidden => cx.new(|cx| TextInput::masked("", cx)),
                    Entry::Text => cx.new(|cx| TextInput::new("", cx)),
                };
                (*key, input)
            })
            .collect();
        Self {
            form,
            inputs,
            sent: false,
            signing: None,
            note: None,
            closed: None,
        }
    }

    pub(super) fn close(&mut self, closed: Closed) {
        self.closed = Some(closed);
    }

    pub(super) fn waits(&self) -> bool {
        self.closed.is_none() && !self.sent
    }

    fn puts_off(&self) -> bool {
        self.waits() && self.signing.is_none() && !matches!(self.form, Form::Grant { .. })
    }

    fn label(key: &str) -> &'static str {
        let chat = &words().chat;
        match key {
            form::ID => chat.login_name,
            form::PASSWORD => chat.login_secret,
            _ => chat.form_value,
        }
    }

    fn title(&self) -> String {
        title(&self.form)
    }
}

fn title(form: &Form) -> String {
    match form {
        Form::Secret { name, login, .. } => (words().chat.form_title)(name, *login),
        Form::Grant { routine, .. } => (words().chat.grant_title)(routine, &lends(form)),
        Form::Connector { name, .. } => (words().chat.connector_title)(name),
    }
}

fn lends(form: &Form) -> String {
    match form {
        Form::Grant { secrets, tools, .. } => {
            (words().chat.grant_what)(!secrets.is_empty(), !tools.is_empty()).to_owned()
        }
        _ => String::new(),
    }
}

fn mark(theme: &Theme, form: &Form) -> gpui::Svg {
    match form {
        Form::Connector { .. } => svg()
            .path(PLUG_ICON)
            .flex_none()
            .size(px(14.))
            .text_color(theme.muted),
        Form::Secret { .. } | Form::Grant { .. } => lock(theme, 14.),
    }
}

/// What came of a form card, as the conversation keeps it once the card is answered.
pub(super) fn came_chip(theme: &Theme, form: &Form, closed: &Closed) -> Div {
    let chat = &words().chat;
    let said = match (form, closed) {
        (Form::Secret { name, login, .. }, Closed::Kept) => (chat.form_kept)(name, *login),
        (Form::Grant { routine, .. }, Closed::Kept) => (chat.grant_kept)(routine, &lends(form)),
        (Form::Grant { routine, .. }, Closed::Later) => {
            (chat.grant_declined)(routine, &lends(form))
        }
        (Form::Connector { name, .. }, Closed::Kept) => (chat.connector_kept)(name),
        (Form::Connector { .. }, Closed::Failed { .. }) => String::from(chat.connector_failed),
        (_, Closed::Later) => String::from(chat.chose_later),
        (_, Closed::Lapsed) => (chat.lapsed)(&title(form)),
        (_, Closed::Failed { .. }) => String::from(chat.form_failed),
    };
    outcome(theme, mark(theme, form), prose(&said))
}

fn lines_under_the_title(form: &Form) -> Vec<SharedString> {
    let chat = &words().chat;
    match form {
        Form::Secret {
            hosts, replaces, ..
        } => {
            let mut lines = vec![SharedString::from((chat.form_hosts)(&hosts.join(", ")))];
            if let Some(old) = replaces {
                lines.push(if old == hosts {
                    SharedString::new_static(chat.form_replaces_same)
                } else {
                    SharedString::from((chat.form_replaces)(&old.join(", ")))
                });
            }
            lines
        }
        Form::Grant { secrets, tools, .. } => {
            let mut lines: Vec<SharedString> = secrets
                .iter()
                .map(|lent| {
                    SharedString::from((chat.grant_line)(&lent.name, &lent.hosts.join(", ")))
                })
                .collect();
            if !tools.is_empty() {
                lines.push(SharedString::from((chat.grant_tools_line)(
                    &tools.join(", "),
                )));
            }
            lines
        }
        Form::Connector { address, .. } => vec![SharedString::from(short_url(address))],
    }
}

impl ChatView {
    pub(super) fn put_off_forms(&mut self, cx: &mut Context<Self>) {
        let waiting: Vec<u64> = self
            .forms
            .iter()
            .filter(|(_, card)| card.puts_off())
            .map(|(id, _)| *id)
            .collect();
        for id in waiting {
            self.send_form(id, false, cx);
        }
    }

    fn send_form(&mut self, id: u64, keep: bool, cx: &mut Context<Self>) {
        let Some(card) = self.forms.get_mut(&id) else {
            return;
        };
        if !card.waits() {
            return;
        }
        if keep
            && card.signing.is_none()
            && let Form::Connector {
                address,
                token: false,
                ..
            } = &card.form
        {
            let address = address.clone();
            return self.sign_in_form(id, address, cx);
        }
        let values = keep.then(|| {
            card.inputs
                .iter()
                .map(|(key, input)| {
                    (
                        (*key).to_owned(),
                        Secret::new(input.read(cx).text().to_owned()),
                    )
                })
                .collect::<BTreeMap<_, _>>()
        });
        for (_, input) in &card.inputs {
            input.update(cx, |input, cx| input.set_text("", cx));
        }
        self.fill_form(id, values, cx);
    }

    fn fill_form(
        &mut self,
        id: u64,
        values: Option<BTreeMap<String, Secret<String>>>,
        cx: &mut Context<Self>,
    ) {
        let Some(card) = self.forms.get_mut(&id) else {
            return;
        };
        card.signing = None;
        card.sent = true;
        let _ = self.say.send(FromWindow::Fill { id, values });
        cx.notify();
    }

    fn sign_in_form(&mut self, id: u64, address: String, cx: &mut Context<Self>) {
        let run = (!cfg!(test)).then(|| {
            sign_in::run(
                sign_in::Ask {
                    urls: vec![address],
                    earlier: None,
                    client: None,
                    scope: None,
                },
                cx,
                move |view, url, cx| {
                    if let Some(signing) = view
                        .forms
                        .get_mut(&id)
                        .and_then(|card| card.signing.as_mut())
                    {
                        cx.open_url(&url);
                        signing.url = Some(url);
                    }
                },
                move |view, done, cx| view.form_signed_in(id, done, cx),
            )
        });
        if let Some(card) = self.forms.get_mut(&id) {
            card.note = None;
            card.signing = Some(Signing {
                url: None,
                _run: run,
            });
        }
        cx.notify();
    }

    fn cancel_form_sign_in(&mut self, id: u64, cx: &mut Context<Self>) {
        if let Some(card) = self.forms.get_mut(&id) {
            card.signing = None;
        }
        cx.notify();
    }

    pub(super) fn form_signed_in(
        &mut self,
        id: u64,
        done: Result<Credential, NotStarted>,
        cx: &mut Context<Self>,
    ) {
        let Some(card) = self.forms.get_mut(&id).filter(|card| card.waits()) else {
            return;
        };
        if card.signing.take().is_none() {
            return;
        }
        let note = match done {
            Ok(credential) => {
                let values = BTreeMap::from([(
                    String::from(form::SIGNED_IN),
                    Secret::new(credential.text()),
                )]);
                return self.fill_form(id, Some(values), cx);
            }
            Err(NotStarted::NotNeeded) => return self.fill_form(id, Some(BTreeMap::new()), cx),
            Err(NotStarted::NeedsClientId) => {
                SharedString::new_static(words().chat.connector_needs_client_id)
            }
            Err(NotStarted::Failed(unsigned)) => {
                eprintln!("dotori: a connector on a card did not sign in: {unsigned}");
                SharedString::from((words().settings.connector_not_added)(unsigned.snag))
            }
        };
        card.note = Some(note);
        cx.notify();
    }

    pub(super) fn form_card(
        &self,
        theme: &Theme,
        id: u64,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        if self.came.contains(&id) {
            return None;
        }
        let card = self.forms.get(&id)?;
        let title = card.title();
        if !card.waits() {
            let line = match &card.closed {
                Some(closed) => came_chip(theme, &card.form, closed),
                None => outcome(
                    theme,
                    mark(theme, &card.form),
                    thinking(theme.muted, ("form-working", id)),
                ),
            };
            return Some(line.into_any_element());
        }
        let shell = div()
            .id(("form-card", id))
            .flex()
            .flex_col()
            .gap_3()
            .w_full()
            .max_w(px(FORM))
            .p_5()
            .rounded_xl()
            .bg(theme.surface)
            .border_t_1()
            .border_color(theme.rim);
        let inputs: Vec<Entity<TextInput>> =
            card.inputs.iter().map(|(_, input)| input.clone()).collect();
        let rows = card.inputs.iter().enumerate().map(|(n, (key, input))| {
            let next = inputs.get(n + 1).cloned();
            let me = cx.entity().downgrade();
            card_field(
                theme,
                ElementId::from(SharedString::from(format!("form-{id}-{key}"))),
                format!("form-{id}-{key}"),
                String::from(FormCard::label(key)),
                input.clone(),
                window,
                cx,
            )
            .on_action(move |_: &Submit, window, cx| match &next {
                Some(next) => window.focus(&next.focus_handle(cx)),
                None => {
                    let _ = me.update(cx, |view, cx| view.send_form(id, true, cx));
                }
            })
        });
        let rows: Vec<_> = rows.collect();
        let button =
            |key: &'static str, label: &'static str, keep: bool, cx: &mut Context<Self>| {
                div()
                    .id(SharedString::from(format!("{key}-{id}")))
                    .debug_selector(move || format!("{key}-{id}"))
                    .flex_none()
                    .px_4()
                    .py_1p5()
                    .rounded_md()
                    .cursor_pointer()
                    .when(keep, |button| {
                        button
                            .main_button(theme)
                            .font_weight(FontWeight::SEMIBOLD)
                            .hover(|button| button.opacity(0.9))
                    })
                    .when(!keep, |button| {
                        button
                            .text_xs()
                            .text_color(theme.muted)
                            .hover(|button| button.bg(theme.bubble).text_color(theme.text))
                    })
                    .child(label)
                    .in_tab_order(theme)
                    .on_click(cx.listener(move |view, _: &ClickEvent, _, cx| {
                        view.send_form(id, keep, cx);
                    }))
            };
        let chat = &words().chat;
        let (later, keep) = match &card.form {
            Form::Secret { .. } => (chat.later, chat.form_keep),
            Form::Grant { .. } => (chat.decline, chat.allow),
            Form::Connector { .. } => (chat.later, chat.connect),
        };
        let said = &words().settings;
        let actions = match &card.signing {
            Some(signing) => div()
                .flex()
                .items_center()
                .gap_3()
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .flex()
                        .items_center()
                        .gap_1p5()
                        .debug_selector(move || format!("form-signing-{id}"))
                        .child(thinking(theme.muted, ("form-signing", id)))
                        .child(div().text_xs().text_color(theme.muted).child(
                            if signing.url.is_some() {
                                said.connector_logging_in
                            } else {
                                said.connector_checking
                            },
                        )),
                )
                .child(
                    div()
                        .id(SharedString::from(format!("form-signing-cancel-{id}")))
                        .debug_selector(move || format!("form-signing-cancel-{id}"))
                        .flex_none()
                        .px_4()
                        .py_1p5()
                        .rounded_md()
                        .cursor_pointer()
                        .text_xs()
                        .text_color(theme.muted)
                        .hover(|button| button.bg(theme.bubble).text_color(theme.text))
                        .child(said.connector_cancel)
                        .in_tab_order(theme)
                        .on_click(cx.listener(move |view, _: &ClickEvent, _, cx| {
                            view.cancel_form_sign_in(id, cx);
                        })),
                ),
            None => div()
                .flex()
                .items_center()
                .justify_end()
                .gap_2()
                .child(button("form-later", later, false, cx))
                .child(button("form-keep", keep, true, cx)),
        };
        let link = card
            .signing
            .as_ref()
            .and_then(|signing| signing.url.as_deref())
            .map(|url| {
                value_field(
                    theme,
                    Value {
                        id: &format!("form-url-{id}"),
                        text: url,
                        shown: Some(&short_url(url)),
                        opens: true,
                        mono: false,
                    },
                    (&self.form_copied, |view: &mut Self| &mut view.form_copied),
                    cx,
                )
            });
        let note = card
            .note
            .clone()
            .map(|note| div().text_xs().text_color(theme.danger).child(note));
        Some(
            div()
                .flex()
                .child(
                    shell
                        .shadow_md()
                        .child(
                            div()
                                .flex()
                                .flex_col()
                                .gap_0p5()
                                .child(
                                    div()
                                        .flex()
                                        .items_center()
                                        .gap_2()
                                        .child(mark(theme, &card.form))
                                        .child(
                                            div()
                                                .flex_1()
                                                .min_w_0()
                                                .text_base()
                                                .line_height(px(24.))
                                                .font_weight(FontWeight::SEMIBOLD)
                                                .child(SharedString::from(title)),
                                        ),
                                )
                                .children(lines_under_the_title(&card.form).into_iter().map(
                                    |line| div().text_xs().text_color(theme.muted).child(line),
                                )),
                        )
                        .children(rows)
                        .children(link)
                        .children(note)
                        .child(actions),
                )
                .into_any_element(),
        )
    }
}

#[cfg(test)]
#[path = "form_card.test.rs"]
mod tests;
