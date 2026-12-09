//! The card in the conversation that asks the owner to type something dotori keeps, such as a
//! token a routine sends. What they type goes to the daemon and on to the vault, never to the
//! model, and the card's fields are emptied once it is sent.

use std::collections::BTreeMap;

use dotori_connectors::channel::form::Closed;
use dotori_connectors::channel::form::Entry;
use dotori_connectors::channel::form::Form;
use dotori_secret::Secret;

use dotori_connectors::channel::form;

use super::*;

/// A form card as this window holds it: what it asks, the fields the owner types into, and how
/// far it got.
pub(super) struct FormCard {
    pub(super) form: Form,
    pub(super) inputs: Vec<(&'static str, Entity<TextInput>)>,
    sent: bool,
    pub(super) closed: Option<Closed>,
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
            closed: None,
        }
    }

    pub(super) fn close(&mut self, closed: Closed) {
        self.closed = Some(closed);
    }

    pub(super) fn waits(&self) -> bool {
        self.closed.is_none() && !self.sent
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
        Form::Grant { routine, .. } => (words().chat.grant_title)(routine),
    }
}

fn chip(theme: &Theme) -> Div {
    div()
        .flex()
        .items_center()
        .gap_2p5()
        .px_4()
        .py_2p5()
        .rounded_xl()
        .bg(theme.surface)
        .border_t_1()
        .border_color(theme.rim)
        .shadow_xs()
        .child(lock(theme, 14.))
}

/// What came of a form card, as the conversation keeps it once the card is answered.
pub(super) fn came_chip(theme: &Theme, form: &Form, closed: &Closed) -> Div {
    let chat = &words().chat;
    let said = match (form, closed) {
        (Form::Secret { name, login, .. }, Closed::Kept) => (chat.form_kept)(name, *login),
        (Form::Grant { routine, .. }, Closed::Kept) => (chat.grant_kept)(routine),
        (Form::Grant { routine, .. }, Closed::Later) => (chat.grant_declined)(routine),
        (_, Closed::Later) => String::from(chat.chose_later),
        (_, Closed::Lapsed) => (chat.lapsed)(&title(form)),
        (_, Closed::Failed { .. }) => String::from(chat.form_failed),
    };
    chip(theme).child(div().flex_1().min_w_0().child(prose(&said)))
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
        Form::Grant { secrets, .. } => secrets
            .iter()
            .map(|lent| SharedString::from((chat.grant_line)(&lent.name, &lent.hosts.join(", "))))
            .collect(),
    }
}

impl ChatView {
    fn send_form(&mut self, id: u64, keep: bool, cx: &mut Context<Self>) {
        let Some(card) = self.forms.get_mut(&id) else {
            return;
        };
        if !card.waits() {
            return;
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
        card.sent = true;
        let _ = self.say.send(FromWindow::Fill { id, values });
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
            return Some(
                div()
                    .flex()
                    .mb(px(TURN_SPACE))
                    .child(match &card.closed {
                        Some(closed) => came_chip(theme, &card.form, closed),
                        None => chip(theme).child(thinking(theme.muted, ("form-working", id))),
                    })
                    .into_any_element(),
            );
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
        };
        Some(
            div()
                .flex()
                .mb(px(TURN_SPACE))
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
                                        .child(lock(theme, 14.))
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
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .justify_end()
                                .gap_2()
                                .child(button("form-later", later, false, cx))
                                .child(button("form-keep", keep, true, cx)),
                        ),
                )
                .into_any_element(),
        )
    }
}
