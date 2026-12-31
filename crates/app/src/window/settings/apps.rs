//! The apps on this PC that dotori acts on without asking, in the PC section of the settings,
//! where the owner lets sends go in each of them too, or takes one off.

use gpui::Context;
use gpui::Div;
use gpui::SharedString;
use gpui::div;
use gpui::prelude::*;

use super::Note;
use super::SettingsView;
use super::fields::switch;
use crate::desktop_apps;
use crate::settings::Settings;
use crate::window::focus::TabStopExt;
use crate::window::form;
use crate::window::table;
use crate::window::table::Column;
use crate::window::table::Mark;
use crate::window::table::Row;
use crate::window::table::Width;
use crate::window::table::table;
use crate::window::theme::Theme;
use crate::words::words;

impl SettingsView {
    pub(super) fn reload_apps(&mut self) {
        if let Ok(settings) = Settings::load(&self.home.settings()) {
            self.apps = desktop_apps::apps(&settings).to_vec();
        }
    }

    fn turn_sends(&mut self, program: &str, sends: bool, cx: &mut Context<Self>) {
        *self.app_flips.entry(program.to_owned()).or_default() += 1;
        let done = desktop_apps::set_sends(&self.home.settings(), program, sends);
        self.settle_apps(done, cx);
    }

    fn remove_app(&mut self, program: &str, cx: &mut Context<Self>) {
        let done = desktop_apps::remove(&self.home.settings(), program);
        self.settle_apps(done, cx);
    }

    fn settle_apps(&mut self, done: Result<(), String>, cx: &mut Context<Self>) {
        self.reload_apps();
        self.note = done.err().map(|error| {
            eprintln!("dotori: the allowed apps: {error}");
            Note::Failed(SharedString::from(words().settings.apps_failed))
        });
        cx.notify();
    }

    pub(super) fn apps_card(&self, theme: &Theme, cx: &mut Context<Self>) -> Div {
        let said = &words().settings;
        let body = if self.apps.is_empty() {
            form::empty(theme, said.apps_empty)
        } else {
            let columns = [
                Column {
                    name: said.app_column,
                    width: Width::Rest,
                },
                Column {
                    name: said.sends_column,
                    width: Width::Share(0.3),
                },
            ];
            let rows = self.apps.iter().map(|app| {
                let program = app.program.clone();
                let sends = app.sends;
                let remove = table::remove(
                    theme,
                    SharedString::from(format!("app-remove-{program}")),
                    &words().removals.app,
                    app.app.clone(),
                    cx,
                    {
                        let program = program.clone();
                        move |view: &mut SettingsView, cx| view.remove_app(&program, cx)
                    },
                );
                let turn = switch(
                    theme,
                    format!("app-sends-{program}"),
                    sends,
                    self.app_flips.get(&program).copied(),
                )
                .in_tab_order(theme)
                .on_click(cx.listener({
                    let program = program.clone();
                    move |view, _, _, cx| view.turn_sends(&program, !sends, cx)
                }));
                Row::new(
                    program.clone(),
                    vec![
                        table::named(
                            theme,
                            &Mark::picture_or_letter(None, &app.app),
                            &app.app,
                            program.as_str(),
                        ),
                        div().flex().child(turn).into_any_element(),
                    ],
                )
                .removed_by(remove)
            });
            table(theme, &columns, rows.collect())
        };
        form::titled(theme, said.apps_title, None::<Div>, None::<Div>, body)
    }
}
