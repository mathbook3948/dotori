//! The connector form, its credential fields and the preset picker.

use gpui::Context;
use gpui::Div;
use gpui::SharedString;
use gpui::Window;
use gpui::div;
use gpui::prelude::*;
use gpui::px;

use crate::settings::Ask;
use crate::window::focus::TabStopExt;
use crate::window::form;
use crate::window::icons::PLUS_ICON;
use crate::window::parts::link;
use crate::window::table::Column;
use crate::window::table::Mark;
use crate::window::table::Row;
use crate::window::table::Width;
use crate::window::table::named;
use crate::window::table::table;
use crate::window::theme::Theme;
use crate::words::connectors::PRESETS;
use crate::words::words;

use super::super::SettingsView;
use super::super::fields::edit_actions;
use super::super::fields::field;
use super::super::fields::field_ringed;
use super::super::fields::save_button;
use super::super::fields::segment;
use super::super::fields::text_button;
use super::CONNECTOR_ASK;
use super::CONNECTOR_KIND;
use super::ConnectorBad;
use super::ConnectorForm;
use super::presets_left;
use crate::window::parts::spinner;

impl SettingsView {
    pub(super) fn connector_form(
        &self,
        theme: &Theme,
        window: &Window,
        cx: &mut Context<Self>,
        form: &ConnectorForm,
    ) -> Div {
        let said = &words().settings;
        let parts = form
            .editing
            .as_ref()
            .is_some_and(|server| !server.parts.is_empty());
        let kind = usize::from(form.by_program);
        let address = segment(
            theme,
            String::from("connector-kind-address"),
            said.connector_address.into(),
            !form.by_program,
        )
        .in_tab_order(theme)
        .on_click(cx.listener(|view, _, _, cx| {
            if let Some(form) = view.connector_form.get_mut() {
                form.by_program = false;
            }
            view.slid(CONNECTOR_KIND, 1);
            cx.notify();
        }));
        let program = segment(
            theme,
            String::from("connector-kind-program"),
            said.connector_program.into(),
            form.by_program,
        )
        .in_tab_order(theme)
        .on_click(cx.listener(|view, _, _, cx| {
            if let Some(form) = view.connector_form.get_mut() {
                form.by_program = true;
            }
            view.slid(CONNECTOR_KIND, 0);
            cx.notify();
        }));
        let where_ = if form.by_program {
            div()
                .flex()
                .flex_col()
                .gap_4()
                .child(field_ringed(
                    theme,
                    window,
                    cx,
                    said.connector_program,
                    [],
                    &form.program,
                    self.connector_bad == Some(ConnectorBad::Where),
                ))
                .child(field(
                    theme,
                    window,
                    cx,
                    said.connector_args,
                    [],
                    &form.args,
                ))
        } else {
            div().child(field_ringed(
                theme,
                window,
                cx,
                said.connector_address,
                [],
                &form.address,
                self.connector_bad == Some(ConnectorBad::Where),
            ))
        };
        div()
            .flex()
            .flex_col()
            .gap_4()
            .child(field_ringed(
                theme,
                window,
                cx,
                said.name,
                [form::about(said.connector_name_hint)],
                &form.name,
                self.connector_bad == Some(ConnectorBad::Name),
            ))
            .children((form.asks_token() && !parts).then(|| {
                form::row_beside(
                    theme,
                    said.connector_kind,
                    self.track(
                        theme,
                        window,
                        CONNECTOR_KIND,
                        kind,
                        vec![
                            (said.connector_address.into(), address),
                            (said.connector_program.into(), program),
                        ],
                    ),
                    [],
                )
            }))
            .children((!parts).then_some(where_))
            .children(self.connector_credentials(theme, window, cx, form))
            .children(
                self.connector_note
                    .clone()
                    .map(|note| div().text_xs().text_color(theme.danger).child(note)),
            )
            .child(form::row_beside(
                theme,
                said.connector_ask,
                self.track(
                    theme,
                    window,
                    CONNECTOR_ASK,
                    Ask::ALL
                        .iter()
                        .position(|ask| *ask == form.ask)
                        .unwrap_or(0),
                    Ask::ALL
                        .into_iter()
                        .map(|ask| {
                            let label = SharedString::from(ask.word());
                            (
                                label.clone(),
                                self.ask_choice(theme, form.ask, ask, label, cx),
                            )
                        })
                        .collect(),
                ),
                [],
            ))
            .children(
                form.signing
                    .as_ref()
                    .and_then(|signing| signing.url.as_ref())
                    .map(|url| self.login_url_box(theme, "", url, cx)),
            )
            .child(match &form.signing {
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
                            .debug_selector(|| String::from("connector-signing"))
                            .child(spinner(theme, 14., SharedString::from("connector-spin")))
                            .child(div().text_xs().text_color(theme.muted).child(
                                if signing.url.is_some() {
                                    said.connector_logging_in
                                } else {
                                    said.connector_checking
                                },
                            )),
                    )
                    .child(
                        text_button(theme, "connector-signing-cancel", said.connector_cancel)
                            .in_tab_order(theme)
                            .on_click(cx.listener(|view, _, _, cx| view.cancel_draft_sign_in(cx))),
                    ),
                None if form.editing.is_some() => edit_actions(
                    text_button(theme, "connector-edit-cancel", said.connector_cancel)
                        .in_tab_order(theme)
                        .on_click(cx.listener(|view, _, _, cx| view.cancel_connector(cx))),
                    save_button(theme, "connector-save", said.save)
                        .in_tab_order(theme)
                        .on_click(cx.listener(|view, _, _, cx| view.submit_connector(cx))),
                ),
                None => div().flex().justify_end().pt_1().child(
                    save_button(theme, "connector-add", said.connector_add)
                        .in_tab_order(theme)
                        .on_click(cx.listener(|view, _, _, cx| view.submit_connector(cx))),
                ),
            })
    }

    fn ask_choice(
        &self,
        theme: &Theme,
        chosen: Ask,
        ask: Ask,
        label: SharedString,
        cx: &mut Context<Self>,
    ) -> gpui::Stateful<Div> {
        let id = match ask {
            Ask::Auto => "connector-ask-auto",
            Ask::Never => "connector-ask-never",
            Ask::Changes => "connector-ask-changes",
            Ask::Every => "connector-ask-every",
        };
        segment(theme, String::from(id), label, chosen == ask)
            .in_tab_order(theme)
            .on_click(cx.listener(move |view, _, _, cx| {
                let Some(form) = view.connector_form.get_mut() else {
                    return;
                };
                let from = Ask::ALL
                    .iter()
                    .position(|was| *was == form.ask)
                    .unwrap_or(0);
                form.ask = ask;
                view.slid(CONNECTOR_ASK, from);
                cx.notify();
            }))
    }

    fn connector_credentials(
        &self,
        theme: &Theme,
        window: &Window,
        cx: &mut Context<Self>,
        form: &ConnectorForm,
    ) -> Option<Div> {
        let said = &words().settings;
        let mut fields: Vec<Div> = Vec::new();
        if form.asks_token() {
            fields.push(field_ringed(
                theme,
                window,
                cx,
                said.connector_token,
                [],
                &form.token,
                self.connector_bad == Some(ConnectorBad::Token),
            ));
        }
        if form.asks_client {
            let bad = self.connector_bad == Some(ConnectorBad::Client);
            fields.push(field_ringed(
                theme,
                window,
                cx,
                said.connector_client_id,
                [],
                &form.client_id,
                bad,
            ));
            fields.push(field_ringed(
                theme,
                window,
                cx,
                said.connector_client_secret,
                (!form.keeps_client_secret(cx))
                    .then(|| form::about(said.connector_client_secret_optional)),
                &form.client_secret,
                bad,
            ));
        }
        let page = form.page().map(|page| {
            let shown = page
                .trim_start_matches("https://")
                .trim_start_matches("http://")
                .trim_end_matches('/');
            div().flex().text_xs().line_height(px(18.)).child(link(
                theme,
                "connector-token-page",
                shown.to_owned(),
                page,
            ))
        });
        if fields.is_empty() && page.is_none() {
            return None;
        }
        Some(
            div()
                .flex()
                .flex_col()
                .gap_1p5()
                .child(div().flex().flex_col().gap_4().children(fields))
                .children(page),
        )
    }

    pub(super) fn connector_picker(&self, theme: &Theme, cx: &mut Context<Self>) -> Div {
        let said = &words().settings;
        let query = self.connector_search.read(cx).text().to_owned();
        let mut rows: Vec<Row> = presets_left(&self.connectors, &query)
            .into_iter()
            .map(|at| {
                let preset = &PRESETS[at];
                Row::new(
                    format!("preset-{}", preset.name),
                    vec![named(
                        theme,
                        &Mark::Icon(preset.icon),
                        preset.title,
                        words().connectors[at],
                    )],
                )
                .leads(cx.listener(move |view, _, _, cx| view.begin_connector(Some(at), cx)))
            })
            .collect();
        rows.push(
            Row::new(
                "connector-own",
                vec![named(
                    theme,
                    &Mark::Icon(PLUS_ICON),
                    said.connector_own,
                    said.connector_own_about,
                )],
            )
            .leads(cx.listener(|view, _, _, cx| view.begin_connector(None, cx))),
        );
        table(
            theme,
            &[Column {
                name: said.connectors_known,
                width: Width::Rest,
            }],
            rows,
        )
    }
}
