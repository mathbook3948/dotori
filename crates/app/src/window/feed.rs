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
use gpui::point;
use gpui::px;

const MARGIN: f32 = 800.;

/// Where a conversation's column is scrolled, given in the terms of a scrolled box: the offset
/// runs from zero at the top down to minus the farthest it can go.
pub(crate) struct Feed {
    list: ListState,
    count: Cell<usize>,
    to_end: Cell<bool>,
}

impl Feed {
    pub(crate) fn new() -> Self {
        Self {
            list: ListState::new(0, ListAlignment::Top, px(MARGIN)),
            count: Cell::new(0),
            to_end: Cell::new(false),
        }
    }

    /// The state the list element draws from.
    pub(crate) fn list(&self) -> ListState {
        self.list.clone()
    }

    /// Takes the number of items the column holds now. Items are only added at the end, and
    /// fewer than before means the column started over. A scroll to the end asked for before
    /// lands after the items taken here.
    pub(crate) fn hold(&self, count: usize) {
        let had = self.count.replace(count);
        if count < had {
            self.list.reset(count);
        } else if count > had {
            self.list.splice(had..had, count - had);
        }
        if self.to_end.take() {
            self.list.scroll_to(ListOffset {
                item_ix: count,
                offset_in_item: px(0.),
            });
        }
    }

    /// Scrolls to the end once the column is next laid out.
    pub(crate) fn scroll_to_bottom(&self) {
        self.to_end.set(true);
    }

    pub(crate) fn offset(&self) -> Point<Pixels> {
        self.list.scroll_px_offset_for_scrollbar()
    }

    pub(crate) fn max_offset(&self) -> Size<Pixels> {
        self.list.max_offset_for_scrollbar()
    }

    pub(crate) fn set_offset(&self, offset: Point<Pixels>) {
        self.list
            .set_offset_from_scrollbar(point(px(0.), offset.y.min(px(0.))));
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
