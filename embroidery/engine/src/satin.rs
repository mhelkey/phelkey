//! Satin: zigzag stitches across a stroke, following its center line.

use std::collections::HashSet;

use crate::geometry::{resample, Point};
use crate::needle::Needle;
use crate::raster::{patches, Region, PIXEL};
use crate::skeleton::{depth_map, Skeleton};
use crate::travel::route;

/// The two needle positions across a stroke, one on each side.
pub type Rung = [Point; 2];

/// Width of the thread, 0.4 mm.
const THREAD: f64 = 4.0;

struct Junction {
    center: Point,
    strokes: Vec<usize>,
}

struct Stroke {
    from: usize,
    to: usize,
    center_line: Vec<Point>,
    rungs: Vec<Rung>,
    /// As drawn, in stitch units.
    width: f64,
    /// Too thin for satin: sewn as a running stitch, out and back.
    is_thin: bool,
    sewn: bool,
}

/// A shape planned as satin strokes.
pub struct SatinPlan {
    junctions: Vec<Junction>,
    strokes: Vec<Stroke>,
}

/// Can this shape be sewn as satin? Too wide or too round shapes are better filled.
pub fn is_suitable(region: &Region) -> bool {
    suits(region, &depth_map(region))
}

fn suits(region: &Region, depth: &[f64]) -> bool {
    /// Longer satin stitches snag.
    const WIDEST: f64 = 70.0;
    let deepest = depth.iter().copied().fold(0.0, f64::max);
    let width = 2.0 * deepest - 1.0;
    let pixels = region.area_mm2 * 100.0 / PIXEL / PIXEL;
    width * PIXEL <= WIDEST && pixels / (width * width) >= 2.0
}

/// Drawings often have a few solid spots joined to long thin lines. Split those, so the
/// spots can be filled and the lines sewn as satin. `None` if it isn't that kind of shape.
pub fn split_solid_spots(region: &Region) -> Option<Vec<Region>> {
    /// Half the width of the narrowest solid spot, in pixels (5 mm wide).
    const RADIUS: f64 = 12.0;
    /// On average. Wider shapes, such as the border of a logo, look best filled in one piece.
    const WIDEST_LINES_MM: f64 = 2.0;
    /// Lines have to make up this share of the shape.
    const MOSTLY_LINES: f64 = 0.5;
    const SMALLEST: usize = 30;
    if region.stroke_mm > WIDEST_LINES_MM {
        return None;
    }
    let depth = depth_map(region);
    if suits(region, &depth) {
        return None;
    }
    // everything a coin of that size can cover without leaving the shape is solid
    let mut is_solid = vec![false; depth.len()];
    let reach = RADIUS as usize;
    for i in (0..depth.len()).filter(|&i| depth[i] > RADIUS) {
        let (x, y) = (i % region.width, i / region.width);
        for row in y.saturating_sub(reach)..=(y + reach).min(region.height - 1) {
            for column in x.saturating_sub(reach)..=(x + reach).min(region.width - 1) {
                let distance = (column.abs_diff(x) as f64).hypot(row.abs_diff(y) as f64);
                let j = row * region.width + column;
                is_solid[j] |= region.mask[j] && distance <= RADIUS;
            }
        }
    }

    let kinds: Vec<i8> = (0..depth.len())
        .map(|i| match (region.mask[i], is_solid[i]) {
            (false, _) => -1,
            (true, solid) => i8::from(solid),
        })
        .collect();
    let (mut solid, mut lines) = (Vec::new(), Vec::new());
    for patch in patches(&kinds, region.width, |kind| kind >= 0) {
        // little corners stay with the spot they belong to
        let is_line = patch.label == 0 && patch.pixels.len() >= SMALLEST;
        if is_line { &mut lines } else { &mut solid }.push(patch.pixels);
    }
    let count = |parts: &[Vec<usize>]| parts.iter().map(Vec::len).sum::<usize>() as f64;
    if count(&lines) < MOSTLY_LINES * (count(&lines) + count(&solid)) {
        return None;
    }

    let mut spots = vec![-1; depth.len()];
    solid.iter().flatten().for_each(|&i| spots[i] = 0);
    let spots = patches(&spots, region.width, |spot| spot == 0)
        .into_iter()
        .filter(|patch| patch.pixels.len() >= SMALLEST)
        .map(|patch| region.part(&patch.pixels));
    let lines = lines.into_iter().map(|pixels| {
        // reach a little into the spot, so no gap opens between the two
        let mask = tucked_under(region, pixels);
        let pixels: Vec<usize> = (0..mask.len()).filter(|&i| mask[i]).collect();
        region.part(&pixels)
    });
    Some(spots.chain(lines).collect())
}

impl SatinPlan {
    /// `forced` skips the check for wide or round shapes. `pull` is added on both sides.
    /// With `thin_runs`, lines too thin for satin become running stitches.
    pub fn new(
        region: &Region,
        spacing: f64,
        pull: f64,
        forced: bool,
        thin_runs: bool,
    ) -> Option<SatinPlan> {
        /// Narrower satin is lumpy, and comes out much heavier than the drawing.
        const THINNEST_SATIN: f64 = 13.0;
        let depth = depth_map(region);
        if !forced && !suits(region, &depth) {
            return None;
        }
        let skeleton = Skeleton::new(region, depth);
        if skeleton.edges.is_empty() {
            return None;
        }

        let junctions: Vec<Junction> = skeleton
            .nodes
            .iter()
            .map(|node| {
                let sum = node
                    .pixels
                    .iter()
                    .map(|&i| region.center_of(i))
                    .fold(Point::default(), |a, b| a + b);
                Junction {
                    center: sum * (1.0 / node.pixels.len() as f64),
                    strokes: node.edges.clone(),
                }
            })
            .collect();

        let ruler = Ruler { region, depth: &skeleton.depth, spacing, pull };
        let strokes = skeleton
            .edges
            .iter()
            .map(|edge| {
                let mut line: Vec<Point> =
                    edge.pixels.iter().map(|&i| region.center_of(i)).collect();
                let last = line.len() - 1;
                line[0] = junctions[edge.from].center;
                line[last] = junctions[edge.to].center;
                let mut line = smooth_line(line);
                for node in [edge.from, edge.to] {
                    let node = &skeleton.nodes[node];
                    if node.edges.len() == 1 && !node.on_ring {
                        ruler.extend_to_edge(&mut line);
                    }
                    line.reverse();
                }
                let center_line = resample(&line, spacing / 2.0);
                let width = ruler.typical_width(&center_line);
                let is_thin = thin_runs && width < THINNEST_SATIN;
                let trim = if thin_runs { trim_for_thread(width) } else { 0.0 };
                let rungs = ruler.rungs(&center_line, trim);
                Stroke {
                    from: edge.from,
                    to: edge.to,
                    center_line,
                    rungs,
                    width,
                    is_thin,
                    sewn: false,
                }
            })
            .collect();

        let mut plan = SatinPlan { junctions, strokes };
        plan.trim_overlaps(region, spacing);
        for stroke in &mut plan.strokes {
            stagger_crowded_ends(&mut stroke.rungs, spacing);
        }
        Some(plan)
    }

    /// Where strokes meet, stop a stroke just inside the junction if the others
    /// already cover it. Shorter strokes give way first.
    fn trim_overlaps(&mut self, region: &Region, spacing: f64) {
        /// Rungs this far under the other strokes still get sewn, to hide the join.
        const TUCK: f64 = 8.0;
        const FEWEST_RUNGS: usize = 6;
        if self.junctions.iter().all(|j| j.strokes.len() <= 2) {
            return;
        }
        let mut layers = vec![0u16; region.mask.len()];
        for stroke in self.strokes.iter().filter(|stroke| !stroke.is_thin) {
            covered_pixels(region, &stroke.rungs).iter().for_each(|&i| layers[i] += 1);
        }
        let tuck = (TUCK / (spacing / 2.0)).round() as usize;
        let mut order: Vec<usize> =
            (0..self.strokes.len()).filter(|&s| !self.strokes[s].is_thin).collect();
        order.sort_by_key(|&s| self.strokes[s].center_line.len());

        for s in order {
            let stroke = &self.strokes[s];
            covered_pixels(region, &stroke.rungs).iter().for_each(|&i| layers[i] -= 1);
            let is_covered = |rung: &Rung| {
                let inside: Vec<usize> = (1..20)
                    .filter_map(|t| region.index_at(rung[0].lerp(rung[1], f64::from(t) / 20.0)))
                    .filter(|&i| region.mask[i])
                    .collect();
                let covered = inside.iter().filter(|&&i| layers[i] > 0).count();
                covered > 0 && covered as f64 >= inside.len() as f64 * 0.85
            };
            let spare = |junction: usize, covered: usize| {
                let meets = self.junctions[junction].strokes.len() > 2;
                if meets {
                    covered.saturating_sub(tuck)
                } else {
                    0
                }
            };
            let count = stroke.rungs.len();
            let start =
                spare(stroke.from, stroke.rungs.iter().take_while(|r| is_covered(r)).count());
            let end =
                spare(stroke.to, stroke.rungs.iter().rev().take_while(|r| is_covered(r)).count());
            if start + end + FEWEST_RUNGS <= count {
                self.strokes[s].rungs = self.strokes[s].rungs[start..count - end].to_vec();
            }
            covered_pixels(region, &self.strokes[s].rungs).iter().for_each(|&i| layers[i] += 1);
        }
    }

    /// Parts of the shape the satin misses, such as sharp corners. Fill these first.
    pub fn bare_spots(&self, region: &Region) -> Vec<Region> {
        const REACH: i64 = 3;
        const SMALLEST: usize = 15;
        let (width, height) = (region.width as i64, region.height as i64);
        let mut covered = vec![false; region.mask.len()];
        for stroke in &self.strokes {
            for (i, pair) in stroke.rungs.windows(2).enumerate() {
                let side = i % 2;
                mark_line(region, &mut covered, pair[0][side], pair[1][1 - side]);
            }
        }

        let is_bare = |x: i64, y: i64| {
            let (mut inside, mut bare) = (0, 0);
            for row in (y - REACH).max(0)..=(y + REACH).min(height - 1) {
                for column in (x - REACH).max(0)..=(x + REACH).min(width - 1) {
                    let i = (row * width + column) as usize;
                    inside += i32::from(region.mask[i]);
                    bare += i32::from(region.mask[i] && !covered[i]);
                }
            }
            f64::from(bare) > f64::from(inside) * 0.35
        };
        let bare: Vec<i8> = (0..region.mask.len())
            .map(|i| i8::from(region.mask[i] && is_bare(i as i64 % width, i as i64 / width)))
            .collect();

        patches(&bare, region.width, |label| label == 1)
            .into_iter()
            .filter(|patch| patch.pixels.len() >= SMALLEST)
            .map(|patch| region.with_mask(tucked_under(region, patch.pixels)))
            .collect()
    }

    /// The junction or stroke end closest to a point.
    pub fn nearest_junction(&self, p: Point) -> usize {
        let distance = |j: usize| self.junctions[j].center.distance(p);
        (0..self.junctions.len()).min_by(|&a, &b| distance(a).total_cmp(&distance(b))).unwrap_or(0)
    }

    /// Sew every stroke: a running stitch out along the center, satin on the way back
    /// (or another running stitch if the stroke is thin).
    /// `prepare` sews whatever goes under the satin at a junction, when the needle first
    /// gets there.
    pub fn sew(
        mut self,
        needle: &mut Needle,
        region: &Region,
        enter: impl FnOnce(&mut Needle, Point),
        mut prepare: impl FnMut(&mut Needle, usize),
    ) {
        let Some(first) = self.nearest_unsewn(needle.position()) else { return };
        enter(needle, self.junctions[first].center);
        self.sew_from(first, needle, &mut prepare);
        while let Some(next) = self.nearest_unsewn(needle.position()) {
            let way = route(region, needle.position(), self.junctions[next].center);
            needle.run_along(&way, 25.0);
            self.sew_from(next, needle, &mut prepare);
        }
    }

    fn nearest_unsewn(&self, from: Point) -> Option<usize> {
        (0..self.junctions.len())
            .filter(|&j| self.junctions[j].strokes.iter().any(|&s| !self.strokes[s].sewn))
            .min_by(|&a, &b| {
                let distance = |j: usize| self.junctions[j].center.distance(from);
                distance(a).total_cmp(&distance(b))
            })
    }

    /// Everything beyond a stroke is sewn before the stroke itself, so its
    /// running stitch ends up hidden and the needle comes back to where it began.
    fn sew_from(
        &mut self,
        junction: usize,
        needle: &mut Needle,
        prepare: &mut impl FnMut(&mut Needle, usize),
    ) {
        const RUNNING_STITCH: f64 = 18.0;
        const LONGEST_SATIN: f64 = 75.0;
        /// Two strands side by side leave a gap in lines wider than this.
        const WIDEST_PAIR: f64 = 9.0;
        prepare(needle, junction);
        for s in self.junctions[junction].strokes.clone() {
            if self.strokes[s].sewn {
                continue;
            }
            self.strokes[s].sewn = true;
            let forward = self.strokes[s].from == junction;
            let mut center_line = std::mem::take(&mut self.strokes[s].center_line);
            let mut rungs = std::mem::take(&mut self.strokes[s].rungs);
            if !forward {
                center_line.reverse();
                rungs.reverse();
            }

            let step = center_line.get(1).map_or(2.0, |p| p.distance(center_line[0]).max(0.1));
            let every = (RUNNING_STITCH / step).round().max(1.0) as usize;
            // on thin lines, out and back run side by side to match the drawn width
            let is_thin = self.strokes[s].is_thin;
            let width = self.strokes[s].width;
            let aside = if is_thin { ((width - THREAD) / 2.0).max(0.0) } else { 0.0 };
            needle.run(center_line[0], 60.0);
            run_beside(needle, &center_line, every, aside);

            let far_end = if forward { self.strokes[s].to } else { self.strokes[s].from };
            self.sew_from(far_end, needle, prepare);

            if is_thin {
                center_line.reverse();
                run_beside(needle, &center_line, every, aside);
                if width > WIDEST_PAIR {
                    // two more strands, evenly spaced between the outer ones
                    for _ in 0..2 {
                        center_line.reverse();
                        run_beside(needle, &center_line, every, aside / 3.0);
                    }
                }
                continue;
            }
            for (i, rung) in rungs.iter().rev().enumerate() {
                let to = rung[i % 2];
                if to.distance(needle.position()) > LONGEST_SATIN {
                    needle.run(to, 60.0);
                } else {
                    needle.stitch_min(to, 3.0);
                }
            }
        }
    }
}

/// How much to take off each side of a stroke because the thread itself has a width. This matters
/// less and less on wider strokes, which need the extra to cover the edges of their neighbours.
fn trim_for_thread(width: f64) -> f64 {
    const FULL_BELOW: f64 = 13.0;
    const NONE_ABOVE: f64 = 25.0;
    let share = (NONE_ABOVE - width) / (NONE_ABOVE - FULL_BELOW);
    share.clamp(0.0, 1.0) * THREAD * 0.75
}

/// Running stitch to the end of a line, a little to one side of it. The ends stay on it.
fn run_beside(needle: &mut Needle, line: &[Point], every: usize, aside: f64) {
    let last = line.len() - 1;
    for i in (every..last).step_by(every) {
        let along = line[(i + every).min(last)] - line[i - every];
        needle.stitch(line[i] + along.unit().perpendicular() * aside);
    }
    needle.stitch(line[last]);
}

/// Measures how far a stroke reaches on both sides of its center line.
struct Ruler<'a> {
    region: &'a Region,
    depth: &'a [f64],
    spacing: f64,
    pull: f64,
}

impl Ruler<'_> {
    fn depth_at(&self, p: Point) -> f64 {
        self.region.index_at(p).map_or(1.0, |i| self.depth[i].max(1.0))
    }

    /// Thinning stops short of the tips of a stroke. Carry the line on to the edge.
    fn extend_to_edge(&self, line: &mut Vec<Point>) {
        let tip = line[0];
        let back = (self.depth_at(tip) * 1.2).round() as usize + 3;
        let direction = tip - line[back.min(line.len() - 1)];
        if direction.length() < 1.0 {
            return;
        }
        let direction = direction.unit();
        let mut extension: Vec<Point> = (1..100)
            .map(|i| tip + direction * (f64::from(i) * 2.0))
            .take_while(|&p| self.region.contains(p))
            .collect();
        extension.reverse();
        line.splice(0..0, extension);
    }

    fn reach(&self, from: Point, direction: Point, limit: f64) -> f64 {
        const STEP: f64 = 0.7;
        let mut distance = 0.0;
        while distance < limit && self.region.contains(from + direction * distance) {
            distance += STEP;
        }
        distance
    }

    /// The median width along a stroke, as drawn.
    fn typical_width(&self, center_line: &[Point]) -> f64 {
        const LIMIT: f64 = 100.0;
        /// `reach` goes about this much too far.
        const OVERSHOOT: f64 = 0.35;
        let last = center_line.len() - 1;
        let ahead = (7.0 / (self.spacing / 2.0)).round().max(1.0) as usize;
        let mut widths: Vec<f64> = (0..=last)
            .map(|i| {
                let along =
                    center_line[(i + ahead).min(last)] - center_line[i.saturating_sub(ahead)];
                let across = along.unit().perpendicular();
                [across, across * -1.0]
                    .map(|side| self.reach(center_line[i], side, LIMIT) - OVERSHOOT)
                    .iter()
                    .sum()
            })
            .collect();
        widths.sort_by(f64::total_cmp);
        widths[widths.len() / 2]
    }

    /// Satin stitches across a stroke, `trim` shorter at both ends than usual.
    fn rungs(&self, center_line: &[Point], trim: f64) -> Vec<Rung> {
        const SMOOTHING: usize = 3;
        const NARROWEST: f64 = 4.0;
        let last = center_line.len() - 1;
        let ahead = (7.0 / (self.spacing / 2.0)).round().max(1.0) as usize;
        let measured: Vec<(Point, [f64; 2])> = center_line
            .iter()
            .enumerate()
            .map(|(i, &p)| {
                let along =
                    center_line[(i + ahead).min(last)] - center_line[i.saturating_sub(ahead)];
                let across = along.unit().perpendicular();
                let limit = self.depth_at(p) * PIXEL * 1.3 + 3.0;
                (across, [self.reach(p, across, limit), self.reach(p, across * -1.0, limit)])
            })
            .collect();
        (0..=last)
            .map(|i| {
                let nearby = &measured[i.saturating_sub(SMOOTHING)..=(i + SMOOTHING).min(last)];
                let reach = |side: usize| {
                    let sum: f64 = nearby.iter().map(|(_, reach)| reach[side]).sum();
                    (sum / nearby.len() as f64).max(NARROWEST) + self.pull - trim
                };
                let across = measured[i].0;
                [center_line[i] + across * reach(0), center_line[i] - across * reach(1)]
            })
            .collect()
    }
}

/// Smooth a line, using fewer neighbours near its ends so they stay in place.
fn smooth_line(mut line: Vec<Point>) -> Vec<Point> {
    const REACH: usize = 4;
    for _ in 0..3 {
        let last = line.len() - 1;
        line = (0..=last)
            .map(|i| {
                let reach = REACH.min(i).min(last - i);
                let nearby = &line[i - reach..=i + reach];
                let sum = nearby.iter().fold(Point::default(), |a, &b| a + b);
                sum * (1.0 / nearby.len() as f64)
            })
            .collect();
    }
    line
}

/// Short stitches. Where a stroke turns tightly, the inside ends all crowd into
/// one spot. Stop some of them partway across, so the thread spreads out.
pub fn stagger_crowded_ends(rungs: &mut [Rung], spacing: f64) {
    /// How far across the stroke a stitch may stop, as a fraction of its length.
    const STOPS: [f64; 6] = [0.0, 0.12, 0.24, 0.36, 0.48, 0.6];
    const LOOK_BACK: usize = 40;
    let roomy = spacing * 0.7;
    let full = rungs.to_vec();

    for side in 0..2 {
        // the needle lands on the same side every second rung
        for parity in 0..2 {
            let mut placed: Vec<Rung> = Vec::new(); // [chosen end, far end]
            for i in (parity..full.len()).step_by(2) {
                let (near, far) = (full[i][side], full[i][1 - side]);
                let recent = &placed[placed.len().saturating_sub(LOOK_BACK)..];
                let crossing = recent
                    .iter()
                    .filter_map(|other| crossing_point([near, far], *other))
                    .filter(|&t| t < 0.6)
                    .fold(0.0, f64::max);

                let mut best = (f64::NEG_INFINITY, near);
                for stop in STOPS {
                    let end = near.lerp(far, stop);
                    let room = if stop < crossing {
                        stop - 1.0 // worse than any stop that doesn't cross
                    } else {
                        recent.iter().map(|other| other[0].distance(end)).fold(1e9, f64::min)
                    };
                    if room > best.0 {
                        best = (room, end);
                    }
                    if room >= roomy {
                        break;
                    }
                }
                placed.push([best.1, far]);
                rungs[i][side] = best.1;
            }
        }
    }
}

/// How far along `a` it crosses `b`, from 0 to 1.
fn crossing_point(a: Rung, b: Rung) -> Option<f64> {
    let (along_a, along_b) = (a[1] - a[0], b[1] - b[0]);
    let turn = along_a.cross(along_b);
    if turn.abs() < 1e-6 {
        return None;
    }
    let gap = b[0] - a[0];
    let t = gap.cross(along_b) / turn;
    let u = gap.cross(along_a) / turn;
    (t > 0.0 && t <= 1.0 && (0.0..=1.0).contains(&u)).then_some(t)
}

/// Pixels under a set of rungs, padded by one so neighbouring rungs join up.
fn covered_pixels(region: &Region, rungs: &[Rung]) -> HashSet<usize> {
    let mut result = HashSet::new();
    let last_row = region.mask.len() - region.width;
    for [a, b] in rungs {
        let steps = a.distance(*b).max(1.0) as usize;
        for i in 0..=steps {
            let p = a.lerp(*b, i as f64 / steps as f64);
            if let Some(i) = region.index_at(p).filter(|&i| i > region.width && i + 1 < last_row) {
                result.extend([i, i - 1, i + 1, i - region.width, i + region.width]);
            }
        }
    }
    result
}

/// Mark the pixels a thread covers. Thread is 0.4 mm thick, so 2 pixels.
fn mark_line(region: &Region, covered: &mut [bool], from: Point, to: Point) {
    let steps = from.distance(to).ceil().max(1.0) as usize;
    let half = PIXEL / 2.0;
    for i in 0..=steps {
        let p = from.lerp(to, i as f64 / steps as f64);
        for (dx, dy) in [(-half, -half), (half, -half), (-half, half), (half, half)] {
            if let Some(i) = region.index_at(p + crate::geometry::point(dx, dy)) {
                covered[i] = true;
            }
        }
    }
}

/// Grow a patch by 3 pixels inside the shape, so its edge lies under the satin.
fn tucked_under(region: &Region, patch: Vec<usize>) -> Vec<bool> {
    let mut mask = vec![false; region.mask.len()];
    for &i in &patch {
        mask[i] = true;
    }
    let mut edge = patch;
    for _ in 0..3 {
        let mut next = Vec::new();
        for i in edge {
            for j in [i - 1, i + 1, i - region.width, i + region.width] {
                if region.mask[j] && !mask[j] {
                    mask[j] = true;
                    next.push(j);
                }
            }
        }
        edge = next;
    }
    mask
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::geometry::point;

    #[test]
    fn a_tight_turn_does_not_pile_up_in_one_spot() {
        // rungs fanning out around a single point
        let pivot = point(0.0, 0.0);
        let mut rungs: Vec<Rung> = (0..60)
            .map(|i| {
                let angle = f64::from(i) * 0.05;
                [pivot, point(angle.cos(), angle.sin()) * 40.0]
            })
            .collect();
        stagger_crowded_ends(&mut rungs, 4.0);
        let at_pivot = rungs.iter().filter(|r| r[0].distance(pivot) < 2.0).count();
        assert!(at_pivot <= 4, "{at_pivot} stitches still end on the pivot");
    }

    #[test]
    fn straight_rungs_are_left_alone() {
        let straight: Vec<Rung> = (0..50)
            .map(|i| [point(f64::from(i) * 2.0, 0.0), point(f64::from(i) * 2.0, 30.0)])
            .collect();
        let mut rungs = straight.clone();
        stagger_crowded_ends(&mut rungs, 4.0);
        assert_eq!(rungs, straight);
    }
}
