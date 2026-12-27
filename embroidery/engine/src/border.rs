//! Patch borders: a wide satin edge around the whole design.

use serde::{Deserialize, Serialize};

use crate::digitize::Block;
use crate::geometry::{loop_normals, point, resample_loop, smooth_loop, Point};
use crate::needle::Needle;
use crate::raster::{patches, squared_distances, Region, PIXEL};
use crate::satin::{stagger_crowded_ends, Rung};

/// Color number of the border, next to the picture's own colors.
pub const BORDER_COLOR: u8 = 102;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Shape {
    Follow,
    #[serde(rename = "rect")]
    Rectangle,
    Circle,
    Oval,
}

/// What the border should look like. Sizes are in mm.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BorderStyle {
    pub shape: Shape,
    pub gap: f64,
    pub width: f64,
    pub corner_radius: f64,
}

/// Where the border goes, in stitch units.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BorderPath {
    pub center_line: Vec<Point>,
    pub width: f64,
    /// Middle of the design.
    pub center: Point,
    /// Half the size of what the border goes around.
    pub half_size: Point,
    /// From there to the outside of the border.
    pub margin: f64,
}

/// Plan a border around the marked pixels. `None` if there is nothing to go around.
pub fn plan(design: &[bool], picture_width: usize, style: &BorderStyle) -> Option<BorderPath> {
    /// With no gap, the border overlaps the design by 0.5 mm so no fabric shows.
    const OVERLAP: f64 = 5.0;
    let pixels: Vec<usize> = (0..design.len()).filter(|&i| design[i]).collect();
    if pixels.is_empty() {
        return None;
    }
    let region = Region::new(&pixels, picture_width);
    // a region has an empty margin of 2 pixels all around
    let size = point(region.width as f64 - 4.0, region.height as f64 - 4.0) * PIXEL;
    let mut half_size = size * 0.5;
    let center = region.origin + point(2.0, 2.0) * PIXEL + half_size;

    let width = style.width * 10.0;
    let gap = if style.gap > 0.0 { style.gap * 10.0 } else { -OVERLAP };
    let offset = gap + width / 2.0;

    let center_line = match style.shape {
        Shape::Rectangle => {
            let radius = (style.corner_radius * 10.0).max(width / 2.0 + 5.0);
            rounded_rectangle(center, half_size + point(offset, offset), radius)
        }
        Shape::Circle | Shape::Oval => {
            if style.shape == Shape::Circle {
                let radius = half_size.x.max(half_size.y);
                half_size = point(radius, radius);
            }
            half_size = half_size * reach_of_ellipse(&region, center, half_size);
            ellipse(center, half_size, offset)
        }
        Shape::Follow => grown_outline(&region, offset),
    };
    Some(BorderPath { center_line, width, center, half_size, margin: offset + width / 2.0 })
}

fn rounded_rectangle(center: Point, half: Point, radius: f64) -> Vec<Point> {
    const STEPS: i32 = 30;
    let radius = radius.min(half.x).min(half.y);
    let corners = [(1.0, -1.0), (1.0, 1.0), (-1.0, 1.0), (-1.0, -1.0)];
    let mut line = Vec::new();
    for (quarter, (right, down)) in corners.into_iter().enumerate() {
        let corner = center + point(right * (half.x - radius), down * (half.y - radius));
        for step in 0..=STEPS {
            let turn = quarter as f64 - 1.0 + f64::from(step) / f64::from(STEPS);
            let angle = turn * std::f64::consts::FRAC_PI_2;
            line.push(corner + point(angle.cos(), angle.sin()) * radius);
        }
    }
    line
}

/// How much an ellipse must be scaled up so the whole design fits inside.
fn reach_of_ellipse(region: &Region, center: Point, radii: Point) -> f64 {
    let filled = (0..region.mask.len()).filter(|&i| region.mask[i]);
    filled
        .map(|i| {
            let p = region.center_of(i) - center;
            (p.x / radii.x).hypot(p.y / radii.y)
        })
        .fold(0.0, f64::max)
}

fn ellipse(center: Point, radii: Point, offset: f64) -> Vec<Point> {
    (0..720)
        .map(|i| {
            let (sin, cos) = (f64::from(i) * std::f64::consts::PI / 360.0).sin_cos();
            let outward = point(cos / radii.x, sin / radii.y).unit();
            center + point(radii.x * cos, radii.y * sin) + outward * offset
        })
        .collect()
}

/// Grow the design, then shrink it part of the way back. That closes narrow gaps
/// and rounds inside corners. Grow further until everything is in one piece.
fn grown_outline(region: &Region, offset: f64) -> Vec<Point> {
    /// Work at half resolution. The outline gets smoothed anyway.
    const COARSE: usize = 2;
    const CLOSINGS: [f64; 5] = [50.0, 100.0, 200.0, 400.0, 800.0]; // 5 to 80 mm
    let cell = COARSE as f64 * PIXEL;

    let mut outline = Vec::new();
    for closing in CLOSINGS {
        let pad = ((offset + closing) / cell).ceil() as usize + 4;
        let width = region.width.div_ceil(COARSE) + 2 * pad;
        let height = region.height.div_ceil(COARSE) + 2 * pad;
        let mut design = vec![false; width * height];
        for i in (0..region.mask.len()).filter(|&i| region.mask[i]) {
            let (x, y) = (i % region.width / COARSE, i / region.width / COARSE);
            design[(y + pad) * width + x + pad] = true;
        }
        let beyond = |marked: &[bool], distance: f64| -> Vec<bool> {
            let limit = (distance / cell).powi(2);
            squared_distances(marked, width, height).into_iter().map(|d| d > limit).collect()
        };
        let outside = beyond(&design, offset + closing);
        let grown = beyond(&outside, closing);

        let labels: Vec<i8> = grown.iter().map(|&g| i8::from(g)).collect();
        let pieces = patches(&labels, width, |label| label == 1);
        let pixels: Vec<usize> = pieces.iter().flat_map(|p| p.pixels.iter().copied()).collect();
        let shape = Region::new(&pixels, width);
        outline = shape
            .outlines()
            .into_iter()
            .max_by(|a, b| area(a).total_cmp(&area(b)))
            .unwrap_or_default();
        for _ in 0..2 {
            outline = smooth_loop(&outline, 4);
        }
        // outlines are measured in ordinary pixels, so scale up to the coarse ones
        let shift = point(pad as f64, pad as f64) * cell;
        for p in &mut outline {
            *p = region.origin + *p * COARSE as f64 - shift;
        }
        if pieces.len() == 1 {
            break;
        }
    }
    outline
}

fn area(outline: &[Point]) -> f64 {
    let next = outline.iter().cycle().skip(1);
    outline.iter().zip(next).map(|(a, b)| a.cross(*b)).sum::<f64>().abs() / 2.0
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BorderJob {
    pub path: BorderPath,
    /// Distance between satin rows.
    pub spacing: f64,
    /// Sew lines for placing and trimming the patch fabric before anything else.
    pub fabric_lines: bool,
}

pub struct SewnBorder {
    /// Placement and tack-down lines, sewn before the design.
    pub fabric_lines: Vec<Block>,
    /// The satin edge, sewn after the design.
    pub satin: Block,
}

pub fn sew(job: &BorderJob, pull: f64, underlay: bool) -> SewnBorder {
    const NORMAL_REACH: f64 = 9.0;
    const OVERLAP: f64 = 8.0;
    let step = job.spacing / 2.0;
    let center_line = resample_loop(&job.path.center_line, step);
    let count = center_line.len();
    let normals = loop_normals(&center_line, (NORMAL_REACH / step).round().max(1.0) as usize);
    let rail = |i: usize, side: f64| center_line[i % count] + normals[i % count] * side;
    let half = job.path.width / 2.0;

    // each block starts in a different place, so the tie-ins don't pile up
    let sew_block = |stage: u8, start: usize, sew: &dyn Fn(&mut Needle)| {
        let from = center_line[start];
        let mut needle = Needle::new(from);
        needle.start_at(from, (center_line[(start + 6) % count] - from).unit());
        sew(&mut needle);
        needle.tie_off();
        Block { color: BORDER_COLOR, stage, stitches: needle.stitches, ..Block::default() }
    };
    let ring = |needle: &mut Needle, start: usize, side: f64| {
        let every = (22.0 / step).round().max(1.0) as usize;
        for i in (0..count).step_by(every).chain([count]) {
            needle.stitch(rail(start + i, side));
        }
    };

    let fabric_lines = if job.fabric_lines {
        let once = sew_block(1, count / 3, &|needle| ring(needle, count / 3, 0.0));
        let twice = sew_block(2, count * 2 / 3, &|needle| {
            ring(needle, count * 2 / 3, 0.0);
            ring(needle, count * 2 / 3, 0.0);
        });
        vec![once, twice]
    } else {
        Vec::new()
    };

    let satin = sew_block(3, 0, &|needle| {
        if underlay {
            ring(needle, 0, 6.0 - half);
            ring(needle, 0, half - 6.0);
            let every = (10.0 / step).round().max(1.0) as usize;
            for (n, i) in (0..count).step_by(every).enumerate() {
                let side = if n % 2 == 0 { half - 5.0 } else { 5.0 - half };
                needle.stitch(rail(i, side));
            }
        }
        let overlap = (OVERLAP / step).round() as usize;
        let edge = half + pull;
        let mut rungs: Vec<Rung> =
            (0..count + overlap).map(|i| [rail(i, edge), rail(i, -edge)]).collect();
        stagger_crowded_ends(&mut rungs, job.spacing);
        for (i, rung) in rungs.iter().enumerate() {
            needle.stitch_min(rung[i % 2], 3.0);
        }
    });
    SewnBorder { fabric_lines, satin }
}

#[cfg(test)]
mod tests {
    use super::*;

    const WIDTH: usize = 400;

    fn style(shape: Shape) -> BorderStyle {
        BorderStyle { shape, gap: 3.0, width: 4.0, corner_radius: 6.0 }
    }

    /// Two squares 8 mm apart.
    fn design() -> Vec<bool> {
        (0..WIDTH * WIDTH)
            .map(|i| {
                let (x, y) = (i % WIDTH, i / WIDTH);
                (150..250).contains(&y) && ((100..180).contains(&x) || (220..300).contains(&x))
            })
            .collect()
    }

    #[test]
    fn every_shape_keeps_its_distance_from_the_design() {
        let design = design();
        for shape in [Shape::Follow, Shape::Rectangle, Shape::Circle, Shape::Oval] {
            let path = plan(&design, WIDTH, &style(shape)).unwrap();
            assert_eq!(path.center, point(400.0, 400.0));
            // center line is gap + half a width = 5 mm away
            let nearest = path
                .center_line
                .iter()
                .flat_map(|&p| {
                    [(200.0, 300.0), (600.0, 300.0), (200.0, 500.0), (600.0, 500.0), (200.0, 400.0)]
                        .map(|(x, y)| p.distance(point(x, y)))
                })
                .fold(f64::INFINITY, f64::min);
            assert!((40.0..60.0).contains(&nearest), "{shape:?}: {nearest}");
        }
    }

    #[test]
    fn stitches_stay_inside_the_border() {
        let path = plan(&design(), WIDTH, &style(Shape::Circle)).unwrap();
        let radius = path.half_size.x + path.margin;
        let job = BorderJob { path, spacing: 4.0, fabric_lines: true };
        let sewn = sew(&job, 0.0, true);
        assert_eq!(sewn.fabric_lines.len(), 2);
        for s in &sewn.satin.stitches {
            let p = point(f64::from(s.x), f64::from(s.y));
            assert!(p.distance(point(400.0, 400.0)) <= radius + 1.5);
        }
    }

    #[test]
    fn nothing_to_go_around() {
        assert!(plan(&[false; 100], 10, &style(Shape::Follow)).is_none());
    }
}
