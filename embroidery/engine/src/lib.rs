//! The stitch engine behind the embroidery page.
//!
//! ```text
//! picture --quantize--> flat colors --digitize--> blocks of stitches --pes--> file
//! ```
//!
//! * `quantize` reduces a picture to thread colors.
//! * `digitize` sews each color, choosing `satin` for strokes and `fill` for areas.
//! * `border` adds a patch edge, `background` finds what to fill behind the design, and `hoops` splits designs too big for one hoop.
//! * `raster`, `skeleton`, `travel`, `geometry` and `needle` are the tools they share.
//!
//! This file is the only one that knows about JavaScript.

pub mod background;
pub mod border;
pub mod digitize;
pub mod fill;
pub mod geometry;
pub mod hoops;
pub mod needle;
pub mod pes;
pub mod quantize;
pub mod raster;
pub mod satin;
pub mod skeleton;
pub mod threads;
pub mod travel;

use serde::{de::DeserializeOwned, Serialize};
use wasm_bindgen::prelude::*;

fn to_js(value: &impl Serialize) -> Result<JsValue, JsError> {
    Ok(serde_wasm_bindgen::to_value(value)?)
}

fn from_js<T: DeserializeOwned>(value: JsValue) -> Result<T, JsError> {
    Ok(serde_wasm_bindgen::from_value(value)?)
}

/// Every thread, in number order.
#[wasm_bindgen(js_name = threadList)]
pub fn thread_list() -> Result<JsValue, JsError> {
    to_js(&threads::THREADS.as_slice())
}

/// The thread closest to a color, skipping the numbers in `used`.
#[wasm_bindgen(js_name = nearestThread)]
pub fn nearest_thread(r: u8, g: u8, b: u8, used: &[u8]) -> Result<JsValue, JsError> {
    to_js(&threads::nearest([r, g, b], used))
}

/// A picture reduced to flat colors.
#[wasm_bindgen]
pub struct Quantized(quantize::FlatPicture);

#[wasm_bindgen]
impl Quantized {
    #[wasm_bindgen(getter)]
    pub fn labels(&self) -> Vec<i8> {
        self.0.labels.clone()
    }

    #[wasm_bindgen(getter)]
    pub fn colors(&self) -> Result<JsValue, JsError> {
        to_js(&self.0.colors)
    }
}

/// `color_count` 0 picks the number of colors automatically.
#[wasm_bindgen(js_name = quantize)]
pub fn quantize_picture(
    rgba: &[u8],
    width: usize,
    height: usize,
    color_count: usize,
    remove_background: bool,
) -> Quantized {
    let count = (color_count > 0).then_some(color_count);
    Quantized(quantize::quantize(rgba, width, height, count, remove_background))
}

/// Plan a patch border around the pixels marked with 1.
#[wasm_bindgen(js_name = planBorder)]
pub fn plan_border(design: &[u8], width: usize, style: JsValue) -> Result<JsValue, JsError> {
    let marked: Vec<bool> = design.iter().map(|&d| d != 0).collect();
    to_js(&border::plan(&marked, width, &from_js(style)?))
}

/// Turn a flat picture into stitches, for one hoop or several.
#[wasm_bindgen(js_name = digitize)]
#[allow(clippy::too_many_arguments)]
pub fn digitize_picture(
    labels: &[i8],
    stitch_types: &[u8],
    angles: &[u8],
    densities: &[u8],
    width: usize,
    columns: usize,
    rows: usize,
    settings: JsValue,
) -> Result<JsValue, JsError> {
    let settings: digitize::Settings = from_js(settings)?;
    let height = labels.len() / width;
    let picture = digitize::Picture { labels, stitch_types, angles, densities, width, height };
    let design = if columns * rows > 1 {
        hoops::digitize_hoops(picture, &settings, columns, rows)
    } else {
        let blocks = digitize::digitize(picture, &settings, None);
        hoops::HoopedDesign { blocks, cuts: Vec::new(), covered_crosses: 0 }
    };
    to_js(&design)
}

/// `threads` holds one thread number per block.
#[wasm_bindgen(js_name = writePes)]
pub fn write_pes(blocks: JsValue, threads: &[u8], name: &str) -> Result<Vec<u8>, JsError> {
    let blocks: Vec<digitize::Block> = from_js(blocks)?;
    Ok(pes::write(&blocks, threads, name))
}

#[wasm_bindgen(js_name = readPes)]
pub fn read_pes(bytes: &[u8]) -> Result<JsValue, JsError> {
    let file = pes::read(bytes).ok_or_else(|| JsError::new("Not a PES file"))?;
    to_js(&file)
}
