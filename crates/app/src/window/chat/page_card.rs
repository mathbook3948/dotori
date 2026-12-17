//! The browser's cards in the conversation: the page the bot browser is on, and what it asks the
//! owner there, such as filling a form, picking an account, or signing in.

use std::sync::Arc;
use std::time::Duration;
use std::time::Instant;

use gpui::AnyElement;
use gpui::App;
use gpui::ClickEvent;
use gpui::Context;
use gpui::Div;
use gpui::ElementId;
use gpui::Entity;
use gpui::Focusable;
use gpui::FontWeight;
use gpui::ImageSource;
use gpui::MouseButton;
use gpui::ObjectFit;
use gpui::RenderImage;
use gpui::SharedString;
use gpui::Stateful;
use gpui::StyledImage;
use gpui::Window;
use gpui::div;
use gpui::img;
use gpui::prelude::*;
use gpui::px;

use super::ChatView;
use super::Follow;
use crate::asked;
use crate::window::browser;
use crate::window::focus::TabStopExt;
use crate::window::identity::Particle;
use crate::window::identity::called;
use crate::window::input::Submit;
use crate::window::input::TextInput;
use crate::window::parts::lock;
use crate::window::parts::prose;
use crate::window::screen::CardShown;
use crate::window::screen::ScreenView;
use crate::window::spaced;
use crate::window::surface::SurfaceExt;
use crate::window::theme::Theme;
use crate::window::tokens::FORM;
use crate::words::words;

impl ChatView {
    fn browser_open(&self, cx: &App) -> bool {
        self.browser.is_some_and(|open| {
            cx.windows()
                .iter()
                .any(|window| window.window_id() == open.window_id())
        })
    }

    fn open_browser(&mut self, take: bool, cx: &mut Context<Self>) {
        self.browser = browser::show(self.browser, &self.screen, take, cx);
        self.screen_changed(cx);
    }

    fn close_browser(&mut self, cx: &mut Context<Self>) {
        if let Some(open) = self.browser.take() {
            let _ = open.update(cx, |_, window, _| window.remove_window());
        }
        self.screen_changed(cx);
    }

    pub(super) fn screen_changed(&mut self, cx: &mut Context<Self>) {
        let ask = self.browser_ask(cx);
        let key = CardKey::of(ask.as_ref());
        let picture = match &ask {
            Some(BrowserAsk::Page {
                picture: Some(picture),
                ..
            }) => Some(Arc::as_ptr(picture) as usize),
            _ => None,
        };
        if key != self.card {
            if key.kind.is_some() && (self.follow != Follow::Off || self.at_bottom()) {
                self.go_down();
            }
            self.focus_card = key.kind == Some("card") && !self.writing(cx);
            self.card = key;
            self.card_picture = picture;
            self.preview_at = Some(Instant::now());
            cx.notify();
            return;
        }
        if picture == self.card_picture || self.preview_pending {
            return;
        }
        let waited = self.preview_at.map_or(PREVIEW_EVERY, |at| at.elapsed());
        if waited >= PREVIEW_EVERY {
            self.card_picture = picture;
            self.preview_at = Some(Instant::now());
            cx.notify();
            return;
        }
        self.preview_pending = true;
        cx.spawn(async move |view, cx| {
            cx.background_executor().timer(PREVIEW_EVERY - waited).await;
            let _ = view.update(cx, |view, cx| {
                view.preview_pending = false;
                view.screen_changed(cx);
            });
        })
        .detach();
    }

    pub(super) fn writing(&self, cx: &App) -> bool {
        let input = self.input.read(cx);
        input.composing() || !input.text().trim().is_empty()
    }

    pub(super) fn browser_ask(&self, cx: &App) -> Option<BrowserAsk> {
        let screen = self.screen.read(cx);
        if let Some(card) = screen.card() {
            return Some(BrowserAsk::Card(card));
        }
        if self.browser_open(cx) {
            return Some(BrowserAsk::Opened);
        }
        if !screen.asking() {
            return None;
        }
        if let Some((site, again, name, secret)) = screen.login() {
            return Some(BrowserAsk::Login {
                site,
                again,
                name,
                secret,
            });
        }
        let asked = screen.asked()?;
        Some(BrowserAsk::Page {
            asked,
            picture: screen.picture(),
        })
    }

    pub(super) fn browser_card(
        &mut self,
        theme: &Theme,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let ask = self.browser_ask(cx);
        let shown_picture = match &ask {
            Some(BrowserAsk::Page { picture, .. }) => picture.clone(),
            _ => None,
        };
        let same = match (&shown_picture, &self.preview) {
            (Some(now), Some(before)) => Arc::ptr_eq(now, before),
            (None, None) => true,
            _ => false,
        };
        if !same {
            if let Some(old) = self.preview.take() {
                let _ = window.drop_image(old);
            }
            self.preview = shown_picture.clone();
        }
        let (opened, login, asked) = match ask? {
            BrowserAsk::Card(card) => return Some(self.page_card(theme, card, window, cx)),
            BrowserAsk::Opened => (true, None, None),
            BrowserAsk::Login {
                site,
                again,
                name,
                secret,
            } => (false, Some((site, again, name, secret)), None),
            BrowserAsk::Page { asked, .. } => (false, None, Some(asked)),
        };
        let button = |id: &'static str, label: &'static str, primary: bool| {
            div()
                .id(id)
                .debug_selector(move || id.to_owned())
                .flex_none()
                .px_4()
                .py_1p5()
                .rounded_md()
                .cursor_pointer()
                .font_weight(FontWeight::SEMIBOLD)
                .when(primary, |button| {
                    button
                        .main_button(theme)
                        .hover(|button| button.opacity(0.9))
                })
                .when(!primary, |button| {
                    button
                        .card(theme)
                        .text_color(theme.text)
                        .hover(|button| button.bg(theme.bubble))
                })
                .child(label)
        };
        let card = |fill| {
            div()
                .flex()
                .flex_col()
                .gap_3()
                .px_4()
                .py_3()
                .rounded_xl()
                .bg(fill)
                .lifted(theme)
        };
        let title = |words: SharedString| div().font_weight(FontWeight::SEMIBOLD).child(words);
        if opened {
            return Some(
                card(theme.surface)
                    .child(title(SharedString::new_static(words().chat.in_browser)))
                    .child(
                        div()
                            .text_color(theme.muted)
                            .child(prose(&(words().chat.in_browser_hint)())),
                    )
                    .child(
                        div()
                            .flex()
                            .justify_end()
                            .gap_2()
                            .child(
                                button("browser-show", words().chat.show_browser, false)
                                    .bg(theme.canvas)
                                    .in_tab_order(theme)
                                    .on_click(cx.listener(|view, _: &ClickEvent, _, cx| {
                                        view.open_browser(false, cx);
                                    })),
                            )
                            .child(
                                button("browser-done", words().chat.browser_done, true)
                                    .in_tab_order(theme)
                                    .on_click(cx.listener(|view, _: &ClickEvent, _, cx| {
                                        view.close_browser(cx)
                                    })),
                            ),
                    )
                    .into_any_element(),
            );
        }
        if let Some((site, again, name, secret)) = login {
            let field = |id: &'static str, label: &'static str, input: Entity<TextInput>| {
                let target = input.clone();
                div()
                    .flex()
                    .flex_col()
                    .gap_1()
                    .child(div().text_xs().text_color(theme.muted).child(label))
                    .child(
                        div()
                            .id(id)
                            .px_3()
                            .py_2()
                            .rounded_lg()
                            .bg(theme.surface)
                            .cursor_text()
                            .on_mouse_down(MouseButton::Left, move |_, window, cx| {
                                window.focus(&target.focus_handle(cx));
                                cx.stop_propagation();
                            })
                            .child(input),
                    )
            };
            let screen = self.screen.clone();
            let next = secret.clone();
            let log_in = move |screen: &Entity<ScreenView>, window: &mut Window, cx: &mut App| {
                screen.update(cx, |screen, cx| screen.log_in(window, cx));
            };
            let go = screen.clone();
            let cancel = screen.clone();
            return Some(
                card(theme.warn_soft)
                    .child(title(SharedString::from((words().chat.log_in_to)(&site))))
                    .child(
                        field("login-name", words().chat.login_name, name).on_action(
                            move |_: &Submit, window, cx| {
                                window.focus(&next.focus_handle(cx));
                            },
                        ),
                    )
                    .child(
                        field("login-secret", words().chat.login_secret, secret)
                            .on_action(move |_: &Submit, window, cx| log_in(&screen, window, cx)),
                    )
                    .when(again, |card| {
                        card.child(
                            div()
                                .px_3()
                                .py_1p5()
                                .rounded_lg()
                                .bg(theme.danger_soft)
                                .text_color(theme.danger)
                                .text_xs()
                                .child(words().chat.login_wrong),
                        )
                    })
                    .child(
                        div()
                            .text_xs()
                            .text_color(theme.muted)
                            .child(words().chat.login_kept),
                    )
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap_2()
                            .child(
                                div()
                                    .id("login-in-browser")
                                    .debug_selector(|| String::from("login-in-browser"))
                                    .flex_1()
                                    .text_xs()
                                    .text_color(theme.text)
                                    .cursor_pointer()
                                    .hover(|link| link.underline())
                                    .child(words().chat.login_in_browser)
                                    .in_tab_order(theme)
                                    .on_click(cx.listener(|view, _: &ClickEvent, _, cx| {
                                        view.open_browser(false, cx);
                                    })),
                            )
                            .child(
                                button("login-cancel", words().chat.cancel, false)
                                    .in_tab_order(theme)
                                    .on_click(move |_, window, cx| {
                                        cancel.update(cx, |screen, cx| {
                                            screen.answer_login(None, window, cx);
                                        });
                                    }),
                            )
                            .child(
                                button("login-go", words().chat.log_in, true)
                                    .in_tab_order(theme)
                                    .on_click(move |_, window, cx| {
                                        go.update(cx, |screen, cx| screen.log_in(window, cx));
                                    }),
                            ),
                    )
                    .into_any_element(),
            );
        }
        let asked = asked?;
        let mut preview = div()
            .id("browser-preview")
            .debug_selector(|| String::from("browser-preview"))
            .w_full()
            .rounded_lg()
            .overflow_hidden()
            .bg(theme.surface)
            .cursor_pointer()
            .children(shown_picture.map(|picture| {
                img(ImageSource::Render(picture))
                    .size_full()
                    .object_fit(ObjectFit::Contain)
            }))
            .in_tab_order(theme)
            .on_click(cx.listener(|view, _: &ClickEvent, _, cx| view.open_browser(true, cx)));
        preview.style().aspect_ratio = Some(16. / 10.);
        Some(
            card(theme.warn_soft)
                .child(title(SharedString::new_static(
                    words().chat.finish_in_browser,
                )))
                .child(prose(&asked))
                .child(preview)
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap_2()
                        .child(
                            div()
                                .flex_1()
                                .text_xs()
                                .text_color(theme.muted)
                                .child(words().chat.preview_hint),
                        )
                        .child(
                            button("browser-later", words().chat.later, false)
                                .in_tab_order(theme)
                                .on_click(cx.listener(|view, _: &ClickEvent, _, cx| {
                                    view.screen.update(cx, |screen, cx| screen.put_off_ask(cx));
                                    view.screen_changed(cx);
                                })),
                        )
                        .child(
                            button("browser-open", words().chat.open_browser, true)
                                .in_tab_order(theme)
                                .on_click(cx.listener(|view, _: &ClickEvent, _, cx| {
                                    view.open_browser(true, cx)
                                })),
                        ),
                )
                .into_any_element(),
        )
    }

    fn page_card(
        &mut self,
        theme: &Theme,
        card: CardShown,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        match card {
            CardShown::Fill {
                id,
                title,
                hint,
                host,
                fields,
                checks,
                submit,
                links,
                keep,
            } => {
                if self.focus_card {
                    self.focus_card = false;
                    if let Some((_, _, first)) = fields.first() {
                        window.focus(&first.focus_handle(cx));
                    }
                }
                let submit_at = submit.0;
                let inputs: Vec<Entity<TextInput>> =
                    fields.iter().map(|(_, _, input)| input.clone()).collect();
                let press = {
                    let screen = self.screen.clone();
                    move |cx: &mut App| {
                        screen.update(cx, |screen, cx| screen.press_card(submit_at, cx));
                    }
                };
                let rows = fields
                    .into_iter()
                    .enumerate()
                    .map(|(n, (at, label, input))| {
                        let next = inputs.get(n + 1).cloned();
                        let press = press.clone();
                        card_field(
                            theme,
                            ElementId::from(("card-field", at)),
                            format!("card-field-{at}"),
                            label,
                            input,
                            window,
                            cx,
                        )
                        .on_action(move |_: &Submit, window, cx| {
                            match &next {
                                Some(next) => window.focus(&next.focus_handle(cx)),
                                None => press(cx),
                            }
                        })
                    });
                let checks = checks.into_iter().map(|(at, label, on)| {
                    let screen = self.screen.clone();
                    div().flex().child(
                        card_tick(
                            theme,
                            ElementId::from(("card-check", at)),
                            format!("card-check-{at}"),
                            on,
                            label,
                        )
                        .in_tab_order(theme)
                        .on_click(move |_, _, cx| {
                            screen.update(cx, |screen, cx| screen.toggle_check(at, cx));
                        }),
                    )
                });
                let keep = keep.map(|keep| {
                    let screen = self.screen.clone();
                    let tick = card_tick(
                        theme,
                        ElementId::from("card-keep"),
                        String::from("card-keep"),
                        keep.on,
                        (words().chat.keep_account)(&host),
                    )
                    .in_tab_order(theme)
                    .on_click(move |_, _, cx| {
                        screen.update(cx, |screen, cx| screen.toggle_keep(cx));
                    });
                    let id = keep.id.filter(|_| keep.on).map(|input| {
                        let press = press.clone();
                        card_field(
                            theme,
                            ElementId::from("card-keep-id"),
                            String::from("card-keep-id"),
                            String::from(words().chat.keep_id),
                            input,
                            window,
                            cx,
                        )
                        .on_action(move |_: &Submit, _, cx| press(cx))
                    });
                    div()
                        .flex()
                        .flex_col()
                        .gap_2()
                        .child(div().flex().child(tick))
                        .children(id)
                });
                let links: Vec<_> = links
                    .into_iter()
                    .map(|(at, label)| {
                        let screen = self.screen.clone();
                        div()
                            .id(("card-link", at))
                            .debug_selector(move || format!("card-link-{at}"))
                            .text_size(px(13.))
                            .line_height(px(18.))
                            .text_color(theme.muted)
                            .underline()
                            .cursor_pointer()
                            .hover(|link| link.text_color(theme.text))
                            .child(SharedString::from(label))
                            .in_tab_order(theme)
                            .on_click(move |_, _, cx| {
                                screen.update(cx, |screen, cx| screen.press_card(at, cx));
                            })
                    })
                    .collect();
                let press = self.screen.clone();
                let later = self.screen.clone();
                div()
                    .flex()
                    .child(
                        div()
                            .id(("fill-card", id))
                            .flex()
                            .flex_col()
                            .gap_3()
                            .w_full()
                            .max_w(px(FORM))
                            .p_5()
                            .rounded_xl()
                            .bg(theme.surface)
                            .border_t_1()
                            .border_color(theme.rim)
                            .shadow_md()
                            .child(
                                div()
                                    .flex()
                                    .flex_col()
                                    .child(
                                        div()
                                            .text_base()
                                            .line_height(px(24.))
                                            .font_weight(FontWeight::SEMIBOLD)
                                            .child(SharedString::from(title)),
                                    )
                                    .child(
                                        div()
                                            .text_xs()
                                            .text_color(theme.muted)
                                            .child(SharedString::from(host)),
                                    )
                                    .children(hint.map(|hint| {
                                        div().text_xs().text_color(theme.muted).child(prose(&hint))
                                    })),
                            )
                            .children(rows)
                            .children(checks)
                            .children(keep)
                            .children(
                                (!links.is_empty())
                                    .then(|| spaced::wrapping().gap_x_3().children(links)),
                            )
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .justify_end()
                                    .gap_2()
                                    .child(
                                        div()
                                            .id("card-later")
                                            .debug_selector(|| String::from("card-later"))
                                            .px_3()
                                            .py_1p5()
                                            .rounded_md()
                                            .text_xs()
                                            .text_color(theme.muted)
                                            .cursor_pointer()
                                            .hover(|later| {
                                                later.bg(theme.bubble).text_color(theme.text)
                                            })
                                            .child(words().chat.later)
                                            .in_tab_order(theme)
                                            .on_click(move |_, _, cx| {
                                                later
                                                    .update(cx, |screen, cx| screen.card_later(cx));
                                            }),
                                    )
                                    .child(
                                        card_button(theme, "card-submit", submit.1, true)
                                            .in_tab_order(theme)
                                            .on_click(move |_, _, cx| {
                                                press.update(cx, |screen, cx| {
                                                    screen.press_card(submit_at, cx);
                                                });
                                            }),
                                    ),
                            ),
                    )
                    .into_any_element()
            }
            CardShown::LogIn {
                site,
                accounts,
                chosen,
                host,
                path,
                trust,
                ..
            } => {
                let several = accounts.len() > 1;
                let choices = accounts.into_iter().enumerate().map(|(n, account)| {
                    let screen = self.screen.clone();
                    div()
                        .id(("card-account", n))
                        .debug_selector(move || format!("card-account-{n}"))
                        .flex()
                        .items_center()
                        .gap_2()
                        .when(several, |choice| {
                            choice
                                .cursor_pointer()
                                .child(radio(theme, n == chosen))
                                .in_tab_order(theme)
                                .on_click(move |_, _, cx| {
                                    screen.update(cx, |screen, cx| screen.choose_account(n, cx));
                                })
                        })
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .child(prose(&asked::log_in_account(&host, &site, &account))),
                        )
                });
                let (allow, decline, trusting) = (
                    self.screen.clone(),
                    self.screen.clone(),
                    self.screen.clone(),
                );
                div()
                    .flex()
                    .flex_col()
                    .gap_3()
                    .px_4()
                    .py_3()
                    .rounded_xl()
                    .bg(theme.warn_soft)
                    .border_t_1()
                    .border_color(theme.rim)
                    .shadow_sm()
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap_2()
                            .child(lock(theme, 16.).text_color(theme.text))
                            .child(
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .child(prose(&asked::log_in_title(&host, &site))),
                            ),
                    )
                    .child(
                        div()
                            .flex()
                            .gap_3()
                            .px_3()
                            .py_2()
                            .rounded_lg()
                            .bg(theme.surface)
                            .child(
                                div()
                                    .flex_none()
                                    .w(px(88.))
                                    .text_xs()
                                    .text_color(theme.muted)
                                    .child(if several {
                                        words().chat.choose_account
                                    } else {
                                        words().chat.account
                                    }),
                            )
                            .child(
                                div()
                                    .flex()
                                    .flex_col()
                                    .gap_1p5()
                                    .flex_1()
                                    .min_w_0()
                                    .children(choices),
                            ),
                    )
                    .child(div().text_xs().text_color(theme.muted).child(prose(
                        &asked::log_in_note(&called(Particle::Subject), &host, &path),
                    )))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap_2()
                            .child(
                                div()
                                    .id("card-trust")
                                    .debug_selector(|| String::from("card-trust"))
                                    .rounded_sm()
                                    .flex()
                                    .flex_1()
                                    .min_w_0()
                                    .items_center()
                                    .gap_2()
                                    .cursor_pointer()
                                    .text_xs()
                                    .text_color(theme.muted)
                                    .child(tick(theme, trust))
                                    .child(
                                        div()
                                            .flex_1()
                                            .min_w_0()
                                            .child(prose(words().chat.stop_asking)),
                                    )
                                    .in_tab_order(theme)
                                    .on_click(move |_, _, cx| {
                                        trusting.update(cx, |screen, cx| screen.toggle_trust(cx));
                                    }),
                            )
                            .child(
                                card_button(theme, "card-decline", words().chat.decline, false)
                                    .in_tab_order(theme)
                                    .on_click(move |_, _, cx| {
                                        decline
                                            .update(cx, |screen, cx| screen.allow_card(false, cx));
                                    }),
                            )
                            .child(
                                card_button(theme, "card-allow", words().chat.log_in, true)
                                    .in_tab_order(theme)
                                    .on_click(move |_, _, cx| {
                                        allow.update(cx, |screen, cx| screen.allow_card(true, cx));
                                    }),
                            ),
                    )
                    .into_any_element()
            }
        }
    }
}

fn card_button(
    theme: &Theme,
    id: &'static str,
    label: impl Into<SharedString>,
    primary: bool,
) -> Stateful<Div> {
    div()
        .id(id)
        .debug_selector(move || id.to_owned())
        .flex_none()
        .px_4()
        .py_1p5()
        .rounded_md()
        .cursor_pointer()
        .font_weight(FontWeight::SEMIBOLD)
        .when(primary, |button| {
            button
                .main_button(theme)
                .hover(|button| button.opacity(0.9))
        })
        .when(!primary, |button| {
            button
                .bg(theme.surface)
                .border_t_1()
                .border_color(theme.rim)
                .text_color(theme.text)
                .hover(|button| button.bg(theme.bubble))
        })
        .child(label.into())
}

pub(super) fn card_field(
    theme: &Theme,
    id: ElementId,
    selector: String,
    label: String,
    input: Entity<TextInput>,
    window: &Window,
    cx: &App,
) -> Div {
    let focus = input.focus_handle(cx);
    let focused = focus.is_focused(window);
    div()
        .flex()
        .flex_col()
        .gap_1()
        .child(
            div()
                .text_xs()
                .text_color(theme.muted)
                .child(SharedString::from(label)),
        )
        .child(
            div()
                .id(id)
                .debug_selector(move || selector)
                .px_3()
                .py_2()
                .rounded_md()
                .bg(theme.canvas)
                .border_1()
                .border_color(if focused {
                    theme.primary.into()
                } else {
                    gpui::transparent_black()
                })
                .cursor_text()
                .on_mouse_down(MouseButton::Left, move |_, window, cx| {
                    window.focus(&focus);
                    cx.stop_propagation();
                })
                .child(input),
        )
}

fn card_tick(
    theme: &Theme,
    id: ElementId,
    selector: String,
    on: bool,
    label: String,
) -> Stateful<Div> {
    div()
        .id(id)
        .debug_selector(move || selector)
        .rounded_sm()
        .flex()
        .items_center()
        .gap_2()
        .cursor_pointer()
        .text_size(px(13.))
        .line_height(px(18.))
        .child(tick(theme, on))
        .child(SharedString::from(label))
}

fn tick(theme: &Theme, on: bool) -> Div {
    div()
        .flex()
        .flex_none()
        .items_center()
        .justify_center()
        .size(px(16.))
        .rounded_sm()
        .text_size(px(11.))
        .font_weight(FontWeight::BOLD)
        .when(on, |tick| tick.main_button(theme).child("✓"))
        .when(!on, |tick| tick.bg(theme.bubble))
}

fn radio(theme: &Theme, on: bool) -> Div {
    div()
        .flex_none()
        .size(px(16.))
        .rounded_full()
        .when(on, |radio| {
            radio
                .border(px(5.))
                .border_color(theme.primary)
                .bg(theme.surface)
        })
        .when(!on, |radio| radio.bg(theme.bubble))
}

pub(super) enum BrowserAsk {
    Card(CardShown),
    Opened,
    Login {
        site: String,
        again: bool,
        name: Entity<TextInput>,
        secret: Entity<TextInput>,
    },
    Page {
        asked: SharedString,
        picture: Option<Arc<RenderImage>>,
    },
}

#[derive(Clone, Default, PartialEq)]
pub(super) struct CardKey {
    pub(super) kind: Option<&'static str>,
    asked: Option<SharedString>,
    login: Option<(String, bool)>,
}

impl CardKey {
    fn of(ask: Option<&BrowserAsk>) -> Self {
        match ask {
            None => Self::default(),
            Some(BrowserAsk::Card(CardShown::Fill { id, .. } | CardShown::LogIn { id, .. })) => {
                Self {
                    kind: Some("card"),
                    asked: Some(SharedString::from(id.to_string())),
                    login: None,
                }
            }
            Some(BrowserAsk::Opened) => Self {
                kind: Some("opened"),
                ..Self::default()
            },
            Some(BrowserAsk::Login { site, again, .. }) => Self {
                kind: Some("login"),
                asked: None,
                login: Some((site.clone(), *again)),
            },
            Some(BrowserAsk::Page { asked, .. }) => Self {
                kind: Some("page"),
                asked: Some(asked.clone()),
                login: None,
            },
        }
    }
}

const PREVIEW_EVERY: Duration = Duration::from_millis(500);
