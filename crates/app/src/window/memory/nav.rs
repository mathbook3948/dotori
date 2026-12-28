//! The list at the left of the memory page: the newest facts, and the parts of the owner's life
//! that hold any, each with how many.

use dotori_memory::Area;
use gpui::AnyElement;
use gpui::Context;
use gpui::Div;
use gpui::FontWeight;
use gpui::div;
use gpui::prelude::*;
use gpui::px;

use crate::window::focus::TabStopExt;
use crate::window::icons::BAG_ICON;
use crate::window::icons::CARD_ICON;
use crate::window::icons::CLOCK_ICON;
use crate::window::icons::CODE_ICON;
use crate::window::icons::HOUSE_ICON;
use crate::window::icons::MORE_ICON;
use crate::window::icons::PERSON_ICON;
use crate::window::icons::SCREEN_ICON;
use crate::window::line::line;
use crate::window::pages::nav_item;
use crate::window::theme::Theme;
use crate::window::tokens::SIDEBAR;
use crate::worded::memory::area_name;
use crate::words::words;

use super::MemoryView;
use super::Shown;

fn look(area: Area) -> (&'static str, &'static str) {
    match area {
        Area::Work => ("memory-work", BAG_ICON),
        Area::Projects => ("memory-projects", CODE_ICON),
        Area::People => ("memory-people", PERSON_ICON),
        Area::Life => ("memory-life", HOUSE_ICON),
        Area::Money => ("memory-money", CARD_ICON),
        Area::Devices => ("memory-devices", SCREEN_ICON),
        Area::Other => ("memory-other", MORE_ICON),
    }
}

fn label(theme: &Theme, name: &'static str, count: Option<usize>) -> Div {
    div()
        .flex_1()
        .min_w_0()
        .flex()
        .items_center()
        .gap_2()
        .child(div().flex_1().min_w_0().flex().child(line(name)))
        .children(count.map(|count| {
            div()
                .flex_none()
                .text_xs()
                .font_weight(FontWeight::NORMAL)
                .text_color(theme.muted)
                .child(count.to_string())
        }))
}

impl MemoryView {
    /// The list of the parts, for the left of the card. There is none while dotori remembers
    /// nothing.
    pub(crate) fn nav(&self, theme: &Theme, cx: &mut Context<Self>) -> Option<AnyElement> {
        if self.remembers_nothing() {
            return None;
        }
        let chosen = |shown: Shown| self.found.is_none() && self.shown == shown;
        let recent = nav_item(
            theme,
            "memory-recent",
            CLOCK_ICON,
            label(theme, words().memory.recent, None),
            chosen(Shown::Recent),
        )
        .debug_selector(|| String::from("memory-recent"))
        .in_tab_order(theme)
        .on_click(cx.listener(|view, _, _, cx| view.turn(Shown::Recent, cx)));
        let mut areas = div().flex().flex_col().gap(px(2.)).pt_3();
        for chapter in &self.book.chapters {
            let shown = Shown::Of(chapter.area);
            let (id, icon) = look(chapter.area);
            areas = areas.child(
                nav_item(
                    theme,
                    id,
                    icon,
                    label(theme, area_name(chapter.area), Some(chapter.count())),
                    chosen(shown),
                )
                .debug_selector(move || String::from(id))
                .in_tab_order(theme)
                .on_click(cx.listener(move |view, _, _, cx| view.turn(shown, cx))),
            );
        }
        Some(
            self.wheels
                .scroller("memory-nav")
                .flex_none()
                .w(px(SIDEBAR))
                .h_full()
                .px_3()
                .pt(px(24.))
                .pb_4()
                .border_r_1()
                .border_color(theme.line)
                .child(div().flex().flex_col().child(recent).child(areas))
                .into_any_element(),
        )
    }
}
