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
use std::f32::consts::FRAC_PI_2;
use std::f32::consts::PI;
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

/// The names on a map at `scale` are drawn this many times their full size.
pub(crate) fn name_zoom(scale: f32) -> f32 {
    scale.clamp(0.8, 1.4)
}

/// How much bigger than the map's scale a map drawn at `scale` draws its circles and dots, so
/// they stay easy to see and to point at.
pub(crate) fn body_zoom(scale: f32) -> f32 {
    scale.max(0.55) / scale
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

    fn ring_radius(first: f32, step: f32, depth: usize) -> f32 {
        first + step * depth.saturating_sub(1) as f32
    }

    fn place_branches(
        &mut self,
        root: usize,
        children: &HashMap<usize, Vec<usize>>,
        depth: &HashMap<usize, usize>,
        needs: &HashMap<usize, f32>,
        first: f32,
        step: f32,
    ) -> Vec<(usize, f32, f32)> {
        let mut polar = Vec::new();
        let mut slices = vec![(root, -FRAC_PI_2 - PI, -FRAC_PI_2 + PI)];
        while let Some((n, from, to)) = slices.pop() {
            let Some(kids) = children.get(&n) else {
                continue;
            };
            let (from, to) = if n == root {
                (from, to)
            } else {
                let d = depth[&n];
                let inner = Self::ring_radius(first, step, d);
                let outer = Self::ring_radius(first, step, d + 1);
                let widest = widest_opening(inner, outer);
                let middle = (from + to) / 2.;
                let half = ((to - from) / 2.).min(widest / 2.);
                (middle - half, middle + half)
            };
            let sum: f32 = kids.iter().map(|k| needs[k]).sum::<f32>().max(1.);
            let mut at = from;
            for &k in kids {
                let share = (to - from) * needs[&k] / sum;
                let angle = at + share / 2.;
                let r = Self::ring_radius(first, step, depth[&k]);
                self.bodies[k].side = side_of(angle);
                polar.push((k, angle, r));
                slices.push((k, at, at + share));
                at += share;
            }
        }
        polar.sort_by(|a, b| a.2.total_cmp(&b.2).then(a.0.cmp(&b.0)));
        polar
    }

    fn clear_branches(
        &mut self,
        root: usize,
        children: &HashMap<usize, Vec<usize>>,
        polar: &mut [(usize, f32, f32)],
        (sx, sy): (f32, f32),
    ) {
        self.bodies[root].at = Spot::default();
        let index: HashMap<usize, usize> = polar
            .iter()
            .enumerate()
            .map(|(i, (n, _, _))| (*n, i))
            .collect();
        let mut done = vec![root];
        for i in 0..polar.len() {
            let n = polar[i].0;
            let mut below = vec![n];
            let mut k = 0;
            while k < below.len() {
                below.extend(children.get(&below[k]).into_iter().flatten().copied());
                k += 1;
            }
            for _ in 0..1000 {
                let (_, angle, r) = polar[i];
                self.bodies[n].at = Spot::new(r * sx * angle.cos(), r * sy * angle.sin());
                let mine = self.name_box(n);
                if !done
                    .iter()
                    .any(|&m| boxes_meet(mine, self.name_box(m), CLEAR))
                {
                    break;
                }
                for m in &below {
                    polar[index[m]].2 += PUSH;
                }
            }
            done.push(n);
        }
    }

    fn place_outer(
        &mut self,
        groups: &[Vec<usize>],
        mut placed: Vec<usize>,
        (sx, sy): (f32, f32),
        lay: &dyn Fn(&mut Self, usize),
    ) {
        if groups.is_empty() {
            return;
        }
        let polar = |at: Spot| {
            let (x, y) = (at.x / sx, at.y / sy);
            (y.atan2(x), x.hypot(y))
        };
        let inner: Vec<(f32, f32)> = placed
            .iter()
            .filter(|n| **n != 0)
            .map(|&n| polar(self.bodies[n].at))
            .collect();
        let widest = inner.iter().map(|(_, r)| *r).fold(FIRST_RING, f32::max);
        let footprint = |layout: &Self, group: &[usize]| {
            let (l, t, r, b) = group
                .iter()
                .map(|&n| layout.name_box(n))
                .reduce(|a, b| (a.0.min(b.0), a.1.min(b.1), a.2.max(b.2), a.3.max(b.3)))
                .unwrap_or_default();
            (r - l).max(b - t) + CLEAR
        };
        let sizes: Vec<f32> = groups.iter().map(|g| footprint(self, g)).collect();
        let total: f32 = sizes.iter().sum();
        let base = (widest * 0.8 + OUTER_GAP).max(total / (TAU * (sx + sy) / 2.));
        let mut turned = -FRAC_PI_2;
        for (group, size) in groups.iter().zip(sizes) {
            let share = size / total * TAU;
            let angle = turned + share / 2.;
            turned += share;
            let root = group[0];
            self.bodies[root].side = side_of(angle);
            lay(self, root);
            let local: Vec<Spot> = group.iter().map(|&n| self.bodies[n].at).collect();
            let mut r = base;
            loop {
                let middle = Spot::new(r * sx * angle.cos(), r * sy * angle.sin());
                for (&n, at) in group.iter().zip(&local) {
                    self.bodies[n].at = Spot::new(middle.x + at.x, middle.y + at.y);
                }
                if r > 100_000. || self.sits_clear(group, &placed, &inner, &polar) {
                    break;
                }
                r += PUSH;
            }
            placed.extend(group);
        }
    }

    fn sits_clear(
        &self,
        group: &[usize],
        placed: &[usize],
        inner: &[(f32, f32)],
        polar: &dyn Fn(Spot) -> (f32, f32),
    ) -> bool {
        let beyond = group.iter().all(|&n| {
            let (angle, r) = polar(self.bodies[n].at);
            inner.iter().all(|(a, other)| {
                let d = (a - angle).rem_euclid(TAU);
                d.min(TAU - d) >= 0.9 || r >= other + OUTER_GAP
            })
        });
        if !beyond {
            return false;
        }
        let mine: HashSet<usize> = group.iter().copied().collect();
        let theirs: HashSet<usize> = placed.iter().copied().collect();
        let boxes_clear = group.iter().all(|&n| {
            let own = self.name_box(n);
            placed
                .iter()
                .all(|&m| !boxes_meet(own, self.name_box(m), CLEAR))
        });
        if !boxes_clear {
            return false;
        }
        let segment = |&(a, b): &(usize, usize)| (self.bodies[a].at, self.bodies[b].at);
        let new: Vec<(Spot, Spot)> = self
            .lines
            .iter()
            .filter(|(a, b)| mine.contains(a) && mine.contains(b))
            .map(segment)
            .collect();
        let old: Vec<(Spot, Spot)> = self
            .lines
            .iter()
            .filter(|(a, b)| theirs.contains(a) && theirs.contains(b))
            .map(segment)
            .collect();
        let new_past_old = new.iter().all(|line| {
            !old.iter().any(|other| segments_cross(*line, *other))
                && placed
                    .iter()
                    .all(|&m| !segment_meets_box(*line, self.name_box(m)))
        });
        new_past_old
            && old.iter().all(|line| {
                group
                    .iter()
                    .all(|&n| !segment_meets_box(*line, self.name_box(n)))
            })
    }

    fn fan_rings(&self, n: usize, count: usize) -> usize {
        let mut left = count;
        let mut rings = 0;
        while left > 0 {
            left = left.saturating_sub(self.fan_room(n, rings));
            rings += 1;
        }
        rings
    }

    fn fan_reach(&self, n: usize, ring: usize) -> f32 {
        self.bodies[n].radius + (FACT_GAP + FACT_RADIUS + FACT_STEP * ring as f32) * self.grow
    }

    fn fan_room(&self, n: usize, ring: usize) -> usize {
        let reach = self.fan_reach(n, ring);
        if n == 0 {
            ((TAU * reach / (FACT_STEP * self.grow)) as usize).max(1)
        } else {
            2 * ((FAN_ARC * reach / (FACT_STEP * self.grow)) as usize + 1)
        }
    }

    fn place_fans(&mut self, fans: &HashMap<usize, Vec<usize>>) {
        for (&home, fan) in fans {
            let at = self.bodies[home].at;
            let round = home == 0;
            let toward = match self.bodies[home].parent {
                _ if round => -FRAC_PI_2,
                Some(parent) => {
                    let to = self.bodies[parent].at;
                    (to.y - at.y).atan2(to.x - at.x)
                }
                None => match self.bodies[home].side {
                    Side::Above => FRAC_PI_2,
                    Side::Below => -FRAC_PI_2,
                    Side::Left => 0.,
                    Side::Right => PI,
                },
            };
            let mut ring = 0;
            let mut k = 0;
            let mut before = 0;
            for &fact in fan {
                if k >= self.fan_room(home, ring) {
                    before += self.fan_room(home, ring);
                    ring += 1;
                    k = 0;
                }
                let reach = self.fan_reach(home, ring);
                let angle = if round {
                    let here = self.fan_room(home, ring).min(fan.len() - before);
                    toward + TAU * k as f32 / here as f32
                } else {
                    let side = if k % 2 == 0 { 1. } else { -1. };
                    toward + side * (FAN_START + FACT_STEP * self.grow / reach * (k / 2) as f32)
                };
                self.bodies[fact].at =
                    Spot::new(at.x + reach * angle.cos(), at.y + reach * angle.sin());
                k += 1;
            }
        }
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
        ((wide / (high.x - low.x).max(1.)).min(tall / (high.y - low.y).max(1.))).clamp(0.3, 1.)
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

const FAN_START: f32 = 0.45;
const FAN_ARC: f32 = PI - 1.15;

const SIDEWAYS: f32 = 2.;

fn segments_cross(a: (Spot, Spot), b: (Spot, Spot)) -> bool {
    let turn = |p: Spot, q: Spot, r: Spot| (q.x - p.x) * (r.y - p.y) - (q.y - p.y) * (r.x - p.x);
    let d1 = turn(b.0, b.1, a.0);
    let d2 = turn(b.0, b.1, a.1);
    let d3 = turn(a.0, a.1, b.0);
    let d4 = turn(a.0, a.1, b.1);
    d1 * d2 < 0. && d3 * d4 < 0.
}

fn segment_meets_box((from, to): (Spot, Spot), (l, t, r, b): (f32, f32, f32, f32)) -> bool {
    let (mut low, mut high) = (0_f32, 1_f32);
    for (start, step, least, most) in [(from.x, to.x - from.x, l, r), (from.y, to.y - from.y, t, b)]
    {
        if step.abs() < f32::EPSILON {
            if start < least || start > most {
                return false;
            }
            continue;
        }
        let (a, b) = ((least - start) / step, (most - start) / step);
        low = low.max(a.min(b));
        high = high.min(a.max(b));
        if low > high {
            return false;
        }
    }
    true
}

fn widest_opening(inner_ring: f32, outer_ring: f32) -> f32 {
    2. * (inner_ring / outer_ring).clamp(-1., 1.).acos()
}

fn side_of(angle: f32) -> Side {
    let (x, y) = (angle.cos(), angle.sin());
    if x > SIDEWAYS {
        Side::Right
    } else if x < -SIDEWAYS {
        Side::Left
    } else if y < -0.2 {
        Side::Above
    } else {
        Side::Below
    }
}

#[cfg(test)]
#[path = "map_layout.test.rs"]
mod tests;
