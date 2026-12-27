//! Splits a design that is too big for one hoop. Hoops are 130 x 180 mm and overlap by 20 mm.

use std::collections::HashSet;

use serde::Serialize;

use crate::digitize::{digitize, Block, Cuts, Picture, Settings, StitchType, WholeShape};
use crate::geometry::{point, Point};
use crate::needle::Stitch;
use crate::raster::{neighbors, patches, Region, BARE, PIXEL};
use crate::satin;

// all in pixels
const HOOP_WIDTH: usize = 650;
const HOOP_HEIGHT: usize = 900;
const STEP_X: usize = 550;
const STEP_Y: usize = 800;
const MARGIN: usize = 6;

/// Color number of the alignment crosses.
pub const CROSS_COLOR: u8 = 101;

/// A shape too big for any single hoop.
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CutShape {
    pub color: i8,
    /// Outlines and appliqué can't be cut without sewing a line along the join.
    pub sews_along_join: bool,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct HoopedDesign {
    pub blocks: Vec<Block>,
    pub cuts: Vec<CutShape>,
    /// Alignment crosses that had to go on top of stitching.
    pub covered_crosses: usize,
}

#[derive(Clone, Copy)]
struct Layout {
    columns: usize,
    rows: usize,
}

impl Layout {
    fn hoops(self) -> usize {
        self.columns * self.rows
    }

    fn corner(self, hoop: usize) -> (usize, usize) {
        (hoop % self.columns * STEP_X, hoop / self.columns * STEP_Y)
    }

    fn holds(self, hoop: usize, area: Bounds) -> bool {
        let (x, y) = self.corner(hoop);
        area.left >= x + MARGIN
            && area.top >= y + MARGIN
            && area.right < x + HOOP_WIDTH - MARGIN
            && area.bottom < y + HOOP_HEIGHT - MARGIN
    }

    fn center(self, hoop: usize) -> Point {
        let (x, y) = self.corner(hoop);
        point((x + HOOP_WIDTH / 2) as f64, (y + HOOP_HEIGHT / 2) as f64)
    }
}

#[derive(Clone, Copy)]
struct Bounds {
    left: usize,
    top: usize,
    right: usize,
    bottom: usize,
}

impl Bounds {
    fn of(pixels: &[usize], width: usize) -> Bounds {
        let mut b = Bounds { left: usize::MAX, top: usize::MAX, right: 0, bottom: 0 };
        for &i in pixels {
            b.left = b.left.min(i % width);
            b.right = b.right.max(i % width);
            b.top = b.top.min(i / width);
            b.bottom = b.bottom.max(i / width);
        }
        b
    }

    fn center(self) -> Point {
        point((self.left + self.right) as f64 / 2.0, (self.top + self.bottom) as f64 / 2.0)
    }
}

/// Digitize a design hoop by hoop.
pub fn digitize_hoops(
    picture: Picture,
    settings: &Settings,
    columns: usize,
    rows: usize,
) -> HoopedDesign {
    let layout = Layout { columns, rows };
    let sewn: HashSet<i8> = settings.colors.iter().map(|c| c.id).collect();
    let labels: Vec<i8> =
        picture.labels.iter().map(|&l| if sewn.contains(&l) { l } else { BARE }).collect();
    let picture = Picture { labels: &labels, ..picture };

    let mut split = Split::new(picture, layout);
    split.assign_shapes(settings);

    let parts: Vec<Vec<Block>> = (0..layout.hoops())
        .map(|hoop| {
            let labels = split.labels_for(hoop);
            if labels.iter().all(|&l| l == BARE) {
                return Vec::new();
            }
            let cuts = Cuts { map: &split.cut_id, shapes: &split.whole_shapes };
            digitize(Picture { labels: &labels, ..picture }, settings, Some(&cuts))
        })
        .collect();

    let has_stitches: Vec<bool> = parts.iter().map(|p| !p.is_empty()).collect();
    let crosses = Crosses::place(picture, layout, &has_stitches);
    let mut blocks = Vec::new();
    for (hoop, part) in parts.into_iter().enumerate() {
        let cross_block = |stitches: &Vec<Stitch>| Block {
            color: CROSS_COLOR,
            alignment: true,
            hoop,
            stitches: stitches.clone(),
            ..Block::default()
        };
        if !crosses.before[hoop].is_empty() {
            blocks.push(cross_block(&crosses.before[hoop]));
        }
        blocks.extend(part.into_iter().map(|block| Block { hoop, ..block }));
        if !crosses.after[hoop].is_empty() {
            blocks.push(cross_block(&crosses.after[hoop]));
        }
    }
    HoopedDesign { blocks, cuts: split.cuts, covered_crosses: crosses.covered }
}

/// Decides which hoop sews which pixel.
struct Split<'a> {
    picture: Picture<'a>,
    layout: Layout,
    owner: Vec<usize>,
    /// 0, or 1 + an index into `whole_shapes`.
    cut_id: Vec<u16>,
    whole_shapes: Vec<WholeShape>,
    cuts: Vec<CutShape>,
    /// Pixels of each hoop that touch the same shape in a later hoop.
    joins: Vec<Vec<usize>>,
}

impl<'a> Split<'a> {
    fn new(picture: Picture<'a>, layout: Layout) -> Split<'a> {
        let (width, height) = (picture.width, picture.height);
        let vertical: Vec<Vec<usize>> = (1..layout.columns)
            .map(|c| {
                let range = (c * STEP_X + MARGIN, c * STEP_X + HOOP_WIDTH - STEP_X - MARGIN - 1);
                cheapest_seam(picture, range, height, |across, along| along * width + across)
            })
            .collect();
        let horizontal: Vec<Vec<usize>> = (1..layout.rows)
            .map(|r| {
                let range = (r * STEP_Y + MARGIN, r * STEP_Y + HOOP_HEIGHT - STEP_Y - MARGIN - 1);
                cheapest_seam(picture, range, width, |across, along| across * width + along)
            })
            .collect();
        let owner = (0..width * height)
            .map(|i| {
                let (x, y) = (i % width, i / width);
                let column = vertical.iter().filter(|seam| x >= seam[y]).count();
                let row = horizontal.iter().filter(|seam| y >= seam[x]).count();
                row * layout.columns + column
            })
            .collect();
        Split {
            picture,
            layout,
            owner,
            cut_id: vec![0; width * height],
            whole_shapes: Vec::new(),
            cuts: Vec::new(),
            joins: vec![Vec::new(); layout.hoops()],
        }
    }

    /// Give whole shapes to one hoop where possible, and note the ones that get cut.
    fn assign_shapes(&mut self, settings: &Settings) {
        let width = self.picture.width;
        for patch in patches(self.picture.labels, width, |l| l != BARE) {
            let first = self.owner[patch.pixels[0]];
            if patch.pixels.iter().all(|&i| self.owner[i] == first) {
                continue;
            }
            let bounds = Bounds::of(&patch.pixels, width);
            let distance = |hoop: usize| self.layout.center(hoop).distance(bounds.center());
            let fitting = (0..self.layout.hoops())
                .filter(|&hoop| self.layout.holds(hoop, bounds))
                .min_by(|&a, &b| distance(a).total_cmp(&distance(b)));
            if let Some(hoop) = fitting {
                patch.pixels.iter().for_each(|&i| self.owner[i] = hoop);
                continue;
            }
            self.cut(patch.label, &patch.pixels, settings);
        }
    }

    fn cut(&mut self, color: i8, pixels: &[usize], settings: &Settings) {
        let whole = Region::new(pixels, self.picture.width);
        self.whole_shapes.push(WholeShape {
            elongation: whole.elongation,
            axis: whole.axis,
            stroke_mm: whole.stroke_mm,
            satin: satin::is_suitable(&whole),
        });
        let id = self.whole_shapes.len() as u16;
        pixels.iter().for_each(|&i| self.cut_id[i] = id);
        self.absorb_scraps(pixels, id);

        let mut hoops = HashSet::new();
        for &i in pixels {
            let own = self.owner[i];
            hoops.insert(own);
            let mut around = neighbors(i, self.picture.width, self.owner.len());
            if around.any(|j| self.cut_id[j] == id && self.owner[j] > own) {
                self.joins[own].push(i);
            }
        }
        if hoops.len() > 1 {
            let of_color = settings.colors.iter().find(|c| c.id == color).map_or(0, |c| c.stitch);
            let stitch = match self.picture.stitch_types[pixels[0]] {
                0 => of_color,
                stitch => stitch,
            };
            let sews_along_join =
                matches!(StitchType::from_code(stitch), StitchType::Outline | StitchType::Applique);
            self.cuts.push(CutShape { color, sews_along_join });
        }
    }

    /// Hand small leftovers of a cut shape to a neighbouring hoop that can reach them.
    fn absorb_scraps(&mut self, pixels: &[usize], id: u16) {
        const SCRAP: usize = 250; // 10 mm²
        let (width, len) = (self.picture.width, self.owner.len());
        let mut seen = HashSet::new();
        for &start in pixels {
            if !seen.insert(start) {
                continue;
            }
            let hoop = self.owner[start];
            let mut part = vec![start];
            let mut nearby = vec![false; self.layout.hoops()];
            let mut next = 0;
            while next < part.len() {
                for j in neighbors(part[next], width, len) {
                    if self.cut_id[j] != id {
                        continue;
                    }
                    if self.owner[j] != hoop {
                        nearby[self.owner[j]] = true;
                    } else if seen.insert(j) {
                        part.push(j);
                    }
                }
                next += 1;
            }
            if part.len() < SCRAP {
                let bounds = Bounds::of(&part, width);
                let taker = (0..nearby.len()).find(|&h| nearby[h] && self.layout.holds(h, bounds));
                if let Some(hoop) = taker {
                    part.iter().for_each(|&i| self.owner[i] = hoop);
                }
            }
        }
    }

    /// What one hoop sews. The hoop sewn first runs 0.6 mm under the next one,
    /// so pulling fabric doesn't open a gap.
    fn labels_for(&self, hoop: usize) -> Vec<i8> {
        let all = self.picture.labels;
        let mut labels: Vec<i8> =
            (0..all.len()).map(|i| if self.owner[i] == hoop { all[i] } else { BARE }).collect();
        let mut edge = self.joins[hoop].clone();
        for _ in 0..3 {
            let mut next = Vec::new();
            for i in edge {
                for j in neighbors(i, self.picture.width, all.len()) {
                    let same_shape = self.cut_id[j] == self.cut_id[i];
                    if same_shape && labels[j] == BARE && self.owner[j] > hoop {
                        labels[j] = all[j];
                        next.push(j);
                    }
                }
            }
            edge = next;
        }
        labels
    }
}

/// The best line to cut along inside an overlap: through gaps first, then along
/// color edges, and through solid stitching only if there is no other way.
fn cheapest_seam(
    picture: Picture,
    (low, high): (usize, usize),
    length: usize,
    index: impl Fn(usize, usize) -> usize,
) -> Vec<usize> {
    const SIDESTEP: f64 = 0.03;
    let labels = picture.labels;
    let cost = |i: usize| {
        let differs = |j: Option<usize>| j.is_none_or(|j| labels[j] != labels[i]);
        if labels[i] == BARE {
            0.02
        } else if differs(i.checked_sub(1)) || differs(i.checked_sub(picture.width)) {
            0.25
        } else {
            1.0
        }
    };
    let breadth = high - low + 1;
    let middle = breadth as f64 / 2.0;
    let mut totals = vec![0.0; breadth];
    let mut came_from: Vec<Vec<usize>> = Vec::with_capacity(length);
    for along in 0..length {
        let mut next = vec![0.0; breadth];
        let mut from = vec![0; breadth];
        for a in 0..breadth {
            let mut best = (totals[a], a);
            if a > 0 && totals[a - 1] + SIDESTEP < best.0 {
                best = (totals[a - 1] + SIDESTEP, a - 1);
            }
            if a + 1 < breadth && totals[a + 1] + SIDESTEP < best.0 {
                best = (totals[a + 1] + SIDESTEP, a + 1);
            }
            from[a] = best.1;
            next[a] = best.0 + cost(index(low + a, along)) + (a as f64 - middle).abs() * 1e-5;
        }
        totals = next;
        came_from.push(from);
    }
    let mut at = (0..breadth).min_by(|&a, &b| totals[a].total_cmp(&totals[b])).unwrap_or(0);
    let mut seam = vec![0; length];
    for along in (0..length).rev() {
        seam[along] = low + at;
        at = came_from[along][at];
    }
    seam
}

/// Two crosses in each overlap. One hoop sews them last, the next one sews them first.
struct Crosses {
    before: Vec<Vec<Stitch>>,
    after: Vec<Vec<Stitch>>,
    covered: usize,
}

impl Crosses {
    fn place(picture: Picture, layout: Layout, has_stitches: &[bool]) -> Crosses {
        let empty = vec![Vec::new(); layout.hoops()];
        let mut crosses = Crosses { before: empty.clone(), after: empty, covered: 0 };
        for hoop in 0..layout.hoops() {
            let right = (hoop % layout.columns + 1 < layout.columns).then_some((hoop + 1, false));
            let below =
                (hoop + layout.columns < layout.hoops()).then_some((hoop + layout.columns, true));
            for (next, is_below) in [right, below].into_iter().flatten() {
                if !has_stitches[hoop] || !has_stitches[next] {
                    continue;
                }
                for far_end in [false, true] {
                    let (center, is_covered) =
                        best_spot(picture, layout.corner(next), is_below, far_end);
                    crosses.covered += usize::from(is_covered);
                    let stitches = cross(center);
                    crosses.after[hoop].extend(&stitches);
                    crosses.before[next].extend(&stitches);
                }
            }
        }
        crosses
    }
}

/// A spot for a cross near one end of an overlap, on bare fabric if there is any.
fn best_spot(
    picture: Picture,
    (left, top): (usize, usize),
    is_below: bool,
    far_end: bool,
) -> (Point, bool) {
    let length = if is_below { HOOP_WIDTH } else { HOOP_HEIGHT };
    let mut best = (f64::INFINITY, Point::default(), false);
    for along in (130..(length as f64 * 0.42).ceil() as usize).step_by(10) {
        for across in [30, 50, 70] {
            let position = if far_end { length - along } else { along };
            let (x, y) = if is_below {
                (left + position, top + across)
            } else {
                (left + across, top + position)
            };
            let covered = (0..=52)
                .step_by(4)
                .flat_map(|dy| (0..=52).step_by(4).map(move |dx| (x + dx - 26, y + dy - 26)))
                .filter(|&(x, y)| picture.labels[y * picture.width + x] != BARE)
                .count();
            let off_center = (across as f64 - 50.0).abs();
            let score = covered as f64 + along as f64 / 400.0 + off_center / 200.0;
            if score < best.0 {
                best = (score, point(x as f64, y as f64) * PIXEL, covered > 0);
            }
        }
    }
    (best.1, best.2)
}

/// A 10 mm cross, sewn loosely so it is easy to pick out.
fn cross(center: Point) -> Vec<Stitch> {
    let (x, y) = (center.x as i32, center.y as i32);
    let steps = [-50, -25, 0, 25, 50];
    let across = steps.map(|d| Stitch { x: x + d, y, jump: d == -50 });
    let down = steps.map(|d| Stitch { x, y: y + d, jump: d == -50 });
    [across, down].concat()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::digitize::tests::settings;

    #[test]
    fn a_wide_bar_is_cut_and_lined_up_with_crosses() {
        let (width, height) = (1200, 900);
        let labels: Vec<i8> = (0..width * height)
            .map(|i| {
                let (x, y) = (i % width, i / width);
                if (100..1100).contains(&x) && (400..500).contains(&y) {
                    0
                } else {
                    BARE
                }
            })
            .collect();
        let zeros = vec![0; labels.len()];
        let picture = Picture {
            labels: &labels,
            stitch_types: &zeros,
            angles: &zeros,
            densities: &zeros,
            width,
            height,
        };
        let design = digitize_hoops(picture, &settings(1), 2, 1);
        assert_eq!(design.cuts.len(), 1);
        assert_eq!(design.covered_crosses, 0);
        let order: Vec<(usize, bool)> =
            design.blocks.iter().map(|b| (b.hoop, b.alignment)).collect();
        assert_eq!(order, [(0, false), (0, true), (1, true), (1, false)]);
        for block in &design.blocks {
            let left = block.hoop as i32 * 1100;
            assert!(block.stitches.iter().all(|s| (left..left + 1300).contains(&s.x)));
        }
    }
}
