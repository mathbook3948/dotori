//! What folds out under a table row and back in. Each part a row opens is kept here by the row's
//! key until it has folded all the way shut, so it can be drawn while it folds and taken back if
//! the row opens again partway. Its height and opacity move together with `motion.expand`.

use std::cell::Cell;
use std::rc::Rc;
use std::time::Instant;

use gpui::AnyElement;
use gpui::App;
use gpui::Div;
use gpui::IntoElement;
use gpui::ParentElement;
use gpui::SharedString;
use gpui::Styled;
use gpui::Window;
use gpui::canvas;
use gpui::div;
use gpui::px;

use crate::window::motion::Fold;
use crate::window::motion::now;

/// The parts of a table that fold out of its rows, each under the key of its row.
pub(crate) struct Folding<T> {
    parts: Vec<Part<T>>,
}

struct Part<T> {
    key: SharedString,
    item: T,
    fold: Option<Fold>,
    height: Rc<Cell<f32>>,
}

impl<T> Default for Folding<T> {
    fn default() -> Self {
        Self { parts: Vec::new() }
    }
}

impl<T> Part<T> {
    fn new(key: SharedString, item: T, fold: Option<Fold>) -> Self {
        Self {
            key,
            item,
            fold,
            height: Rc::new(Cell::new(0.)),
        }
    }
}

fn start(fold: &mut Option<Fold>, now: Instant) {
    match fold {
        Some(fold) => fold.turn(true, now),
        None => *fold = Some(Fold::opening(now)),
    }
}

impl<T> Folding<T> {
    /// Opens `item` under `key` beside whatever else is open. A part still folding shut there
    /// turns back from where it is, holding `item` now.
    pub(crate) fn open(&mut self, key: impl Into<SharedString>, item: T, cx: &App) {
        let key = key.into();
        match self.parts.iter_mut().find(|part| part.key == key) {
            Some(part) => {
                part.item = item;
                start(&mut part.fold, now(cx));
            }
            None => self
                .parts
                .push(Part::new(key, item, Some(Fold::opening(now(cx))))),
        }
    }

    /// Opens `item` under `key` and folds every other part shut, for a table that shows one at a
    /// time.
    pub(crate) fn open_only(&mut self, key: impl Into<SharedString>, item: T, cx: &App) {
        let key = key.into();
        self.close_where(|part| part.key != key, cx);
        self.open(key, item, cx);
    }

    /// Like `open_only`, for a part that waits to fold out until `unfold`, such as one still
    /// loading what it shows. A part still folding shut there turns back with what it held, and
    /// `make` is called only for a new one.
    pub(crate) fn open_only_held(
        &mut self,
        key: impl Into<SharedString>,
        make: impl FnOnce() -> T,
        cx: &App,
    ) {
        let key = key.into();
        self.close_where(|part| part.key != key, cx);
        match self.parts.iter_mut().find(|part| part.key == key) {
            Some(part) => {
                if let Some(fold) = &mut part.fold {
                    fold.turn(true, now(cx));
                }
            }
            None => self.parts.push(Part::new(key, make(), None)),
        }
    }

    /// Starts folding out the part under `key` that waited.
    pub(crate) fn unfold(&mut self, key: &str, cx: &App) {
        let now = now(cx);
        for part in &mut self.parts {
            if part.key == key && part.fold.is_none() {
                part.fold = Some(Fold::opening(now));
            }
        }
    }

    /// Folds the part under `key` shut.
    pub(crate) fn close(&mut self, key: &str, cx: &App) {
        self.close_where(|part| part.key == key, cx);
    }

    /// Folds every part shut.
    pub(crate) fn close_all(&mut self, cx: &App) {
        self.close_where(|_| true, cx);
    }

    fn close_where(&mut self, which: impl Fn(&Part<T>) -> bool, cx: &App) {
        let now = now(cx);
        self.parts.retain_mut(|part| {
            if !which(part) {
                return true;
            }
            match &mut part.fold {
                Some(fold) => {
                    fold.turn(false, now);
                    true
                }
                None => false,
            }
        });
    }

    /// Drops the part under `key` at once, without folding.
    pub(crate) fn shut(&mut self, key: &str) {
        self.parts.retain(|part| part.key != key);
    }

    /// Whether any part is on its way open or shut.
    pub(crate) fn moving(&self, cx: &App) -> bool {
        let now = now(cx);
        self.parts
            .iter()
            .filter_map(|part| part.fold)
            .any(|fold| fold.moving(now))
    }

    /// Drops every part at once, without folding.
    pub(crate) fn clear(&mut self) {
        self.parts.clear();
    }

    /// Keeps only the parts whose item `keep` says still has a row.
    pub(crate) fn retain(&mut self, keep: impl Fn(&T) -> bool) {
        self.parts.retain(|part| keep(&part.item));
    }

    fn opened(&self) -> impl Iterator<Item = &Part<T>> {
        self.parts
            .iter()
            .filter(|part| part.fold.is_none_or(|fold| fold.opens()))
    }

    /// The part that is opening or open, in a table that shows one at a time. A part folding
    /// shut is gone from here at once, so what acts on the open part no longer finds it.
    pub(crate) fn get(&self) -> Option<&T> {
        self.opened().next().map(|part| &part.item)
    }

    pub(crate) fn get_mut(&mut self) -> Option<&mut T> {
        self.parts
            .iter_mut()
            .find(|part| part.fold.is_none_or(|fold| fold.opens()))
            .map(|part| &mut part.item)
    }

    /// Whether the part under `key` is opening or open.
    pub(crate) fn opens(&self, key: &str) -> bool {
        self.opened().any(|part| part.key == key)
    }

    /// The part under `key` as it is drawn now, whether it opens or folds shut.
    pub(crate) fn find(&self, key: &str, cx: &App) -> Option<Folded<'_, T>> {
        let now = now(cx);
        self.parts
            .iter()
            .find(|part| part.key == key)
            .map(|part| Folded {
                item: &part.item,
                opens: part.fold.is_none_or(|fold| fold.opens()),
                shown: part.fold.map_or(0., |fold| fold.shown_at(now)),
                height: &part.height,
            })
    }

    /// Drops the parts that folded all the way shut, and asks for the next frame while any part
    /// moves. A view calls it as it draws.
    pub(crate) fn settle(&mut self, window: &mut Window, cx: &App) {
        let now = now(cx);
        self.parts
            .retain(|part| !part.fold.is_some_and(|fold| fold.shut(now)));
        for fold in self.parts.iter().filter_map(|part| part.fold) {
            if fold.moving(now) {
                fold.seen(now);
                window.request_animation_frame();
            }
        }
    }
}

/// A part as it is drawn now.
pub(crate) struct Folded<'a, T> {
    pub(crate) item: &'a T,
    opens: bool,
    shown: f32,
    height: &'a Rc<Cell<f32>>,
}

impl<T> Folded<'_, T> {
    /// Whether it is opening or open, rather than folding shut.
    pub(crate) fn opens(&self) -> bool {
        self.opens
    }

    /// How far open it is, from 0 shut to 1 open.
    pub(crate) fn shown(&self) -> f32 {
        self.shown
    }

    /// `content` as much of its height shows as the part is open, fading with it.
    pub(crate) fn body(&self, content: Div) -> AnyElement {
        div()
            .h(px(self.height.get() * self.shown))
            .overflow_hidden()
            .opacity(self.shown)
            .child(measured(self.height, content))
            .into_any_element()
    }
}

/// `content` at its own height, which it writes to `height` each time it is laid out, asking for
/// another frame when it changed.
pub(crate) fn measured(height: &Rc<Cell<f32>>, content: Div) -> Div {
    let height = Rc::clone(height);
    div().relative().flex_none().child(content).child(
        canvas(
            move |bounds, window, _| {
                let seen: f32 = bounds.size.height.into();
                if (height.get() - seen).abs() > 0.5 {
                    height.set(seen);
                    window.request_animation_frame();
                }
            },
            |_, _, _, _| {},
        )
        .absolute()
        .inset_0(),
    )
}

#[cfg(test)]
#[path = "fold.test.rs"]
mod tests;
