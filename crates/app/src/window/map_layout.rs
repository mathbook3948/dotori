//! Where the memory map puts its nodes: they push each other apart, the links between them pull
//! like springs, and everything is drawn gently to the middle. The layout cools as it moves and
//! stops when it is still, so a map nobody touches costs nothing.

const PUSH: f32 = 4000.;
const PULL: f32 = 0.06;
const GRAVITY: f32 = 0.006;
const FLATTEN: f32 = 1.8;
const GAP: f32 = 18.;
const COOLING: f32 = 0.985;
const COLD: f32 = 0.02;
const STRIDE: f32 = 24.;

/// A point on the map, in the map's own units.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(crate) struct Spot {
    pub(crate) x: f32,
    pub(crate) y: f32,
}

impl Spot {
    pub(crate) fn new(x: f32, y: f32) -> Self {
        Self { x, y }
    }

    pub(crate) fn distance(self, other: Spot) -> f32 {
        (self.x - other.x).hypot(self.y - other.y)
    }
}

#[derive(Clone, Debug)]
struct Body {
    at: Spot,
    radius: f32,
    held: bool,
}

#[derive(Clone, Debug)]
struct Spring {
    a: usize,
    b: usize,
    length: f32,
}

/// The bodies of the map and the springs between them.
#[derive(Clone, Debug, Default)]
pub(crate) struct Layout {
    bodies: Vec<Body>,
    springs: Vec<Spring>,
    heat: f32,
}

impl Layout {
    /// Adds a body of `radius` beside the body `near`, or around the middle, and says its
    /// number. Bodies placed beside the same one fan out around it.
    pub(crate) fn add(&mut self, radius: f32, near: Option<usize>) -> usize {
        let n = self.bodies.len();
        let center = near.map_or(Spot::default(), |near| self.bodies[near].at);
        let reach = near.map_or(40. + 12. * (n as f32).sqrt(), |near| {
            self.bodies[near].radius + radius + GAP * 3.
        });
        let turn = n as f32 * 2.399_963;
        let at = Spot::new(center.x + reach * turn.cos(), center.y + reach * turn.sin());
        self.bodies.push(Body {
            at,
            radius,
            held: false,
        });
        n
    }

    /// Keeps only the bodies `kept` marks, where they are, with the springs between them, and
    /// says each old body's new number.
    pub(crate) fn keep(&mut self, kept: &[bool]) -> Vec<Option<usize>> {
        let mut numbers = Vec::with_capacity(self.bodies.len());
        let mut next = 0;
        for &kept in kept {
            numbers.push(kept.then(|| {
                next += 1;
                next - 1
            }));
        }
        let mut n = 0;
        self.bodies.retain(|_| {
            n += 1;
            kept[n - 1]
        });
        self.springs = self
            .springs
            .iter()
            .filter_map(|spring| {
                Some(Spring {
                    a: numbers[spring.a]?,
                    b: numbers[spring.b]?,
                    length: spring.length,
                })
            })
            .collect();
        numbers
    }

    /// Joins the bodies `a` and `b` with a spring that rests at `length`.
    pub(crate) fn link(&mut self, a: usize, b: usize, length: f32) {
        self.springs.push(Spring { a, b, length });
    }

    pub(crate) fn len(&self) -> usize {
        self.bodies.len()
    }

    pub(crate) fn at(&self, body: usize) -> Spot {
        self.bodies[body].at
    }

    pub(crate) fn radius(&self, body: usize) -> f32 {
        self.bodies[body].radius
    }

    /// Holds `body` at `at` until it is let go: what the owner dragged stays where they put it.
    pub(crate) fn hold(&mut self, body: usize, at: Spot) {
        self.bodies[body].at = at;
        self.bodies[body].held = true;
        self.warm(0.3);
    }

    /// Gives the layout at least `heat` to move with, 1 being a layout just made.
    pub(crate) fn warm(&mut self, heat: f32) {
        self.heat = self.heat.max(heat);
    }

    pub(crate) fn is_still(&self) -> bool {
        self.heat < COLD
    }

    /// Moves every body one step and cools. Says whether the layout still moves.
    pub(crate) fn step(&mut self) -> bool {
        if self.is_still() {
            return false;
        }
        let n = self.bodies.len();
        let mut force = vec![Spot::default(); n];
        for a in 0..n {
            for b in a + 1..n {
                let (p, q) = (self.bodies[a].at, self.bodies[b].at);
                let (mut dx, mut dy) = (q.x - p.x, q.y - p.y);
                if dx == 0. && dy == 0. {
                    (dx, dy) = (0.1 * (b - a) as f32, 0.1);
                }
                let d2 = (dx * dx + dy * dy).max(1.);
                let d = d2.sqrt();
                let push = PUSH / d2;
                let (ra, rb) = (self.bodies[a].radius, self.bodies[b].radius);
                let room = ra + rb + GAP * (ra.min(rb) / 6.).clamp(1., 4.);
                let shove = if d < room { (room - d) * 0.5 } else { 0. };
                let f = push + shove;
                force[a].x -= dx / d * f;
                force[a].y -= dy / d * f;
                force[b].x += dx / d * f;
                force[b].y += dy / d * f;
            }
        }
        for spring in &self.springs {
            let (p, q) = (self.bodies[spring.a].at, self.bodies[spring.b].at);
            let (dx, dy) = (q.x - p.x, q.y - p.y);
            let d = dx.hypot(dy).max(0.01);
            let f = (d - spring.length) * PULL;
            force[spring.a].x += dx / d * f;
            force[spring.a].y += dy / d * f;
            force[spring.b].x -= dx / d * f;
            force[spring.b].y -= dy / d * f;
        }
        let stride = STRIDE * self.heat;
        for (body, force) in self.bodies.iter_mut().zip(force) {
            if body.held {
                continue;
            }
            let fx = force.x - body.at.x * GRAVITY;
            let fy = force.y - body.at.y * GRAVITY * FLATTEN;
            let size = fx.hypot(fy);
            if size > 0. {
                let moved = size.min(stride);
                body.at.x += fx / size * moved;
                body.at.y += fy / size * moved;
            }
        }
        self.heat *= COOLING;
        !self.is_still()
    }

    /// Steps until the layout is still, at most `steps` times.
    pub(crate) fn settle(&mut self, steps: usize) {
        for _ in 0..steps {
            if !self.step() {
                return;
            }
        }
    }

    /// The smallest box around every body, edges included, as its two corners.
    pub(crate) fn extent(&self) -> Option<(Spot, Spot)> {
        let mut bodies = self.bodies.iter();
        let first = bodies.next()?;
        let corner = |body: &Body, sign: f32| {
            Spot::new(
                body.at.x + sign * body.radius,
                body.at.y + sign * body.radius,
            )
        };
        let (mut low, mut high) = (corner(first, -1.), corner(first, 1.));
        for body in bodies {
            let (l, h) = (corner(body, -1.), corner(body, 1.));
            low = Spot::new(low.x.min(l.x), low.y.min(l.y));
            high = Spot::new(high.x.max(h.x), high.y.max(h.y));
        }
        Some((low, high))
    }

    /// The body under `at`, the one on top when bodies overlap.
    pub(crate) fn body_at(&self, at: Spot, slack: f32) -> Option<usize> {
        self.bodies
            .iter()
            .enumerate()
            .rev()
            .find(|(_, body)| body.at.distance(at) <= body.radius + slack)
            .map(|(n, _)| n)
    }
}

#[cfg(test)]
#[path = "map_layout.test.rs"]
mod tests;
