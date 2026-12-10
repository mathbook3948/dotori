//! dotori's character at the top of the chat window, alive: at rest it blinks and now and then
//! tilts its head and looks aside, and while dotori works it hops, sways and rocks in turn. The
//! character is drawn as three pieces, its cap, its nut and its eyes, so each can move on its own.
//! The owner's own picture has no eyes to move, so it only rises and sways with the work.

use std::time::Duration;
use std::time::Instant;

use gpui::Context;
use gpui::Div;
use gpui::Hsla;
use gpui::Render;
use gpui::Subscription;
use gpui::Task;
use gpui::Transformation;
use gpui::Window;
use gpui::div;
use gpui::img;
use gpui::point;
use gpui::prelude::*;
use gpui::px;
use gpui::radians;
use gpui::size;
use gpui::svg;

use crate::window::identity;
use crate::window::motion::BUSY;
use crate::window::motion::IDLE;
use crate::window::motion::SETTLE;
use crate::window::parts::CHARACTER;
use crate::window::parts::picture;
use crate::window::theme::Theme;
use crate::window::themes::LOGO;
use crate::window::tokens::PICTURE;

/// The character's picture at the top of the chat window, which knows whether dotori works and
/// moves to match.
pub(crate) struct Head {
    working: bool,
    since: Instant,
    from: Pose,
    wake: Option<Task<()>>,
    watching: Option<Subscription>,
}

/// When the character needs its next frame.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Next {
    /// It moves, so at once.
    Now,
    /// It stands still until then.
    After(Duration),
    /// It stands still until the window comes to the front or dotori starts working.
    Never,
}

impl Head {
    pub(crate) fn new() -> Self {
        Self {
            working: false,
            since: Instant::now(),
            from: REST,
            wake: None,
            watching: None,
        }
    }

    /// Starts working or resting at `now`, moving from where the character is toward the new
    /// motion with `motion.settle`, so it never jumps.
    pub(crate) fn work(&mut self, working: bool, now: Instant) {
        if working == self.working {
            return;
        }
        self.from = self.pose(now);
        self.working = working;
        self.since = now;
    }

    /// Starts its rest over from where it is at `now`, as its window comes to the front after
    /// standing still behind, so the time that passed meanwhile never shows as a jump.
    pub(crate) fn wake_up(&mut self, now: Instant) {
        if self.working {
            return;
        }
        self.from = self.pose(now);
        self.since = now;
    }

    /// Where the character is at `now`.
    pub(crate) fn pose(&self, now: Instant) -> Pose {
        let elapsed = now.saturating_duration_since(self.since);
        let seconds = elapsed.as_secs_f32();
        let target = if self.working {
            busy(seconds)
        } else {
            idle(seconds)
        };
        self.from.toward(target, SETTLE.at(elapsed))
    }

    /// When the character needs its next frame after `now`. At rest in a window that is not in
    /// front it finishes what it was doing and then waits, so a window nobody looks at never
    /// wakes.
    pub(crate) fn next(&self, now: Instant, in_front: bool) -> Next {
        let elapsed = now.saturating_duration_since(self.since);
        if self.working || SETTLE.moving(elapsed) {
            return Next::Now;
        }
        match idle_still_for(elapsed.as_secs_f32()) {
            None => Next::Now,
            Some(_) if !in_front => Next::Never,
            Some(wait) => Next::After(Duration::from_secs_f32(wait)),
        }
    }
}

impl Render for Head {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = Theme::of(window);
        let now = Instant::now();
        let pose = self.pose(now);
        if self.watching.is_none() {
            self.watching = Some(cx.observe_window_activation(window, |head, _, cx| {
                head.wake_up(Instant::now());
                cx.notify();
            }));
        }
        self.wake = None;
        match self.next(now, window.is_window_active()) {
            Next::Now => window.request_animation_frame(),
            Next::Never => {}
            Next::After(wait) => {
                self.wake = Some(cx.spawn(async move |head, cx| {
                    cx.background_executor().timer(wait).await;
                    let _ = head.update(cx, |_, cx| cx.notify());
                }));
            }
        }
        let shown = match identity::icon() {
            Some(icon) => owner(&icon, pose),
            None => character(&theme, pose),
        };
        div()
            .flex_none()
            .relative()
            .size(px(PICTURE))
            .child(ground(&theme, pose))
            .child(shown)
    }
}

fn character(theme: &Theme, pose: Pose) -> Div {
    let colors = if theme.is_dark() { LOGO.1 } else { LOGO.0 };
    let body = pose.body();
    let pieces = [
        (CAP_PIECE, Hsla::from(colors.cap), body.then(pose.cap())),
        (NUT_PIECE, Hsla::from(colors.nut), body),
        (EYES_PIECE, Hsla::from(theme.canvas), body.then(pose.eyes())),
    ];
    div()
        .absolute()
        .top_0()
        .left_0()
        .size(px(PICTURE))
        .children(pieces.into_iter().map(|(path, color, moved)| {
            svg()
                .path(path)
                .absolute()
                .top_0()
                .left_0()
                .size(px(PICTURE))
                .text_color(color)
                .with_transformation(moved.transformation())
        }))
}

fn owner(icon: &std::path::Path, pose: Pose) -> Div {
    let (x, y) = pose.body().apply(256., 256.);
    div()
        .absolute()
        .left(px((x - 256.) * UNIT))
        .top(px((y - 256.) * UNIT))
        .size(px(PICTURE))
        .child(img(picture(icon, PICTURE)).size_full().rounded_full())
}

fn ground(theme: &Theme, pose: Pose) -> Div {
    let raised = (pose.lift * UNIT / 9.).clamp(0., 0.65);
    let kept = 1. - raised;
    let (width, height) = (30. * kept * pose.sx, 5.2 * kept);
    let center = 256. + pose.dx;
    div()
        .absolute()
        .left(px(center * UNIT - width / 2.))
        .top(px(453.5 * UNIT - height / 2.))
        .w(px(width))
        .h(px(height))
        .rounded_full()
        .bg(Hsla::from(theme.text).opacity(0.1 * kept * pose.ground))
}

/// The character's pieces, each an SVG of the character's square that GPUI draws in one color.
pub(crate) const CAP_PIECE: &str = "character/piece/cap.svg";
/// The nut without its eyes.
pub(crate) const NUT_PIECE: &str = "character/piece/nut.svg";
/// The two eyes, drawn in the canvas's color over the nut.
pub(crate) const EYES_PIECE: &str = "character/piece/eyes.svg";

/// The SVG of the piece at `path`, cut from the character so the pieces always match it.
pub(crate) fn piece(path: &str) -> Option<String> {
    let whole = CHARACTER
        .replace("{side}", "512")
        .replace("{cap}", "black")
        .replace("{nut}", "black");
    let opened = whole.find('>')? + 1;
    let nut = whole.find(r#"<path fill="black" fill-rule"#)?;
    let shapes = whole[nut..].split_once(r#" d=""#)?.1.split_once('"')?.0;
    let (outline, eyes) = shapes.split_once("Z M")?;
    let inner = match path {
        CAP_PIECE => whole[opened..nut].to_string(),
        NUT_PIECE => format!(r#"<path d="{outline}Z"/>"#),
        EYES_PIECE => format!(r#"<path d="M{eyes}"/>"#),
        _ => return None,
    };
    Some(format!("{}{inner}</svg>", &whole[..opened]))
}

const UNIT: f32 = PICTURE / 512.;

/// Where each piece of the character is, in the units of its 512 square.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Pose {
    pub(crate) lift: f32,
    pub(crate) dx: f32,
    pub(crate) tilt: f32,
    pub(crate) pivot: f32,
    pub(crate) sx: f32,
    pub(crate) sy: f32,
    pub(crate) cap_lift: f32,
    pub(crate) cap_tilt: f32,
    pub(crate) look: f32,
    pub(crate) look_down: f32,
    pub(crate) open: f32,
    pub(crate) ground: f32,
}

/// The character standing still with its eyes open.
pub(crate) const REST: Pose = Pose {
    lift: 0.,
    dx: 0.,
    tilt: 0.,
    pivot: FEET,
    sx: 1.,
    sy: 1.,
    cap_lift: 0.,
    cap_tilt: 0.,
    look: 0.,
    look_down: 0.,
    open: 1.,
    ground: 0.,
};

const FEET: f32 = 450.;
const CAP_FOOT: f32 = 212.;
const EYE_MIDDLE: f32 = 318.;

impl Pose {
    /// The pose `along` of the way from this one to `to`.
    pub(crate) fn toward(self, to: Pose, along: f32) -> Pose {
        let at = |from: f32, to: f32| from + (to - from) * along;
        Pose {
            lift: at(self.lift, to.lift),
            dx: at(self.dx, to.dx),
            tilt: at(self.tilt, to.tilt),
            pivot: at(self.pivot, to.pivot),
            sx: at(self.sx, to.sx),
            sy: at(self.sy, to.sy),
            cap_lift: at(self.cap_lift, to.cap_lift),
            cap_tilt: at(self.cap_tilt, to.cap_tilt),
            look: at(self.look, to.look),
            look_down: at(self.look_down, to.look_down),
            open: at(self.open, to.open),
            ground: at(self.ground, to.ground),
        }
    }

    fn body(self) -> Affine {
        Affine::moved(self.dx, -self.lift)
            .then(Affine::turned(self.tilt, 256., self.pivot))
            .then(Affine::stretched(self.sx, self.sy, 256., FEET))
    }

    fn cap(self) -> Affine {
        Affine::moved(0., -self.cap_lift).then(Affine::turned(self.cap_tilt, 256., CAP_FOOT))
    }

    fn eyes(self) -> Affine {
        Affine::moved(self.look, self.look_down).then(Affine::stretched(
            1.,
            self.open.max(0.08),
            256.,
            EYE_MIDDLE,
        ))
    }
}

/// The character at rest `seconds` after it began resting.
pub(crate) fn idle(seconds: f32) -> Pose {
    let t = seconds % IDLE.duration.as_secs_f32();
    let eased = |x: f32| IDLE.curve.ease(x);
    let mut pose = REST;
    pose.open = BLINKS
        .iter()
        .map(|start| (t - start) / BLINK)
        .find(|along| (0.0..=1.0).contains(along))
        .map_or(1., |along| 1. - 0.92 * (std::f32::consts::PI * along).sin());
    let aside = LOOKS
        .iter()
        .zip([1., -1.])
        .map(|((from, until), side)| side * (eased((t - from) / TURN) - eased((t - until) / TURN)))
        .sum::<f32>();
    pose.look = 16. * aside;
    pose.tilt = -4. * aside;
    pose
}

const BLINKS: [f32; 4] = [1.2, 5.6, 5.82, 10.4];
const BLINK: f32 = 0.16;
const LOOKS: [(f32, f32); 2] = [(2.6, 4.2), (7.4, 9.0)];
const TURN: f32 = 0.35;

fn idle_still_for(seconds: f32) -> Option<f32> {
    let cycle = IDLE.duration.as_secs_f32();
    let t = seconds % cycle;
    let moving = BLINKS.iter().map(|start| (*start, start + BLINK)).chain(
        LOOKS
            .iter()
            .flat_map(|(from, until)| [(*from, from + TURN), (*until, until + TURN)]),
    );
    let mut next = cycle + BLINKS[0];
    for (from, until) in moving {
        if (from..until).contains(&t) {
            return None;
        }
        if from > t {
            next = next.min(from);
        }
    }
    Some(next - t)
}

/// The character at work `seconds` after it began working: a few hops, a few sways as if busy
/// with something, and a few rocks back and forth, each easing in and out of standing still so
/// one runs into the next without a jump.
pub(crate) fn busy(seconds: f32) -> Pose {
    let t = seconds % BUSY.duration.as_secs_f32();
    let (moved, at, length) = if t < HOPS {
        (hop(t), t, HOPS)
    } else if t < HOPS + SWAYS {
        (sway(t - HOPS), t - HOPS, SWAYS)
    } else {
        (rock(t - HOPS - SWAYS), t - HOPS - SWAYS, ROCKS)
    };
    let eased = |x: f32| BUSY.curve.ease(x);
    let mut pose = REST.toward(moved, eased(at / EASE).min(eased((length - at) / EASE)));
    pose.ground = 1.;
    pose
}

const HOPS: f32 = 2.4;
const SWAYS: f32 = 2.4;
const ROCKS: f32 = 3.2;
const EASE: f32 = 0.25;

fn hop(t: f32) -> Pose {
    let along = (t % 0.6) / 0.6;
    let mut pose = REST;
    if along < 0.72 {
        let up = along / 0.72;
        let reach = (std::f32::consts::PI * up).sin();
        pose.lift = 55. * 4. * up * (1. - up);
        pose.sy = 1. + 0.04 * reach;
        pose.sx = 1. - 0.03 * reach;
    } else {
        let down = (std::f32::consts::PI * (along - 0.72) / 0.28).sin();
        pose.sy = 1. - 0.12 * down;
        pose.sx = 1. + 0.08 * down;
    }
    pose
}

fn sway(t: f32) -> Pose {
    let wave = (std::f32::consts::TAU * t / 0.8).sin();
    let mut pose = REST;
    pose.tilt = 7. * wave;
    pose.look = 10. * wave;
    pose.look_down = 10.;
    pose.cap_tilt = -3. * wave;
    pose.open = 0.75;
    pose
}

fn rock(t: f32) -> Pose {
    let wave = (std::f32::consts::TAU * t / 1.6).sin();
    let mut pose = REST;
    pose.tilt = 16. * wave;
    pose.pivot = 330.;
    pose.dx = 30. * wave;
    pose.lift = 5. * wave.abs();
    pose.look = 14. * wave;
    pose
}

#[derive(Clone, Copy, Debug, PartialEq)]
struct Affine {
    a: f32,
    b: f32,
    c: f32,
    d: f32,
    e: f32,
    f: f32,
}

impl Affine {
    fn moved(x: f32, y: f32) -> Self {
        Self {
            a: 1.,
            b: 0.,
            c: 0.,
            d: 1.,
            e: x,
            f: y,
        }
    }

    fn turned(degrees: f32, x: f32, y: f32) -> Self {
        let (sin, cos) = degrees.to_radians().sin_cos();
        Self::moved(x, y)
            .then(Self {
                a: cos,
                b: sin,
                c: -sin,
                d: cos,
                e: 0.,
                f: 0.,
            })
            .then(Self::moved(-x, -y))
    }

    fn stretched(sx: f32, sy: f32, x: f32, y: f32) -> Self {
        Self::moved(x, y)
            .then(Self {
                a: sx,
                b: 0.,
                c: 0.,
                d: sy,
                e: 0.,
                f: 0.,
            })
            .then(Self::moved(-x, -y))
    }

    fn then(self, inner: Self) -> Self {
        Self {
            a: self.a * inner.a + self.c * inner.b,
            b: self.b * inner.a + self.d * inner.b,
            c: self.a * inner.c + self.c * inner.d,
            d: self.b * inner.c + self.d * inner.d,
            e: self.a * inner.e + self.c * inner.f + self.e,
            f: self.b * inner.e + self.d * inner.f + self.f,
        }
    }

    fn apply(self, x: f32, y: f32) -> (f32, f32) {
        (
            self.a * x + self.c * y + self.e,
            self.b * x + self.d * y + self.f,
        )
    }

    fn transformation(self) -> Transformation {
        let turn = self.b.atan2(self.a);
        let sx = self.a.hypot(self.b);
        let sy = (self.a * self.d - self.b * self.c) / sx;
        let (x, y) = self.apply(256., 256.);
        Transformation::rotate(radians(turn))
            .with_scaling(size(sx, sy))
            .with_translation(point(px((x - 256.) * UNIT), px((y - 256.) * UNIT)))
    }
}

#[cfg(test)]
#[path = "head.test.rs"]
mod tests;
