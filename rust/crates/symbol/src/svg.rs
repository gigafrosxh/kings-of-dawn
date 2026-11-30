//! SVG export of primitives and a sanitising import of a strict SVG subset.
//!
//! Import keeps only `svg`, `g`, `rect`, `polygon`, `ellipse`, `circle` and
//! `path` (absolute `M`/`L`/`H`/`V`/`Z`) with `#rgb`/`#rrggbb` fills. Scripts,
//! `foreignObject`, `style`, `image`, `use`, links, event handlers (`on*`),
//! external references, transforms, DOCTYPE/ENTITY declarations and all other
//! content are dropped and reported, never executed or resolved.

use std::fmt::Write as _;

use crate::model::{
    MAX_LAYERS, MAX_POINTS, MediaLicense, Point, Primitive, Rgb, ShieldShape, SymbolAsset,
    VectorLayer,
};
use crate::render::shield_outline;

/// Maximum accepted SVG size in bytes.
pub const MAX_SVG_BYTES: usize = 512 * 1024;

fn shield_name(s: ShieldShape) -> &'static str {
    match s {
        ShieldShape::Heater => "heater",
        ShieldShape::French => "french",
        ShieldShape::Swiss => "swiss",
        ShieldShape::Round => "round",
        ShieldShape::Lozenge => "lozenge",
    }
}

fn points_attr(pts: &[(f64, f64)]) -> String {
    pts.iter()
        .map(|(x, y)| format!("{x},{y}"))
        .collect::<Vec<_>>()
        .join(" ")
}

/// Exports a symbol; numbers use Rust's shortest round-trip formatting, so a
/// re-import yields exactly the previewed primitives.
pub fn export(asset: &SymbolAsset) -> String {
    let mut o = String::new();
    let _ = write!(
        o,
        "<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"{}\" height=\"{}\" viewBox=\"0 0 1000 1000\" preserveAspectRatio=\"none\"",
        u32::from(asset.aspect.0) * 100,
        u32::from(asset.aspect.1) * 100
    );
    if let Some(s) = asset.shield {
        let _ = write!(o, " data-kod-shield=\"{}\"", shield_name(s));
    }
    o.push('>');
    if let Some(s) = asset.shield {
        let _ = write!(
            o,
            "<clipPath id=\"kod-shield\"><polygon points=\"{}\"/></clipPath><g clip-path=\"url(#kod-shield)\">",
            points_attr(&shield_outline(s))
        );
    } else {
        o.push_str("<g>");
    }
    for p in asset.primitives() {
        match p {
            Primitive::Polygon(pts, c) => {
                let _ = write!(
                    o,
                    "<polygon points=\"{}\" fill=\"#{c:06x}\" fill-rule=\"evenodd\"/>",
                    points_attr(&pts)
                );
            }
            Primitive::Ellipse((cx, cy), (rx, ry), c) => {
                let _ = write!(
                    o,
                    "<ellipse cx=\"{cx}\" cy=\"{cy}\" rx=\"{rx}\" ry=\"{ry}\" fill=\"#{c:06x}\"/>"
                );
            }
        }
    }
    o.push_str("</g></svg>");
    o
}

/// Result of an import.
#[derive(Debug, Clone, PartialEq)]
pub struct Imported {
    /// Width : height from the root's width/height (default 3:2).
    pub aspect: (u8, u8),
    /// Shield from `data-kod-shield`, if any.
    pub shield: Option<ShieldShape>,
    /// Accepted primitives in document order.
    pub primitives: Vec<Primitive>,
    /// What was removed and why (element or attribute names).
    pub removed: Vec<String>,
}

struct Tag<'a> {
    name: &'a str,
    attrs: Vec<(&'a str, &'a str)>,
    closing: bool,
    self_closing: bool,
}

/// Splits markup into tags; text, comments, processing instructions and
/// declarations are skipped (declarations are reported).
fn tags<'a>(svg: &'a str, removed: &mut Vec<String>) -> Vec<Tag<'a>> {
    let mut out = Vec::new();
    let mut rest = svg;
    while let Some(start) = rest.find('<') {
        rest = &rest[start..];
        if let Some(r) = rest.strip_prefix("<!--") {
            rest = r.find("-->").map_or("", |e| &r[e + 3..]);
            continue;
        }
        if rest.starts_with("<!") || rest.starts_with("<?") {
            if rest.starts_with("<!") {
                removed.push("declaration (DOCTYPE/ENTITY)".into());
            }
            // Skip to the matching '>' (internal subsets end with "]>").
            let end = if rest.contains('[') && rest.find('[') < rest.find('>') {
                rest.find("]>").map(|e| e + 1)
            } else {
                rest.find('>')
            };
            rest = end.map_or("", |e| &rest[e + 1..]);
            continue;
        }
        let Some(end) = rest.find('>') else { break };
        let body = &rest[1..end];
        rest = &rest[end + 1..];
        let closing = body.starts_with('/');
        let self_closing = body.ends_with('/');
        let body = body.trim_start_matches('/').trim_end_matches('/').trim();
        let (name, mut attr_src) = body.split_once(char::is_whitespace).unwrap_or((body, ""));
        let mut attrs = Vec::new();
        while let Some(eq) = attr_src.find('=') {
            let key = attr_src[..eq].trim();
            let after = attr_src[eq + 1..].trim_start();
            let Some(q) = after.chars().next().filter(|c| *c == '"' || *c == '\'') else {
                break;
            };
            let Some(close) = after[1..].find(q) else {
                break;
            };
            attrs.push((key, &after[1..1 + close]));
            attr_src = &after[close + 2..];
        }
        out.push(Tag {
            name,
            attrs,
            closing,
            self_closing,
        });
    }
    out
}

fn color(v: &str) -> Option<Rgb> {
    let hex = v.trim().strip_prefix('#')?;
    let full = match hex.len() {
        3 => hex.chars().flat_map(|c| [c, c]).collect::<String>(),
        6 => hex.to_owned(),
        _ => return None,
    };
    u32::from_str_radix(&full, 16).ok()
}

fn num(v: &str) -> Option<f64> {
    v.trim().parse::<f64>().ok().filter(|x| x.is_finite())
}

fn points(v: &str) -> Option<Vec<(f64, f64)>> {
    let nums: Vec<f64> = v
        .split(|c: char| c == ',' || c.is_whitespace())
        .filter(|s| !s.is_empty())
        .map(num)
        .collect::<Option<_>>()?;
    (nums.len().is_multiple_of(2) && nums.len() >= 6)
        .then(|| nums.chunks(2).map(|c| (c[0], c[1])).collect())
}

/// Absolute M/L/H/V/Z path; one subpath per M, merged into one even-odd polygon list.
fn path(d: &str) -> Option<Vec<(f64, f64)>> {
    let mut pts = Vec::new();
    let mut cmd = ' ';
    let mut nums: Vec<f64> = Vec::new();
    let flush = |cmd: char, nums: &mut Vec<f64>, pts: &mut Vec<(f64, f64)>| -> Option<()> {
        match cmd {
            'M' | 'L' => {
                if !nums.len().is_multiple_of(2) {
                    return None;
                }
                pts.extend(nums.chunks(2).map(|c| (c[0], c[1])));
            }
            'H' => {
                let y = pts.last()?.1;
                pts.extend(nums.iter().map(|x| (*x, y)));
            }
            'V' => {
                let x = pts.last()?.0;
                pts.extend(nums.iter().map(|y| (x, *y)));
            }
            'Z' | ' ' => {}
            _ => return None,
        }
        nums.clear();
        Some(())
    };
    let mut token = String::new();
    for ch in d.chars().chain(std::iter::once(' ')) {
        if ch.is_ascii_alphabetic()
            || ch == ','
            || ch.is_whitespace()
            || (ch == '-' && !token.is_empty() && !token.ends_with('e'))
        {
            if !token.is_empty() {
                nums.push(num(&token)?);
                token.clear();
            }
            if ch.is_ascii_alphabetic() {
                flush(cmd, &mut nums, &mut pts)?;
                cmd = ch;
                if !"MLHVZ".contains(ch) {
                    return None; // relative or curved commands are not accepted
                }
            } else if ch == '-' {
                token.push(ch);
            }
        } else {
            token.push(ch);
        }
    }
    flush(cmd, &mut nums, &mut pts)?;
    (pts.len() >= 3).then_some(pts)
}

/// Sanitising import of the SVG subset.
pub fn import(svg: &str) -> Result<Imported, String> {
    if svg.len() > MAX_SVG_BYTES {
        return Err(format!("SVG larger than {MAX_SVG_BYTES} bytes"));
    }
    let mut removed = Vec::new();
    let all = tags(svg, &mut removed);
    let mut aspect = (3u8, 2u8);
    let mut shield = None;
    let mut primitives = Vec::new();
    let mut skip_depth = 0usize; // inside a dropped container (script, clipPath, defs, …)
    let mut saw_root = false;
    for t in &all {
        let name = t.name.to_ascii_lowercase();
        let container = !t.self_closing;
        if skip_depth > 0 {
            if t.closing {
                skip_depth -= 1;
            } else if container {
                skip_depth += 1;
            }
            continue;
        }
        if t.closing {
            continue;
        }
        let unsafe_attr = t.attrs.iter().find(|(k, v)| {
            let k = k.to_ascii_lowercase();
            k.starts_with("on")
                || k.contains("href")
                || k == "style"
                || k == "transform"
                || v.to_ascii_lowercase().contains("url(") && k != "clip-path"
        });
        let fill = t
            .attrs
            .iter()
            .find(|(k, _)| *k == "fill")
            .and_then(|(_, v)| color(v));
        let attr = |key: &str| {
            t.attrs
                .iter()
                .find(|(k, _)| *k == key)
                .and_then(|(_, v)| num(v))
        };
        match name.as_str() {
            "svg" if !saw_root => {
                saw_root = true;
                if let (Some(w), Some(h)) = (attr("width"), attr("height")) {
                    let (w, h) = ((w / 100.0).round(), (h / 100.0).round());
                    if (1.0..=16.0).contains(&w) && (1.0..=16.0).contains(&h) {
                        aspect = (w as u8, h as u8);
                    }
                }
                shield = t
                    .attrs
                    .iter()
                    .find(|(k, _)| *k == "data-kod-shield")
                    .and_then(|(_, v)| match *v {
                        "heater" => Some(ShieldShape::Heater),
                        "french" => Some(ShieldShape::French),
                        "swiss" => Some(ShieldShape::Swiss),
                        "round" => Some(ShieldShape::Round),
                        "lozenge" => Some(ShieldShape::Lozenge),
                        _ => None,
                    });
                if let Some((k, _)) = unsafe_attr {
                    removed.push(format!("svg@{k}"));
                }
            }
            "g" | "title" | "desc" => {
                if let Some((k, _)) = unsafe_attr.filter(|(k, _)| *k != "clip-path") {
                    removed.push(format!("{name}@{k}"));
                }
            }
            "rect" | "polygon" | "ellipse" | "circle" | "path" => {
                if let Some((k, _)) = unsafe_attr {
                    removed.push(format!("{name} (attribute {k})"));
                    continue;
                }
                let Some(c) = fill else {
                    removed.push(format!("{name} (fill not #rgb/#rrggbb)"));
                    continue;
                };
                let prim = match name.as_str() {
                    "rect" => match (
                        attr("x").or(Some(0.0)),
                        attr("y").or(Some(0.0)),
                        attr("width"),
                        attr("height"),
                    ) {
                        (Some(x), Some(y), Some(w), Some(h)) => Some(Primitive::Polygon(
                            vec![(x, y), (x + w, y), (x + w, y + h), (x, y + h)],
                            c,
                        )),
                        _ => None,
                    },
                    "polygon" => t
                        .attrs
                        .iter()
                        .find(|(k, _)| *k == "points")
                        .and_then(|(_, v)| points(v))
                        .map(|p| Primitive::Polygon(p, c)),
                    "ellipse" => match (attr("cx"), attr("cy"), attr("rx"), attr("ry")) {
                        (Some(cx), Some(cy), Some(rx), Some(ry)) if rx > 0.0 && ry > 0.0 => {
                            Some(Primitive::Ellipse((cx, cy), (rx, ry), c))
                        }
                        _ => None,
                    },
                    "circle" => match (attr("cx"), attr("cy"), attr("r")) {
                        (Some(cx), Some(cy), Some(r)) if r > 0.0 => {
                            Some(Primitive::Ellipse((cx, cy), (r, r), c))
                        }
                        _ => None,
                    },
                    _ => t
                        .attrs
                        .iter()
                        .find(|(k, _)| *k == "d")
                        .and_then(|(_, v)| path(v))
                        .map(|p| Primitive::Polygon(p, c)),
                };
                match prim {
                    Some(Primitive::Polygon(p, _)) if p.len() > MAX_POINTS => {
                        removed.push(format!("{name} (more than {MAX_POINTS} points)"))
                    }
                    Some(p) => primitives.push(p),
                    None => removed.push(format!("{name} (unsupported geometry)")),
                }
            }
            "clippath" | "defs" => {
                if container {
                    skip_depth = 1;
                }
            }
            other => {
                removed.push(other.to_owned());
                if container {
                    skip_depth = 1;
                }
            }
        }
    }
    if !saw_root {
        return Err("no <svg> root".into());
    }
    if primitives.is_empty() {
        return Err("no supported shapes".into());
    }
    if primitives.len() > MAX_LAYERS {
        return Err(format!("more than {MAX_LAYERS} shapes"));
    }
    Ok(Imported {
        aspect,
        shield,
        primitives,
        removed,
    })
}

fn clamp_point(x: f64, y: f64) -> Point {
    (
        x.round().clamp(0.0, 1000.0) as u16,
        y.round().clamp(0.0, 1000.0) as u16,
    )
}

/// Turns an import into an editable asset (coordinates rounded to whole ‰;
/// ellipses become 32-gons unless they are circles of the symbol's aspect).
pub fn to_asset(imported: &Imported, license: MediaLicense) -> SymbolAsset {
    let (aw, ah) = (f64::from(imported.aspect.0), f64::from(imported.aspect.1));
    let layers = imported
        .primitives
        .iter()
        .map(|p| match p {
            Primitive::Polygon(pts, c) => VectorLayer::Polygon {
                points: pts.iter().map(|&(x, y)| clamp_point(x, y)).collect(),
                color: *c,
            },
            Primitive::Ellipse((cx, cy), (rx, ry), c) if (rx - ry * ah / aw).abs() < 0.5 => {
                VectorLayer::Circle {
                    center: clamp_point(*cx, *cy),
                    radius: ry.round().clamp(1.0, 1000.0) as u16,
                    color: *c,
                }
            }
            Primitive::Ellipse((cx, cy), (rx, ry), c) => VectorLayer::Polygon {
                points: (0..32)
                    .map(|i| {
                        // Octagon-refined polygon from a 32-point table of the unit circle (no trig).
                        let (ux, uy) = UNIT32[i];
                        clamp_point(cx + rx * ux, cy + ry * uy)
                    })
                    .collect(),
                color: *c,
            },
        })
        .collect();
    SymbolAsset {
        aspect: imported.aspect,
        layers,
        shield: imported.shield,
        license: Some(license),
    }
}

const H: f64 = std::f64::consts::FRAC_1_SQRT_2;
// cos/sin of k·11.25°, k = 0..32 (rounded to 6 decimals).
const UNIT32: [(f64, f64); 32] = [
    (1.0, 0.0),
    (0.980785, 0.19509),
    (0.92388, 0.382683),
    (0.83147, 0.55557),
    (H, H),
    (0.55557, 0.83147),
    (0.382683, 0.92388),
    (0.19509, 0.980785),
    (0.0, 1.0),
    (-0.19509, 0.980785),
    (-0.382683, 0.92388),
    (-0.55557, 0.83147),
    (-H, H),
    (-0.83147, 0.55557),
    (-0.92388, 0.382683),
    (-0.980785, 0.19509),
    (-1.0, 0.0),
    (-0.980785, -0.19509),
    (-0.92388, -0.382683),
    (-0.83147, -0.55557),
    (-H, -H),
    (-0.55557, -0.83147),
    (-0.382683, -0.92388),
    (-0.19509, -0.980785),
    (0.0, -1.0),
    (0.19509, -0.980785),
    (0.382683, -0.92388),
    (0.55557, -0.83147),
    (H, -H),
    (0.83147, -0.55557),
    (0.92388, -0.382683),
    (0.980785, -0.19509),
];
