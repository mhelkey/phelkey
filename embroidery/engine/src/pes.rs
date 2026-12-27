//! Reads and writes PES files for Brother machines.
//!
//! A PES file wraps a PEC section, which is the part the machine sews from.
//! We write the simplest wrapper, version 1.

use serde::Serialize;

use crate::digitize::Block;
use crate::needle::Stitch;
use crate::threads::{by_number, Thread};

const THREAD_CHANGE: [u8; 2] = [0xfe, 0xb0];
const END: u8 = 0xff;
const JUMP: i32 = 0x10;
const TRIM: i32 = 0x20;

const ICON_WIDTH: usize = 48;
const ICON_HEIGHT: usize = 38;
/// From the start of the PEC section to the first stitch.
const PEC_HEADER: usize = 512 + 16;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
pub struct Bounds {
    pub left: i32,
    pub top: i32,
    pub right: i32,
    pub bottom: i32,
}

/// The area covered by some blocks. `None` if there are no stitches.
pub fn bounds(blocks: &[Block]) -> Option<Bounds> {
    let stitches = || blocks.iter().flat_map(|b| &b.stitches);
    Some(Bounds {
        left: stitches().map(|s| s.x).min()?,
        top: stitches().map(|s| s.y).min()?,
        right: stitches().map(|s| s.x).max()?,
        bottom: stitches().map(|s| s.y).max()?,
    })
}

#[derive(Default)]
struct Writer {
    bytes: Vec<u8>,
}

impl Writer {
    fn put(&mut self, bytes: &[u8]) {
        self.bytes.extend_from_slice(bytes);
    }

    fn u16(&mut self, value: i32) {
        self.put(&(value as u16).to_le_bytes());
    }

    /// One coordinate as 12 bits plus a flag.
    fn long_move(&mut self, distance: i32, flag: i32) {
        let value = (distance & 0xfff) | 0x8000 | flag << 8;
        self.put(&(value as u16).to_be_bytes());
    }

    fn stitch(&mut self, dx: i32, dy: i32) {
        let is_short = |d: i32| (-63..63).contains(&d);
        if is_short(dx) && is_short(dy) {
            self.put(&[(dx & 127) as u8, (dy & 127) as u8]);
        } else {
            self.long_move(dx, 0);
            self.long_move(dy, 0);
        }
    }
}

/// `threads` holds one thread number per block.
pub fn write(blocks: &[Block], threads: &[u8], name: &str) -> Vec<u8> {
    let Some(area) = bounds(blocks) else { return Vec::new() };
    let (width, height) = (area.right - area.left, area.bottom - area.top);
    // halves round up, to match how the machine centers a design
    let center = (area.left + (width + 1) / 2, area.top + (height + 1) / 2);
    let mut out = Writer::default();

    out.put(b"#PES0001");
    out.put(&[22, 0, 0, 0]); // where the PEC section starts
    let needs_large_hoop = width > 1000 || height > 1000;
    out.u16(i32::from(needs_large_hoop));
    out.put(&[0; 8]);

    let label: String = name.chars().filter(char::is_ascii_alphanumeric).take(8).collect();
    let label = if label.is_empty() { "design" } else { &label };
    out.put(format!("LA:{label:<16}\r").as_bytes());
    out.put(&[b' '; 12]);
    out.put(&[0xff, 0, (ICON_WIDTH / 8) as u8, ICON_HEIGHT as u8]);
    out.put(&[32, 32, 32, 32, 100, 32, 0, 32, 0, 32, 32, 32]);
    out.put(&[(blocks.len() - 1) as u8]);
    out.put(threads);
    out.put(&vec![b' '; 463 - blocks.len()]);

    let stitches_at = out.bytes.len();
    out.put(&[0, 0, 0, 0, 0, 0x31, 0xff, 0xf0]); // bytes 2 to 4: length, filled in below
    out.u16(width);
    out.u16(height);
    out.u16(0x1e0);
    out.u16(0x1b0);
    out.long_move(center.0 - area.left, JUMP);
    out.long_move(center.1 - area.top, JUMP);

    let (mut x, mut y) = center;
    let mut is_first_stitch = true;
    for (i, block) in blocks.iter().enumerate() {
        if i > 0 {
            out.put(&THREAD_CHANGE);
            out.put(&[if i % 2 == 1 { 2 } else { 1 }]);
        }
        for stitch in &block.stitches {
            let (dx, dy) = (stitch.x - x, stitch.y - y);
            (x, y) = (stitch.x, stitch.y);
            if stitch.jump {
                let flag = if is_first_stitch { JUMP } else { TRIM };
                out.long_move(dx, flag);
                out.long_move(dy, flag);
                out.put(&[0, 0]);
            } else {
                out.stitch(dx, dy);
            }
            is_first_stitch = false;
        }
    }
    out.put(&[END]);
    let length = (out.bytes.len() - stitches_at) as u32;
    out.bytes[stitches_at + 2..stitches_at + 5].copy_from_slice(&length.to_le_bytes()[..3]);

    // pictures for the machine's screen: the whole design, then each color
    out.put(&icon(blocks, area));
    for block in blocks {
        out.put(&icon(std::slice::from_ref(block), area));
    }
    out.bytes
}

/// A small black and white picture of some blocks inside a frame.
fn icon(blocks: &[Block], area: Bounds) -> [u8; ICON_WIDTH / 8 * ICON_HEIGHT] {
    let mut bits = [0; ICON_WIDTH / 8 * ICON_HEIGHT];
    let mut set = |x: usize, y: usize| bits[y * ICON_WIDTH / 8 + x / 8] |= 1 << (x % 8);

    let (right, bottom) = (ICON_WIDTH - 1, ICON_HEIGHT - 1);
    for x in 4..44 {
        set(x, 1);
        set(x, bottom - 1);
    }
    for y in 5..33 {
        set(1, y);
        set(right - 1, y);
    }
    for (x, y) in [(3, 2), (2, 3)] {
        for (x, y) in [(x, y), (right - x, y), (x, bottom - y), (right - x, bottom - y)] {
            set(x, y);
        }
    }
    for (x, y) in [(1, 4), (right - 1, 4), (1, 33), (right - 1, 33)] {
        set(x, y);
    }

    let width = f64::from((area.right - area.left).max(1));
    let height = f64::from((area.bottom - area.top).max(1));
    let scale = (40.0 / width).min(30.0 / height);
    let center_x = f64::from(area.left) + (width / 2.0).round();
    let center_y = f64::from(area.top) + (height / 2.0).round();
    for block in blocks {
        let mut previous: Option<(f64, f64)> = None;
        for stitch in &block.stitches {
            let x = 24.0 + (f64::from(stitch.x) - center_x) * scale;
            let y = 19.0 + (f64::from(stitch.y) - center_y) * scale;
            if let Some((from_x, from_y)) = previous.filter(|_| !stitch.jump) {
                let steps = (x - from_x).hypot(y - from_y).ceil() as i32 + 1;
                for i in 0..=steps {
                    let t = f64::from(i) / f64::from(steps);
                    let (x, y) = (from_x + (x - from_x) * t, from_y + (y - from_y) * t);
                    set((x + 0.5) as usize, (y + 0.5) as usize);
                }
            }
            previous = Some((x, y));
        }
    }
    bits
}

#[derive(Debug, Serialize)]
pub struct PesFile {
    pub blocks: Vec<Block>,
    /// One thread per block.
    pub threads: Vec<Thread>,
}

/// Read any PES or PEC file. `None` if it isn't one or it is cut short.
pub fn read(bytes: &[u8]) -> Option<PesFile> {
    let pec = match bytes.get(..4)? {
        b"#PES" => u32::from_le_bytes(bytes.get(8..12)?.try_into().ok()?) as usize,
        b"#PEC" => 8,
        _ => return None,
    };
    if bytes.get(pec..pec + 3)? != b"LA:" {
        return None;
    }
    let count = usize::from(bytes.get(pec + 48)?.wrapping_add(1));
    let threads = bytes.get(pec + 49..pec + 49 + count)?;

    let mut reader = Reader { bytes, at: pec + PEC_HEADER };
    let mut blocks = vec![Block::default()];
    let (mut x, mut y) = (0, 0);
    let mut is_moving = true;
    while let Some(&next) = bytes.get(reader.at).filter(|&&b| b != END) {
        if next == THREAD_CHANGE[0] && bytes.get(reader.at + 1) == Some(&THREAD_CHANGE[1]) {
            reader.at += 3;
            blocks.push(Block { color: blocks.len() as u8, ..Block::default() });
            is_moving = true;
            continue;
        }
        let ((dx, x_flag), (dy, y_flag)) = (reader.coordinate()?, reader.coordinate()?);
        let from = (x, y);
        x += dx;
        y += dy;
        if x_flag || y_flag {
            is_moving = true;
            continue;
        }
        let stitches = &mut blocks.last_mut()?.stitches;
        if is_moving {
            stitches.push(Stitch { x: from.0, y: from.1, jump: true });
        }
        if dx != 0 || dy != 0 || !is_moving {
            stitches.push(Stitch { x, y, jump: false });
        }
        is_moving = false;
    }
    let threads = (0..blocks.len()).map(|i| by_number(threads.get(i).copied().unwrap_or(20)));
    Some(PesFile { threads: threads.collect(), blocks })
}

struct Reader<'a> {
    bytes: &'a [u8],
    at: usize,
}

impl Reader<'_> {
    fn byte(&mut self) -> Option<i32> {
        let byte = *self.bytes.get(self.at)?;
        self.at += 1;
        Some(i32::from(byte))
    }

    /// A distance, and whether it is a jump or trim.
    fn coordinate(&mut self) -> Option<(i32, bool)> {
        let first = self.byte()?;
        if first & 0x80 == 0 {
            return Some((if first & 0x40 != 0 { first - 0x80 } else { first }, false));
        }
        let value = (first & 0x0f) << 8 | self.byte()?;
        let distance = if value & 0x800 != 0 { value - 0x1000 } else { value };
        Some((distance, first & 0x30 != 0))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn stitch(x: i32, y: i32, jump: bool) -> Stitch {
        Stitch { x, y, jump }
    }

    #[test]
    fn what_we_write_reads_back_the_same() {
        let blocks = [
            vec![stitch(0, 0, true), stitch(30, 0, false), stitch(30, 700, false)],
            vec![
                stitch(500, 100, true),
                stitch(480, 90, false),
                stitch(200, 300, true),
                stitch(210, 300, false),
            ],
        ]
        .map(|stitches| Block { stitches, ..Block::default() });
        let file = read(&write(&blocks, &[5, 20], "Test")).unwrap();
        let names: Vec<&str> = file.threads.iter().map(|t| t.name).collect();
        assert_eq!(names, ["Red", "Black"]);
        for (before, after) in blocks.iter().zip(&file.blocks) {
            assert_eq!(before.stitches, after.stitches);
        }
    }

    #[test]
    fn rejects_other_files() {
        assert!(read(b"not embroidery").is_none());
        assert!(read(b"#PES0001").is_none());
    }
}
