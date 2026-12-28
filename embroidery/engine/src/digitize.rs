//! Turns a picture of flat colors into stitches, one color at a time.

use std::collections::HashMap;
use std::f64::consts::{FRAC_PI_2, FRAC_PI_4};

use serde::{Deserialize, Serialize};

use crate::background::{self, BACKGROUND_COLOR};
use crate::border::{self, BorderJob};
use crate::fill::{self, Entry, Rows, Texture};
use crate::geometry::{loop_from_nearest, loop_normals, point, resample_loop, simplify, Point};
use crate::needle::{Needle, Stitch};
use crate::raster::{patches, Region, PIXEL};
use crate::satin::{split_solid_spots, SatinPlan};
use crate::travel::route;

const FILL_STITCH: f64 = 34.0;
const UNDERLAY_STITCH: f64 = 30.0;
const OUTLINE_STITCH: f64 = 22.0;
/// How closely running stitches follow an outline.
const OUTLINE_TOLERANCE: f64 = 1.6;
/// Density is stored in steps of 5%. This is 100%.
const NORMAL_DENSITY: f64 = 20.0;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StitchType {
    Auto,
    Fill,
    Satin,
    Outline,
    Applique,
}

impl StitchType {
    pub fn from_code(code: u8) -> StitchType {
        match code {
            1 => StitchType::Fill,
            2 => StitchType::Satin,
            3 => StitchType::Outline,
            4 => StitchType::Applique,
            _ => StitchType::Auto,
        }
    }
}

/// How to sew one color. Zero means "use the default".
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct ColorSettings {
    pub id: i8,
    pub stitch: u8,
    pub texture: u8,
    pub density: u8,
    /// Degrees. `None` follows the setting for the whole design.
    pub angle: Option<f64>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Settings {
    /// In sewing order.
    pub colors: Vec<ColorSettings>,
    /// Distance between rows.
    pub spacing: f64,
    /// Extra width to make up for fabric pulling in.
    pub pull: f64,
    /// Degrees. `None` picks a direction for each shape.
    pub angle: Option<f64>,
    pub underlay: bool,
    /// Finish fills with a running stitch around the edge.
    pub outline: bool,
    /// This color holds lettering, which keeps small parts such as dots.
    pub lettering: i8,
    pub border: Option<BorderJob>,
    /// How to fill the patch behind the design. Needs a border.
    pub background: Option<ColorSettings>,
}

/// The picture, plus settings for single shapes. All maps have one entry per pixel;
/// zero means "same as the color".
#[derive(Clone, Copy)]
pub struct Picture<'a> {
    pub labels: &'a [i8],
    pub stitch_types: &'a [u8],
    /// Degrees / 45 + 1.
    pub angles: &'a [u8],
    pub densities: &'a [u8],
    pub width: usize,
    pub height: usize,
}

/// Measurements of a shape that was cut to fit several hoops. Its parts are sewn alike.
#[derive(Clone, Copy, Debug)]
pub struct WholeShape {
    pub elongation: f64,
    pub axis: f64,
    pub stroke_mm: f64,
    pub satin: bool,
}

/// Which pixels belong to cut shapes: 0, or 1 + an index into `shapes`.
pub struct Cuts<'a> {
    pub map: &'a [u16],
    pub shapes: &'a [WholeShape],
}

/// Stitches between two thread changes.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct Block {
    pub color: u8,
    /// 1 and 2 are placement and tack-down lines, 3 is the satin that covers them.
    /// 0 for everything else.
    #[serde(default)]
    pub stage: u8,
    #[serde(default)]
    pub hoop: usize,
    /// Crosses for lining up hoops, not part of the design.
    #[serde(default)]
    pub alignment: bool,
    pub stitches: Vec<Stitch>,
}

/// A shape with its settings worked out.
struct Job {
    region: Region,
    stitch: StitchType,
    spacing: f64,
    /// Radians.
    angle: f64,
    /// Leave out the running stitch around a fill: another part or the border goes there.
    skip_edge: bool,
    is_lettering: bool,
}

pub fn digitize(picture: Picture, settings: &Settings, cuts: Option<&Cuts>) -> Vec<Block> {
    let mut parked = point(picture.width as f64, picture.height as f64) * (PIXEL / 2.0);
    let border =
        settings.border.as_ref().map(|job| border::sew(job, settings.pull, settings.underlay));
    let (mut blocks, border_satin) = match border {
        Some(sewn) => (sewn.fabric_lines, Some(sewn.satin)),
        None => (Vec::new(), None),
    };

    if let (Some(border), Some(color)) = (&settings.border, &settings.background) {
        let block = sew_background(picture, settings, border, color, parked);
        if let Some(last) = block.stitches.last() {
            parked = point(f64::from(last.x), f64::from(last.y));
            blocks.push(block);
        }
    }

    for (position, color) in settings.colors.iter().enumerate() {
        let (applique, mut waiting): (Vec<Job>, Vec<Job>) =
            jobs(picture, settings, cuts, position, color)
                .into_iter()
                .partition(|job| job.stitch == StitchType::Applique);

        let mut needle = Needle::new(parked);
        while !waiting.is_empty() {
            let next = nearest_job(&waiting, needle.position(), color.id == settings.lettering);
            let job = waiting.remove(next);
            sew_job(&mut needle, &job, settings, Texture::from_code(color.texture));
        }
        let mut finish = |mut needle: Needle, stage: u8| {
            if needle.has_sewn() {
                needle.tie_off();
                parked = needle.position();
                let color = color.id as u8;
                blocks.push(Block { color, stage, stitches: needle.stitches, ..Block::default() });
            }
            parked
        };
        let mut at = finish(needle, 0);
        if !applique.is_empty() {
            for stage in 1..=3 {
                let mut needle = Needle::new(at);
                for job in &applique {
                    sew_applique(&mut needle, job, stage);
                }
                at = finish(needle, stage);
            }
        }
    }
    blocks.extend(border_satin);
    blocks
}

/// Fill the patch behind the design. The border covers the ends of the rows.
fn sew_background(
    picture: Picture,
    settings: &Settings,
    border: &BorderJob,
    color: &ColorSettings,
    from: Point,
) -> Block {
    let covered: Vec<bool> = (0..picture.labels.len())
        .map(|i| {
            let sewn = settings.colors.iter().find(|c| c.id == picture.labels[i]);
            sewn.is_some_and(|color| {
                let code = first_set([picture.stitch_types[i], color.stitch]);
                // these two leave the middle of a shape bare
                !matches!(StitchType::from_code(code), StitchType::Outline | StitchType::Applique)
            })
        })
        .collect();

    let mut needle = Needle::new(from);
    for region in background::areas(&border.path, &covered, picture.width) {
        let job = Job {
            region,
            stitch: StitchType::Fill,
            spacing: row_spacing(settings, color.density),
            // the design's own fills are slanted, so level rows keep them from sinking in
            angle: color.angle.unwrap_or(0.0).to_radians(),
            skip_edge: true,
            is_lettering: false,
        };
        sew_fill(&mut needle, &job, settings, Texture::from_code(color.texture));
    }
    if needle.has_sewn() {
        needle.tie_off();
    }
    Block { color: BACKGROUND_COLOR as u8, stitches: needle.stitches, ..Block::default() }
}

/// The first value that isn't zero.
fn first_set(values: [u8; 2]) -> u8 {
    values.into_iter().find(|&v| v != 0).unwrap_or(0)
}

/// Distance between rows for a density. Zero is the normal density.
fn row_spacing(settings: &Settings, density: u8) -> f64 {
    let density = if density == 0 { NORMAL_DENSITY } else { f64::from(density) };
    (settings.spacing * NORMAL_DENSITY / density).max(2.5)
}

/// Every shape of one color, with its settings.
fn jobs(
    picture: Picture,
    settings: &Settings,
    cuts: Option<&Cuts>,
    position: usize,
    color: &ColorSettings,
) -> Vec<Job> {
    let smallest = if color.id == settings.lettering { 8 } else { 30 };

    patches(picture.labels, picture.width, |label| label == color.id)
        .into_iter()
        .filter(|patch| patch.pixels.len() >= smallest)
        .flat_map(|patch| {
            let pixel = patch.pixels[0];
            let region = Region::new(&patch.pixels, picture.width);
            let is_cut = cuts.is_some_and(|cuts| cuts.map[pixel] > 0);
            let is_auto = first_set([picture.stitch_types[pixel], color.stitch]) == 0;
            let parts = if is_auto && !is_cut { split_solid_spots(&region) } else { None };
            parts.unwrap_or_else(|| vec![region]).into_iter().map(move |region| (pixel, region))
        })
        .map(|(pixel, mut region)| {
            let mut stitch =
                StitchType::from_code(first_set([picture.stitch_types[pixel], color.stitch]));

            let whole = cuts.and_then(|cuts| {
                let id = cuts.map[pixel] as usize;
                (id > 0).then(|| cuts.shapes[id - 1])
            });
            if let Some(whole) = whole {
                region.elongation = whole.elongation;
                region.axis = whole.axis;
                region.stroke_mm = whole.stroke_mm;
                if stitch == StitchType::Auto && !whole.satin {
                    stitch = StitchType::Fill;
                }
            }

            let chosen = match picture.angles[pixel] {
                0 => color.angle.or(settings.angle),
                angle => Some(f64::from(angle - 1) * 45.0),
            };
            let angle = match chosen {
                Some(degrees) => degrees.to_radians(),
                // sew across long thin shapes
                None if region.elongation > 2.2 && region.stroke_mm < 5.0 => {
                    region.axis + FRAC_PI_2
                }
                // neighbouring colors slant opposite ways, so their edges don't line up
                None if position % 2 == 1 => -FRAC_PI_4,
                None => FRAC_PI_4,
            };
            Job {
                stitch,
                spacing: row_spacing(
                    settings,
                    first_set([picture.densities[pixel], color.density]),
                ),
                angle,
                skip_edge: whole.is_some(),
                is_lettering: color.id == settings.lettering,
                region,
            }
        })
        .collect()
}

/// The closest shape comes next. Lettering goes from left to right instead.
fn nearest_job(jobs: &[Job], from: Point, is_lettering: bool) -> usize {
    let distance = |job: &Job| {
        let region = &job.region;
        let far = region.origin + point(region.width as f64, region.height as f64) * PIXEL;
        if is_lettering {
            region.origin.x
        } else {
            let gap = |low: f64, high: f64, at: f64| (low - at).max(0.0).max(at - high);
            gap(region.origin.x, far.x, from.x).hypot(gap(region.origin.y, far.y, from.y))
        }
    };
    (0..jobs.len()).min_by(|&a, &b| distance(&jobs[a]).total_cmp(&distance(&jobs[b]))).unwrap_or(0)
}

fn sew_job(needle: &mut Needle, job: &Job, settings: &Settings, texture: Texture) {
    if job.stitch == StitchType::Outline {
        return sew_outline(needle, &job.region);
    }
    if matches!(job.stitch, StitchType::Auto | StitchType::Satin) {
        let forced = job.stitch == StitchType::Satin;
        let thin_runs = !forced && !job.is_lettering;
        let plan = SatinPlan::new(&job.region, job.spacing, settings.pull, forced, thin_runs);
        if let Some(plan) = plan {
            return sew_satin(needle, job, plan);
        }
    }
    sew_fill(needle, job, settings, texture);
}

fn sew_satin(needle: &mut Needle, job: &Job, plan: SatinPlan) {
    let region = &job.region;
    // Fill each bare spot when passing by. Doing them all first would mean running
    // up and down the same thin lines many times.
    let mut waiting: HashMap<usize, Vec<(Region, Rows)>> = HashMap::new();
    for spot in plan.bare_spots(region) {
        let rows = Rows::new(&spot, job.angle, job.spacing, 0.0);
        if !rows.is_empty() {
            let junction = plan.nearest_junction(rows.first_corner());
            waiting.entry(junction).or_default().push((spot, rows));
        }
    }
    let fill_spots = |needle: &mut Needle, junction: usize| {
        let Some(spots) = waiting.remove(&junction) else { return };
        let junction = needle.position();
        for (spot, rows) in spots {
            // get there inside the whole shape: the spots themselves don't touch
            let way = route(region, needle.position(), rows.first_corner());
            needle.run_along(&way, 25.0);
            fill::sew(needle, &spot, rows, FILL_STITCH, Texture::Brick, Entry::Travel);
        }
        needle.run_along(&route(region, needle.position(), junction), 25.0);
    };
    plan.sew(needle, region, |needle, to| fill::enter(needle, region, to, Entry::Jump), fill_spots);
}

fn sew_fill(needle: &mut Needle, job: &Job, settings: &Settings, texture: Texture) {
    const UNDERLAY_SPACING: f64 = 25.0;
    /// Underlay stays this far inside, so it doesn't peek out.
    const UNDERLAY_INSET: f64 = 6.0;
    let region = &job.region;
    let mut entry = Entry::Jump;

    if settings.underlay && region.area_mm2 > 14.0 && region.stroke_mm > 2.0 {
        let rows = Rows::new(region, job.angle + FRAC_PI_2, UNDERLAY_SPACING, -UNDERLAY_INSET);
        if !rows.is_empty() {
            fill::sew(needle, region, rows, UNDERLAY_STITCH, texture, entry);
            entry = Entry::Travel;
        }
    }
    let rows = Rows::new(region, job.angle, job.spacing, settings.pull);
    if rows.is_empty() && entry == Entry::Jump {
        return;
    }
    fill::sew(needle, region, rows, FILL_STITCH, texture, entry);

    if settings.outline && region.stroke_mm > 0.8 && !job.skip_edge {
        for outline in region.outlines() {
            let line = simplify(&loop_from_nearest(&outline, needle.position()), OUTLINE_TOLERANCE);
            needle.run_along(&route(region, needle.position(), line[0]), 25.0);
            needle.run_along(&line[1..], OUTLINE_STITCH);
        }
    }
}

/// Two rounds of running stitch along the edge.
fn sew_outline(needle: &mut Needle, region: &Region) {
    for outline in region.outlines() {
        let line = simplify(&loop_from_nearest(&outline, needle.position()), OUTLINE_TOLERANCE);
        needle.start_at(line[0], (line[1] - line[0]).unit());
        for _ in 0..2 {
            needle.run_along(&line[1..], OUTLINE_STITCH);
        }
    }
}

/// Stage 1 shows where the fabric goes, 2 holds it down, 3 covers the cut edge with satin.
fn sew_applique(needle: &mut Needle, job: &Job, stage: u8) {
    const HALF_WIDTH: f64 = 17.0;
    const OVERLAP: usize = 6;
    for outline in job.region.outlines() {
        if stage < 3 {
            let line = simplify(&loop_from_nearest(&outline, outline[0]), OUTLINE_TOLERANCE);
            needle.start_at(line[0], (line[1] - line[0]).unit());
            for _ in 0..stage {
                needle.run_along(&line[1..], OUTLINE_STITCH);
            }
            continue;
        }
        let step = job.spacing / 2.0;
        let line = resample_loop(&outline, step);
        let normals = loop_normals(&line, (9.0 / step).round().max(1.0) as usize);
        needle.start_at(line[0], (line[1 % line.len()] - line[0]).unit());
        for i in 0..line.len() + OVERLAP {
            let side = if i % 2 == 0 { HALF_WIDTH } else { -HALF_WIDTH };
            let i = i % line.len();
            needle.stitch_min(line[i] + normals[i] * side, 3.0);
        }
    }
}

#[cfg(test)]
pub mod tests {
    use super::*;

    pub fn settings(colors: usize) -> Settings {
        Settings {
            colors: (0..colors)
                .map(|id| ColorSettings { id: id as i8, ..ColorSettings::default() })
                .collect(),
            spacing: 4.0,
            pull: 2.0,
            angle: None,
            underlay: true,
            outline: true,
            lettering: 100,
            border: None,
            background: None,
        }
    }

    fn sew(labels: &[i8], width: usize, settings: &Settings) -> Vec<Block> {
        let zeros = vec![0; labels.len()];
        let picture = Picture {
            labels,
            stitch_types: &zeros,
            angles: &zeros,
            densities: &zeros,
            width,
            height: labels.len() / width,
        };
        digitize(picture, settings, None)
    }

    /// A 30 mm disc in color 0 with a 3 mm wide bar in color 1 across it.
    fn disc_with_bar() -> Vec<i8> {
        (0..200 * 200)
            .map(|i| {
                let (x, y) = (f64::from(i % 200) - 100.0, f64::from(i / 200) - 100.0);
                match () {
                    _ if y.abs() < 7.5 && x.abs() < 60.0 => 1,
                    _ if x.hypot(y) < 75.0 => 0,
                    _ => -1,
                }
            })
            .collect()
    }

    #[test]
    fn sews_one_block_per_color_without_long_stitches() {
        let blocks = sew(&disc_with_bar(), 200, &settings(2));
        assert_eq!(blocks.iter().map(|b| b.color).collect::<Vec<_>>(), [0, 1]);
        for block in &blocks {
            assert!(block.stitches[0].jump);
            for pair in block.stitches.windows(2).filter(|p| !p[1].jump) {
                let length =
                    f64::from(pair[1].x - pair[0].x).hypot(f64::from(pair[1].y - pair[0].y));
                assert!(length <= 80.0, "{length}");
            }
        }
    }

    #[test]
    fn lines_around_a_solid_spot_are_satin() {
        // a 12 mm spot with a cross of 1.6 mm lines through it, 60 mm long
        let labels: Vec<i8> = (0..320 * 320)
            .map(|i| {
                let (x, y) = (f64::from(i % 320) - 160.0, f64::from(i / 320) - 160.0);
                let on_line = x.abs().min(y.abs()) < 4.0 && x.abs().max(y.abs()) < 150.0;
                if on_line || x.hypot(y) < 20.0 {
                    0
                } else {
                    -1
                }
            })
            .collect();
        let blocks = sew(&labels, 320, &settings(1));
        // out on the line, satin goes from side to side
        let on_right_arm: Vec<&Stitch> =
            blocks[0].stitches.iter().filter(|s| (420..600).contains(&s.x)).collect();
        let sides = |s: &&&Stitch| (s.y - 320).abs() >= 5;
        assert!(on_right_arm.iter().filter(sides).count() * 2 > on_right_arm.len());
    }

    #[test]
    fn thin_lines_are_running_stitches_unless_satin_is_chosen() {
        let labels: Vec<i8> = (0..200 * 100)
            .map(|i| {
                if (49..52).contains(&(i / 200)) && (20..180).contains(&(i % 200)) {
                    0
                } else {
                    -1
                }
            })
            .collect();
        let mut settings = settings(1);
        let height = |settings: &Settings| {
            let blocks = sew(&labels, 200, settings);
            let ys = || blocks[0].stitches.iter().map(|s| s.y);
            ys().max().unwrap() - ys().min().unwrap()
        };
        assert!(height(&settings) <= 5);
        settings.colors[0].stitch = 2;
        assert!(height(&settings) >= 8);
    }

    #[test]
    fn heavier_lines_are_sewn_only_a_little_wider() {
        let sewn_width = |pixels: usize| {
            let labels: Vec<i8> = (0..200 * 100)
                .map(|i| {
                    let on_line = (40..40 + pixels).contains(&(i / 200));
                    i8::from(on_line && (20..180).contains(&(i % 200))) - 1
                })
                .collect();
            let blocks = sew(&labels, 200, &settings(1));
            let ys =
                || blocks[0].stitches.iter().filter(|s| (100..300).contains(&s.x)).map(|s| s.y);
            ys().max().unwrap() - ys().min().unwrap()
        };
        let widths: Vec<i32> = (3..=10).map(sewn_width).collect();
        // each step adds 0.2 mm to the drawing
        assert!(widths.windows(2).all(|w| (0..=5).contains(&(w[1] - w[0]))), "{widths:?}");
    }

    #[test]
    fn applique_stops_for_placing_and_trimming_fabric() {
        let mut settings = settings(2);
        settings.colors[0].stitch = 4;
        let blocks = sew(&disc_with_bar(), 200, &settings);
        assert_eq!(blocks.iter().map(|b| b.stage).collect::<Vec<_>>(), [1, 2, 3, 0]);
    }

    #[test]
    fn the_background_sews_after_the_fabric_lines_and_before_the_design() {
        let labels = disc_with_bar();
        let design: Vec<bool> = labels.iter().map(|&label| label >= 0).collect();
        let shape = border::Shape::Circle;
        let style = border::BorderStyle { shape, gap: 2.0, width: 4.0, corner_radius: 6.0 };
        let path = border::plan(&design, 200, &style).unwrap();
        let mut settings = settings(2);
        settings.border = Some(BorderJob { path, spacing: 4.0, fabric_lines: true });
        settings.background = Some(ColorSettings::default());
        let colors: Vec<u8> = sew(&labels, 200, &settings).iter().map(|b| b.color).collect();
        assert_eq!(colors, [102, 102, 103, 0, 1, 102]);
    }

    #[test]
    fn denser_settings_use_more_thread() {
        let count = |density| {
            let mut settings = settings(2);
            settings.colors[0].density = density;
            sew(&disc_with_bar(), 200, &settings)[0].stitches.len()
        };
        assert!(count(15) < count(20) && count(20) < count(30));
    }
}
