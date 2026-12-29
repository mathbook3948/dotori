//! The pickers a page opens: the options of a select, a typed value for date, time and color
//! fields, the OS file chooser for a file input, and the page's alert, confirm and prompt while
//! the owner holds the browser.

use dotori_link::screen::ScreenLine;
use gpui::AnyElement;
use gpui::Context;
use gpui::Focusable;
use gpui::FontWeight;
use gpui::MouseButton;
use gpui::SharedString;
use gpui::div;
use gpui::prelude::*;
use gpui::px;
use serde_json::Value;
use serde_json::json;

use crate::window::focus::TabStopExt;
use crate::window::input::TextInput;
use crate::window::pick;
use crate::window::pick::Ask;
use crate::window::surface::SurfaceExt;
use crate::window::theme::Theme;
use crate::words::words;

use super::Mode;
use super::ScreenView;

impl ScreenView {
    pub(super) fn open_picker(&mut self, picker: Option<&Value>, cx: &mut Context<Self>) {
        self.typed = None;
        let Some(picker) = picker else {
            return;
        };
        match picker.get("kind").and_then(Value::as_str) {
            Some("value") => {
                let now = picker
                    .get("value")
                    .and_then(Value::as_str)
                    .unwrap_or_default()
                    .to_owned();
                let hint = match picker.get("type").and_then(Value::as_str) {
                    Some("date") => "2026-11-23",
                    Some("time") => "14:30",
                    Some("datetime-local") => "2026-11-23T14:30",
                    Some("month") => "2026-11",
                    Some("week") => "2026-W48",
                    _ => "#8b5a2b",
                };
                self.typed = Some(cx.new(|cx| {
                    let mut input = TextInput::new(hint, cx);
                    input.set_text(&now, cx);
                    input
                }));
            }
            Some("dialog") if picker.get("type").and_then(Value::as_str) == Some("prompt") => {
                let now = picker
                    .get("value")
                    .and_then(Value::as_str)
                    .unwrap_or_default()
                    .to_owned();
                self.typed = Some(cx.new(|cx| {
                    let mut input = TextInput::new("", cx);
                    input.set_text(&now, cx);
                    input
                }));
            }
            Some("files") if self.mode == Mode::Owner => {
                self.prompted = true;
                let multiple = picker
                    .get("multiple")
                    .and_then(Value::as_bool)
                    .unwrap_or(false);
                let ask = || Ask {
                    title: Some(words().screen.upload_prompt),
                    near: None,
                    many: multiple,
                };
                let over = self.drawn_in.and_then(|drawn_in| {
                    cx.update_window(drawn_in, |_, window, _| pick::files(ask(), Some(window)))
                        .ok()
                });
                let chosen = over.unwrap_or_else(|| pick::files(ask(), None));
                cx.spawn(async move |view, cx| {
                    let files: Vec<String> = chosen
                        .await
                        .iter()
                        .map(|path| path.display().to_string())
                        .collect();
                    let _ = view.update(cx, |view, _| {
                        if files.is_empty() {
                            view.say(ScreenLine::Pick.line(json!({ "cancel": true })));
                        } else {
                            view.say(ScreenLine::Pick.line(json!({ "files": files })));
                        }
                    });
                })
                .detach();
            }
            _ => {}
        }
    }

    pub(super) fn pick(&mut self, chosen: Value, cx: &mut Context<Self>) {
        self.say(ScreenLine::Pick.line(json!({ "value": chosen })));
        self.picker = None;
        self.typed = None;
        cx.notify();
    }

    fn answer_dialog(&mut self, accept: bool, cx: &mut Context<Self>) {
        let mut answer = json!({ "accept": accept });
        if accept && let Some(typed) = &self.typed {
            answer["text"] = json!(typed.read(cx).text());
        }
        self.say(ScreenLine::Pick.line(answer));
        self.picker = None;
        self.typed = None;
        cx.notify();
    }

    fn dialog_body(&self, picker: &Value, theme: &Theme, cx: &mut Context<Self>) -> AnyElement {
        let message = picker
            .get("message")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_owned();
        let asks = picker.get("type").and_then(Value::as_str) != Some("alert");
        div()
            .flex()
            .flex_col()
            .gap_2()
            .child(div().child(SharedString::from(message)))
            .when_some(self.typed.clone(), |body, typed| {
                body.child(
                    div()
                        .id("typed")
                        .px_3()
                        .py_1p5()
                        .rounded_lg()
                        .bg(theme.canvas)
                        .border_1()
                        .border_color(theme.line)
                        .cursor_text()
                        .on_mouse_down(
                            MouseButton::Left,
                            cx.listener(|view, _, window, cx| {
                                if let Some(typed) = &view.typed {
                                    window.focus(&typed.focus_handle(cx), cx);
                                }
                                cx.stop_propagation();
                            }),
                        )
                        .child(typed),
                )
            })
            .child(
                div()
                    .flex()
                    .justify_end()
                    .gap_2()
                    .when(asks, |row| {
                        row.child(
                            div()
                                .id("refuse")
                                .debug_selector(|| String::from("refuse"))
                                .px_3()
                                .py_1p5()
                                .rounded_lg()
                                .cursor_pointer()
                                .hover(|button| button.bg(theme.canvas))
                                .child(words().screen.cancel)
                                .in_tab_order(theme)
                                .on_click(
                                    cx.listener(|view, _, _, cx| view.answer_dialog(false, cx)),
                                ),
                        )
                    })
                    .child(
                        div()
                            .id("accept")
                            .debug_selector(|| String::from("accept"))
                            .px_3()
                            .py_1p5()
                            .rounded_lg()
                            .cursor_pointer()
                            .main_button(theme)
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(words().screen.ok)
                            .in_tab_order(theme)
                            .on_click(cx.listener(|view, _, _, cx| view.answer_dialog(true, cx))),
                    ),
            )
            .into_any_element()
    }

    pub(super) fn picker_card(&self, theme: &Theme, cx: &mut Context<Self>) -> Option<AnyElement> {
        let picker = self.picker.as_ref()?;
        let kind = picker.get("kind").and_then(Value::as_str)?;
        let title = match kind {
            "select" => words().screen.select_title,
            "value" => words().screen.value_title,
            "dialog" => words().screen.dialog_title,
            _ => words().screen.files_title,
        };
        let body = match kind {
            "dialog" => self.dialog_body(picker, theme, cx),
            "select" => {
                let selected = picker.get("selected").and_then(Value::as_i64).unwrap_or(-1);
                let options = picker
                    .get("options")
                    .and_then(Value::as_array)
                    .cloned()
                    .unwrap_or_default();
                self.wheels
                    .scroller("options")
                    .max_h(px(260.))
                    .children(options.into_iter().enumerate().map(|(index, option)| {
                        let label = option
                            .get("label")
                            .and_then(Value::as_str)
                            .unwrap_or_default()
                            .to_owned();
                        let disabled = option
                            .get("disabled")
                            .and_then(Value::as_bool)
                            .unwrap_or(false);
                        let chosen = index as i64 == selected;
                        div()
                            .id(("option", index))
                            .px_3()
                            .py_1p5()
                            .rounded_md()
                            .when(chosen, |row| {
                                row.bg(theme.canvas).font_weight(FontWeight::SEMIBOLD)
                            })
                            .when(disabled, |row| row.text_color(theme.muted))
                            .when(!disabled, |row| {
                                row.cursor_pointer()
                                    .hover(|row| row.bg(theme.canvas))
                                    .in_tab_order(theme)
                                    .on_click(cx.listener(move |view, _, _, cx| {
                                        view.pick(json!(index), cx)
                                    }))
                            })
                            .child(SharedString::from(label))
                    }))
                    .into_any_element()
            }
            "value" => div()
                .flex()
                .items_center()
                .gap_2()
                .child(
                    div()
                        .id("typed")
                        .flex_1()
                        .px_3()
                        .py_1p5()
                        .rounded_lg()
                        .bg(theme.canvas)
                        .border_1()
                        .border_color(theme.line)
                        .cursor_text()
                        .on_mouse_down(
                            MouseButton::Left,
                            cx.listener(|view, _, window, cx| {
                                if let Some(typed) = &view.typed {
                                    window.focus(&typed.focus_handle(cx), cx);
                                }
                                cx.stop_propagation();
                            }),
                        )
                        .children(self.typed.clone()),
                )
                .child(
                    div()
                        .id("put")
                        .px_3()
                        .py_1p5()
                        .rounded_lg()
                        .cursor_pointer()
                        .main_button(theme)
                        .font_weight(FontWeight::SEMIBOLD)
                        .child(words().screen.put)
                        .in_tab_order(theme)
                        .on_click(cx.listener(|view, _, _, cx| {
                            let text = view
                                .typed
                                .as_ref()
                                .map(|typed| typed.read(cx).text().to_owned())
                                .unwrap_or_default();
                            view.pick(json!(text), cx);
                        })),
                )
                .into_any_element(),
            _ => div()
                .text_color(theme.muted)
                .child(if self.mode == Mode::Owner {
                    words().screen.files_owner
                } else {
                    words().screen.files_agent
                })
                .into_any_element(),
        };
        Some(
            div()
                .id("picker")
                .occlude()
                .absolute()
                .top(px(16.))
                .left(px(16.))
                .right(px(16.))
                .flex()
                .flex_col()
                .gap_2()
                .p_3()
                .rounded_xl()
                .bg(theme.surface)
                .border_1()
                .border_color(theme.line)
                .shadow_lg()
                .child(
                    div()
                        .flex()
                        .items_center()
                        .child(
                            div()
                                .flex_1()
                                .font_weight(FontWeight::SEMIBOLD)
                                .child(title),
                        )
                        .child(
                            div()
                                .id("cancel-pick")
                                .px_2()
                                .py_0p5()
                                .rounded_md()
                                .cursor_pointer()
                                .text_xs()
                                .text_color(theme.muted)
                                .hover(|cancel| cancel.bg(theme.canvas))
                                .child(words().screen.close)
                                .in_tab_order(theme)
                                .on_click(cx.listener(|view, _, _, cx| {
                                    view.say(ScreenLine::Pick.line(json!({ "cancel": true })));
                                    view.picker = None;
                                    view.typed = None;
                                    cx.notify();
                                })),
                        ),
                )
                .child(body)
                .into_any_element(),
        )
    }
}
