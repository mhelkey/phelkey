//! Reduces a picture to a few flat thread colors.

use std::collections::HashMap;

use serde::Serialize;

use crate::raster::{neighbors, patches, BARE, PIXEL};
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
    let clusters = cluster(&mut shades, width * height, color_count);

    let labels: Vec<i8> =
        shade_at.iter().map(|s| s.map_or(BARE, |s| shades[s].cluster as i8)).collect();
    let mut labels = remove_slivers(labels, width, height);
    if remove_background {
        clear_background(&mut labels, width, height);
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

/// Sort the shades into clusters (k-means) and return how many there are.
fn cluster(shades: &mut [Shade], pixel_count: usize, color_count: Option<usize>) -> usize {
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
    centers.len()
}

/// Drop anything thinner than about 0.6 mm or smaller than 1.2 mm², which can't be
/// sewn, and let the neighbours grow into the hole.
fn remove_slivers(labels: Vec<i8>, width: usize, height: usize) -> Vec<i8> {
    const EMPTY: i8 = -2;
    const SMALLEST: usize = 30;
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

/// Clear the color that covers most of the picture's border, starting from the border.
fn clear_background(labels: &mut [i8], width: usize, height: usize) {
    const LEAST_SHARE: f64 = 0.4;
    let top_and_bottom = (0..width).flat_map(|x| [x, (height - 1) * width + x]);
    let sides = (0..height).flat_map(|y| [y * width, y * width + width - 1]);
    let border: Vec<usize> = top_and_bottom.chain(sides).collect();

    let mut counts: HashMap<i8, usize> = HashMap::new();
    for &i in &border {
        *counts.entry(labels[i]).or_default() += 1;
    }
    let commonest = counts.into_iter().max_by_key(|&(label, count)| (count, -label));
    let Some((background, count)) = commonest else { return };
    if background == BARE || (count as f64) <= border.len() as f64 * LEAST_SHARE {
        return;
    }
    let mut open: Vec<usize> = border.into_iter().filter(|&i| labels[i] == background).collect();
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

/// Big areas first. Thin line work goes last, so it covers the joins.
fn sewing_order(labels: &[i8], width: usize, clusters: usize) -> Vec<usize> {
    const SMALLEST: usize = 30;
    const THIN: f64 = 30.0; // 3 mm
    let mut area = vec![0usize; clusters];
    let mut perimeter = vec![0usize; clusters];
    for (i, &label) in labels.iter().enumerate().filter(|(_, &label)| label >= 0) {
        let color = label as usize;
        area[color] += 1;
        let same = neighbors(i, width, labels.len()).filter(|&j| labels[j] == label).count();
        perimeter[color] += 4 - same;
    }
    let is_thin = |c: usize| 2.0 * area[c] as f64 / perimeter[c] as f64 * 1.27 * PIXEL < THIN;
    let mut order: Vec<usize> = (0..clusters).filter(|&c| area[c] > SMALLEST).collect();
    order.sort_by_key(|&c| (is_thin(c), std::cmp::Reverse(area[c])));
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

    #[test]
    fn an_empty_picture_has_no_colors() {
        assert!(quantize(&[0; 400], 10, 10, None, true).colors.is_empty());
    }
}
