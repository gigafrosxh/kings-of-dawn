//! Symbol model: layers, shields, licences, and their reduction to primitives.
//!
//! Coordinates are per mille (0..=1000) of the symbol's width (x) and height
//! (y). Every layer reduces to [`Primitive`]s (polygons and ellipses); the
//! raster preview, the SVG export and the SVG import all work on these
//! primitives, which is why export and preview agree.

use kod_core::{Decode, DecodeError, Decoder, Encode, Encoder};

/// Colour 0xRRGGBB.
pub type Rgb = u32;
/// Point in per mille of width and height.
pub type Point = (u16, u16);

/// Maximum layers per symbol.
pub const MAX_LAYERS: usize = 64;
/// Maximum points per polygon.
pub const MAX_POINTS: usize = 256;

/// One editable layer.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum VectorLayer {
    /// Whole field.
    Field(Rgb),
    /// Equal stripes, horizontal (`true`) or vertical.
    Stripes {
        /// Orientation.
        horizontal: bool,
        /// Colours from top/left.
        colors: Vec<Rgb>,
    },
    /// Cross with arm width (‰ of height) and vertical arm centre x (‰ of width; 500 = centred, ~360 = Nordic).
    Cross {
        /// Colour.
        color: Rgb,
        /// Arm width.
        width: u16,
        /// Centre of the vertical arm.
        center_x: u16,
    },
    /// Diagonal cross with arm width (‰ of height).
    Saltire {
        /// Colour.
        color: Rgb,
        /// Arm width.
        width: u16,
    },
    /// Circle at centre with radius in ‰ of height.
    Circle {
        /// Centre.
        center: Point,
        /// Radius.
        radius: u16,
        /// Colour.
        color: Rgb,
    },
    /// Five-pointed star, outer radius in ‰ of height.
    Star {
        /// Centre.
        center: Point,
        /// Outer radius.
        radius: u16,
        /// Colour.
        color: Rgb,
    },
    /// Free polygon (also the result of importing paths).
    Polygon {
        /// Vertices.
        points: Vec<Point>,
        /// Colour.
        color: Rgb,
    },
}

/// Shield outline of a coat of arms.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ShieldShape {
    /// Heater shield (pointed bottom).
    Heater = 0,
    /// French shield (rounded bottom with point).
    French = 1,
    /// Swiss shield (rectangular, rounded bottom).
    Swiss = 2,
    /// Round shield.
    Round = 3,
    /// Lozenge.
    Lozenge = 4,
}

impl ShieldShape {
    /// From stable tag.
    pub fn from_tag(tag: u8) -> Option<Self> {
        [
            Self::Heater,
            Self::French,
            Self::Swiss,
            Self::Round,
            Self::Lozenge,
        ]
        .get(tag as usize)
        .copied()
    }
}

/// Licence of user-supplied media.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct MediaLicense {
    /// Where it came from (URL or "eigene Arbeit").
    pub source: String,
    /// Author.
    pub author: String,
    /// SPDX-like licence id, e.g. "CC-BY-4.0", "CC0-1.0", "own-work".
    pub license: String,
}

impl MediaLicense {
    /// Licences accepted for media shipped or shared with a save.
    pub const ACCEPTED: [&'static str; 6] = [
        "own-work",
        "CC0-1.0",
        "PDDL-1.0",
        "Public-Domain",
        "CC-BY-4.0",
        "CC-BY-SA-4.0",
    ];

    /// True when all fields are set and the licence is accepted.
    pub fn is_valid(&self) -> bool {
        !self.source.trim().is_empty()
            && !self.author.trim().is_empty()
            && Self::ACCEPTED.contains(&self.license.as_str())
    }
}

/// A flag (no shield) or coat of arms (with shield).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SymbolAsset {
    /// Aspect ratio width : height (e.g. 3:2); shields use 5:6.
    pub aspect: (u8, u8),
    /// Layers bottom to top.
    pub layers: Vec<VectorLayer>,
    /// Shield outline clipping all layers (coat of arms).
    pub shield: Option<ShieldShape>,
    /// Licence when imported from outside; `None` for symbols built in the editor.
    pub license: Option<MediaLicense>,
}

/// Anthem as own audio file with licence.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AnthemMedia {
    /// Title.
    pub title: String,
    /// File name inside the save's media folder (no path separators).
    pub file: String,
    /// Licence.
    pub license: MediaLicense,
}

/// Geometric primitive (per mille space).
#[derive(Debug, Clone, PartialEq)]
pub enum Primitive {
    /// Filled polygon, even-odd rule.
    Polygon(Vec<(f64, f64)>, Rgb),
    /// Filled ellipse: centre, radii in ‰ of width and height.
    Ellipse((f64, f64), (f64, f64), Rgb),
}

// Unit five-pointed star (outer radius 1, inner 0.382), top point first, y down.
const STAR: [(f64, f64); 10] = [
    (0.0, -1.0),
    (0.224_514, -0.309_017),
    (0.951_057, -0.309_017),
    (0.363_271, 0.118_034),
    (0.587_785, 0.809_017),
    (0.0, 0.381_966),
    (-0.587_785, 0.809_017),
    (-0.363_271, 0.118_034),
    (-0.951_057, -0.309_017),
    (-0.224_514, -0.309_017),
];

impl SymbolAsset {
    /// A plain flag 3:2 with one field.
    pub fn flag(color: Rgb) -> Self {
        Self {
            aspect: (3, 2),
            layers: vec![VectorLayer::Field(color)],
            shield: None,
            license: None,
        }
    }

    /// A coat of arms 5:6 with one tincture.
    pub fn arms(shape: ShieldShape, tincture: Rgb) -> Self {
        Self {
            aspect: (5, 6),
            layers: vec![VectorLayer::Field(tincture)],
            shield: Some(shape),
            license: None,
        }
    }

    /// Reduces all layers to primitives (bottom to top).
    pub fn primitives(&self) -> Vec<Primitive> {
        let (aw, ah) = (
            f64::from(self.aspect.0.max(1)),
            f64::from(self.aspect.1.max(1)),
        );
        let rect = |x0: f64, y0: f64, x1: f64, y1: f64, c: Rgb| {
            Primitive::Polygon(vec![(x0, y0), (x1, y0), (x1, y1), (x0, y1)], c)
        };
        let mut out = Vec::new();
        for layer in &self.layers {
            match layer {
                VectorLayer::Field(c) => out.push(rect(0.0, 0.0, 1000.0, 1000.0, *c)),
                VectorLayer::Stripes { horizontal, colors } => {
                    let n = colors.len().max(1) as f64;
                    for (i, c) in colors.iter().enumerate() {
                        let (a, b) = (1000.0 * i as f64 / n, 1000.0 * (i + 1) as f64 / n);
                        out.push(if *horizontal {
                            rect(0.0, a, 1000.0, b, *c)
                        } else {
                            rect(a, 0.0, b, 1000.0, *c)
                        });
                    }
                }
                VectorLayer::Cross {
                    color,
                    width,
                    center_x,
                } => {
                    let half_h = f64::from(*width) / 2.0;
                    let half_w = half_h * ah / aw; // same visual width on both arms
                    let cx = f64::from(*center_x);
                    out.push(rect(cx - half_w, 0.0, cx + half_w, 1000.0, *color));
                    out.push(rect(0.0, 500.0 - half_h, 1000.0, 500.0 + half_h, *color));
                }
                VectorLayer::Saltire { color, width } => {
                    let d = f64::from(*width) / 2.0;
                    out.push(Primitive::Polygon(
                        vec![
                            (0.0, 0.0),
                            (d, 0.0),
                            (1000.0, 1000.0 - d),
                            (1000.0, 1000.0),
                            (1000.0 - d, 1000.0),
                            (0.0, d),
                        ],
                        *color,
                    ));
                    out.push(Primitive::Polygon(
                        vec![
                            (1000.0, 0.0),
                            (1000.0, d),
                            (d, 1000.0),
                            (0.0, 1000.0),
                            (0.0, 1000.0 - d),
                            (1000.0 - d, 0.0),
                        ],
                        *color,
                    ));
                }
                VectorLayer::Circle {
                    center,
                    radius,
                    color,
                } => {
                    let r = f64::from(*radius);
                    out.push(Primitive::Ellipse(
                        (f64::from(center.0), f64::from(center.1)),
                        (r * ah / aw, r),
                        *color,
                    ));
                }
                VectorLayer::Star {
                    center,
                    radius,
                    color,
                } => {
                    let r = f64::from(*radius);
                    let (cx, cy) = (f64::from(center.0), f64::from(center.1));
                    out.push(Primitive::Polygon(
                        STAR.iter()
                            .map(|(x, y)| (cx + x * r * ah / aw, cy + y * r))
                            .collect(),
                        *color,
                    ));
                }
                VectorLayer::Polygon { points, color } => {
                    out.push(Primitive::Polygon(
                        points
                            .iter()
                            .map(|&(x, y)| (f64::from(x), f64::from(y)))
                            .collect(),
                        *color,
                    ));
                }
            }
        }
        out
    }

    /// Validation shared by commands and import.
    pub fn validate(&self) -> Result<(), String> {
        if self.aspect.0 == 0
            || self.aspect.1 == 0
            || self.aspect.0 > 4 * self.aspect.1
            || self.aspect.1 > 4 * self.aspect.0
        {
            return Err("aspect ratio must be between 1:4 and 4:1".into());
        }
        if self.layers.is_empty() || self.layers.len() > MAX_LAYERS {
            return Err(format!("1..={MAX_LAYERS} layers"));
        }
        let ok_point = |p: &Point| p.0 <= 1000 && p.1 <= 1000;
        for l in &self.layers {
            let color_ok = |c: &Rgb| *c <= 0xFF_FFFF;
            let valid = match l {
                VectorLayer::Field(c) => color_ok(c),
                VectorLayer::Stripes { colors, .. } => {
                    (1..=16).contains(&colors.len()) && colors.iter().all(color_ok)
                }
                VectorLayer::Cross {
                    color,
                    width,
                    center_x,
                } => color_ok(color) && (1..=500).contains(width) && *center_x <= 1000,
                VectorLayer::Saltire { color, width } => {
                    color_ok(color) && (1..=500).contains(width)
                }
                VectorLayer::Circle {
                    center,
                    radius,
                    color,
                }
                | VectorLayer::Star {
                    center,
                    radius,
                    color,
                } => color_ok(color) && ok_point(center) && (1..=1000).contains(radius),
                VectorLayer::Polygon { points, color } => {
                    color_ok(color)
                        && (3..=MAX_POINTS).contains(&points.len())
                        && points.iter().all(ok_point)
                }
            };
            if !valid {
                return Err(format!("invalid layer {l:?}"));
            }
        }
        if let Some(lic) = &self.license
            && !lic.is_valid()
        {
            return Err("imported symbols need source, author and an accepted licence".into());
        }
        Ok(())
    }
}

// --- canonical encoding --------------------------------------------------------------

impl Encode for VectorLayer {
    fn encode(&self, enc: &mut Encoder) {
        match self {
            Self::Field(c) => {
                enc.put(&0u8);
                enc.put(c);
            }
            Self::Stripes { horizontal, colors } => {
                enc.put(&1u8);
                enc.put(horizontal);
                enc.put(colors);
            }
            Self::Cross {
                color,
                width,
                center_x,
            } => {
                enc.put(&2u8);
                enc.put(color);
                enc.put(width);
                enc.put(center_x);
            }
            Self::Saltire { color, width } => {
                enc.put(&3u8);
                enc.put(color);
                enc.put(width);
            }
            Self::Circle {
                center,
                radius,
                color,
            } => {
                enc.put(&4u8);
                enc.put(center);
                enc.put(radius);
                enc.put(color);
            }
            Self::Star {
                center,
                radius,
                color,
            } => {
                enc.put(&5u8);
                enc.put(center);
                enc.put(radius);
                enc.put(color);
            }
            Self::Polygon { points, color } => {
                enc.put(&6u8);
                enc.put(points);
                enc.put(color);
            }
        }
    }
}

impl Decode for VectorLayer {
    fn decode(dec: &mut Decoder<'_>) -> Result<Self, DecodeError> {
        let tag: u8 = dec.get()?;
        Ok(match tag {
            0 => Self::Field(dec.get()?),
            1 => Self::Stripes {
                horizontal: dec.get()?,
                colors: dec.get()?,
            },
            2 => Self::Cross {
                color: dec.get()?,
                width: dec.get()?,
                center_x: dec.get()?,
            },
            3 => Self::Saltire {
                color: dec.get()?,
                width: dec.get()?,
            },
            4 => Self::Circle {
                center: dec.get()?,
                radius: dec.get()?,
                color: dec.get()?,
            },
            5 => Self::Star {
                center: dec.get()?,
                radius: dec.get()?,
                color: dec.get()?,
            },
            6 => Self::Polygon {
                points: dec.get()?,
                color: dec.get()?,
            },
            _ => {
                return Err(DecodeError::InvalidTag {
                    ty: "VectorLayer",
                    tag: u32::from(tag),
                });
            }
        })
    }
}

impl Encode for ShieldShape {
    fn encode(&self, enc: &mut Encoder) {
        enc.put(&(*self as u8));
    }
}
impl Decode for ShieldShape {
    fn decode(dec: &mut Decoder<'_>) -> Result<Self, DecodeError> {
        let tag: u8 = dec.get()?;
        Self::from_tag(tag).ok_or(DecodeError::InvalidTag {
            ty: "ShieldShape",
            tag: u32::from(tag),
        })
    }
}

impl Encode for MediaLicense {
    fn encode(&self, enc: &mut Encoder) {
        enc.put(&self.source);
        enc.put(&self.author);
        enc.put(&self.license);
    }
}
impl Decode for MediaLicense {
    fn decode(dec: &mut Decoder<'_>) -> Result<Self, DecodeError> {
        Ok(Self {
            source: dec.get()?,
            author: dec.get()?,
            license: dec.get()?,
        })
    }
}

impl Encode for SymbolAsset {
    fn encode(&self, enc: &mut Encoder) {
        enc.put(&self.aspect);
        enc.put(&self.layers);
        enc.put(&self.shield);
        enc.put(&self.license);
    }
}
impl Decode for SymbolAsset {
    fn decode(dec: &mut Decoder<'_>) -> Result<Self, DecodeError> {
        Ok(Self {
            aspect: dec.get()?,
            layers: dec.get()?,
            shield: dec.get()?,
            license: dec.get()?,
        })
    }
}

impl Encode for AnthemMedia {
    fn encode(&self, enc: &mut Encoder) {
        enc.put(&self.title);
        enc.put(&self.file);
        enc.put(&self.license);
    }
}
impl Decode for AnthemMedia {
    fn decode(dec: &mut Decoder<'_>) -> Result<Self, DecodeError> {
        Ok(Self {
            title: dec.get()?,
            file: dec.get()?,
            license: dec.get()?,
        })
    }
}
