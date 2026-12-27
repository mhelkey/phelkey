//! Brother's thread list and color matching.

use serde::Serialize;

pub type Rgb = [u8; 3];

#[derive(Clone, Copy, Debug, Serialize)]
pub struct Thread {
    /// The number the machine knows this thread by.
    pub number: u8,
    pub rgb: Rgb,
    pub name: &'static str,
}

const fn thread(number: u8, r: u8, g: u8, b: u8, name: &'static str) -> Thread {
    Thread { number, rgb: [r, g, b], name }
}

/// In number order: `THREADS[0]` is thread 1.
pub const THREADS: [Thread; 63] = [
    thread(1, 14, 31, 124, "Prussian Blue"),
    thread(2, 10, 85, 163, "Blue"),
    thread(3, 0, 135, 119, "Teal Green"),
    thread(4, 75, 107, 175, "Cornflower Blue"),
    thread(5, 237, 23, 31, "Red"),
    thread(6, 209, 92, 0, "Reddish Brown"),
    thread(7, 145, 54, 151, "Magenta"),
    thread(8, 228, 154, 203, "Light Lilac"),
    thread(9, 145, 95, 172, "Lilac"),
    thread(10, 158, 214, 125, "Mint Green"),
    thread(11, 232, 169, 0, "Deep Gold"),
    thread(12, 254, 186, 53, "Orange"),
    thread(13, 255, 255, 0, "Yellow"),
    thread(14, 112, 188, 31, "Lime Green"),
    thread(15, 186, 152, 0, "Brass"),
    thread(16, 168, 168, 168, "Silver"),
    thread(17, 125, 111, 0, "Russet Brown"),
    thread(18, 255, 255, 179, "Cream Brown"),
    thread(19, 79, 85, 86, "Pewter"),
    thread(20, 0, 0, 0, "Black"),
    thread(21, 11, 61, 145, "Ultramarine"),
    thread(22, 119, 1, 118, "Royal Purple"),
    thread(23, 41, 49, 51, "Dark Gray"),
    thread(24, 42, 19, 1, "Dark Brown"),
    thread(25, 246, 74, 138, "Deep Rose"),
    thread(26, 178, 118, 36, "Light Brown"),
    thread(27, 252, 187, 197, "Salmon Pink"),
    thread(28, 254, 55, 15, "Vermilion"),
    thread(29, 240, 240, 240, "White"),
    thread(30, 106, 28, 138, "Violet"),
    thread(31, 168, 221, 196, "Seacrest"),
    thread(32, 37, 132, 187, "Sky Blue"),
    thread(33, 254, 179, 67, "Pumpkin"),
    thread(34, 255, 243, 107, "Cream Yellow"),
    thread(35, 208, 166, 96, "Khaki"),
    thread(36, 209, 84, 0, "Clay Brown"),
    thread(37, 102, 186, 73, "Leaf Green"),
    thread(38, 19, 74, 70, "Peacock Blue"),
    thread(39, 135, 135, 135, "Gray"),
    thread(40, 216, 204, 198, "Warm Gray"),
    thread(41, 67, 86, 7, "Dark Olive"),
    thread(42, 253, 217, 222, "Flesh Pink"),
    thread(43, 249, 147, 188, "Pink"),
    thread(44, 0, 56, 34, "Deep Green"),
    thread(45, 178, 175, 212, "Lavender"),
    thread(46, 104, 106, 176, "Wisteria Violet"),
    thread(47, 239, 227, 185, "Beige"),
    thread(48, 247, 56, 102, "Carmine"),
    thread(49, 181, 75, 100, "Amber Red"),
    thread(50, 19, 43, 26, "Olive Green"),
    thread(51, 199, 1, 86, "Dark Fuchsia"),
    thread(52, 254, 158, 50, "Tangerine"),
    thread(53, 168, 222, 235, "Light Blue"),
    thread(54, 0, 103, 62, "Emerald Green"),
    thread(55, 78, 41, 144, "Purple"),
    thread(56, 47, 126, 32, "Moss Green"),
    thread(57, 255, 204, 204, "Flesh Pink"),
    thread(58, 255, 217, 17, "Harvest Gold"),
    thread(59, 9, 91, 166, "Electric Blue"),
    thread(60, 240, 249, 112, "Lemon Yellow"),
    thread(61, 227, 243, 91, "Fresh Green"),
    thread(62, 255, 153, 0, "Orange"),
    thread(63, 255, 240, 141, "Cream Yellow"),
];

/// Look up a thread by number. Unknown numbers count as black.
pub fn by_number(number: u8) -> Thread {
    const BLACK: Thread = THREADS[19];
    THREADS.iter().copied().find(|t| t.number == number).unwrap_or(BLACK)
}

/// The thread that looks closest to a color, skipping numbers already in use.
pub fn nearest(rgb: Rgb, used: &[u8]) -> Option<Thread> {
    let target = perceptual(rgb.map(f64::from));
    THREADS.iter().copied().filter(|t| !used.contains(&t.number)).min_by(|a, b| {
        let gap = |t: &Thread| color_gap(target, perceptual(t.rgb.map(f64::from)));
        gap(a).total_cmp(&gap(b))
    })
}

/// OKLab: a color space where distance matches how different two colors look.
pub fn perceptual(rgb: [f64; 3]) -> [f64; 3] {
    let [r, g, b] = rgb.map(|channel| {
        let c = channel / 255.0;
        if c <= 0.04045 {
            c / 12.92
        } else {
            ((c + 0.055) / 1.055).powf(2.4)
        }
    });
    let l = (0.4122 * r + 0.5363 * g + 0.0515 * b).cbrt();
    let m = (0.2119 * r + 0.6807 * g + 0.1074 * b).cbrt();
    let s = (0.0883 * r + 0.2817 * g + 0.63 * b).cbrt();
    [
        0.2105 * l + 0.7936 * m - 0.0041 * s,
        1.978 * l - 2.4286 * m + 0.4506 * s,
        0.0259 * l + 0.7828 * m - 0.8087 * s,
    ]
}

/// Squared distance between two perceptual colors.
pub fn color_gap(a: [f64; 3], b: [f64; 3]) -> f64 {
    (0..3).map(|i| (a[i] - b[i]).powi(2)).sum()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn exact_colors_match_themselves() {
        assert_eq!(nearest([237, 23, 31], &[]).unwrap().name, "Red");
        assert_ne!(nearest([237, 23, 31], &[5]).unwrap().number, 5);
    }
}
