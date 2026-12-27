//! Records what the needle does.

use serde::{Deserialize, Serialize};

use crate::geometry::{point, Point};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Stitch {
    pub x: i32,
    pub y: i32,
    /// Move here without sewing.
    pub jump: bool,
}

/// Default shortest stitch, 0.4 mm. Shorter ones bunch up thread.
pub const SHORTEST: f64 = 4.0;
/// How far tie stitches go back and forth.
const TIE: f64 = 6.0;

pub struct Needle {
    pub stitches: Vec<Stitch>,
    /// Where the previous color ended.
    parked: Point,
    last: Option<Point>,
}

impl Needle {
    pub fn new(parked: Point) -> Needle {
        Needle { stitches: Vec::new(), parked, last: None }
    }

    pub fn position(&self) -> Point {
        self.last.unwrap_or(self.parked)
    }

    pub fn has_sewn(&self) -> bool {
        self.last.is_some()
    }

    fn push(&mut self, p: Point, jump: bool) -> Point {
        let (x, y) = ((p.x + 0.5).floor(), (p.y + 0.5).floor());
        self.stitches.push(Stitch { x: x as i32, y: y as i32, jump });
        point(x, y)
    }

    /// One stitch, skipped if it would be shorter than `shortest`.
    pub fn stitch_min(&mut self, to: Point, shortest: f64) {
        let rounded = point((to.x + 0.5).floor(), (to.y + 0.5).floor());
        if self.last.is_some_and(|last| rounded.distance(last) < shortest) {
            return;
        }
        self.last = Some(self.push(to, false));
    }

    pub fn stitch(&mut self, to: Point) {
        self.stitch_min(to, SHORTEST);
    }

    /// A straight line of stitches no longer than `longest`.
    pub fn run(&mut self, to: Point, longest: f64) {
        let from = self.position();
        let count = (from.distance(to) / longest).ceil().max(1.0) as usize;
        for i in 1..=count {
            self.stitch(from.lerp(to, i as f64 / count as f64));
        }
    }

    pub fn run_along(&mut self, line: &[Point], longest: f64) {
        for &p in line {
            self.run(p, longest);
        }
    }

    /// Tie off, jump to a new place and tie in, hiding the tie stitches along `inward`.
    pub fn start_at(&mut self, p: Point, inward: Point) {
        self.tie_off();
        let landed = self.push(p, true);
        self.last = Some(landed);
        self.tie(inward);
    }

    /// Secure the thread by stitching back over what was just sewn.
    pub fn tie_off(&mut self) {
        let Some(last) = self.last else { return };
        let back = self
            .stitches
            .iter()
            .rev()
            .map(|s| point(f64::from(s.x), f64::from(s.y)))
            .find(|p| p.distance(last) >= TIE)
            .map_or(point(1.0, 0.0), |p| (p - last).unit());
        self.tie(back);
    }

    fn tie(&mut self, direction: Point) {
        let Some(last) = self.last else { return };
        for _ in 0..2 {
            self.push(last + direction * TIE, false);
            self.push(last, false);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn runs_are_split_and_tie_offs_stay_on_the_line() {
        let mut needle = Needle::new(Point::default());
        needle.start_at(point(0.0, 0.0), point(1.0, 0.0));
        needle.run(point(100.0, 0.0), 25.0);
        needle.tie_off();
        assert!(needle.stitches.iter().all(|s| (0..=100).contains(&s.x) && s.y == 0));
        assert_eq!(needle.stitches.iter().filter(|s| s.jump).count(), 1);
    }
}
