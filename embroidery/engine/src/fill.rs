//! Fills: rows of stitches back and forth across a shape.

use crate::geometry::{point, Point};
use crate::needle::Needle;
use crate::raster::Region;
use crate::travel::route;

/// Longest stitch while travelling between parts of a fill.
const TRAVEL_STITCH: f64 = 25.0;

/// How needle holes line up from row to row.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Texture {
    #[default]
    Brick,
    Ridges,
    Twill,
    Scattered,
}

impl Texture {
    pub fn from_code(code: u8) -> Texture {
        match code {
            1 => Texture::Ridges,
            2 => Texture::Twill,
            3 => Texture::Scattered,
            _ => Texture::Brick,
        }
    }

    /// How far to shift the holes in a row, as a fraction of a stitch.
    fn shift(self, row: i64) -> f64 {
        match self {
            Texture::Brick => [0.0, 0.5, 0.25, 0.75][row.rem_euclid(4) as usize],
            Texture::Ridges => 0.0,
            Texture::Twill => row.rem_euclid(8) as f64 / 8.0,
            Texture::Scattered => ((row as f64 * 12.9898).sin() * 43758.5453).rem_euclid(1.0),
        }
    }
}

/// Part of a row that lies inside the shape.
#[derive(Clone, Copy)]
struct Row {
    number: i64,
    /// Distance of the row from the origin, across the rows.
    offset: f64,
    start: f64,
    end: f64,
}

/// Rows stacked without a gap or a fork, so they can be sewn in one go.
type Section = Vec<Row>;

pub struct Rows {
    sections: Vec<Section>,
    along: Point,
}

impl Rows {
    /// Lay rows over a shape. `extend` makes each row longer (or shorter) at both ends.
    pub fn new(region: &Region, angle: f64, spacing: f64, extend: f64) -> Rows {
        let along = point(angle.cos(), angle.sin());
        let across = along.perpendicular();
        let far =
            region.origin + point(region.width as f64, region.height as f64) * crate::raster::PIXEL;
        let corners =
            [region.origin, point(far.x, region.origin.y), point(region.origin.x, far.y), far];
        let range = |axis: Point| {
            corners
                .iter()
                .map(|p| p.x * axis.x + p.y * axis.y)
                .fold((f64::INFINITY, f64::NEG_INFINITY), |(low, high), v| {
                    (low.min(v), high.max(v))
                })
        };
        let (row_low, row_high) = range(across);
        let (start, end) = range(along);

        let mut sections: Vec<Section> = Vec::new();
        let mut previous: Vec<(Row, usize)> = Vec::new();
        let mut number = (row_low / spacing).ceil() as i64;
        while number as f64 * spacing <= row_high {
            let offset = number as f64 * spacing;
            let inside = |t: f64| region.contains(along * t + across * offset);
            let rows: Vec<Row> = spans(start, end, inside)
                .into_iter()
                .map(|(a, b)| Row { number, offset, start: a - extend, end: b + extend })
                .filter(|row| row.end - row.start >= 3.0)
                .collect();

            let touches = |a: &Row, b: &Row| a.end.min(b.end) - a.start.max(b.start) > 0.0;
            let mut current = Vec::new();
            for row in &rows {
                let above: Vec<&(Row, usize)> =
                    previous.iter().filter(|(p, _)| touches(p, row)).collect();
                // carry on a section only while it neither splits nor merges
                let section = match above[..] {
                    [(only, section)] if rows.iter().filter(|r| touches(only, r)).count() == 1 => {
                        *section
                    }
                    _ => {
                        sections.push(Vec::new());
                        sections.len() - 1
                    }
                };
                sections[section].push(*row);
                current.push((*row, section));
            }
            previous = current;
            number += 1;
        }
        Rows { sections, along }
    }

    pub fn is_empty(&self) -> bool {
        self.sections.is_empty()
    }

    /// Where the first row starts.
    pub fn first_corner(&self) -> Point {
        let row = self.sections[0][0];
        self.position(&row, row.start)
    }

    fn position(&self, row: &Row, t: f64) -> Point {
        self.along * t + self.along.perpendicular() * row.offset
    }
}

/// Stretches of `start..=end` that are inside, checked every 0.1 mm. Tiny gaps are ignored.
fn spans(start: f64, end: f64, inside: impl Fn(f64) -> bool) -> Vec<(f64, f64)> {
    let mut result: Vec<(f64, f64)> = Vec::new();
    let mut opened = None;
    let mut t = start;
    while t <= end + 1.0 {
        let is_inside = t <= end && inside(t);
        match opened {
            None if is_inside => opened = Some(t),
            Some(from) if !is_inside => {
                match result.last_mut() {
                    Some(last) if from - last.1 < 3.0 => last.1 = t - 1.0,
                    _ => result.push((from, t - 1.0)),
                }
                opened = None;
            }
            _ => {}
        }
        t += 1.0;
    }
    result
}

/// How to reach the first row.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Entry {
    Jump,
    Travel,
}

pub fn enter(needle: &mut Needle, region: &Region, to: Point, entry: Entry) {
    match entry {
        Entry::Jump => needle.start_at(to, region.inward(to)),
        Entry::Travel => {
            needle.run_along(&route(region, needle.position(), to), TRAVEL_STITCH);
        }
    }
}

/// Sew all rows, always moving on to the nearest unsewn section.
pub fn sew(
    needle: &mut Needle,
    region: &Region,
    rows: Rows,
    stitch_length: f64,
    texture: Texture,
    mut entry: Entry,
) {
    let mut waiting: Vec<Section> = rows.sections.clone();
    while !waiting.is_empty() {
        let here = needle.position();
        let mut nearest = (f64::INFINITY, 0, false, false, here);
        for (i, section) in waiting.iter().enumerate() {
            for from_last in [false, true] {
                for from_end in [false, true] {
                    let row = if from_last { section[section.len() - 1] } else { section[0] };
                    let corner = rows.position(&row, if from_end { row.end } else { row.start });
                    let distance = corner.distance(here);
                    if distance < nearest.0 {
                        nearest = (distance, i, from_last, from_end, corner);
                    }
                }
            }
        }
        let (_, index, from_last, from_end, corner) = nearest;
        let mut section = waiting.remove(index);
        if from_last {
            section.reverse();
        }
        enter(needle, region, corner, entry);
        entry = Entry::Travel;
        sew_section(needle, region, &rows, &section, from_end, stitch_length, texture);
    }
}

fn sew_section(
    needle: &mut Needle,
    region: &Region,
    rows: &Rows,
    section: &[Row],
    mut from_end: bool,
    stitch_length: f64,
    texture: Texture,
) {
    /// Rows longer than this get needle holes between the ends.
    const NEEDS_HOLES: f64 = 45.0;
    /// Holes stay this far from the ends of the row.
    const END_GAP: f64 = 8.0;
    /// Farther than this from the last row, go around instead of straight across.
    const ADJACENT: f64 = 10.0;

    for (i, row) in section.iter().enumerate() {
        let length = row.end - row.start;
        let (near, far) = if from_end { (row.end, row.start) } else { (row.start, row.end) };
        let near = rows.position(row, near);
        if i > 0 {
            if near.distance(needle.position()) > ADJACENT {
                needle.run_along(&route(region, needle.position(), near), TRAVEL_STITCH);
            } else if length > END_GAP {
                // always sew both ends of a row: skipping one saves a tiny stitch but leaves slits
                needle.stitch_min(near, 2.5);
            }
        }
        if length > NEEDS_HOLES {
            let shift = texture.shift(row.number);
            let first = (row.start / stitch_length - shift).ceil() as i64;
            let mut holes: Vec<f64> = (first..)
                .map(|n| (n as f64 + shift) * stitch_length)
                .take_while(|&t| t < row.end)
                .filter(|&t| t - row.start > END_GAP && row.end - t > END_GAP)
                .collect();
            if from_end {
                holes.reverse();
            }
            for t in holes {
                needle.stitch(rows.position(row, t));
            }
        }
        needle.stitch(rows.position(row, far));
        from_end = !from_end;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_ring_is_split_into_sections_and_filled_without_long_stitches() {
        let pixels: Vec<usize> = (10..110)
            .flat_map(|y| (10..110).map(move |x| (x, y)))
            .filter(|&(x, y)| {
                let radius = f64::hypot(x as f64 - 60.0, y as f64 - 60.0);
                (20.0..50.0).contains(&radius)
            })
            .map(|(x, y)| y * 120 + x)
            .collect();
        let region = Region::new(&pixels, 120);
        let rows = Rows::new(&region, 0.0, 4.0, 0.0);
        assert_eq!(rows.sections.len(), 4);
        let mut needle = Needle::new(Point::default());
        sew(&mut needle, &region, rows, 34.0, Texture::Brick, Entry::Jump);
        let longest = needle
            .stitches
            .windows(2)
            .filter(|w| !w[1].jump)
            .map(|w| f64::hypot(f64::from(w[1].x - w[0].x), f64::from(w[1].y - w[0].y)))
            .fold(0.0, f64::max);
        assert!(longest < 60.0, "{longest}");
    }
}
