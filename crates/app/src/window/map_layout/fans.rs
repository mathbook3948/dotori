use std::collections::HashMap;
use std::f32::consts::FRAC_PI_2;
use std::f32::consts::PI;
use std::f32::consts::TAU;

use super::FACT_GAP;
use super::FACT_RADIUS;
use super::FACT_STEP;
use super::Layout;
use super::Side;
use super::Spot;

const FAN_START: f32 = 0.45;

const FAN_ARC: f32 = PI - 1.15;

impl Layout {
    pub(super) fn fan_rings(&self, n: usize, count: usize) -> usize {
        let mut left = count;
        let mut rings = 0;
        while left > 0 {
            left = left.saturating_sub(self.fan_room(n, rings));
            rings += 1;
        }
        rings
    }

    pub(super) fn fan_reach(&self, n: usize, ring: usize) -> f32 {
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

    pub(super) fn place_fans(&mut self, fans: &HashMap<usize, Vec<usize>>) {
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
}
