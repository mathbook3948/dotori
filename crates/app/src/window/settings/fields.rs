//! Shared field parts: text fields, switches, segments and buttons.

use gpui::AnimationExt;
use gpui::App;
use gpui::Context;
use gpui::Div;
use gpui::Entity;
use gpui::Focusable;
use gpui::FontWeight;
use gpui::MouseButton;
use gpui::Pixels;
use gpui::SharedString;
use gpui::Window;
use gpui::div;
use gpui::prelude::*;
use gpui::px;
use gpui::relative;

use crate::window::form;
use crate::window::input::TextInput;
use crate::window::motion::SWITCH;
use crate::window::surface::SurfaceExt;
use crate::window::surface::framed;
use crate::window::surface::hairline;
use crate::window::theme::Theme;
use crate::window::tokens::FIELD_RADIUS;

use super::SettingsView;
use super::general::choice_width;

pub(in crate::window) fn switch(
    theme: &Theme,
    id: impl Into<SharedString>,
    on: bool,
    flipped: Option<usize>,
) -> gpui::Stateful<gpui::Div> {
    let to = if on { 1. } else { 0. };
    let (lit, surface) = (theme.primary, theme.surface);
    let drawn = move |inner: Div, at: f32| {
        inner
            .child(
                div()
                    .absolute()
                    .inset_0()
                    .rounded_full()
                    .bg(lit)
                    .opacity(at),
            )
            .child(
                div()
                    .absolute()
                    .top(px(2.))
                    .left(px(2. + KNOB_TRAVEL * at))
                    .size(px(18.))
                    .rounded_full()
                    .bg(surface)
                    .shadow_sm(),
            )
    };
    let inner = div().relative().size_full();
    let inner = match flipped {
        Some(moved) => inner
            .with_animation(("flip", moved), SWITCH.animation(), move |inner, t| {
                drawn(inner, (1. - to) + (2. * to - 1.) * t)
            })
            .into_any_element(),
        None => drawn(inner, to).into_any_element(),
    };
    let id: SharedString = id.into();
    div()
        .id(id.clone())
        .debug_selector(move || id.to_string())
        .flex_none()
        .w(px(40.))
        .h(px(22.))
        .rounded_full()
        .cursor_pointer()
        .bg(theme.line)
        .child(inner)
}

const KNOB_TRAVEL: f32 = 18.;

const TRACK_PADDING: f32 = 3.;

pub(super) const SEGMENT_PADDING: f32 = 20.;

pub(super) const SEGMENT_TEXT: f32 = 13.;

pub(super) fn typed_count(
    input: &Entity<TextInput>,
    largest: u32,
    cx: &App,
) -> Result<Option<u32>, ()> {
    let typed = input.read(cx).text().trim();
    if typed.is_empty() {
        return Ok(None);
    }
    typed
        .parse::<u32>()
        .ok()
        .filter(|count| (1..=largest).contains(count))
        .map(Some)
        .ok_or(())
}

pub(super) fn field(
    theme: &Theme,
    window: &Window,
    cx: &App,
    label: &'static str,
    notes: impl IntoIterator<Item = form::Note>,
    input: &Entity<TextInput>,
) -> Div {
    field_ringed(theme, window, cx, label, notes, input, false)
}

pub(super) fn field_ringed(
    theme: &Theme,
    window: &Window,
    cx: &App,
    label: &'static str,
    notes: impl IntoIterator<Item = form::Note>,
    input: &Entity<TextInput>,
    alarm: bool,
) -> Div {
    form::row(
        theme,
        label,
        field_box(theme, window, cx, input, alarm),
        notes,
    )
}

pub(super) fn masked_field(cx: &mut Context<SettingsView>) -> Entity<TextInput> {
    let input = cx.new(|cx| TextInput::masked("", cx));
    cx.observe(&input, |_, _, cx| cx.notify()).detach();
    input
}

pub(super) fn save_button(
    theme: &Theme,
    id: &'static str,
    label: &'static str,
) -> gpui::Stateful<Div> {
    div()
        .id(id)
        .debug_selector(move || String::from(id))
        .px_4()
        .py_2()
        .rounded_md()
        .main_button(theme)
        .cursor_pointer()
        .font_weight(FontWeight::SEMIBOLD)
        .hover(|button| button.opacity(0.9))
        .child(label)
}

pub(super) fn edit_actions(cancel: gpui::Stateful<Div>, save: gpui::Stateful<Div>) -> Div {
    div()
        .flex()
        .items_center()
        .justify_end()
        .gap_3()
        .pt_1()
        .child(cancel)
        .child(save)
}

pub(super) fn field_box(
    theme: &Theme,
    window: &Window,
    cx: &App,
    input: &Entity<TextInput>,
    alarm: bool,
) -> Div {
    let focus = input.focus_handle(cx);
    let ring = if alarm {
        Some(theme.danger.into())
    } else {
        (focus.is_focused(window) && window.is_window_active()).then(|| theme.primary.into())
    };
    let width = hairline(window);
    framed(
        ring,
        FIELD_RADIUS - width,
        width,
        div()
            .id(gpui::ElementId::View(input.entity_id()))
            .px_3()
            .py(px(form::FIELD_PADDING))
            .rounded(px(FIELD_RADIUS) - px(width))
            .bg(theme.canvas)
            .cursor_text()
            .on_mouse_down(MouseButton::Left, move |_, window, cx| {
                window.focus(&focus);
                cx.stop_propagation();
            })
            .child(input.clone()),
    )
}

pub(super) fn inline_field(
    theme: &Theme,
    window: &Window,
    cx: &App,
    input: &Entity<TextInput>,
    alarm: bool,
    min_height: Option<Pixels>,
) -> Div {
    let focus = input.focus_handle(cx);
    let ring = if alarm {
        Some(theme.danger.into())
    } else {
        (focus.is_focused(window) && window.is_window_active()).then(|| theme.primary.into())
    };
    let width = hairline(window);
    framed(
        ring,
        FIELD_RADIUS - width,
        width,
        div()
            .id(gpui::ElementId::View(input.entity_id()))
            .px_3()
            .py_1p5()
            .when_some(min_height, |field, height| field.min_h(height))
            .rounded(px(FIELD_RADIUS) - px(width))
            .bg(theme.canvas)
            .text_size(px(13.))
            .cursor_text()
            .on_mouse_down(MouseButton::Left, move |_, window, cx| {
                window.focus(&focus);
                cx.stop_propagation();
            })
            .child(input.clone()),
    )
}

pub(super) fn text_button(
    theme: &Theme,
    id: impl Into<SharedString>,
    text: impl Into<SharedString>,
) -> gpui::Stateful<Div> {
    let id = id.into();
    let selector = id.to_string();
    div()
        .id(id)
        .debug_selector(move || selector.clone())
        .flex_none()
        .px_2()
        .py_1()
        .rounded_md()
        .cursor_pointer()
        .text_xs()
        .text_color(theme.muted)
        .hover(|button| button.text_color(theme.text))
        .child(text.into())
}

pub(super) fn segment(
    theme: &Theme,
    id: String,
    label: SharedString,
    chosen: bool,
) -> gpui::Stateful<Div> {
    div()
        .id(SharedString::from(id.clone()))
        .debug_selector(move || id.clone())
        .flex_1()
        .min_w_0()
        .px(px(SEGMENT_PADDING))
        .py_1()
        .rounded(px(8.))
        .flex()
        .justify_center()
        .text_size(px(SEGMENT_TEXT))
        .cursor_pointer()
        .when(chosen, |segment| {
            segment
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(theme.text)
        })
        .when(!chosen, |segment| segment.text_color(theme.muted))
        .child(label)
}

impl SettingsView {
    pub(super) fn flipped(&self, switch: &'static str) -> Option<usize> {
        self.slides.get(switch).map(|(_, moved)| *moved)
    }

    pub(super) fn slid(&mut self, switch: &'static str, from: usize) {
        let (_, moved) = self.slides.get(switch).copied().unwrap_or_default();
        self.slides.insert(switch, (from, moved + 1));
    }

    pub(super) fn track(
        &self,
        theme: &Theme,
        window: &Window,
        switch: &'static str,
        chosen: usize,
        options: Vec<(SharedString, gpui::Stateful<Div>)>,
    ) -> Div {
        let count = options.len().max(1) as f32;
        let choice = choice_width(window, options.iter().map(|(label, _)| label.clone()));
        let options = options.into_iter().map(|(_, option)| option);
        let to = chosen as f32;
        let thumb = div()
            .absolute()
            .top_0()
            .bottom_0()
            .w(relative(1. / count))
            .left(relative(to / count))
            .rounded(px(8.))
            .raised(theme);
        let thumb = match self.slides.get(switch).copied() {
            Some((from, moved)) => {
                let from = from as f32;
                thumb
                    .with_animation((switch, moved), SWITCH.animation(), move |thumb, t| {
                        thumb.left(relative((from + (to - from) * t) / count))
                    })
                    .into_any_element()
            }
            None => thumb.into_any_element(),
        };
        div().flex().min_w_0().child(
            div()
                .w(px(choice * count + 2. * TRACK_PADDING))
                .max_w_full()
                .min_w_0()
                .p(px(TRACK_PADDING))
                .rounded(px(11.))
                .bg(theme.bubble)
                .child(
                    div()
                        .relative()
                        .grid()
                        .grid_cols(options.len().max(1) as u16)
                        .child(thumb)
                        .children(options),
                ),
        )
    }
}
