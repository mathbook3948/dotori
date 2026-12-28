//! The scrolled column of a conversation. Only the items in sight, and a margin around them, are
//! built and laid out in a frame, so a frame costs the same however long the conversation grows.
//! The rest keep the height they had when last measured.

use std::cell::Cell;

use gpui::Bounds;
use gpui::ListAlignment;
use gpui::ListOffset;
use gpui::ListState;
use gpui::Pixels;
use gpui::Point;
use gpui::Size;
use gpui::px;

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
    landing: Cell<Option<Landing>>,
}

#[derive(Clone, Copy, Debug)]
enum Landing {
    /// The next frame draws the line this far below the top, with nothing drawn over it, and
    /// measures the lines over it.
    Asked(Pixels),
    /// The lines over it are measured, so the place can be told from them and they are drawn too.
    Drawn(Pixels),
}

impl Feed {
    pub(crate) fn new() -> Self {
        Self {
            list: ListState::new(2, ListAlignment::Top, px(MARGIN)),
            lines: Cell::new(0),
            card: Cell::new(false),
            to_end: Cell::new(false),
            landing: Cell::new(None),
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
                offset_in_item: px(0.),
            });
        }
        self.settle();
    }

    /// Whether line `n` is out of sight: over the view, of which the first `above` is covered,
    /// or with `below`, under it too.
    pub(crate) fn out_of_sight(&self, n: usize, above: Pixels, below: bool) -> bool {
        let view = self.list.viewport_bounds();
        let item = n + 1;
        match self.list.bounds_for_item(item) {
            Some(line) => {
                line.bottom() <= view.top() + above || (below && line.top() >= view.bottom())
            }
            None => {
                below
                    || (item + 1..self.items()).any(|later| {
                        self.list
                            .bounds_for_item(later)
                            .is_some_and(|line| line.top() < view.bottom())
                    })
            }
        }
    }

    /// Takes `more` lines that go before all the others, leaving the place in sight where it is.
    pub(crate) fn put_before(&self, more: usize) {
        if more == 0 {
            return;
        }
        let first = 1;
        let top = self.top();
        let above = self
            .bounds_for_item(first)
            .map(|line| line.top() - self.bounds().top())
            .filter(|_| top < first);
        self.lines.set(self.lines.get() + more);
        self.list.splice(first..first, more);
        if let Some(above) = above {
            self.land(first + more, above);
        } else if top > first {
            self.list.splice(first + more..first + more + 1, 1);
        }
    }

    /// The item at the top of the view.
    pub(crate) fn top(&self) -> usize {
        self.list.logical_scroll_top().item_ix
    }

    /// Whether the end of the column is in sight.
    pub(crate) fn at_end(&self) -> bool {
        self.bounds_for_item(self.items() - 1)
            .is_some_and(|end| end.bottom() <= self.bounds().bottom() + px(1.))
    }

    /// Whether the column needs one more frame to finish a move to a line.
    pub(crate) fn landing(&self) -> bool {
        self.landing.get().is_some()
    }

    fn land(&self, item_ix: usize, above: Pixels) {
        self.list.scroll_to(ListOffset {
            item_ix,
            offset_in_item: -above,
        });
        self.landing.set(Some(Landing::Asked(above)));
    }

    fn settle(&self) {
        match self.landing.get() {
            Some(Landing::Asked(above)) => self.landing.set(Some(Landing::Drawn(above))),
            Some(Landing::Drawn(above)) => {
                self.landing.set(None);
                if self.list.logical_scroll_top().offset_in_item < px(0.) {
                    self.list.scroll_by(above);
                    self.list.scroll_by(-above);
                }
            }
            None => {}
        }
    }

    /// Forgets every line and the heights measured, for a conversation that starts over.
    pub(crate) fn forget(&self) {
        self.lines.set(0);
        self.card.set(false);
        self.landing.set(None);
        self.list.reset(2);
    }

    /// Scrolls to the end once the column is next laid out.
    pub(crate) fn scroll_to_bottom(&self) {
        self.to_end.set(true);
    }

    /// Lets go of a scroll to the end asked for and not done yet, for a move elsewhere.
    pub(crate) fn stay(&self) {
        self.to_end.set(false);
    }

    /// Scrolls so line `n` starts `above` below the top of the view. The heights of the lines over
    /// it may not be known yet: the next frame draws the line in its place and measures them, and
    /// the one after draws them too.
    pub(crate) fn show_line(&self, n: usize, above: Pixels) {
        self.land(n + 1, above);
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

    /// The box the column shows through, as it was last laid out.
    pub(crate) fn bounds(&self) -> Bounds<Pixels> {
        self.list.viewport_bounds()
    }

    /// Whether the column has been laid out yet.
    pub(crate) fn laid_out(&self) -> bool {
        self.bounds().size.height > px(0.)
    }

    /// Where item `n` is, while it is in sight or below it and measured.
    pub(crate) fn bounds_for_item(&self, n: usize) -> Option<Bounds<Pixels>> {
        self.list.bounds_for_item(n)
    }
}

#[cfg(test)]
#[path = "feed.test.rs"]
mod tests;
