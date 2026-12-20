//! The motion tokens of DESIGN.md: how long each kind of movement takes and how it eases. A test
//! reads DESIGN.md, so a change there fails until it is made here too.

use std::time::Duration;
use std::time::Instant;

use gpui::Animation;
use gpui::App;
use gpui::ease_in_out;
use gpui::ease_out_quint;

mod animated;

pub(crate) use animated::Animate;
pub(crate) use animated::Animated;

/// The time movements are measured by: the clock GPUI keeps, which a test moves by hand, so a
/// movement never depends on how fast the machine runs.
pub(crate) fn now(cx: &App) -> Instant {
    cx.background_executor().now()
}

/// How a movement eases between its start and its end.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Curve {
    /// Fast at first and slow at the end, for what arrives.
    EaseOut,
    /// Slow at both ends, for what changes in place.
    EaseInOut,
    /// The same speed the whole way, for a spinner that turns without a seam.
    Linear,
}

impl Curve {
    /// Where a movement `progress` of the way through its time is, from 0 to 1.
    pub(crate) fn ease(self, progress: f32) -> f32 {
        let t = progress.clamp(0.0, 1.0);
        match self {
            Self::EaseOut => ease_out_quint()(t),
            Self::EaseInOut => ease_in_out(t),
            Self::Linear => t,
        }
    }
}

/// One motion token: a duration and a curve.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Motion {
    /// The token's name in DESIGN.md, which a test sees when the movement runs.
    pub(crate) name: &'static str,
    pub(crate) duration: Duration,
    pub(crate) curve: Curve,
}

impl Motion {
    const fn new(name: &'static str, millis: u64, curve: Curve) -> Self {
        Self {
            name,
            duration: Duration::from_millis(millis),
            curve,
        }
    }

    /// How far along the movement is `elapsed` after it began, eased, from 0 to 1.
    pub(crate) fn at(self, elapsed: Duration) -> f32 {
        if self.duration.is_zero() {
            return 1.0;
        }
        self.curve
            .ease(elapsed.as_secs_f32() / self.duration.as_secs_f32())
    }

    /// Whether the movement is still going `elapsed` after it began.
    pub(crate) fn moving(self, elapsed: Duration) -> bool {
        elapsed < self.duration
    }

    /// The movement as a GPUI animation that runs once.
    pub(crate) fn animation(self) -> Animation {
        let (name, curve) = (self.name, self.curve);
        Animation::new(self.duration).with_easing(move |t| {
            seen::moving(name, t);
            curve.ease(t)
        })
    }
}

/// A color or what shows on hover changing under the pointer.
pub(crate) const HOVER: Motion = Motion::new("hover", 120, Curve::EaseOut);
/// A reply, a tool line or a card arriving.
pub(crate) const MESSAGE_ENTER: Motion = Motion::new("message-enter", 180, Curve::EaseOut);
/// Something opening or closing in place, its height and opacity changing together.
pub(crate) const EXPAND: Motion = Motion::new("expand", 180, Curve::EaseInOut);
/// The assistant's picture settling in as the onboarding window greets the owner.
pub(crate) const GREET: Motion = Motion::new("greet", 260, Curve::EaseOut);
/// One onboarding step giving way to the next as the whole screen slides in.
pub(crate) const STEP: Motion = Motion::new("step", 240, Curve::EaseOut);
/// The raised segment of a switch sliding to the one the owner picked.
pub(crate) const SWITCH: Motion = Motion::new("switch", 180, Curve::EaseOut);
/// The settings pane gliding down to the part a link names.
pub(crate) const GLIDE: Motion = Motion::new("glide", 320, Curve::EaseInOut);
/// A scrolled part gliding to where a turn of the mouse wheel sends it.
pub(crate) const WHEEL: Motion = Motion::new("wheel", 160, Curve::EaseOut);
/// One mark giving way to another in its place, such as the copy icon turning into a check.
pub(crate) const CROSS_FADE: Motion = Motion::new("cross-fade", 180, Curve::EaseInOut);
/// The conversation following new text.
pub(crate) const FOLLOW: Motion = Motion::new("follow", 180, Curve::EaseOut);
/// One breath of the logo while dotori works or starts. It repeats.
pub(crate) const WORKING: Motion = Motion::new("working", 1600, Curve::EaseInOut);
/// One round of dotori's character at rest: a few blinks and a
/// look to each side. It repeats.
pub(crate) const IDLE: Motion = Motion::new("idle", 12000, Curve::EaseInOut);
/// One round of dotori's character at work: hops, sways and rocks in turn. It repeats.
pub(crate) const BUSY: Motion = Motion::new("busy", 11000, Curve::EaseInOut);
/// dotori's character moving from rest into work or back.
pub(crate) const SETTLE: Motion = Motion::new("settle", 700, Curve::EaseInOut);
/// One turn of a spinner while dotori checks something. It repeats without a seam.
pub(crate) const SPIN: Motion = Motion::new("spin", 800, Curve::Linear);
/// One breath of a skeleton while a list waits for what it will show. It repeats.
pub(crate) const SKELETON: Motion = Motion::new("skeleton", 1200, Curve::EaseInOut);

/// How far what arrives rises as it fades in, `spacing.rise` of DESIGN.md.
pub(crate) const RISE: f32 = 6.;

/// How far an onboarding step slides in from the side it comes from, `spacing.slide` of
/// DESIGN.md.
pub(crate) const SLIDE: f32 = 28.;

impl Motion {
    /// The movement as an animation that waits `delay` before it starts, so a few things can
    /// arrive one after another.
    pub(crate) fn after(self, delay: Duration) -> Animation {
        let total = delay + self.duration;
        let (wait, length, curve) = (delay.as_secs_f32(), self.duration.as_secs_f32(), self.curve);
        let name = self.name;
        Animation::new(total).with_easing(move |t| {
            seen::moving(name, t);
            let elapsed = t * (wait + length);
            curve.ease(((elapsed - wait) / length).max(0.0))
        })
    }
}

impl Motion {
    /// The movement in and out again: nothing until `from`, in over the token's time, held, and
    /// out over the token's time ending at `until`, so a mark shows for a while and goes.
    pub(crate) fn between(self, from: Duration, until: Duration) -> Animation {
        let (start, end, length, curve) = (
            from.as_secs_f32(),
            until.as_secs_f32(),
            self.duration.as_secs_f32(),
            self.curve,
        );
        let name = self.name;
        Animation::new(until).with_easing(move |t| {
            seen::moving(name, t);
            let elapsed = t * end;
            let coming = curve.ease((elapsed - start) / length);
            let going = curve.ease((end - elapsed) / length);
            coming.min(going).max(0.0)
        })
    }
}

/// How far something that opens and closes in place is open, from 0 shut to 1 open, as it
/// moves with `motion.expand`. Turning back partway starts from where it is, so it never jumps,
/// and takes the part of the token's time that the way left takes, so it keeps its pace.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Fold {
    from: f32,
    to: f32,
    since: Instant,
}

impl Fold {
    /// Shut at `now`, and starting to open.
    pub(crate) fn opening(now: Instant) -> Self {
        Self {
            from: 0.0,
            to: 1.0,
            since: now,
        }
    }

    /// Open all the way at `now`, with no way left to move.
    pub(crate) fn open(now: Instant) -> Self {
        Self {
            from: 1.0,
            to: 1.0,
            since: now,
        }
    }

    /// Turns toward open or shut from where it is at `now`.
    pub(crate) fn turn(&mut self, open: bool, now: Instant) {
        self.from = self.shown_at(now);
        self.to = if open { 1.0 } else { 0.0 };
        self.since = now;
    }

    /// Whether it is opening or open, rather than closing or shut.
    pub(crate) fn opens(&self) -> bool {
        self.to > 0.5
    }

    pub(crate) fn moving(&self, now: Instant) -> bool {
        now.saturating_duration_since(self.since) < self.length()
    }

    /// Whether it closed all the way by `now`.
    pub(crate) fn shut(&self, now: Instant) -> bool {
        !self.opens() && !self.moving(now)
    }

    /// Notes a frame drawn at `now` while it moves, for the tests that look at what moved.
    pub(crate) fn seen(&self, now: Instant) {
        seen::moving(
            EXPAND.name,
            self.along(now.saturating_duration_since(self.since)),
        );
    }

    fn length(&self) -> Duration {
        EXPAND.duration.mul_f32((self.to - self.from).abs())
    }

    fn along(&self, elapsed: Duration) -> f32 {
        let length = self.length();
        if length.is_zero() {
            return 1.0;
        }
        elapsed.as_secs_f32() / length.as_secs_f32()
    }

    /// How far open it is at `now`, from 0 shut to 1 open.
    pub(crate) fn shown_at(&self, now: Instant) -> f32 {
        let along = EXPAND
            .curve
            .ease(self.along(now.saturating_duration_since(self.since)));
        self.from + (self.to - self.from) * along
    }
}

/// How bright the logo is `progress` of the way through one breath: full at both ends and
/// dimmest in the middle, so a breath runs into the next without a jump.
pub(crate) fn breath(progress: f32) -> f32 {
    let wave = 1.0 - (2.0 * progress.clamp(0.0, 1.0) - 1.0).abs();
    1.0 - 0.55 * WORKING.curve.ease(wave)
}

/// What moved while the windows drew, so a test can tell a movement nobody asked for, such as a
/// switch sliding again when its section opens. Outside tests it records nothing.
pub(crate) mod seen {
    #[cfg(test)]
    thread_local! {
        static MOVED: std::cell::RefCell<Vec<&'static str>> = const { std::cell::RefCell::new(Vec::new()) };
    }

    /// Notes that the movement `name` drew a frame `progress` of the way through.
    pub(crate) fn moving(name: &'static str, progress: f32) {
        #[cfg(test)]
        if progress < 1.0 {
            MOVED.with(|moved| moved.borrow_mut().push(name));
        }
        #[cfg(not(test))]
        let _ = (name, progress);
    }

    /// The movements that drew a frame short of their end since the last call, each once.
    #[cfg(test)]
    pub(crate) fn take() -> Vec<&'static str> {
        let mut moved = MOVED.with(|moved| std::mem::take(&mut *moved.borrow_mut()));
        moved.sort_unstable();
        moved.dedup();
        moved
    }
}

#[cfg(test)]
#[path = "motion.test.rs"]
mod tests;
