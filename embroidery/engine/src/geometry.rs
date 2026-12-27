//! Points and polylines. Everything is in stitch units: 1 unit = 0.1 mm.

use std::ops::{Add, Mul, Sub};

use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Point {
    pub x: f64,
    pub y: f64,
}

pub fn point(x: f64, y: f64) -> Point {
    Point { x, y }
}

impl Add for Point {
    type Output = Point;
    fn add(self, other: Point) -> Point {
        point(self.x + other.x, self.y + other.y)
    }
}

impl Sub for Point {
    type Output = Point;
    fn sub(self, other: Point) -> Point {
        point(self.x - other.x, self.y - other.y)
    }
}

impl Mul<f64> for Point {
    type Output = Point;
    fn mul(self, scale: f64) -> Point {
        point(self.x * scale, self.y * scale)
    }
}

impl Point {
    pub fn length(self) -> f64 {
        self.x.hypot(self.y)
    }

    pub fn distance(self, other: Point) -> f64 {
        (self - other).length()
    }

    pub fn lerp(self, other: Point, t: f64) -> Point {
        self + (other - self) * t
    }

    pub fn cross(self, other: Point) -> f64 {
        self.x * other.y - self.y * other.x
    }

    /// The same direction with length 1. A zero vector stays zero.
    pub fn unit(self) -> Point {
        let length = self.length();
        if length > 0.0 {
            self * (1.0 / length)
        } else {
            self
        }
    }

    /// Turned a quarter turn, to point across a line instead of along it.
    pub fn perpendicular(self) -> Point {
        point(-self.y, self.x)
    }
}

/// Evenly spaced points along a line. Always keeps the first point.
pub fn resample(line: &[Point], step: f64) -> Vec<Point> {
    let mut result = vec![line[0]];
    let mut until_next = step;
    for pair in line.windows(2) {
        let (mut from, to) = (pair[0], pair[1]);
        let mut remaining = from.distance(to);
        while remaining >= until_next {
            from = from.lerp(to, until_next / remaining);
            result.push(from);
            remaining = from.distance(to);
            until_next = step;
        }
        until_next -= remaining;
    }
    result
}

/// Evenly spaced points around a loop, without repeating the first one at the end.
pub fn resample_loop(outline: &[Point], step: f64) -> Vec<Point> {
    let mut closed = outline.to_vec();
    closed.push(outline[0]);
    let mut result = resample(&closed, step);
    while result.len() > 1 && result[result.len() - 1].distance(result[0]) < step / 2.0 {
        result.pop();
    }
    result
}

/// Unit vectors pointing across a loop at each of its points.
pub fn loop_normals(points: &[Point], reach: usize) -> Vec<Point> {
    let count = points.len();
    (0..count)
        .map(|i| {
            let before = points[(i + count - reach % count) % count];
            let after = points[(i + reach) % count];
            (after - before).unit().perpendicular()
        })
        .collect()
}

/// Drop points that are within `tolerance` of a straight line (Douglas-Peucker).
pub fn simplify(line: &[Point], tolerance: f64) -> Vec<Point> {
    let last = line.len() - 1;
    let mut keep = vec![false; line.len()];
    keep[0] = true;
    keep[last] = true;
    let mut spans = vec![(0, last)];
    while let Some((start, end)) = spans.pop() {
        let (from, to) = (line[start], line[end]);
        let length = from.distance(to);
        let mut farthest = None;
        let mut largest = tolerance;
        for (i, &p) in line.iter().enumerate().take(end).skip(start + 1) {
            let offset = if length < 1.0 {
                p.distance(from)
            } else {
                (to - from).cross(p - from).abs() / length
            };
            if offset > largest {
                largest = offset;
                farthest = Some(i);
            }
        }
        if let Some(i) = farthest {
            keep[i] = true;
            spans.push((start, i));
            spans.push((i, end));
        }
    }
    line.iter().zip(keep).filter(|(_, kept)| *kept).map(|(p, _)| *p).collect()
}

/// Moving average around a loop. Each point is averaged with `reach` neighbours on both sides.
pub fn smooth_loop(points: &[Point], reach: usize) -> Vec<Point> {
    let count = points.len();
    let window = 2 * reach + 1;
    (0..count)
        .map(|i| {
            let sum = (0..window)
                .map(|d| points[(i + d + count - reach % count) % count])
                .fold(Point::default(), Point::add);
            sum * (1.0 / window as f64)
        })
        .collect()
}

/// A loop rotated to begin at the point nearest to `from`, ending where it began.
pub fn loop_from_nearest(outline: &[Point], from: Point) -> Vec<Point> {
    let nearest = (0..outline.len())
        .min_by(|&a, &b| outline[a].distance(from).total_cmp(&outline[b].distance(from)))
        .unwrap_or(0);
    let mut result = outline[nearest..].to_vec();
    result.extend_from_slice(&outline[..=nearest]);
    result
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn resampling_keeps_even_steps_around_corners() {
        let line = [point(0.0, 0.0), point(10.0, 0.0), point(10.0, 10.0)];
        assert_eq!(resample(&line, 5.0).len(), 5);
        let square = [point(0.0, 0.0), point(10.0, 0.0), point(10.0, 10.0), point(0.0, 10.0)];
        assert_eq!(resample_loop(&square, 5.0).len(), 8);
    }

    #[test]
    fn simplify_drops_points_on_a_straight_line() {
        let line = [point(0.0, 0.0), point(5.0, 0.1), point(10.0, 0.0), point(10.0, 9.0)];
        assert_eq!(simplify(&line, 1.0).len(), 3);
    }
}
