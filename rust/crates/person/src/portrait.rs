//! Procedural portraits: a bust drawn from the portrait seed of a person.
//! No external images are used; the same seed always yields the same pixels.

use kod_core::DetRng;

/// Largest accepted edge length in pixels.
pub const MAX_PORTRAIT_EDGE: u32 = 512;

const SKIN: [[u8; 3]; 6] = [
    [241, 205, 176],
    [224, 180, 140],
    [198, 145, 105],
    [160, 110, 75],
    [118, 78, 52],
    [86, 58, 40],
];
const HAIR: [[u8; 3]; 7] = [
    [30, 24, 20],
    [70, 48, 30],
    [120, 84, 50],
    [178, 140, 88],
    [150, 150, 150],
    [220, 220, 215],
    [110, 40, 25],
];
const COAT: [[u8; 3]; 6] = [
    [34, 36, 44],
    [52, 44, 38],
    [28, 46, 64],
    [60, 30, 34],
    [40, 52, 40],
    [70, 70, 74],
];
const BACKDROP: [[u8; 3]; 4] = [[58, 52, 44], [44, 50, 58], [64, 58, 50], [50, 46, 52]];

/// Appearance derived from a portrait seed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Appearance {
    /// Skin tone index.
    pub skin: u8,
    /// Hair colour index.
    pub hair: u8,
    /// Hair style: 0 bald, 1 short, 2 parted, 3 long.
    pub style: u8,
    /// Coat colour index.
    pub coat: u8,
    /// Backdrop index.
    pub backdrop: u8,
    /// Glasses.
    pub glasses: bool,
    /// Beard.
    pub beard: bool,
    /// Moustache.
    pub moustache: bool,
}

impl Appearance {
    /// Appearance of a seed.
    pub fn of(seed: u32) -> Self {
        let mut r = DetRng::from_seed(u64::from(seed) ^ 0x5EED_0FFA_CE00);
        Self {
            skin: r.below(SKIN.len() as u64) as u8,
            hair: r.below(HAIR.len() as u64) as u8,
            style: r.below(4) as u8,
            coat: r.below(COAT.len() as u64) as u8,
            backdrop: r.below(BACKDROP.len() as u64) as u8,
            glasses: r.below(3) == 0,
            beard: r.below(4) == 0,
            moustache: r.below(3) == 0,
        }
    }
}

fn in_ellipse(u: f32, v: f32, cx: f32, cy: f32, rx: f32, ry: f32) -> bool {
    let (dx, dy) = ((u - cx) / rx, (v - cy) / ry);
    dx * dx + dy * dy <= 1.0
}

fn ring(u: f32, v: f32, cx: f32, cy: f32, r: f32, w: f32) -> bool {
    let d = ((u - cx) * (u - cx) + (v - cy) * (v - cy)).sqrt();
    (d - r).abs() <= w
}

fn shade(c: [u8; 3], f: f32) -> [u8; 3] {
    c.map(|x| (f32::from(x) * f).clamp(0.0, 255.0) as u8)
}

/// Colour of one point of the portrait (u, v in 0..1, v downwards).
fn pixel(a: &Appearance, u: f32, v: f32) -> [u8; 3] {
    let skin = SKIN[a.skin as usize];
    let hair = HAIR[a.hair as usize];
    let coat = COAT[a.coat as usize];
    let dark = [20, 18, 16];
    // Head and face details.
    let head = in_ellipse(u, v, 0.5, 0.42, 0.19, 0.25);
    if head {
        let eye_l = in_ellipse(u, v, 0.43, 0.41, 0.022, 0.016);
        let eye_r = in_ellipse(u, v, 0.57, 0.41, 0.022, 0.016);
        if eye_l || eye_r {
            return dark;
        }
        if a.glasses
            && (ring(u, v, 0.43, 0.41, 0.05, 0.007)
                || ring(u, v, 0.57, 0.41, 0.05, 0.007)
                || ((0.475..0.525).contains(&u) && (v - 0.41).abs() < 0.006))
        {
            return [40, 36, 30];
        }
        if (a.beard && v > 0.5 && !in_ellipse(u, v, 0.5, 0.56, 0.06, 0.025))
            || (a.moustache && (v - 0.525).abs() < 0.014 && (u - 0.5).abs() < 0.07)
        {
            return shade(hair, 0.9);
        }
        if (v - 0.56).abs() < 0.006 && (u - 0.5).abs() < 0.045 {
            return shade(skin, 0.6);
        }
        let hair_top = match a.style {
            0 => false,
            1 => v < 0.27,
            2 => v < 0.26 + if u < 0.44 { 0.03 } else { 0.0 },
            _ => v < 0.29 || (u - 0.5).abs() > 0.16 && v < 0.5,
        };
        if hair_top {
            return hair;
        }
        // Light from the left.
        return shade(skin, 1.05 - (u - 0.4).abs() * 0.5);
    }
    if a.style == 3 && in_ellipse(u, v, 0.5, 0.45, 0.23, 0.3) && v < 0.62 {
        return shade(hair, 0.85);
    }
    if a.style != 0 && in_ellipse(u, v, 0.5, 0.3, 0.2, 0.12) && v < 0.32 {
        return hair;
    }
    // Neck, collar, coat.
    if (u - 0.5).abs() < 0.08 && (0.6..0.8).contains(&v) {
        return shade(skin, 0.85);
    }
    if in_ellipse(u, v, 0.5, 1.08, 0.46, 0.36) {
        if v > 0.74 && (u - 0.5).abs() < (v - 0.72) * 0.55 {
            // Shirt and tie.
            return if (u - 0.5).abs() < 0.018 {
                shade(coat, 0.6)
            } else {
                [228, 224, 214]
            };
        }
        return shade(coat, 1.1 - (u - 0.3).abs() * 0.4);
    }
    shade(BACKDROP[a.backdrop as usize], 1.15 - v * 0.45)
}

/// RGBA pixels (row-major, top row first) of the portrait for `seed`.
/// `None` when an edge is 0 or larger than [`MAX_PORTRAIT_EDGE`].
pub fn render_portrait(seed: u32, width: u32, height: u32) -> Option<Vec<u8>> {
    if width == 0 || height == 0 || width > MAX_PORTRAIT_EDGE || height > MAX_PORTRAIT_EDGE {
        return None;
    }
    let a = Appearance::of(seed);
    let mut out = Vec::with_capacity((width * height * 4) as usize);
    for y in 0..height {
        for x in 0..width {
            let u = (x as f32 + 0.5) / width as f32;
            let v = (y as f32 + 0.5) / height as f32;
            let [r, g, b] = pixel(&a, u, v);
            out.extend_from_slice(&[r, g, b, 255]);
        }
    }
    Some(out)
}
