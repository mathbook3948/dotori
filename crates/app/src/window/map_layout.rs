//! Where the memory map puts its nodes. The owner stands in the middle. What the owner's facts
//! name spreads out from there branch by branch, each branch in its own slice of the circle and
//! never wider than its ring allows, so no two drawn lines cross. What nothing links to the owner
//! waits on an outer ring, smaller and fainter, and each fact sits close around what it is about.
//! Things linked to each other but not to the owner stay together there: each such group is laid
//! out around its own most linked subject the same way the owner's branches are, then moves out
//! as one piece until it covers nothing and crosses no line already drawn.
//!
//! A branch never opens wider than its next ring can hold without its lines reaching back across
//! the ring it came from, and a branch that would cover what is already placed moves further out
//! along its own direction with everything beyond it, which keeps it inside its slice. Facts
//! around a subject leave the way back to the subject it hangs from clear, or its name's side
//! when it hangs from nothing.
//!
//! The arrangement is worked out once for what is shown and the size of the view, so a map
//! nobody touches costs nothing.

use std::collections::HashMap;
use std::collections::HashSet;
use std::collections::VecDeque;
use std::f32::consts::TAU;

/// The size names are drawn at on a map at full size.
pub(crate) const NAME: f32 = 13.;
/// How much smaller the names on the outer ring are.
pub(crate) const FAR_NAME: f32 = 11.5 / NAME;
/// The room between a subject and its name.
pub(crate) const NAME_GAP: f32 = 6.;
const OWNER_RADIUS: f32 = 22.;
const SUBJECT_RADIUS: f32 = 22.;
const FAR_SHARE: f32 = 0.7;
const FACT_RADIUS: f32 = 5.;
const FACT_GAP: f32 = 6.;
const FACT_STEP: f32 = 12.;
const FIRST_RING: f32 = 105.;
const RING_STEP: f32 = 72.;
const OUTER_GAP: f32 = 80.;
const ROOM: f32 = 26.;
const CLEAR: f32 = 10.;
const PUSH: f32 = 12.;

/// The smallest scale a map is arranged for. From here up no name covers another. A graph too
/// big to show whole at this scale is seen whole by drawing it smaller still, and then the names
/// that would cover each other are left out.
pub(crate) const CLEAR_FROM: f32 = 0.3;

/// The names on a map at `scale` are drawn this many times their full size.
pub(crate) fn name_zoom(scale: f32) -> f32 {
    scale.clamp(0.8, 1.4)
}

/// How much bigger than the map's scale a map drawn at `scale` draws its circles and dots, so
/// they stay easy to see and to point at. Below [`CLEAR_FROM`] they shrink with the map, or
/// they would cover each other.
pub(crate) fn body_zoom(scale: f32) -> f32 {
    scale.max(0.55) / scale.max(CLEAR_FROM)
}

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

/// What the map shows, one piece per node. The owner is piece 0.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Piece {
    Owner,
    /// A person, place or thing, with its name's width at full size.
    Subject {
        name: f32,
    },
    /// A fact, which sits beside the piece numbered `home`.
    Fact {
        home: usize,
    },
}

/// Where a subject's name goes: away from the middle.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Side {
    Above,
    Below,
    Left,
    Right,
}

#[derive(Clone, Debug)]
struct Body {
    at: Spot,
    radius: f32,
    reach: f32,
    side: Side,
    far: bool,
    parent: Option<usize>,
}

/// Where every node of the map is.
#[derive(Clone, Debug, Default)]
pub(crate) struct Layout {
    bodies: Vec<Body>,
    names: Vec<f32>,
    lines: HashSet<(usize, usize)>,
    zoom: f32,
    grow: f32,
}

fn pair(a: usize, b: usize) -> (usize, usize) {
    (a.min(b), a.max(b))
}

fn boxes_meet(a: (f32, f32, f32, f32), b: (f32, f32, f32, f32), gap: f32) -> bool {
    a.0 < b.2 + gap && b.0 < a.2 + gap && a.1 < b.3 + gap && b.1 < a.3 + gap
}

fn stretch(wide: f32, tall: f32) -> (f32, f32) {
    let aspect = (wide / tall.max(1.)).max(0.1).sqrt();
    (
        aspect.clamp(1., 1.6) * 1.1,
        (1. / aspect).clamp(0.75, 1.) * 1.1,
    )
}

impl Layout {
    /// Arranges `pieces` for a view `wide` by `tall` at full size. `ties` join the owner and
    /// subjects that a fact names together.
    pub(crate) fn arrange(pieces: &[Piece], ties: &[(usize, usize)], wide: f32, tall: f32) -> Self {
        let (mut zoom, mut grow) = (1., 1.);
        let mut layout = Self::default();
        for _ in 0..4 {
            layout = Self::arranged(pieces, ties, (wide, tall), zoom, grow);
            let scale = layout.fit_scale(wide, tall);
            let next = (name_zoom(scale) / scale, body_zoom(scale));
            if (next.0 - zoom).abs() < 0.01 && (next.1 - grow).abs() < 0.01 {
                break;
            }
            (zoom, grow) = next;
        }
        layout
    }

    fn arranged(
        pieces: &[Piece],
        ties: &[(usize, usize)],
        view: (f32, f32),
        zoom: f32,
        grow: f32,
    ) -> Self {
        let (sx, sy) = stretch(view.0, view.1);
        let mut near: HashMap<usize, Vec<usize>> = HashMap::new();
        for &(a, b) in ties {
            if a != b && a < pieces.len() && b < pieces.len() {
                near.entry(a).or_default().push(b);
                near.entry(b).or_default().push(a);
            }
        }
        for list in near.values_mut() {
            list.sort_unstable();
            list.dedup();
        }
        let mut fans: HashMap<usize, Vec<usize>> = HashMap::new();
        for (n, piece) in pieces.iter().enumerate() {
            if let Piece::Fact { home } = piece {
                fans.entry(*home).or_default().push(n);
            }
        }
        let fan_size = |n: usize| fans.get(&n).map_or(0, Vec::len);

        let mut lines = HashSet::new();
        let mut parent: HashMap<usize, usize> = HashMap::new();
        let mut children: HashMap<usize, Vec<usize>> = HashMap::new();
        let mut depth: HashMap<usize, usize> = HashMap::new();
        let mut tree = |root: usize, depth: &mut HashMap<usize, usize>| {
            let mut members = vec![root];
            depth.insert(root, 0);
            let mut queue = VecDeque::from([root]);
            while let Some(n) = queue.pop_front() {
                let mut next = near.get(&n).cloned().unwrap_or_default();
                next.sort_by_key(|m| (std::cmp::Reverse(fan_size(*m)), *m));
                for m in next {
                    if depth.contains_key(&m) {
                        continue;
                    }
                    depth.insert(m, depth[&n] + 1);
                    children.entry(n).or_default().push(m);
                    parent.insert(m, n);
                    lines.insert(pair(n, m));
                    members.push(m);
                    queue.push_back(m);
                }
            }
            members
        };
        let main = tree(0, &mut depth);

        let mut rest: Vec<usize> = (0..pieces.len())
            .filter(|n| matches!(pieces[*n], Piece::Subject { .. }) && !depth.contains_key(n))
            .collect();
        rest.sort_by_key(|n| (std::cmp::Reverse(near.get(n).map_or(0, Vec::len)), *n));
        let mut outer_depth: HashMap<usize, usize> = HashMap::new();
        let mut groups: Vec<Vec<usize>> = Vec::new();
        for start in rest {
            if !outer_depth.contains_key(&start) {
                groups.push(tree(start, &mut outer_depth));
            }
        }
        let outer: Vec<usize> = groups.iter().flatten().copied().collect();
        let far: HashSet<usize> = outer.iter().copied().collect();

        let mut layout = Self {
            bodies: pieces
                .iter()
                .enumerate()
                .map(|(n, piece)| Body {
                    at: Spot::default(),
                    radius: grow
                        * match piece {
                            Piece::Owner => OWNER_RADIUS,
                            Piece::Subject { .. } if far.contains(&n) => SUBJECT_RADIUS * FAR_SHARE,
                            Piece::Subject { .. } => SUBJECT_RADIUS,
                            Piece::Fact { .. } => FACT_RADIUS,
                        },
                    reach: 0.,
                    side: Side::Below,
                    far: far.contains(&n),
                    parent: parent.get(&n).copied(),
                })
                .collect(),
            names: pieces
                .iter()
                .enumerate()
                .map(|(n, piece)| match piece {
                    Piece::Subject { name } if far.contains(&n) => name * FAR_NAME * zoom,
                    Piece::Subject { name } => name * zoom,
                    _ => 0.,
                })
                .collect(),
            lines,
            zoom,
            grow,
        };
        for body in &mut layout.bodies {
            body.reach = body.radius;
        }
        for (&home, fan) in &fans {
            let rings = layout.fan_rings(home, fan.len());
            layout.bodies[home].reach = layout.fan_reach(home, rings - 1) + FACT_RADIUS * grow;
            for &fact in fan {
                if layout.bodies[home].far {
                    layout.bodies[fact].far = true;
                }
            }
        }

        let width = |layout: &Self, n: usize| {
            (layout.names[n] + ROOM).max(2. * layout.bodies[n].reach + CLEAR)
        };
        let mut needs: HashMap<usize, f32> = HashMap::new();
        let mut order: Vec<(usize, usize)> = depth
            .iter()
            .chain(&outer_depth)
            .map(|(n, d)| (*d, *n))
            .collect();
        order.sort_unstable_by_key(|(d, n)| (std::cmp::Reverse(*d), *n));
        for &(_, n) in &order {
            let below: f32 = children
                .get(&n)
                .into_iter()
                .flatten()
                .map(|c| needs[c])
                .sum();
            needs.insert(n, width(&layout, n).max(below));
        }
        let mean = (sx + sy) / 2.;
        let first_ring = |layout: &Self, root: usize, least: f32| {
            let total: f32 = children
                .get(&root)
                .into_iter()
                .flatten()
                .map(|c| needs[c])
                .sum();
            (total / (TAU * mean))
                .max(least)
                .max(layout.bodies[root].reach + layout.bodies[root].radius * 3.)
        };
        let first = first_ring(&layout, 0, FIRST_RING);
        let mut polar = layout.place_branches(0, &children, &depth, &needs, first, RING_STEP);
        layout.clear_branches(0, &children, &mut polar, (sx, sy));
        let lay = |layout: &mut Self, root: usize| {
            let first = first_ring(layout, root, FIRST_RING * FAR_SHARE);
            let step = RING_STEP * FAR_SHARE;
            let mut polar =
                layout.place_branches(root, &children, &outer_depth, &needs, first, step);
            layout.clear_branches(root, &children, &mut polar, (sx, sy));
        };
        for group in &groups {
            lay(&mut layout, group[0]);
        }
        layout.place_outer(&groups, main, (sx, sy), &lay);
        layout.place_fans(&fans);
        layout
    }

    fn name_box(&self, n: usize) -> (f32, f32, f32, f32) {
        let body = &self.bodies[n];
        let at = body.at;
        let reach = body.reach;
        let (mut l, mut t, mut r, mut b) = (at.x - reach, at.y - reach, at.x + reach, at.y + reach);
        let wide = self.names[n];
        if wide > 0. {
            let tall = NAME * self.zoom * if body.far { FAR_NAME } else { 1. } * 1.3;
            match body.side {
                Side::Right => {
                    r += NAME_GAP + wide;
                    t = t.min(at.y - tall / 2.);
                    b = b.max(at.y + tall / 2.);
                }
                Side::Left => {
                    l -= NAME_GAP + wide;
                    t = t.min(at.y - tall / 2.);
                    b = b.max(at.y + tall / 2.);
                }
                Side::Above => {
                    t -= NAME_GAP + tall;
                    l = l.min(at.x - wide / 2.);
                    r = r.max(at.x + wide / 2.);
                }
                Side::Below => {
                    b += NAME_GAP + tall;
                    l = l.min(at.x - wide / 2.);
                    r = r.max(at.x + wide / 2.);
                }
            }
        }
        (l, t, r, b)
    }

    fn fit_scale(&self, wide: f32, tall: f32) -> f32 {
        let Some((low, high)) = self.extent() else {
            return 1.;
        };
        ((wide / (high.x - low.x).max(1.)).min(tall / (high.y - low.y).max(1.)))
            .clamp(CLEAR_FROM, 1.)
    }

    pub(crate) fn len(&self) -> usize {
        self.bodies.len()
    }

    pub(crate) fn at(&self, body: usize) -> Spot {
        self.bodies[body].at
    }

    #[cfg(test)]
    pub(crate) fn radius(&self, body: usize) -> f32 {
        self.bodies[body].radius
    }

    /// The radius of `body` on a map drawn at `scale`, in the map's units.
    pub(crate) fn drawn_radius(&self, body: usize, scale: f32) -> f32 {
        self.bodies[body].radius / self.grow.max(f32::EPSILON) * body_zoom(scale)
    }

    /// How wide the name beside `body` is at full size, nothing for a body with no name beside
    /// it.
    pub(crate) fn name_width(&self, body: usize) -> f32 {
        self.names[body] / self.zoom.max(f32::EPSILON)
    }

    pub(crate) fn side(&self, body: usize) -> Side {
        self.bodies[body].side
    }

    /// Whether `body` waits on the outer ring, linked to nothing the owner's facts name.
    pub(crate) fn is_far(&self, body: usize) -> bool {
        self.bodies[body].far
    }

    /// Whether the line between `a` and `b` is drawn before anyone points at either.
    pub(crate) fn shows_line(&self, a: usize, b: usize) -> bool {
        self.lines.contains(&pair(a, b))
    }

    /// Moves `body` by `x` and `y`, with `along` going with it.
    pub(crate) fn shift(&mut self, body: usize, x: f32, y: f32, along: &[usize]) {
        for &n in std::iter::once(&body).chain(along) {
            let at = self.bodies[n].at;
            self.bodies[n].at = Spot::new(at.x + x, at.y + y);
        }
    }

    /// The smallest box around every body, names included, as its two corners.
    pub(crate) fn extent(&self) -> Option<(Spot, Spot)> {
        let mut boxes = (0..self.bodies.len()).map(|n| self.name_box(n));
        let first = boxes.next()?;
        let (l, t, r, b) = boxes.fold(first, |a, b| {
            (a.0.min(b.0), a.1.min(b.1), a.2.max(b.2), a.3.max(b.3))
        });
        Some((Spot::new(l, t), Spot::new(r, b)))
    }

    /// The body under `at` on a map drawn at `scale`, the one on top when bodies overlap.
    pub(crate) fn body_at(&self, at: Spot, slack: f32, scale: f32) -> Option<usize> {
        (0..self.bodies.len())
            .rev()
            .find(|&n| self.bodies[n].at.distance(at) <= self.drawn_radius(n, scale) + slack)
    }
}

fn segments_cross(a: (Spot, Spot), b: (Spot, Spot)) -> bool {
    let turn = |p: Spot, q: Spot, r: Spot| (q.x - p.x) * (r.y - p.y) - (q.y - p.y) * (r.x - p.x);
    let d1 = turn(b.0, b.1, a.0);
    let d2 = turn(b.0, b.1, a.1);
    let d3 = turn(a.0, a.1, b.0);
    let d4 = turn(a.0, a.1, b.1);
    d1 * d2 < 0. && d3 * d4 < 0.
}

mod branches;
mod fans;

#[cfg(test)]
#[path = "map_layout.test.rs"]
mod tests;
