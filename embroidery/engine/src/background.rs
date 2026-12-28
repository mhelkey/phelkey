//! Patch backgrounds: thread instead of bare fabric behind the design.

use crate::border::BorderPath;
use crate::geometry::Point;
use crate::raster::{patches, squared_distances, Region, PIXEL};

/// Color number of the background, next to the picture's own colors.
pub const BACKGROUND_COLOR: i8 = 103;

/// The area to fill: everything inside the border, except under large solid shapes. A second
/// full layer of thread there would only make the patch stiff.
///
/// `covered` marks the pixels that the design fills with thread. A patch with a narrow waist
/// can give several areas.
pub fn areas(border: &BorderPath, covered: &[bool], width: usize) -> Vec<Region> {
    /// The background reaches this far under the border. Any further would pile up thread.
    const TUCK: f64 = 10.0;
    let height = covered.len() / width;
    let holes = holes(covered, width);
    let outside: Vec<bool> =
        inside(&border.center_line, width, height).iter().map(|inside| !inside).collect();
    let inset = ((border.width / 2.0 - TUCK).max(0.0) / PIXEL).powi(2);
    let mut labels: Vec<i8> = squared_distances(&outside, width, height)
        .into_iter()
        .map(|d| i8::from(d > inset))
        .collect();
    for (label, hole) in labels.iter_mut().zip(holes) {
        *label &= i8::from(!hole);
    }
    patches(&labels, width, |label| label == 1)
        .into_iter()
        .map(|patch| Region::new(&patch.pixels, width))
        .collect()
}

/// The middle of each large solid shape.
fn holes(covered: &[bool], width: usize) -> Vec<bool> {
    /// The background reaches this far under a shape, so no gap opens when fabric pulls in.
    const OVERLAP: f64 = 15.0;
    /// Leave out parts of a hole narrower than twice this. They would only chop up the rows.
    const ROUNDING: f64 = 15.0;
    const SMALLEST_MM2: f64 = 60.0;
    let height = covered.len() / width;
    let squared = |distance: f64| (distance / PIXEL).powi(2);

    let bare: Vec<bool> = covered.iter().map(|c| !c).collect();
    let cores: Vec<bool> = squared_distances(&bare, width, height)
        .into_iter()
        .map(|d| d > squared(OVERLAP + ROUNDING))
        .collect();
    let rounded: Vec<i8> = squared_distances(&cores, width, height)
        .into_iter()
        .map(|d| i8::from(d < squared(ROUNDING)))
        .collect();

    let pixels_per_mm2 = (10.0 / PIXEL).powi(2);
    let mut holes = vec![false; covered.len()];
    for patch in patches(&rounded, width, |label| label == 1) {
        if patch.pixels.len() as f64 >= SMALLEST_MM2 * pixels_per_mm2 {
            for i in patch.pixels {
                holes[i] = true;
            }
        }
    }
    holes
}

/// Which pixels lie inside a closed line.
fn inside(line: &[Point], width: usize, height: usize) -> Vec<bool> {
    let mut inside = vec![false; width * height];
    for (y, row) in inside.chunks_mut(width).enumerate() {
        let level = (y as f64 + 0.5) * PIXEL;
        let mut crossings: Vec<f64> = line
            .iter()
            .zip(line.iter().cycle().skip(1))
            .filter(|(a, b)| (a.y <= level) != (b.y <= level))
            .map(|(a, b)| a.x + (b.x - a.x) * (level - a.y) / (b.y - a.y))
            .collect();
        crossings.sort_by(f64::total_cmp);
        for pair in crossings.as_chunks::<2>().0 {
            let column = |x: f64| ((x / PIXEL).round().max(0.0) as usize).min(width);
            row[column(pair[0])..column(pair[1])].fill(true);
        }
    }
    inside
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::geometry::point;

    const WIDTH: usize = 300;

    /// A 4 mm border along a 50 mm square, around a covered square of the given size in mm.
    fn square_patch(size_mm: usize) -> Vec<Region> {
        let edge = [(50.0, 50.0), (550.0, 50.0), (550.0, 550.0), (50.0, 550.0)];
        let edge = edge.map(|(x, y)| point(x, y));
        let near = 150 - size_mm * 5 / 2..150 + size_mm * 5 / 2;
        let covered: Vec<bool> = (0..WIDTH * WIDTH)
            .map(|i| near.contains(&(i % WIDTH)) && near.contains(&(i / WIDTH)))
            .collect();
        let border = BorderPath {
            center_line: edge.to_vec(),
            width: 40.0,
            center: point(300.0, 300.0),
            half_size: point(230.0, 230.0),
            margin: 40.0,
        };
        areas(&border, &covered, WIDTH)
    }

    #[test]
    fn reaches_under_the_border_and_under_small_shapes() {
        let areas = square_patch(8);
        assert_eq!(areas.len(), 1);
        // 1 mm in from the middle of the border on every side
        assert!((areas[0].area_mm2 - 48.0 * 48.0).abs() < 30.0, "{}", areas[0].area_mm2);
        assert!(areas[0].contains(point(300.0, 300.0)));
        assert!(!areas[0].contains(point(40.0, 300.0)));
    }

    #[test]
    fn leaves_out_the_middle_of_large_shapes() {
        let areas = square_patch(30);
        assert!(!areas[0].contains(point(300.0, 300.0)));
        // the shape starts at 150, and the background reaches 1.5 mm under it
        assert!(areas[0].contains(point(162.0, 300.0)));
        assert!(!areas[0].contains(point(170.0, 300.0)));
    }
}
