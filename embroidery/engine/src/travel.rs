//! Getting from one place to another inside a shape, so the thread stays hidden.

use crate::geometry::Point;
use crate::raster::{Region, PIXEL};

/// Points to pass through on the way from `from` to `to`. The last one is always `to`.
///
/// The shortest way always squeezes past the same inside corners, which piles up
/// thread there. So routes take turns keeping 0, 1, 2 or 3 mm away from the edge.
pub fn route(region: &Region, from: Point, to: Point) -> Vec<Point> {
    const DETOUR: usize = 5; // pixels, 1 mm
    if (Walk { region, from, to, margin: 0.0 }).is_clear(from, to) {
        return vec![to];
    }
    let margin = region.next_detour() * DETOUR;
    let mut route = Walk { region, from, to, margin: margin as f64 }.shortest();
    if route.is_none() && margin > 0 {
        route = Walk { region, from, to, margin: 0.0 }.shortest();
    }
    route.unwrap_or_else(|| vec![to])
}

struct Walk<'a> {
    region: &'a Region,
    from: Point,
    to: Point,
    /// Pixels to stay away from the edge, except close to the ends of the route.
    margin: f64,
}

impl Walk<'_> {
    fn allows(&self, i: usize) -> bool {
        if !self.region.mask[i] {
            return false;
        }
        if self.margin == 0.0 || self.region.clearance()[i] >= self.margin * self.margin {
            return true;
        }
        let p = self.region.center_of(i);
        let near_end = (self.margin + 2.0) * PIXEL;
        p.distance(self.from) < near_end || p.distance(self.to) < near_end
    }

    /// Can the needle go straight from `a` to `b`?
    fn is_clear(&self, a: Point, b: Point) -> bool {
        let steps = (a.distance(b) / PIXEL).ceil().max(1.0) as usize;
        (1..steps).all(|i| {
            let p = a.lerp(b, i as f64 / steps as f64);
            self.region.index_at(p).is_some_and(|i| self.allows(i))
        })
    }

    fn shortest(&self) -> Option<Vec<Point>> {
        let start = nearest_filled(self.region, self.from)?;
        let end = nearest_filled(self.region, self.to)?;
        let toward_end = self.flood_from(end, start)?;
        let mut steps = Vec::new();
        let mut at = start;
        while at != end {
            steps.push(self.region.center_of(at));
            at = toward_end[at]?;
        }
        steps.push(self.to);
        Some(self.straighten(&steps))
    }

    /// For each pixel reached, the next pixel on the way back to `source`.
    fn flood_from(&self, source: usize, target: usize) -> Option<Vec<Option<usize>>> {
        let width = self.region.width as isize;
        let around = [-1, 1, -width, width, -width - 1, -width + 1, width - 1, width + 1];
        let mut previous = vec![None; self.region.mask.len()];
        previous[source] = Some(source);
        let mut frontier = vec![source];
        while previous[target].is_none() {
            let mut next = Vec::new();
            for &i in &frontier {
                for step in around {
                    let j = (i as isize + step) as usize;
                    if previous[j].is_none() && self.allows(j) {
                        previous[j] = Some(i);
                        next.push(j);
                    }
                }
            }
            if next.is_empty() {
                return None;
            }
            frontier = next;
        }
        Some(previous)
    }

    /// Replace runs of pixel steps with straight lines where nothing is in the way.
    fn straighten(&self, steps: &[Point]) -> Vec<Point> {
        const STRIDE: usize = 3;
        let mut result = Vec::new();
        let mut at = self.from;
        let mut i = 0;
        while i < steps.len() {
            let mut reach = i;
            while reach + STRIDE < steps.len() && self.is_clear(at, steps[reach + STRIDE]) {
                reach += STRIDE;
            }
            if reach == i && reach + 1 < steps.len() && self.is_clear(at, steps[reach + 1]) {
                reach += 1;
            }
            at = steps[reach];
            result.push(at);
            i = reach + 1;
        }
        result
    }
}

/// The filled pixel closest to a position, looking up to 12 pixels away.
fn nearest_filled(region: &Region, p: Point) -> Option<usize> {
    let (x, y) = region.pixel_at(p);
    (0..=12).step_by(3).find_map(|reach: i64| {
        let mut best: Option<(i64, usize)> = None;
        for row in (y - reach).max(0)..=(y + reach).min(region.height as i64 - 1) {
            for column in (x - reach).max(0)..=(x + reach).min(region.width as i64 - 1) {
                let i = row as usize * region.width + column as usize;
                let distance = (column - x).pow(2) + (row - y).pow(2);
                if region.mask[i] && best.is_none_or(|(closest, _)| distance < closest) {
                    best = Some((distance, i));
                }
            }
        }
        best.map(|(_, i)| i)
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::geometry::point;

    #[test]
    fn goes_around_a_notch_instead_of_across_it() {
        // a U shape: 60 x 60 pixels with a slot cut from the top
        let pixels: Vec<usize> = (10..70)
            .flat_map(|y| (10..70).map(move |x| (x, y)))
            .filter(|&(x, y)| !(30..50).contains(&x) || y >= 50)
            .map(|(x, y)| y * 100 + x)
            .collect();
        let region = Region::new(&pixels, 100);
        for _ in 0..4 {
            let (from, to) = (point(40.0, 40.0), point(120.0, 40.0));
            let way = route(&region, from, to);
            assert!(way.len() > 1);
            assert_eq!(*way.last().unwrap(), to);
            assert!(way.iter().any(|p| p.y >= 98.0));
        }
    }
}
