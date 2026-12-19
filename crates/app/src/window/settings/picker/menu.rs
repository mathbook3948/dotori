//! Drawing a picker and its open menu: the shown value, the rows, where the menu sits in the
//! window, and the menu of actions.

use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;

use gpui::AnyElement;
use gpui::Bounds;
use gpui::Corner;
use gpui::Div;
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

use crate::window::focus::TabStopExt;
use crate::window::icons::CHECK_ICON;
use crate::window::icons::CHEVRON_ICON;
use crate::window::icons::SEARCH_ICON;
use crate::window::input::Down;
use crate::window::input::Submit;
use crate::window::input::Up;
use crate::window::line::line;
use crate::window::parts::tip;
use crate::window::skeleton::Awaited;
use crate::window::skeleton::Skeleton;
use crate::window::surface::SurfaceExt;
use crate::window::surface::framed;
use crate::window::surface::hairline;
use crate::window::theme::Theme;
use crate::window::wheel::scroller;
use crate::words::words;

use super::super::SettingsView;
use super::Picker;
use super::ROWS_SHOWN;
use super::Sits;
use super::names_models;

const ROW: f32 = 38.;
const SHOWN_SKELETON: f32 = 96.;
const DETAILED_ROW: f32 = 56.;
const DETAILED_WIDTH: f32 = 320.;
const MENU_EDGE: f32 = 4.;
const GAP: f32 = 4.;
const WINDOW_EDGE: f32 = 8.;

/// Where each picker was drawn last, so its list opens next to it.
#[derive(Clone, Default)]
pub(in crate::window::settings) struct Drawn(Rc<RefCell<HashMap<&'static str, Bounds<Pixels>>>>);

impl Drawn {
    pub(in crate::window::settings) fn at(&self, id: &'static str) -> Option<Bounds<Pixels>> {
        self.0.borrow().get(id).copied()
    }

    /// A canvas over the element it sits in, which notes where that element was drawn.
    pub(in crate::window::settings) fn note(&self, id: &'static str) -> impl IntoElement {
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
pub(in crate::window::settings) struct Action {
    id: &'static str,
    label: &'static str,
    detail: Option<&'static str>,
    icon: Option<&'static str>,
    act: fn(&mut SettingsView, &mut Context<SettingsView>),
}

impl Action {
    pub(in crate::window::settings) fn new(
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

    pub(in crate::window::settings) fn with_detail(mut self, detail: &'static str) -> Self {
        self.detail = Some(detail);
        self
    }

    pub(in crate::window::settings) fn with_icon(mut self, icon: &'static str) -> Self {
        self.icon = Some(icon);
        self
    }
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

impl SettingsView {
    pub(super) fn picker(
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
            Sits::Settings => (super::super::FIELD_RADIUS, false),
            Sits::Onboarding { alarm } => (super::super::onboarding::FIELD, alarm),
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
            .rounded(px(radius) - px(width))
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
                trigger.h(px(42.) - px(2. * width)).px_3p5()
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
            Sits::Settings => super::super::FIELD_RADIUS,
            Sits::Onboarding { .. } => super::super::onboarding::FIELD,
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
                            scroller(
                                SharedString::from(format!("{id}-list")),
                                &self.picker_scroll,
                            )
                            .max_h(rows_tall)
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
    pub(in crate::window::settings) fn actions_menu(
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
            super::super::onboarding::FIELD
        } else {
            super::super::FIELD_RADIUS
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
}
