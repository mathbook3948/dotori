//! The chat window's drawer: the routines that run next, the facts dotori remembered lately, the
//! skills it kept and the way to the settings, on a sheet the menu button slides in from the
//! window's left edge. Each part's heading opens that part's own page, so a part with nothing in
//! it still shows its heading, with a line under it that says it holds nothing yet, and each row
//! opens its own thing on that page.

use gpui::App;
use gpui::ClickEvent;
use gpui::Context;
use gpui::Div;
use gpui::FocusHandle;
use gpui::FontWeight;
use gpui::KeyDownEvent;
use gpui::MouseButton;
use gpui::SharedString;
use gpui::Window;
use gpui::div;
use gpui::prelude::*;
use gpui::svg;

use crate::home::Home;
use crate::routines::Routines;
use crate::settings::pages::Pages;
use crate::skills::Skills;
use crate::usage::Usage;
use crate::window::chat::ChatView;
use crate::window::chrome::Frame;
use crate::window::focus::FocusExt;
use crate::window::focus::TabStopExt;
use crate::window::icons::CHEVRON_RIGHT_ICON;
use crate::window::icons::CLOCK_ICON;
use crate::window::icons::MENU_ICON;
use crate::window::icons::NOTEBOOK_ICON;
use crate::window::icons::SETTINGS_ICON;
use crate::window::icons::SKILL_ICON;
use crate::window::kept::Kept;
use crate::window::kept::Opening;
use crate::window::line::line;
use crate::window::memory;
use crate::window::parts::inked_icon_button;
use crate::window::surface::SurfaceExt;
use crate::window::theme::Theme;
use crate::window::tokens::DRAWER;
use crate::window::wheel::Wheels;
use crate::worded::drawer::Held;
use crate::worded::drawer::Keeper;
use crate::worded::drawer::worded;
use crate::words::words;
use dotori_link::window::Glimpse;
use gpui::px;

const SMALL: (f32, f32) = (13., 18.);
const CAPTION: (f32, f32) = (12., 16.);
const GAP: f32 = 16.;
const PAD: f32 = 8.;
const ROW_GAP: f32 = 6.;
const SMALL_ICON: f32 = 13.;
const ROW_LEFT_PAD: f32 = PAD + SMALL_ICON + ROW_GAP;
const ROW_PAD: f32 = 6.;
const XS: f32 = 4.;
const EMPTY_PAD: f32 = 12.;
const MD: f32 = 8.;
const XL: f32 = 16.;

/// What reads the drawer of the home at `home`, on the memory the windows share.
pub(crate) fn keeper(home: &Home, cx: &mut App) -> Keeper {
    Keeper::new(
        Routines::of(home),
        memory::shared(home, cx),
        Skills::of(home),
        Usage::of(home),
        Pages::new(home),
        home.site_icons(),
        home.record(),
    )
    .with_topics(crate::topics::Topics::of(home))
}

struct Entry {
    title: String,
    caption: Option<String>,
    opening: Opening,
}

/// The drawer: topics, what dotori holds, and the way to the settings, on a `surface` sheet that
/// slides in from the window's left edge over a `scrim`, `shown` of the way out. A press on the
/// scrim or Escape closes it.
#[expect(
    clippy::too_many_arguments,
    reason = "drawer renders the sheet from ChatView's split fields"
)]
pub(crate) fn drawer(
    topics: Div,
    held: &Held,
    wheels: &Wheels,
    theme: &Theme,
    frame: Frame,
    shown: f32,
    focus: &FocusHandle,
    cx: &mut Context<ChatView>,
) -> Div {
    let all = &words().chat;
    let glance = worded(held);
    let entries = |rows: Vec<Glimpse>, opening: fn(String) -> Opening| -> Vec<Entry> {
        rows.into_iter()
            .map(|row| Entry {
                title: row.title,
                caption: row.under,
                opening: opening(row.id),
            })
            .collect()
    };
    let sections = [
        section(
            theme,
            ("side-routines", CLOCK_ICON, all.side_routines),
            Kept::Routines,
            words().routines.empty,
            entries(glance.coming, Opening::Routine),
            cx,
        ),
        section(
            theme,
            ("side-memory", NOTEBOOK_ICON, all.side_remembered),
            Kept::Memory,
            words().memory.empty,
            entries(glance.learned, Opening::Fact),
            cx,
        ),
        section(
            theme,
            ("side-skills", SKILL_ICON, all.side_skills),
            Kept::Skills,
            words().skills.empty,
            entries(glance.changed, Opening::Skill),
            cx,
        ),
    ];
    let settings = div()
        .id("side-settings")
        .debug_selector(|| String::from("side-settings"))
        .flex()
        .flex_none()
        .items_center()
        .gap(px(6.))
        .px(px(PAD))
        .py(px(6.))
        .rounded(px(MD))
        .cursor_pointer()
        .text_size(px(SMALL.0))
        .line_height(px(SMALL.1))
        .hover(|row| row.bg(theme.bubble))
        .child(
            svg()
                .path(SETTINGS_ICON)
                .flex_none()
                .size(px(13.))
                .text_color(theme.muted),
        )
        .child(words().common.settings)
        .in_tab_order(theme)
        .on_click(cx.listener(|view, _, window, cx| view.open_settings(None, window, cx)));
    let sheet = div()
        .id("side")
        .debug_selector(|| String::from("side"))
        .occlude()
        .absolute()
        .top_0()
        .bottom_0()
        .left(px(-DRAWER * (1. - shown)))
        .w(px(DRAWER))
        .flex()
        .flex_col()
        .rounded_tr(px(XL))
        .rounded_br(px(XL))
        .bg(theme.surface)
        .lifted(theme)
        .track_focus(focus)
        .holds_tabs(focus)
        .on_key_down(cx.listener(|view, event: &KeyDownEvent, _, cx| {
            if event.keystroke.key == "escape" {
                view.shut_drawer(cx);
                cx.stop_propagation();
            }
        }))
        .child(frame.bare().strip(theme, div(), div()))
        .child(
            wheels
                .scroller("side-parts")
                .flex_1()
                .min_h_0()
                .px(px(PAD))
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .gap(px(GAP))
                        .child(topics)
                        .children(sections),
                ),
        )
        .child(div().p(px(PAD)).child(settings));
    div()
        .absolute()
        .inset_0()
        .child(
            div()
                .id("side-scrim")
                .debug_selector(|| String::from("side-scrim"))
                .occlude()
                .absolute()
                .inset_0()
                .bg(theme.scrim)
                .opacity(shown)
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(|view, _, _, cx| view.shut_drawer(cx)),
                ),
        )
        .child(sheet)
}

/// The button that opens the drawer: an icon button whose icon is in `text`, tinted in `primary`
/// when another topic has unread activity.
pub(crate) fn menu_button(
    unread: bool,
    theme: &Theme,
    cx: &mut Context<ChatView>,
) -> impl IntoElement + use<> {
    let ink = if unread { theme.primary } else { theme.text };
    let button = inked_icon_button("menu", MENU_ICON, words().chat.menu, ink, theme)
        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
        .in_tab_order(theme)
        .on_click(cx.listener(|view, _, window, cx| view.open_drawer(window, cx)));
    div()
        .flex()
        .items_center()
        .when(unread, |wrap| {
            wrap.debug_selector(|| String::from("topic-unread"))
        })
        .child(button)
}

fn section(
    theme: &Theme,
    (id, icon, heading): (&'static str, &'static str, &'static str),
    page: Kept,
    empty: &'static str,
    rows: Vec<Entry>,
    cx: &mut Context<ChatView>,
) -> Div {
    let open = |opening: Opening| {
        move |view: &mut ChatView,
              _: &ClickEvent,
              window: &mut Window,
              cx: &mut Context<ChatView>| { view.open_kept(opening.clone(), window, cx) }
    };
    let title = div()
        .id(id)
        .debug_selector(move || id.to_owned())
        .flex()
        .items_center()
        .gap(px(ROW_GAP))
        .px(px(PAD))
        .py(px(4.))
        .rounded(px(MD))
        .cursor_pointer()
        .text_xs()
        .font_weight(FontWeight::MEDIUM)
        .text_color(theme.muted)
        .hover(|title| title.bg(theme.bubble))
        .child(
            svg()
                .path(icon)
                .flex_none()
                .size(px(SMALL_ICON))
                .text_color(theme.muted),
        )
        .child(div().flex_1().min_w_0().child(heading))
        .child(
            svg()
                .path(CHEVRON_RIGHT_ICON)
                .flex_none()
                .size(px(12.))
                .text_color(theme.muted),
        )
        .in_tab_order(theme)
        .on_click(cx.listener(open(Opening::Page(page))));
    let nothing = rows.is_empty().then(|| {
        div()
            .debug_selector(move || format!("{id}-empty"))
            .pl(px(ROW_LEFT_PAD))
            .pr(px(PAD))
            .py(px(EMPTY_PAD))
            .text_size(px(SMALL.0))
            .line_height(px(SMALL.1))
            .text_color(theme.muted)
            .child(
                div()
                    .debug_selector(move || format!("{id}-empty-label"))
                    .child(empty),
            )
    });
    let rows = rows.into_iter().enumerate().map(|(n, entry)| {
        div()
            .id(SharedString::from(format!("{id}-{n}")))
            .debug_selector(move || format!("{id}-{n}"))
            .flex()
            .flex_col()
            .min_w_0()
            .pl(px(ROW_LEFT_PAD))
            .pr(px(PAD))
            .py(px(ROW_PAD))
            .rounded(px(MD))
            .cursor_pointer()
            .hover(|row| row.bg(theme.bubble))
            .child(
                div()
                    .debug_selector(move || format!("{id}-{n}-label"))
                    .min_w_0()
                    .text_size(px(SMALL.0))
                    .line_height(px(SMALL.1))
                    .child(line(entry.title)),
            )
            .children(entry.caption.map(|caption| {
                div()
                    .min_w_0()
                    .text_size(px(CAPTION.0))
                    .line_height(px(CAPTION.1))
                    .text_color(theme.muted)
                    .child(line(caption))
            }))
            .in_tab_order(theme)
            .on_click(cx.listener(open(entry.opening)))
    });
    div()
        .flex()
        .flex_col()
        .child(title)
        .children(nothing)
        .child(div().flex().flex_col().gap(px(XS)).children(rows))
}

#[cfg(test)]
#[path = "side.test.rs"]
mod tests;
