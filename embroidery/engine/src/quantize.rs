//! Reduces a picture to a few flat thread colors.

use std::collections::{HashMap, HashSet};

use serde::Serialize;

use crate::raster::{all_neighbors, neighbors, patches, BARE, PIXEL};
use crate::threads::{color_gap, nearest, perceptual, Rgb, Thread};

#[derive(Debug, Serialize)]
pub struct PickedColor {
    pub rgb: Rgb,
    pub thread: Thread,
}

#[derive(Debug)]
pub struct FlatPicture {
    /// One color index per pixel, or `BARE`.
    pub labels: Vec<i8>,
    /// In a good sewing order: big areas first, thin lines last.
    pub colors: Vec<PickedColor>,
}

/// Pixels of nearly the same color.
#[derive(Default)]
struct Shade {
    count: f64,
    rgb: [f64; 3],
    seen_as: [f64; 3],
    cluster: usize,
}

/// `pixels` is RGBA. With no `color_count`, use as many colors as the picture needs.
pub fn quantize(
    pixels: &[u8],
    width: usize,
    height: usize,
    color_count: Option<usize>,
    remove_background: bool,
) -> FlatPicture {
    let (mut shades, shade_at) = group_shades(pixels);
    if shades.is_empty() {
        return FlatPicture { labels: vec![BARE; width * height], colors: Vec::new() };
    }
    let centers = cluster(&mut shades, width * height, color_count);
    let clusters = centers.len();

    let labels: Vec<i8> =
        shade_at.iter().map(|s| s.map_or(BARE, |s| shades[s].cluster as i8)).collect();
    let background = find_background(&labels, width, height);
    let paper = match background {
        BARE => main_fill(&labels, width, clusters),
        color => color,
    };
    let labels = match color_count {
        Some(_) => labels,
        None => merge_blurry_colors(labels, width, paper, &centers),
    };
    let mut labels = remove_slivers(labels, width, height, paper, background != BARE, &centers);
    if remove_background && background != BARE {
        clear_background(&mut labels, width, height, background);
        clear_paper_inside_drawing(&mut labels, width, background);
    }

    let order = sewing_order(&labels, width, clusters);
    let mut position = vec![BARE; clusters];
    for (new, &old) in order.iter().enumerate() {
        position[old] = new as i8;
    }
    for label in labels.iter_mut().filter(|l| **l >= 0) {
        *label = position[*label as usize];
    }

    let mut used = Vec::new();
    let colors = order
        .into_iter()
        .filter_map(|cluster| {
            // the commonest shade, so blended edge pixels don't muddy the color
            let mut shown: Option<&Shade> = None;
            for shade in shades.iter().filter(|s| s.cluster == cluster) {
                if shown.is_none_or(|s| shade.count > s.count) {
                    shown = Some(shade);
                }
            }
            let rgb = shown?.rgb.map(|v| v.round() as u8);
            let thread = nearest(rgb, &used)?;
            used.push(thread.number);
            Some(PickedColor { rgb, thread })
        })
        .collect();
    FlatPicture { labels, colors }
}

/// Group pixels by the top 5 bits of each channel. See-through pixels belong to no shade.
fn group_shades(pixels: &[u8]) -> (Vec<Shade>, Vec<Option<usize>>) {
    let mut shades: Vec<Shade> = Vec::new();
    let mut known: HashMap<[u8; 3], usize> = HashMap::new();
    let shade_at = pixels
        .as_chunks::<4>()
        .0
        .iter()
        .map(|pixel| {
            if pixel[3] < 128 {
                return None;
            }
            let index =
                *known.entry([pixel[0] >> 3, pixel[1] >> 3, pixel[2] >> 3]).or_insert_with(|| {
                    shades.push(Shade::default());
                    shades.len() - 1
                });
            let shade = &mut shades[index];
            shade.count += 1.0;
            for channel in 0..3 {
                shade.rgb[channel] += f64::from(pixel[channel]);
            }
            Some(index)
        })
        .collect();
    for shade in &mut shades {
        shade.rgb = shade.rgb.map(|sum| sum / shade.count);
        shade.seen_as = perceptual(shade.rgb);
    }
    (shades, shade_at)
}

/// Sort the shades into clusters (k-means) and return the middle of each cluster.
fn cluster(shades: &mut [Shade], pixel_count: usize, color_count: Option<usize>) -> Vec<[f64; 3]> {
    const MOST_AUTOMATIC: usize = 9;
    const ROUNDS: usize = 14;
    // when choosing the number of colors ourselves, only add ones that clearly differ
    let (most, least_gap, least_score) = match color_count {
        Some(count) => (count, 0.0012, 1e-4),
        None => (MOST_AUTOMATIC, 0.005, 0.0012),
    };

    let mut commonest = &shades[0];
    for shade in shades.iter() {
        if shade.count > commonest.count {
            commonest = shade;
        }
    }
    let mut centers = vec![commonest.seen_as];
    while centers.len() < most {
        // far from the centers so far, and covering a fair part of the picture
        let mut best = None;
        let mut best_score = least_score;
        for shade in shades.iter() {
            let gap = centers.iter().map(|&c| color_gap(shade.seen_as, c)).fold(9.0, f64::min);
            let score = gap * (shade.count / pixel_count as f64).sqrt();
            if gap > least_gap && score > best_score {
                best_score = score;
                best = Some(shade.seen_as);
            }
        }
        let Some(center) = best else { break };
        centers.push(center);
    }

    for _ in 0..ROUNDS {
        let mut sums = vec![([0.0; 3], 0.0); centers.len()];
        for shade in shades.iter_mut() {
            shade.cluster = (0..centers.len())
                .min_by(|&a, &b| {
                    let gap = |c: usize| color_gap(shade.seen_as, centers[c]);
                    gap(a).total_cmp(&gap(b))
                })
                .unwrap_or(0);
            let (sum, weight) = &mut sums[shade.cluster];
            *weight += shade.count;
            for (total, value) in sum.iter_mut().zip(shade.seen_as) {
                *total += value * shade.count;
            }
        }
        for (center, (sum, weight)) in centers.iter_mut().zip(sums) {
            if weight > 0.0 {
                *center = sum.map(|total| total / weight);
            }
        }
    }
    centers
}

/// Marks a pixel that has no color yet.
const EMPTY: i8 = -2;
/// Smaller patches (1.2 mm²) can't be sewn.
const SMALLEST: usize = 30;

/// Drop specks and the blurry edges between colors, and let the neighbours grow into
/// the hole. Drawn lines stay.
fn remove_slivers(
    labels: Vec<i8>,
    width: usize,
    height: usize,
    paper: i8,
    is_real_paper: bool,
    centers: &[[f64; 3]],
) -> Vec<i8> {
    let block = |i: usize| {
        [
            i - width - 1,
            i - width,
            i - width + 1,
            i - 1,
            i,
            i + 1,
            i + width - 1,
            i + width,
            i + width + 1,
        ]
    };
    let mut kept = vec![EMPTY; labels.len()];
    for y in 1..height - 1 {
        for x in 1..width - 1 {
            let i = y * width + x;
            if block(i).iter().all(|&j| labels[j] == labels[i]) {
                block(i).iter().for_each(|&j| kept[j] = labels[i]);
            }
        }
    }
    for patch in patches(&kept, width, |label| label != EMPTY) {
        if patch.pixels.len() < SMALLEST {
            patch.pixels.iter().for_each(|&i| kept[i] = EMPTY);
        }
    }
    keep_lines(&mut kept, &labels, width, paper, is_real_paper, centers);

    let mut edge: Vec<usize> = (0..kept.len()).filter(|&i| kept[i] != EMPTY).collect();
    if edge.is_empty() {
        return labels;
    }
    while !edge.is_empty() {
        let mut next = Vec::new();
        for i in edge {
            for j in neighbors(i, width, kept.len()) {
                if kept[j] == EMPTY {
                    kept[j] = kept[i];
                    next.push(j);
                }
            }
        }
        edge = next;
    }
    kept
}

/// Pictures with soft edges have in-between colors that only show up right next to the
/// real color. They don't need a thread of their own.
fn merge_blurry_colors(labels: Vec<i8>, width: usize, paper: i8, centers: &[[f64; 3]]) -> Vec<i8> {
    /// This share of the color has to touch the real one.
    const MOSTLY: f64 = 0.7;
    if paper == BARE {
        return labels;
    }
    let colors = 0..centers.len() as i8;
    let mut becomes: Vec<i8> = colors.clone().collect();
    // for each pair of colors, how many pixels of the first touch the second
    let mut touching = vec![vec![0usize; centers.len()]; centers.len()];
    let mut counts = vec![0usize; centers.len()];
    for i in (0..labels.len()).filter(|&i| labels[i] >= 0) {
        let mut beside = vec![false; centers.len()];
        all_neighbors(i, width, labels.len())
            .filter(|&j| labels[j] >= 0)
            .for_each(|j| beside[labels[j] as usize] = true);
        let color = labels[i] as usize;
        counts[color] += 1;
        (0..centers.len()).filter(|&c| beside[c]).for_each(|c| touching[color][c] += 1);
    }
    let from_paper = |c: i8| color_gap(centers[c as usize], centers[paper as usize]);
    // the paler part of a blurry edge belongs to the paper (gaps are squared distances)
    let is_pale = |color: i8, ink: i8| from_paper(color) < 0.4 * 0.4 * from_paper(ink);
    // In a drawing with a single ink, paler lines are the same ink fading out.
    let is_faded = |color: i8, ink: i8| {
        /// Stricter than for blurry edges, or dark blue would pass for faded black.
        const SAME_INK: f64 = 0.12;
        blend_error(color, paper, ink, centers).is_some_and(|error| error < SAME_INK)
    };
    let ink = colors
        .clone()
        .max_by(|&a, &b| from_paper(a).total_cmp(&from_paper(b)))
        .filter(|&ink| colors.clone().all(|c| c == paper || c == ink || is_faded(c, ink)));
    let mut fades = vec![false; centers.len()];
    for color in colors.clone().filter(|&c| c != paper) {
        let is_real = |ink: &i8| {
            let touches = touching[color as usize][*ink as usize] as f64;
            ![color, paper].contains(ink)
                && is_blend(color, paper, *ink, centers)
                && touches > counts[color as usize] as f64 * MOSTLY
        };
        let real =
            colors.clone().filter(is_real).max_by(|&a, &b| from_paper(a).total_cmp(&from_paper(b)));
        if let Some(real) = real {
            becomes[color as usize] = if is_pale(color, real) { paper } else { real };
        } else if let Some(ink) = ink.filter(|_| average_width(&labels, width, color) < THIN) {
            becomes[color as usize] = ink;
            fades[color as usize] = true;
        }
    }
    // a color may have joined one that is blurry itself
    let settle = |mut color: i8| {
        while becomes[color as usize] != color {
            color = becomes[color as usize];
        }
        color
    };
    let is_edge = |i: usize| {
        all_neighbors(i, width, labels.len()).any(|j| {
            let ink = labels[j];
            ink >= 0 && ink != paper && is_pale(labels[i], ink)
        })
    };
    (0..labels.len())
        .map(|i| match labels[i] {
            label if label < 0 => label,
            label if fades[label as usize] && is_edge(i) => paper,
            label => settle(label),
        })
        .collect()
}

/// Where a thin line looks faded, because it falls between two pixels, give it the
/// color of the rest of the line.
fn join_faded_lines(
    labels: &[i8],
    kept: &[i8],
    width: usize,
    paper: i8,
    centers: &[[f64; 3]],
) -> Vec<i8> {
    let mut joined = labels.to_vec();
    if paper == BARE {
        return joined;
    }
    let (columns, rows) = (width as isize, (labels.len() / width) as isize);
    // paper on both sides, so this isn't the edge of something bigger
    let is_on_line = |i: usize| {
        let (x, y) = ((i % width) as isize, (i / width) as isize);
        let is_paper = |right: isize, down: isize| {
            (1..=2).any(|step| {
                let (x, y) = (x + right * step, y + down * step);
                (0..columns).contains(&x)
                    && (0..rows).contains(&y)
                    && labels[(y * columns + x) as usize] == paper
            })
        };
        [(1, 0), (0, 1), (1, 1), (1, -1)].iter().any(|&(x, y)| is_paper(x, y) && is_paper(-x, -y))
    };
    let mut open: Vec<usize> =
        (0..labels.len()).filter(|&i| labels[i] >= 0 && labels[i] != paper).collect();
    while let Some(i) = open.pop() {
        let ink = joined[i];
        for j in all_neighbors(i, width, labels.len()) {
            let faded = joined[j];
            if faded < 0 || faded == paper || faded == ink || kept[j] != EMPTY {
                continue;
            }
            if is_blend(faded, paper, ink, centers) && is_on_line(j) {
                joined[j] = ink;
                open.push(j);
            }
        }
    }
    joined
}

/// Put back the drawn lines among the pixels that are still empty.
fn keep_lines(
    kept: &mut [i8],
    labels: &[i8],
    width: usize,
    paper: i8,
    is_real_paper: bool,
    centers: &[[f64; 3]],
) {
    /// 3 mm. Shorter pieces are specks.
    const SHORTEST: usize = 15;
    /// 1 mm. Pieces that continue something thicker, such as the tip of a leaf, can be shorter.
    const SHORTEST_TIP: usize = 5;
    let labels = &join_faded_lines(labels, kept, width, paper, centers);

    let mut thick_part = vec![None; kept.len()];
    for (id, patch) in patches(kept, width, |label| label != EMPTY).iter().enumerate() {
        patch.pixels.iter().for_each(|&i| thick_part[i] = Some(id));
    }

    let mut lines = Vec::new();
    let mut seen: Vec<bool> = kept.iter().map(|&label| label != EMPTY).collect();
    for start in 0..labels.len() {
        if seen[start] {
            continue;
        }
        let label = labels[start];
        seen[start] = true;
        let mut pixels = vec![start];
        let mut beside: HashMap<i8, usize> = HashMap::new();
        let mut continues = HashSet::new();
        let mut next = 0;
        while next < pixels.len() {
            // corners count as touching, or slanted lines would fall apart
            for j in all_neighbors(pixels[next], width, labels.len()) {
                if labels[j] != label {
                    *beside.entry(labels[j]).or_default() += 1;
                } else if let Some(part) = thick_part[j].filter(|_| kept[j] == label) {
                    continues.insert(part);
                } else if !seen[j] {
                    seen[j] = true;
                    pixels.push(j);
                }
            }
            next += 1;
        }
        // narrow gaps between lines stay open, but thin strips of a fill color can go
        let is_gap = label == paper && is_real_paper;
        if label == BARE || (label == paper && !is_gap) || is_blurry_edge(label, &beside, centers) {
            continue;
        }
        let span = |values: &dyn Fn(usize) -> usize| {
            let (low, high) = pixels
                .iter()
                .fold((usize::MAX, 0), |(low, high), &i| (low.min(values(i)), high.max(values(i))));
            high - low
        };
        let shortest = match continues.len() {
            0 => SHORTEST,
            1 => SHORTEST_TIP,
            _ => 0, // joins two parts of a line
        };
        if span(&|i| i % width).max(span(&|i| i / width)) >= shortest {
            lines.push((label, pixels));
        }
    }

    for (label, pixels) in &lines {
        pixels.iter().for_each(|&i| kept[i] = *label);
    }
    // where a line only touches itself at a corner, fill the corner in
    for (label, pixels) in lines.iter().filter(|(label, _)| *label != paper) {
        for &i in pixels.iter().filter(|&&i| i + width < labels.len()) {
            let x = i % width;
            let sides = [(x > 0).then(|| i - 1), (x + 1 < width).then_some(i + 1)];
            for side in sides.into_iter().flatten() {
                let (below, corner) = (i + width, side + width);
                if [kept[corner], kept[i]] == [*label; 2]
                    && ![kept[side], kept[below]].contains(label)
                {
                    kept[below] = *label;
                }
            }
        }
    }
}

/// Where two colors meet, pictures have a thin strip of in-between colors.
fn is_blurry_edge(label: i8, beside: &HashMap<i8, usize>, centers: &[[f64; 3]]) -> bool {
    /// Each side needs this share of the other's length.
    const LEAST_SHARE: f64 = 0.2;
    let mut sides: Vec<(usize, i8)> =
        beside.iter().filter(|(&l, _)| l != BARE).map(|(&l, &count)| (count, l)).collect();
    sides.sort_unstable();
    let [.., (fewer, a), (more, b)] = sides[..] else { return false };
    if (fewer as f64) < more as f64 * LEAST_SHARE {
        return false;
    }
    is_blend(label, a, b, centers)
}

/// Is this color about what you get by mixing the two others?
fn is_blend(label: i8, a: i8, b: i8, centers: &[[f64; 3]]) -> bool {
    blend_error(label, a, b, centers).is_some_and(|error| error < 0.35)
}

/// How far a color is off the straight blend of two others, as a share of the distance between
/// them. `None` if it isn't in between.
fn blend_error(label: i8, a: i8, b: i8, centers: &[[f64; 3]]) -> Option<f64> {
    let [color, a, b] = [label, a, b].map(|l| centers[l as usize]);
    let minus = |p: [f64; 3], q: [f64; 3]| [p[0] - q[0], p[1] - q[1], p[2] - q[2]];
    let dot = |p: [f64; 3], q: [f64; 3]| p[0] * q[0] + p[1] * q[1] + p[2] * q[2];
    let (across, along) = (minus(b, a), minus(color, a));
    let length = dot(across, across);
    let share = dot(along, across) / length;
    let off = dot(along, along) - share * share * length;
    (0.0..=1.0).contains(&share).then(|| (off.max(0.0) / length).sqrt())
}

/// On a clear background, the commonest color takes the place of the paper: thin strips
/// of it are gaps between other shapes. Unless it is line work itself.
fn main_fill(labels: &[i8], width: usize, clusters: usize) -> i8 {
    let mut counts = vec![0usize; clusters];
    labels.iter().filter(|&&l| l >= 0).for_each(|&l| counts[l as usize] += 1);
    let commonest = (0..clusters).max_by_key(|&c| counts[c]).map_or(BARE, |c| c as i8);
    if average_width(labels, width, commonest) < THIN {
        BARE
    } else {
        commonest
    }
}

/// The color that covers most of the picture's border, or `BARE` if there is none.
fn find_background(labels: &[i8], width: usize, height: usize) -> i8 {
    const LEAST_SHARE: f64 = 0.4;
    let mut counts: HashMap<i8, usize> = HashMap::new();
    for i in border_pixels(width, height) {
        *counts.entry(labels[i]).or_default() += 1;
    }
    let least = border_pixels(width, height).count() as f64 * LEAST_SHARE;
    let commonest = counts.into_iter().max_by_key(|&(label, count)| (count, -label));
    commonest.filter(|&(_, count)| count as f64 > least).map_or(BARE, |(label, _)| label)
}

fn border_pixels(width: usize, height: usize) -> impl Iterator<Item = usize> {
    let top_and_bottom = (0..width).flat_map(move |x| [x, (height - 1) * width + x]);
    let sides = (0..height).flat_map(move |y| [y * width, y * width + width - 1]);
    top_and_bottom.chain(sides)
}

/// Clear the background, starting from the border, so the same color inside the design stays.
fn clear_background(labels: &mut [i8], width: usize, height: usize, background: i8) {
    let mut open: Vec<usize> =
        border_pixels(width, height).filter(|&i| labels[i] == background).collect();
    open.iter().for_each(|&i| labels[i] = BARE);
    while let Some(i) = open.pop() {
        for j in neighbors(i, width, labels.len()) {
            if labels[j] == background {
                labels[j] = BARE;
                open.push(j);
            }
        }
    }
}

/// In a drawing made only of thin lines, leave out the paper inside closed shapes too.
fn clear_paper_inside_drawing(labels: &mut [i8], width: usize, paper: i8) {
    let inks: HashSet<i8> = labels.iter().copied().filter(|&l| l >= 0 && l != paper).collect();
    if !inks.is_empty() && inks.iter().all(|&ink| average_width(labels, width, ink) < THIN) {
        labels.iter_mut().filter(|label| **label == paper).for_each(|label| *label = BARE);
    }
}

/// Colors thinner than this on average (3 mm) are line work.
const THIN: f64 = 30.0;

/// About how wide the shapes of one color are, in stitch units.
fn average_width(labels: &[i8], width: usize, color: i8) -> f64 {
    let (mut area, mut perimeter) = (0, 0);
    for i in (0..labels.len()).filter(|&i| labels[i] == color) {
        area += 1;
        perimeter += 4 - neighbors(i, width, labels.len()).filter(|&j| labels[j] == color).count();
    }
    2.0 * f64::from(area) / perimeter as f64 * 1.27 * PIXEL
}

/// Big areas first. Thin line work goes last, so it covers the joins.
fn sewing_order(labels: &[i8], width: usize, clusters: usize) -> Vec<usize> {
    let mut area = vec![0usize; clusters];
    labels.iter().filter(|&&l| l >= 0).for_each(|&l| area[l as usize] += 1);
    let mut order: Vec<usize> = (0..clusters).filter(|&c| area[c] > SMALLEST).collect();
    order.sort_by_cached_key(|&c| {
        (average_width(labels, width, c as i8) < THIN, std::cmp::Reverse(area[c]))
    });
    order
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_the_colors_and_clears_the_background() {
        let (width, height) = (60, 60);
        let pixels: Vec<u8> = (0..width * height)
            .flat_map(|i| {
                let (x, y) = (i % width, i / width);
                if (15..45).contains(&x) && (15..45).contains(&y) {
                    if x < 25 {
                        [0, 0, 0, 255]
                    } else {
                        [237, 23, 31, 255]
                    }
                } else {
                    [255, 255, 255, 255]
                }
            })
            .collect();
        let flat = quantize(&pixels, width, height, None, true);
        let names: Vec<&str> = flat.colors.iter().map(|c| c.thread.name).collect();
        assert_eq!(names, ["Red", "Black"]);
        assert_eq!(flat.labels[0], BARE);
        assert_eq!(flat.labels[30 * width + 30], 0);
    }

    /// Blurry lines, like in a real picture: `shade` gives 0 (paper) to 1 (ink).
    fn drawing(size: usize, shade: impl Fn(f64, f64) -> f64, ink: [f64; 3]) -> Vec<u8> {
        (0..size * size)
            .flat_map(|i| {
                let amount = shade((i % size) as f64, (i / size) as f64).clamp(0.0, 1.0);
                let [r, g, b] = ink.map(|v| (255.0 + (v - 255.0) * amount) as u8);
                [r, g, b, 255]
            })
            .collect()
    }

    #[test]
    fn keeps_thin_lines_whole() {
        let size = 150;
        for thickness in [1.5, 2.0, 2.5] {
            let ring = |x: f64, y: f64| {
                let off = ((x - 75.0).hypot(y - 75.0) - 50.0).abs();
                thickness / 2.0 + 0.5 - off
            };
            let pixels = drawing(size, ring, [44.0; 3]);
            let flat = quantize(&pixels, size, size, None, true);
            assert_eq!(flat.colors.len(), 1, "{thickness}"); // no paper inside the ring
            let parts = patches(&flat.labels, size, |label| label != BARE);
            assert_eq!(parts.len(), 1, "{thickness}");
            assert!(parts[0].pixels.len() > 314, "{thickness}"); // once around
        }
    }

    #[test]
    fn keeps_fills_inside_outlines_on_a_clear_background() {
        // a gray disc with a 2 mm teal outline, like a logo with its background cut out
        let size = 150;
        let pixels: Vec<u8> = (0..size * size)
            .flat_map(|i| {
                let from_middle = ((i % size) as f64 - 75.0).hypot((i / size) as f64 - 75.0);
                match from_middle {
                    r if r < 50.0 => [130, 160, 175, 255],
                    r if r < 60.0 => [15, 75, 80, 255],
                    _ => [0; 4],
                }
            })
            .collect();
        let flat = quantize(&pixels, size, size, None, true);
        assert_eq!(flat.colors.len(), 2);
        assert_ne!(flat.labels[75 * size + 75], BARE);
    }

    #[test]
    fn a_line_that_fades_out_keeps_its_color() {
        const WIDTH: usize = 200;
        // black with gray edges, then only gray
        let mut pixels = Vec::new();
        for i in 0..WIDTH * 100 {
            let (x, y) = (i % WIDTH, i / WIDTH);
            let gray = match (y, x) {
                (49..=51, 10..=110) => 20,
                (48 | 52, 10..=110) | (49..=51, 111..=190) => 130,
                _ => 255,
            };
            pixels.extend([gray, gray, gray, 255]);
        }
        let flat = quantize(&pixels, WIDTH, 100, None, true);
        assert_eq!(flat.colors.len(), 1);
        assert!((12..188).all(|x| flat.labels[50 * WIDTH + x] == 0));
    }

    #[test]
    fn dark_blue_is_not_faded_black() {
        // two lines on white
        let mut pixels = Vec::new();
        for i in 0..200 * 100 {
            let color = match (i / 200, i % 200) {
                (30..=34, 10..=190) => [0, 0, 0],
                (60..=64, 10..=190) => [42, 98, 196],
                _ => [255, 255, 255],
            };
            pixels.extend(color);
            pixels.push(255);
        }
        assert_eq!(quantize(&pixels, 200, 100, None, true).colors.len(), 2);
    }

    #[test]
    fn blurry_edges_are_not_lines() {
        let size = 150;
        let disc = |x: f64, y: f64| (50.0 - (x - 75.0).hypot(y - 75.0)) / 3.0;
        let pixels = drawing(size, disc, [216.0, 35.0, 47.0]);
        let flat = quantize(&pixels, size, size, Some(4), true);
        let sewn: HashSet<i8> = flat.labels.iter().copied().filter(|&l| l >= 0).collect();
        assert_eq!(sewn.len(), 1);
    }

    #[test]
    fn an_empty_picture_has_no_colors() {
        assert!(quantize(&[0; 400], 10, 10, None, true).colors.is_empty());
    }
}
