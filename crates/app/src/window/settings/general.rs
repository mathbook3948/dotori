//! The general section of the settings: the look, the language, the time zone, the browser,
//! starting at login, and whether commands ask first.

use dotori_core::clock::now_ms;
use gpui::App;
use gpui::ClickEvent;
use gpui::Context;
use gpui::Div;
use gpui::Entity;
use gpui::FontWeight;
use gpui::SharedString;
use gpui::Window;
use gpui::div;
use gpui::prelude::*;
use gpui::px;
use gpui::relative;

use super::Note;
use super::SettingsView;
use super::fields::SEGMENT_PADDING;
use super::fields::SEGMENT_TEXT;
use super::fields::field_box;
use super::fields::segment;
use super::fields::switch;
use super::picker::LANGUAGE_PICKER;
use super::picker::Sits;
use super::picker::ZONE_PICKER;
use crate::autostart;
use crate::language;
use crate::language::Language;
use crate::pc_store::PcStore;
use crate::routines::Routines;
use crate::settings::COMMANDS_ASK;
use crate::settings::Settings;
use crate::settings::WindowSettings;
use crate::settings::choices::browser_file;
use crate::window::focus::TabStopExt;
use crate::window::form;
use crate::window::input::TextInput;
use crate::window::pick;
use crate::window::pick::Ask;
use crate::window::theme::Look;
use crate::window::theme::Theme;
use crate::window::tokens::CHOICE;
use crate::window::tokens::PICKER;
use crate::words::words;

const THEME_NAME: f32 = 12.;
const THEME_GAP: f32 = 10.;

impl SettingsView {
    fn set_look(&mut self, name: &str, look: Look, cx: &mut Context<Self>) {
        let was = crate::window::theme::saved().1;
        if was != look {
            let looks = [Look::System, Look::Light, Look::Dark];
            self.slid(
                LOOK,
                looks.iter().position(|option| *option == was).unwrap_or(0),
            );
        }
        crate::window::theme::choose(name, look);
        let path = self.home.settings();
        let window = WindowSettings {
            theme: Some(name.to_owned()),
            look: Some(look.name().to_owned()),
        };
        let earlier = self.look_saving.take();
        self.look_saving = Some(cx.spawn(async move |view, cx| {
            if let Some(earlier) = earlier {
                earlier.await;
            }
            let saved = cx
                .background_spawn(async move {
                    Settings::load(&path).and_then(|mut settings| {
                        settings.window = Some(window);
                        settings.save_parts(&path, &["window"])
                    })
                })
                .await;
            if let Err(error) = saved {
                let _ = view.update(cx, |view, cx| {
                    view.note = Some(Note::Failed(SharedString::from(error)));
                    cx.notify();
                });
            }
        }));
        cx.refresh_windows();
    }

    pub(super) fn look_card(
        &self,
        theme: &Theme,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> gpui::Div {
        let said = &words().settings;
        let widest = crate::window::theme::names()
            .map(|name| label_width(window, theme_label(name).into(), THEME_NAME))
            .fold(0., f32::max);
        let count = crate::window::theme::names().count() as f32;
        let theme_row = form::row_roomy(
            theme,
            said.theme,
            self.theme_list(theme, cx),
            widest * count + THEME_GAP * (count - 1.),
            crate::window::theme::overridden().then(|| form::about(said.theme_overridden)),
        );
        form::rows(
            theme,
            [
                theme_row,
                form::row_track(theme, said.look, self.look_switch(theme, window, cx)),
            ],
        )
    }

    pub(super) fn theme_list(&self, theme: &Theme, cx: &mut Context<Self>) -> gpui::Div {
        let (index, look) = crate::window::theme::saved();
        let current = crate::window::theme::names().nth(index).unwrap_or_default();
        let themes = crate::window::theme::names().map(|name| {
            let chosen = name == current;
            let (light, dark) = crate::window::theme::named(name).unwrap_or((*theme, *theme));
            let half = |side: Theme, body: Div| {
                body.flex_1()
                    .min_w_0()
                    .h_full()
                    .bg(side.canvas)
                    .flex()
                    .flex_col()
                    .justify_end()
                    .gap(px(4.))
                    .p(px(6.))
                    .child(
                        div()
                            .w(relative(0.7))
                            .h(px(4.))
                            .rounded_full()
                            .bg(side.line),
                    )
                    .child(
                        div()
                            .w(relative(0.45))
                            .h(px(4.))
                            .rounded_full()
                            .bg(side.primary),
                    )
            };
            div()
                .id(SharedString::from(format!("theme-{name}")))
                .debug_selector(move || format!("theme-{name}"))
                .flex()
                .flex_col()
                .gap_1p5()
                .cursor_pointer()
                .child(
                    div()
                        .h(px(52.))
                        .rounded(px(10.))
                        .p(px(2.))
                        .bg(if chosen { theme.primary } else { theme.line })
                        .flex()
                        .child(half(light, div().rounded_l(px(8.))))
                        .child(half(dark, div().rounded_r(px(8.)))),
                )
                .child(
                    div()
                        .text_size(px(THEME_NAME))
                        .text_color(if chosen { theme.text } else { theme.muted })
                        .when(chosen, |name| name.font_weight(FontWeight::SEMIBOLD))
                        .child(theme_label(name)),
                )
                .in_tab_order(theme)
                .on_click(cx.listener(move |view, _, _, cx| view.set_look(name, look, cx)))
        });
        div()
            .grid()
            .grid_cols(5)
            .gap(px(THEME_GAP))
            .children(themes)
    }

    pub(super) fn look_switch(
        &self,
        theme: &Theme,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> gpui::Div {
        let (index, look) = crate::window::theme::saved();
        let current = crate::window::theme::names().nth(index).unwrap_or_default();
        let looks = [Look::System, Look::Light, Look::Dark].map(|option| {
            let chosen = option == look;
            let common = &words().common;
            let label = match option {
                Look::System => common.follow_system,
                Look::Light => common.light,
                Look::Dark => common.dark,
            };
            (
                SharedString::new_static(label),
                segment(
                    theme,
                    format!("look-{}", option.name()),
                    SharedString::new_static(label),
                    chosen,
                )
                .in_tab_order(theme)
                .on_click(cx.listener(move |view, _, _, cx| view.set_look(current, option, cx))),
            )
        });
        let at = [Look::System, Look::Light, Look::Dark]
            .iter()
            .position(|option| *option == look)
            .unwrap_or(0);
        self.track(theme, window, LOOK, at, looks.into_iter().collect())
    }

    pub(super) fn language_card(
        &self,
        theme: &Theme,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Div {
        form::row_beside(
            theme,
            words().common.language,
            div().w(px(PICKER)).child(self.picker(
                theme,
                window,
                cx,
                LANGUAGE_PICKER,
                Sits::Settings,
            )),
            [],
        )
    }

    pub(super) fn zone_card(&self, theme: &Theme, window: &Window, cx: &mut Context<Self>) -> Div {
        let said = &words().settings;
        form::row_beside(
            theme,
            said.zone_title,
            div()
                .w(px(PICKER))
                .child(self.picker(theme, window, cx, ZONE_PICKER, Sits::Settings)),
            [form::about(said.zone_about)],
        )
    }

    pub(super) fn checks_in_card(&self, theme: &Theme, cx: &mut Context<Self>) -> Div {
        form::row_beside(
            theme,
            words().settings.checks_in,
            switch(
                theme,
                CHECKS_IN_SWITCH,
                self.checks_in,
                self.flipped(CHECKS_IN_SWITCH),
            )
            .in_tab_order(theme)
            .on_click(cx.listener(|view, _, _, cx| view.flip_checks_in(cx))),
            [],
        )
    }

    fn flip_checks_in(&mut self, cx: &mut Context<Self>) {
        let on = !self.checks_in;
        match Routines::of(&self.home).set_checks_in(on, now_ms()) {
            Ok(()) => {
                self.slid(CHECKS_IN_SWITCH, 0);
                self.checks_in = on;
                self.note = None;
            }
            Err(error) => self.note = Some(Note::Failed(SharedString::from(error))),
        }
        cx.notify();
    }

    pub(super) fn browser_card(
        &self,
        theme: &Theme,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Div {
        let said = &words().settings;
        form::row(
            theme,
            said.browser_title,
            path_field(
                theme,
                window,
                cx,
                &self.browser_path,
                self.alarmed(&self.browser_path),
                "browser-choose",
                cx.listener(|view, _, window, cx| {
                    let input = view.browser_path.clone();
                    view.pick_path(input, "browser", browser_file, window, cx);
                }),
            ),
            self.missing_note("browser"),
        )
    }

    pub(super) fn login_card(&self, theme: &Theme, cx: &mut Context<Self>) -> Div {
        form::row_beside(
            theme,
            words().settings.start_at_login,
            switch(
                theme,
                LOGIN_SWITCH,
                self.starts_at_login,
                self.flipped(LOGIN_SWITCH),
            )
            .in_tab_order(theme)
            .on_click(cx.listener(|view, _, _, cx| view.flip_login(cx))),
            [],
        )
    }

    fn flip_login(&mut self, cx: &mut Context<Self>) {
        let on = !self.starts_at_login;
        match autostart::choose(&PcStore::new(&self.home), on) {
            Ok(()) => {
                self.slid(LOGIN_SWITCH, 0);
                self.starts_at_login = on;
                self.note = None;
            }
            Err(error) => {
                eprintln!("dotori: the start at login stays as it was: {error}");
                self.note = Some(Note::Failed(SharedString::new_static(
                    words().settings.start_at_login_failed,
                )));
            }
        }
        cx.notify();
    }

    pub(super) fn commands_card(&self, theme: &Theme, cx: &mut Context<Self>) -> Div {
        form::row_beside(
            theme,
            words().settings.commands_alone,
            switch(
                theme,
                COMMANDS_SWITCH,
                !self.commands_ask,
                self.flipped(COMMANDS_SWITCH),
            )
            .in_tab_order(theme)
            .on_click(cx.listener(|view, _, _, cx| view.flip_commands(cx))),
            [],
        )
    }

    fn flip_commands(&mut self, cx: &mut Context<Self>) {
        let ask = !self.commands_ask;
        let kept = Settings::change_part(&self.home.settings(), COMMANDS_ASK, |settings| {
            settings.commands_ask = ask;
        });
        match kept {
            Ok(()) => {
                self.slid(COMMANDS_SWITCH, 0);
                self.commands_ask = ask;
                self.note = None;
            }
            Err(error) => {
                eprintln!("dotori: whether commands ask stays as it was: {error}");
                self.note = Some(Note::Failed(SharedString::new_static(
                    words().settings.commands_alone_failed,
                )));
            }
        }
        cx.notify();
    }

    fn pick_path(
        &mut self,
        input: Entity<TextInput>,
        part: &'static str,
        fit: fn(&str) -> String,
        window: &Window,
        cx: &mut Context<Self>,
    ) {
        if self.browsing.is_some() {
            return;
        }
        let near = {
            let field = input.read(cx);
            let typed = fit(field.text());
            if typed.is_empty() {
                field.placeholder().to_owned()
            } else {
                typed
            }
        };
        let picked = pick::files(
            Ask {
                title: Some(words().settings.choose_path),
                near: Some(&near),
                many: false,
            },
            Some(window),
        );
        self.browsing = Some(cx.spawn(async move |view, cx| {
            let path = picked.await.into_iter().next();
            let _ = view.update(cx, |view, cx| {
                view.browsing = None;
                let Some(path) = path else {
                    return;
                };
                input.update(cx, |input, cx| {
                    input.set_text(&fit(&path.display().to_string()), cx)
                });
                view.save_part(part, false, cx);
            });
        }));
    }

    pub(super) fn set_zone(&mut self, name: Option<String>, cx: &mut Context<Self>) {
        let routines = Routines::of(&self.home);
        match routines.set_zone(name.as_deref(), now_ms()) {
            Ok(()) => {
                self.zone = routines.zone_name().ok().flatten();
                self.note = None;
            }
            Err(error) => self.note = Some(Note::Failed(SharedString::from(error))),
        }
        cx.notify();
    }

    pub(super) fn set_language(&mut self, language: Language, cx: &mut Context<Self>) {
        language::choose(language);
        let path = self.home.settings();
        let earlier = self.look_saving.take();
        self.look_saving = Some(cx.spawn(async move |view, cx| {
            if let Some(earlier) = earlier {
                earlier.await;
            }
            let saved = cx
                .background_spawn(async move {
                    Settings::load(&path).and_then(|mut settings| {
                        settings.language = Some(language);
                        settings.save_parts(&path, &["language"])
                    })
                })
                .await;
            if let Err(error) = saved {
                let _ = view.update(cx, |view, cx| {
                    view.note = Some(Note::Failed(SharedString::from(error)));
                    cx.notify();
                });
            }
        }));
        cx.refresh_windows();
    }
}

fn label_width(window: &Window, label: SharedString, size: f32) -> f32 {
    let mut style = window.text_style();
    style.font_weight = FontWeight::SEMIBOLD;
    let run = style.to_run(label.len());
    let line = window
        .text_system()
        .shape_line(label, px(size), &[run], None);
    f32::from(line.width).ceil()
}

/// How wide each choice of a track is: all alike where `size.choice` holds every label, and
/// otherwise each as wide as its own label needs, so a long one takes no room from the others.
pub(super) fn choice_widths(
    window: &Window,
    labels: impl Iterator<Item = SharedString>,
) -> Vec<f32> {
    let widths: Vec<f32> = labels
        .map(|label| label_width(window, label, SEGMENT_TEXT) + 2. * SEGMENT_PADDING)
        .collect();
    if widths.iter().all(|width| *width <= CHOICE) {
        vec![CHOICE; widths.len()]
    } else {
        widths
    }
}

fn theme_label(name: &str) -> &'static str {
    (words().common.theme)(name)
}

pub(super) const LOGIN_SWITCH: &str = "login-switch";
pub(super) const CHECKS_IN_SWITCH: &str = "checks-in-switch";
pub(super) const COMMANDS_SWITCH: &str = "commands-switch";

fn path_field(
    theme: &Theme,
    window: &Window,
    cx: &App,
    input: &Entity<TextInput>,
    alarm: bool,
    id: &'static str,
    choose: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
) -> Div {
    div()
        .flex()
        .items_center()
        .gap_3()
        .child(
            div()
                .flex_1()
                .min_w_0()
                .child(field_box(theme, window, cx, input, alarm)),
        )
        .child(
            div()
                .id(id)
                .debug_selector(move || id.to_owned())
                .flex_none()
                .px_4()
                .py_1p5()
                .rounded_lg()
                .cursor_pointer()
                .font_weight(FontWeight::MEDIUM)
                .bg(theme.canvas)
                .text_color(theme.text)
                .hover(|button| button.bg(theme.bubble))
                .child(words().settings.choose_path)
                .in_tab_order(theme)
                .on_click(choose),
        )
}

const LOOK: &str = "look";
