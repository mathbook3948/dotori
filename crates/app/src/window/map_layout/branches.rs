use std::collections::HashMap;
use std::collections::HashSet;
use std::f32::consts::FRAC_PI_2;
use std::f32::consts::PI;
use std::f32::consts::TAU;

use super::CLEAR;
use super::FIRST_RING;
use super::Layout;
use super::OUTER_GAP;
use super::PUSH;
use super::Side;
use super::Spot;
use super::boxes_meet;
use super::segments_cross;

const SIDEWAYS: f32 = 2.;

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

impl Layout {
    fn ring_radius(first: f32, step: f32, depth: usize) -> f32 {
        first + step * depth.saturating_sub(1) as f32
    }

    pub(super) fn place_branches(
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

    pub(super) fn clear_branches(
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

    pub(super) fn place_outer(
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
}
