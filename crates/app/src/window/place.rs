use std::collections::HashMap;
use std::collections::HashSet;

use gpui::Bounds;
use gpui::Pixels;
use gpui::WindowBounds;
use gpui::point;
use gpui::px;
use gpui::size;

use crate::pc_store::PcStore;
use crate::pc_store::WindowPlace;
use crate::window::Which;

const GRIP: f32 = 40.;
const SHOWN: f32 = 120.;

/// Where each window of this process stands, as its platform last said, and which of those the
/// store has not been told yet. Each window is kept apart under its own name.
pub(crate) struct Places {
    store: PcStore,
    now: HashMap<Which, WindowPlace>,
    unsaved: HashSet<Which>,
}

impl Places {
    pub(crate) fn new(store: PcStore) -> Self {
        Self {
            store,
            now: HashMap::new(),
            unsaved: HashSet::new(),
        }
    }

    /// Where `which` opens: where it was last left, brought onto `screens` when none of them
    /// shows it any more, or nothing when it was never left anywhere.
    pub(crate) fn opening(
        &mut self,
        which: Which,
        screens: &[Bounds<Pixels>],
    ) -> Option<WindowBounds> {
        let kept = self
            .store
            .window_place(which.name())
            .inspect_err(|error| eprintln!("dotori: where the window was is lost: {error}"))
            .ok()
            .flatten()?;
        let place = fit(kept, screens);
        self.now.insert(which, place);
        let bounds = bounds_of(place);
        Some(if place.maximized {
            WindowBounds::Maximized(bounds)
        } else {
            WindowBounds::Windowed(bounds)
        })
    }

    /// Notes where `which` stands as it opened, unless it opened where it was left.
    pub(crate) fn opened(&mut self, which: Which, bounds: WindowBounds) {
        if let WindowBounds::Windowed(bounds) = bounds {
            self.now.entry(which).or_insert(place_of(bounds, false));
        }
    }

    /// Notes that `which` now stands at `bounds`, and says whether that changed what it keeps.
    /// A maximized window keeps the bounds it had before, since not every platform tells the
    /// bounds it goes back to, and a full screen one keeps all it had.
    pub(crate) fn moved(&mut self, which: Which, bounds: WindowBounds) -> bool {
        let before = self.now.get(&which).copied();
        let place = match bounds {
            WindowBounds::Windowed(bounds) => place_of(bounds, false),
            WindowBounds::Maximized(bounds) => WindowPlace {
                maximized: true,
                ..before.unwrap_or_else(|| place_of(bounds, true))
            },
            WindowBounds::Fullscreen(_) => return false,
        };
        if before == Some(place) {
            return false;
        }
        self.now.insert(which, place);
        self.unsaved.insert(which);
        true
    }

    /// Tells the store where `which` stands, if it moved since the store was last told.
    pub(crate) fn save(&mut self, which: Which) {
        if !self.unsaved.remove(&which) {
            return;
        }
        if let Some(place) = self.now.get(&which)
            && let Err(error) = self.store.keep_window_place(which.name(), *place)
        {
            eprintln!("dotori: cannot keep where the window is: {error}");
        }
    }

    /// Tells the store where `which` stands as it closes, and forgets it until it opens again.
    pub(crate) fn closed(&mut self, which: Which) {
        self.save(which);
        self.now.remove(&which);
    }

    /// Tells the store where every window that moved stands.
    pub(crate) fn save_all(&mut self) {
        let moved: Vec<Which> = self.unsaved.iter().copied().collect();
        for which in moved {
            self.save(which);
        }
    }
}

/// `place` as it is, when one of `screens` shows enough of its top edge to grab it, or else
/// moved the shortest way onto the screen nearest it, and made no larger than that screen.
pub(crate) fn fit(place: WindowPlace, screens: &[Bounds<Pixels>]) -> WindowPlace {
    if screens.iter().any(|screen| grips(place, *screen)) {
        return place;
    }
    let (center_x, center_y) = (place.x + place.width / 2., place.y + place.height / 2.);
    let Some(screen) = screens
        .iter()
        .min_by(|a, b| away(center_x, center_y, **a).total_cmp(&away(center_x, center_y, **b)))
    else {
        return place;
    };
    let (left, top, right, bottom) = edges(*screen);
    let width = place.width.min(right - left);
    let height = place.height.min(bottom - top);
    WindowPlace {
        x: place.x.clamp(left, right - width),
        y: place.y.clamp(top, bottom - height),
        width,
        height,
        maximized: place.maximized,
    }
}

fn grips(place: WindowPlace, screen: Bounds<Pixels>) -> bool {
    let (left, top, right, bottom) = edges(screen);
    let strip = GRIP.min(place.height);
    let wide = (place.x + place.width).min(right) - place.x.max(left);
    let tall = (place.y + strip).min(bottom) - place.y.max(top);
    wide >= SHOWN.min(place.width) && tall >= strip
}

fn away(x: f32, y: f32, screen: Bounds<Pixels>) -> f32 {
    let (left, top, right, bottom) = edges(screen);
    let dx = (left - x).max(x - right).max(0.);
    let dy = (top - y).max(y - bottom).max(0.);
    dx.hypot(dy)
}

fn edges(screen: Bounds<Pixels>) -> (f32, f32, f32, f32) {
    let left = f32::from(screen.origin.x);
    let top = f32::from(screen.origin.y);
    (
        left,
        top,
        left + f32::from(screen.size.width),
        top + f32::from(screen.size.height),
    )
}

fn place_of(bounds: Bounds<Pixels>, maximized: bool) -> WindowPlace {
    WindowPlace {
        x: f32::from(bounds.origin.x),
        y: f32::from(bounds.origin.y),
        width: f32::from(bounds.size.width),
        height: f32::from(bounds.size.height),
        maximized,
    }
}

fn bounds_of(place: WindowPlace) -> Bounds<Pixels> {
    Bounds::new(
        point(px(place.x), px(place.y)),
        size(px(place.width), px(place.height)),
    )
}

#[cfg(test)]
#[path = "place.test.rs"]
mod tests;
