//! Working with shapes made of pixels: splitting a picture into regions,
//! measuring them and tracing their outlines.

use std::cell::{Cell, OnceCell};
use std::collections::HashMap;

use crate::geometry::{point, smooth_loop, Point};

/// One picture pixel is 0.2 mm, so 2 stitch units.
pub const PIXEL: f64 = 2.0;

/// Label for bare fabric.
pub const BARE: i8 = -1;

/// The up, down, left and right neighbours of a pixel that exist.
pub fn neighbors(i: usize, width: usize, len: usize) -> impl Iterator<Item = usize> {
    let x = i % width;
    [
        (x > 0).then(|| i - 1),
        (x + 1 < width).then_some(i + 1),
        i.checked_sub(width),
        (i + width < len).then_some(i + width),
    ]
    .into_iter()
    .flatten()
}

/// Like `neighbors`, plus the four that touch at a corner.
pub fn all_neighbors(i: usize, width: usize, len: usize) -> impl Iterator<Item = usize> {
    let (x, y) = ((i % width) as isize, (i / width) as isize);
    let height = (len / width) as isize;
    (-1..=1)
        .flat_map(|down| (-1..=1).map(move |right| (right, down)))
        .filter(|&step| step != (0, 0))
        .map(move |(right, down)| (x + right, y + down))
        .filter(move |&(x, y)| x >= 0 && y >= 0 && x < width as isize && y < height)
        .map(move |(x, y)| y as usize * width + x as usize)
}

/// Touching pixels that share a label.
pub struct Patch {
    pub label: i8,
    pub pixels: Vec<usize>,
}

/// Split a picture into patches, looking only at labels that `wanted` accepts.
pub fn patches(labels: &[i8], width: usize, wanted: impl Fn(i8) -> bool) -> Vec<Patch> {
    let mut seen = vec![false; labels.len()];
    let mut result = Vec::new();
    for start in 0..labels.len() {
        let label = labels[start];
        if seen[start] || !wanted(label) {
            continue;
        }
        seen[start] = true;
        let mut pixels = vec![start];
        let mut next = 0;
        while next < pixels.len() {
            for j in neighbors(pixels[next], width, labels.len()) {
                if !seen[j] && labels[j] == label {
                    seen[j] = true;
                    pixels.push(j);
                }
            }
            next += 1;
        }
        result.push(Patch { label, pixels });
    }
    result
}

/// One shape to sew: a small mask with an empty 2 pixel margin, plus measurements.
#[derive(Clone)]
pub struct Region {
    pub mask: Vec<bool>,
    pub width: usize,
    pub height: usize,
    /// Position of the mask's top left corner in the design.
    pub origin: Point,
    pub area_mm2: f64,
    /// Average thickness, as if the shape were a long stroke.
    pub stroke_mm: f64,
    /// Length over width: 1 for a disc, large for a bar.
    pub elongation: f64,
    /// Direction of the long axis, in radians.
    pub axis: f64,
    clearance: OnceCell<Vec<f64>>,
    detours: Cell<usize>,
}

impl Region {
    pub fn new(pixels: &[usize], picture_width: usize) -> Region {
        let position = |i: usize| ((i % picture_width) as i64, (i / picture_width) as i64);
        let (mut left, mut top, mut right, mut bottom) = (i64::MAX, i64::MAX, 0, 0);
        for &i in pixels {
            let (x, y) = position(i);
            left = left.min(x);
            top = top.min(y);
            right = right.max(x);
            bottom = bottom.max(y);
        }
        left -= 2;
        top -= 2;
        let width = (right - left + 3) as usize;
        let height = (bottom - top + 3) as usize;

        let local: Vec<(usize, usize)> = pixels
            .iter()
            .map(|&i| {
                let (x, y) = position(i);
                ((x - left) as usize, (y - top) as usize)
            })
            .collect();
        let mut mask = vec![false; width * height];
        let count = local.len() as f64;
        let mut center = Point::default();
        for &(x, y) in &local {
            mask[y * width + x] = true;
            center = center + point(x as f64, y as f64) * (1.0 / count);
        }

        let (mut xx, mut yy, mut xy, mut perimeter) = (0.0, 0.0, 0.0, 0);
        for &(x, y) in &local {
            let offset = point(x as f64, y as f64) - center;
            xx += offset.x * offset.x;
            yy += offset.y * offset.y;
            xy += offset.x * offset.y;
            let i = y * width + x;
            perimeter += [i - 1, i + 1, i - width, i + width].iter().filter(|&&j| !mask[j]).count();
        }
        let spread = xx + yy;
        let skew = ((xx - yy).powi(2) + 4.0 * xy * xy).sqrt();
        // counting pixel edges overstates the length of slanted outlines by about 27%
        let stroke_pixels = 2.0 * count / perimeter as f64 * 1.27;

        Region {
            mask,
            width,
            height,
            origin: point(left as f64, top as f64) * PIXEL,
            area_mm2: count * PIXEL * PIXEL / 100.0,
            stroke_mm: stroke_pixels * PIXEL / 10.0,
            elongation: ((spread + skew) / (spread - skew).max(1e-6)).sqrt(),
            axis: 0.5 * (2.0 * xy).atan2(xx - yy),
            clearance: OnceCell::new(),
            detours: Cell::new(0),
        }
    }

    /// A new shape made of some of this one's pixels.
    pub fn part(&self, pixels: &[usize]) -> Region {
        let mut part = Region::new(pixels, self.width);
        part.origin = part.origin + self.origin;
        part
    }

    /// The same frame with different pixels filled in.
    pub fn with_mask(&self, mask: Vec<bool>) -> Region {
        Region { mask, clearance: OnceCell::new(), ..self.clone() }
    }

    /// Mask column and row of a design position. May be outside the mask.
    pub fn pixel_at(&self, p: Point) -> (i64, i64) {
        let local = (p - self.origin) * (1.0 / PIXEL);
        (local.x.floor() as i64, local.y.floor() as i64)
    }

    /// Mask index of a design position, if it is inside the mask.
    pub fn index_at(&self, p: Point) -> Option<usize> {
        let (x, y) = self.pixel_at(p);
        let inside = x >= 0 && y >= 0 && x < self.width as i64 && y < self.height as i64;
        inside.then(|| y as usize * self.width + x as usize)
    }

    pub fn contains(&self, p: Point) -> bool {
        self.index_at(p).is_some_and(|i| self.mask[i])
    }

    /// Design position of the middle of a mask pixel.
    pub fn center_of(&self, i: usize) -> Point {
        let (x, y) = (i % self.width, i / self.width);
        self.origin + point(x as f64 + 0.5, y as f64 + 0.5) * PIXEL
    }

    /// A direction that leads from `p` into the shape, for hiding tie-in stitches.
    pub fn inward(&self, p: Point) -> Point {
        let directions = (0..8).map(|i| {
            let angle = f64::from(i) * std::f64::consts::FRAC_PI_4;
            point(angle.cos(), angle.sin())
        });
        let depth =
            |d: &Point| (1..=8).filter(|&i| self.contains(p + *d * f64::from(i * 2))).count();
        // the first of the deepest directions
        directions.rev().max_by_key(depth).unwrap_or(point(1.0, 0.0))
    }

    /// Squared distance in pixels from each pixel to the shape's edge.
    pub fn clearance(&self) -> &[f64] {
        self.clearance.get_or_init(|| {
            let outside: Vec<bool> = self.mask.iter().map(|inside| !inside).collect();
            squared_distances(&outside, self.width, self.height)
        })
    }

    /// Counts 0, 1, 2, 3, 0, ... Travel stitches use it to take turns between routes.
    pub fn next_detour(&self) -> usize {
        let turn = self.detours.get();
        self.detours.set((turn + 1) % 4);
        turn
    }

    /// Smoothed outlines as loops, holes included. Specks are left out.
    pub fn outlines(&self) -> Vec<Vec<Point>> {
        const SMOOTHING: usize = 3;
        const SHORTEST: usize = 20;
        self.pixel_edges()
            .into_iter()
            .filter(|corners| corners.len() >= SHORTEST)
            .map(|corners| {
                let line: Vec<Point> = corners
                    .into_iter()
                    .map(|(x, y)| self.origin + point(x as f64, y as f64) * PIXEL)
                    .collect();
                smooth_loop(&line, SMOOTHING)
            })
            .collect()
    }

    /// Follow the edges between filled and empty pixels, corner by corner.
    fn pixel_edges(&self) -> Vec<Vec<(usize, usize)>> {
        type Corner = (usize, usize);
        let mut leaving: HashMap<Corner, Vec<Corner>> = HashMap::new();
        let mut starts: Vec<Corner> = Vec::new();
        let mut add = |from: Corner, to: Corner| {
            leaving
                .entry(from)
                .or_insert_with(|| {
                    starts.push(from);
                    Vec::new()
                })
                .push(to);
        };
        for y in 1..self.height - 1 {
            for x in 1..self.width - 1 {
                let i = y * self.width + x;
                if !self.mask[i] {
                    continue;
                }
                if !self.mask[i - self.width] {
                    add((x, y), (x + 1, y));
                }
                if !self.mask[i + 1] {
                    add((x + 1, y), (x + 1, y + 1));
                }
                if !self.mask[i + self.width] {
                    add((x + 1, y + 1), (x, y + 1));
                }
                if !self.mask[i - 1] {
                    add((x, y + 1), (x, y));
                }
            }
        }
        let mut loops = Vec::new();
        for start in starts {
            loop {
                let mut corners = Vec::new();
                let mut at = start;
                while let Some(next) = leaving.get_mut(&at).and_then(Vec::pop) {
                    corners.push(at);
                    at = next;
                }
                if corners.is_empty() {
                    break;
                }
                loops.push(corners);
            }
        }
        loops
    }
}

/// Squared distance from every pixel to the nearest marked one
/// (Felzenszwalb and Huttenlocher's exact transform: columns first, then rows).
pub fn squared_distances(marked: &[bool], width: usize, height: usize) -> Vec<f64> {
    const FAR: f64 = 1e9;
    let mut grid: Vec<f64> = marked.iter().map(|&m| if m { 0.0 } else { FAR }).collect();
    let longest = width.max(height);
    let mut line = vec![0.0; longest];
    let mut parabolas = vec![0usize; longest];
    let mut bounds = vec![0.0; longest + 1];

    let mut transform = |start: usize, stride: usize, count: usize| {
        for (i, value) in line.iter_mut().enumerate().take(count) {
            *value = grid[start + i * stride];
        }
        let height_at = |line: &[f64], i: usize| line[i] + (i * i) as f64;
        let mut top = 0;
        parabolas[0] = 0;
        bounds[0] = f64::NEG_INFINITY;
        bounds[1] = f64::INFINITY;
        for q in 1..count {
            let crossing = loop {
                let p = parabolas[top];
                let at = (height_at(&line, q) - height_at(&line, p)) / (2.0 * (q - p) as f64);
                if at > bounds[top] {
                    break at;
                }
                top -= 1;
            };
            top += 1;
            parabolas[top] = q;
            bounds[top] = crossing;
            bounds[top + 1] = f64::INFINITY;
        }
        let mut current = 0;
        for q in 0..count {
            while bounds[current + 1] < q as f64 {
                current += 1;
            }
            let p = parabolas[current];
            grid[start + q * stride] = (q as f64 - p as f64).powi(2) + line[p];
        }
    };
    for x in 0..width {
        transform(x, width, height);
    }
    for y in 0..height {
        transform(y * width, 1, width);
    }
    grid
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rectangle() -> Region {
        let pixels: Vec<usize> =
            (10..20).flat_map(|y| (10..50).map(move |x| y * 100 + x)).collect();
        Region::new(&pixels, 100)
    }

    #[test]
    fn measures_a_rectangle() {
        let region = rectangle();
        assert_eq!(region.area_mm2, 16.0);
        assert!((region.elongation - 4.0).abs() < 0.1);
        assert!(region.axis.abs() < 1e-9);
        assert_eq!(region.outlines().len(), 1);
    }

    #[test]
    fn inward_points_into_the_shape() {
        let region = rectangle();
        let right_edge = point(98.0, 30.0);
        assert!(region.inward(right_edge).x < 0.0);
    }

    #[test]
    fn distances_are_exact() {
        let mut marked = vec![false; 25];
        marked[0] = true;
        assert_eq!(squared_distances(&marked, 5, 5)[24], 32.0);
    }
}
