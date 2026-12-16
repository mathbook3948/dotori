//! The scrolled column of a conversation. Only the items in sight, and a margin around them, are
//! built and laid out in a frame, so a frame costs the same however long the conversation grows.
//! The rest keep the height they had when last measured.

use std::cell::Cell;

use crate::window::zoom::pt;
use gpui::Bounds;
use gpui::ListAlignment;
use gpui::ListOffset;
use gpui::ListState;
use gpui::Pixels;
use gpui::Point;
use gpui::Size;
use gpui::point;

const MARGIN: f32 = 800.;

/// What an item of the column is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Item {
    Top,
    Line(usize),
    Card,
    Bottom,
}

/// Where a conversation's column is scrolled, given in the terms of a scrolled box: the offset
/// runs from zero at the top down to minus the farthest it can go. The column holds a top spacer,
/// the lines, a card when one shows, and a bottom spacer, in that order.
pub(crate) struct Feed {
    list: ListState,
    lines: Cell<usize>,
    card: Cell<bool>,
    to_end: Cell<bool>,
}

impl Feed {
    pub(crate) fn new() -> Self {
        Self {
            list: ListState::new(2, ListAlignment::Top, pt(MARGIN)),
            lines: Cell::new(0),
            card: Cell::new(false),
            to_end: Cell::new(false),
        }
    }

    /// The state the list element draws from.
    pub(crate) fn list(&self) -> ListState {
        self.list.clone()
    }

    /// The number of items in the column.
    pub(crate) fn items(&self) -> usize {
        self.lines.get() + 2 + usize::from(self.card.get())
    }

    /// What item `n` of the column is.
    pub(crate) fn item(&self, n: usize) -> Item {
        let lines = self.lines.get();
        match n {
            0 => Item::Top,
            n if n <= lines => Item::Line(n - 1),
            n if n == lines + 1 && self.card.get() => Item::Card,
            _ => Item::Bottom,
        }
    }

    /// Takes the lines and the card the column holds now. Lines are only added at the end, before
    /// the card, so the items already measured keep their heights and the place in sight stays.
    /// A scroll to the end asked for before lands after what is taken here.
    pub(crate) fn hold(&self, lines: usize, card: bool) {
        let had = self.lines.replace(lines);
        if lines < had {
            self.list.reset(self.items());
        } else if lines > had {
            self.list.splice(had + 1..had + 1, lines - had);
        }
        let end = lines + 1;
        match (self.card.replace(card), card) {
            (false, true) => self.list.splice(end..end, 1),
            (true, false) => self.list.splice(end..end + 1, 0),
            _ => {}
        }
        if self.to_end.take() {
            self.list.scroll_to(ListOffset {
                item_ix: self.items(),
                offset_in_item: pt(0.),
            });
        }
    }

    /// Forgets every line and the heights measured, for a conversation that starts over.
    pub(crate) fn forget(&self) {
        self.lines.set(0);
        self.card.set(false);
        self.list.reset(2);
    }

    /// Scrolls to the end once the column is next laid out.
    pub(crate) fn scroll_to_bottom(&self) {
        self.to_end.set(true);
    }

    /// Scrolls so line `n` starts `above` below the top of the view.
    pub(crate) fn show_line(&self, n: usize, above: Pixels) {
        self.list.scroll_to(ListOffset {
            item_ix: n + 1,
            offset_in_item: pt(0.),
        });
        self.list.scroll_by(-above);
    }

    /// Scrolls down by `distance`, or up when it is negative, from the item in sight at the top,
    /// so items above that are measured since do not move where it lands.
    pub(crate) fn scroll_by(&self, distance: Pixels) {
        self.list.scroll_by(distance);
    }

    pub(crate) fn offset(&self) -> Point<Pixels> {
        self.list.scroll_px_offset_for_scrollbar()
    }

    pub(crate) fn max_offset(&self) -> Size<Pixels> {
        self.list.max_offset_for_scrollbar()
    }

    pub(crate) fn set_offset(&self, offset: Point<Pixels>) {
        self.list
            .set_offset_from_scrollbar(point(pt(0.), offset.y.min(pt(0.))));
    }

    /// The box the column shows through, as it was last laid out.
    pub(crate) fn bounds(&self) -> Bounds<Pixels> {
        self.list.viewport_bounds()
    }

    /// Whether the column has been laid out yet.
    pub(crate) fn laid_out(&self) -> bool {
        self.bounds().size.height > pt(0.)
    }

    /// Where item `n` is, while it is in sight or below it and measured.
    pub(crate) fn bounds_for_item(&self, n: usize) -> Option<Bounds<Pixels>> {
        self.list.bounds_for_item(n)
    }
}

#[cfg(test)]
#[path = "feed.test.rs"]
mod tests;
