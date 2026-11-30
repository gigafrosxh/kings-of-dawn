//! Line-based text form of a symbol, used by the C ABI and the editor UI.
//!
//! ```text
//! aspect 3 2
//! shield heater|french|swiss|round|lozenge   (coats of arms only)
//! field #rrggbb
//! stripes h|v #rrggbb,#rrggbb,...
//! cross #rrggbb <width> <center_x>
//! saltire #rrggbb <width>
//! circle #rrggbb <x> <y> <radius>
//! star #rrggbb <x> <y> <radius>
//! polygon #rrggbb <x>,<y> <x>,<y> ...
//! license <licence>|<author>|<source>
//! ```
//! Coordinates are per mille. Order of layer lines is bottom to top.

use std::fmt::Write as _;

use crate::model::{MediaLicense, Point, Rgb, ShieldShape, SymbolAsset, VectorLayer};

const SHIELDS: [(&str, ShieldShape); 5] = [
    ("heater", ShieldShape::Heater),
    ("french", ShieldShape::French),
    ("swiss", ShieldShape::Swiss),
    ("round", ShieldShape::Round),
    ("lozenge", ShieldShape::Lozenge),
];

fn rgb(s: &str) -> Result<Rgb, String> {
    let hex = s
        .strip_prefix('#')
        .filter(|h| h.len() == 6)
        .ok_or_else(|| format!("colour {s:?} must be #rrggbb"))?;
    u32::from_str_radix(hex, 16).map_err(|_| format!("colour {s:?} must be #rrggbb"))
}

fn n(s: Option<&str>) -> Result<u16, String> {
    s.ok_or("missing number")?
        .parse::<u16>()
        .map_err(|_| "number must be 0..=65535".to_owned())
}

fn point(s: &str) -> Result<Point, String> {
    let (x, y) = s
        .split_once(',')
        .ok_or_else(|| format!("point {s:?} must be x,y"))?;
    Ok((n(Some(x))?, n(Some(y))?))
}

/// Parses and validates the text form.
pub fn parse(text: &str) -> Result<SymbolAsset, String> {
    let mut asset = SymbolAsset {
        aspect: (3, 2),
        layers: Vec::new(),
        shield: None,
        license: None,
    };
    for (no, line) in text.lines().enumerate() {
        let line = line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let err = |e: String| format!("line {}: {e}", no + 1);
        let (kw, rest) = line.split_once(char::is_whitespace).unwrap_or((line, ""));
        let mut it = rest.split_whitespace();
        let layer = match kw {
            "aspect" => {
                let (w, h) = (n(it.next()).map_err(err)?, n(it.next()).map_err(err)?);
                asset.aspect = (
                    u8::try_from(w).map_err(|_| err("aspect".into()))?,
                    u8::try_from(h).map_err(|_| err("aspect".into()))?,
                );
                continue;
            }
            "shield" => {
                let name = it.next().unwrap_or("");
                asset.shield = Some(
                    SHIELDS
                        .iter()
                        .find(|(k, _)| *k == name)
                        .ok_or_else(|| err(format!("unknown shield {name:?}")))?
                        .1,
                );
                continue;
            }
            "license" => {
                let mut parts = rest.splitn(3, '|').map(str::trim);
                asset.license = Some(MediaLicense {
                    license: parts.next().unwrap_or("").to_owned(),
                    author: parts.next().unwrap_or("").to_owned(),
                    source: parts.next().unwrap_or("").to_owned(),
                });
                continue;
            }
            "field" => VectorLayer::Field(rgb(it.next().unwrap_or("")).map_err(err)?),
            "stripes" => {
                let horizontal = match it.next() {
                    Some("h") => true,
                    Some("v") => false,
                    _ => return Err(err("stripes need h or v".into())),
                };
                let colors = it
                    .next()
                    .unwrap_or("")
                    .split(',')
                    .map(rgb)
                    .collect::<Result<_, _>>()
                    .map_err(err)?;
                VectorLayer::Stripes { horizontal, colors }
            }
            "cross" => VectorLayer::Cross {
                color: rgb(it.next().unwrap_or("")).map_err(err)?,
                width: n(it.next()).map_err(err)?,
                center_x: n(it.next()).map_err(err)?,
            },
            "saltire" => VectorLayer::Saltire {
                color: rgb(it.next().unwrap_or("")).map_err(err)?,
                width: n(it.next()).map_err(err)?,
            },
            "circle" | "star" => {
                let color = rgb(it.next().unwrap_or("")).map_err(err)?;
                let center = (n(it.next()).map_err(err)?, n(it.next()).map_err(err)?);
                let radius = n(it.next()).map_err(err)?;
                if kw == "circle" {
                    VectorLayer::Circle {
                        center,
                        radius,
                        color,
                    }
                } else {
                    VectorLayer::Star {
                        center,
                        radius,
                        color,
                    }
                }
            }
            "polygon" => {
                let color = rgb(it.next().unwrap_or("")).map_err(err)?;
                VectorLayer::Polygon {
                    points: it
                        .by_ref()
                        .map(point)
                        .collect::<Result<_, _>>()
                        .map_err(err)?,
                    color,
                }
            }
            other => return Err(err(format!("unknown keyword {other:?}"))),
        };
        if it.next().is_some() && !matches!(kw, "polygon") {
            return Err(err("too many values".into()));
        }
        asset.layers.push(layer);
    }
    asset.validate()?;
    Ok(asset)
}

/// Writes the text form (inverse of [`parse`]).
pub fn write(asset: &SymbolAsset) -> String {
    let mut o = format!("aspect {} {}\n", asset.aspect.0, asset.aspect.1);
    if let Some(s) = asset.shield {
        let name = SHIELDS
            .iter()
            .find(|(_, v)| *v == s)
            .map_or("heater", |(k, _)| k);
        let _ = writeln!(o, "shield {name}");
    }
    for l in &asset.layers {
        let _ = match l {
            VectorLayer::Field(c) => writeln!(o, "field #{c:06x}"),
            VectorLayer::Stripes { horizontal, colors } => writeln!(
                o,
                "stripes {} {}",
                if *horizontal { "h" } else { "v" },
                colors
                    .iter()
                    .map(|c| format!("#{c:06x}"))
                    .collect::<Vec<_>>()
                    .join(",")
            ),
            VectorLayer::Cross {
                color,
                width,
                center_x,
            } => writeln!(o, "cross #{color:06x} {width} {center_x}"),
            VectorLayer::Saltire { color, width } => writeln!(o, "saltire #{color:06x} {width}"),
            VectorLayer::Circle {
                center,
                radius,
                color,
            } => writeln!(o, "circle #{color:06x} {} {} {radius}", center.0, center.1),
            VectorLayer::Star {
                center,
                radius,
                color,
            } => writeln!(o, "star #{color:06x} {} {} {radius}", center.0, center.1),
            VectorLayer::Polygon { points, color } => writeln!(
                o,
                "polygon #{color:06x} {}",
                points
                    .iter()
                    .map(|(x, y)| format!("{x},{y}"))
                    .collect::<Vec<_>>()
                    .join(" ")
            ),
        };
    }
    if let Some(l) = &asset.license {
        let _ = writeln!(o, "license {}|{}|{}", l.license, l.author, l.source);
    }
    o
}
