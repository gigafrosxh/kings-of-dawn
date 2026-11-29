//! GeoJSON FeatureCollection → [`Atlas`].
//!
//! Every feature becomes one polity assertion and one de facto border
//! version. Nothing is repaired silently: features with missing fields,
//! invalid years, invalid geometry (after rounding to micro-degrees) or
//! overlapping intervals of the same polity are excluded and listed in the
//! [`ImportReport`] with the reason.

use std::collections::BTreeMap;
use std::fmt;

use kod_atlas::{
    Atlas, AtlasError, BorderId, BorderVersion, Certainty, Layer, MultiPolygon, Point,
    PolityAssertion, Polygon, Precision, Ring, SourceEntry, SourceManifest, SourceRef,
    ValidityInterval,
};
use kod_scenario::atlas::{CoverageGap, DataQuality, PolityId};

use crate::decimal::{to_int, to_micro};
use crate::json::{self, Value};

/// How the source numbers years.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum YearConvention {
    /// 0 = 1 BC, -1 = 2 BC (internal convention).
    Astronomical,
    /// No year 0; -1 = 1 BC.
    Historical,
}

/// Property names of the source's features.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FieldMap {
    /// Stable polity key (string or number); features sharing it are one polity.
    pub key: String,
    /// Display name.
    pub name: String,
    /// First year.
    pub from: String,
    /// Last year (see [`ImportConfig::to_inclusive`]).
    pub to: String,
    /// Optional record id; the feature index is used when absent.
    pub record: Option<String>,
}

/// Import settings for one source.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ImportConfig {
    /// Atlas dataset id.
    pub dataset_id: String,
    /// Atlas dataset version.
    pub dataset_version: String,
    /// Manifest entry of the source (decision, license, attribution).
    pub source: SourceEntry,
    /// License recorded for every imported record.
    pub record_license: String,
    /// Property names.
    pub fields: FieldMap,
    /// Year numbering of the source.
    pub years: YearConvention,
    /// `true` when the `to` year is still part of the validity.
    pub to_inclusive: bool,
    /// Data quality assigned to imported polities.
    pub quality: DataQuality,
    /// Temporal precision of the source.
    pub precision: Precision,
    /// Declared coverage gaps.
    pub gaps: Vec<CoverageGap>,
    /// Only features whose property `.0` equals `.1` are imported; the others
    /// are listed as excluded (e.g. `Type = POLITY` drops alliance records).
    pub filter: Option<(String, String)>,
    /// Features whose name starts with this prefix are composite entities
    /// (e.g. Cliopatria's "(British Empire)") and go to the de jure layer;
    /// all others are de facto.
    pub de_jure_name_prefix: Option<String>,
}

/// Why the whole import failed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ImportError {
    /// The input is not valid JSON.
    Json(json::ParseError),
    /// The input is not a GeoJSON FeatureCollection.
    NotFeatureCollection,
    /// The resulting atlas violates its invariants (e.g. license rules).
    Atlas(Vec<AtlasError>),
}

impl fmt::Display for ImportError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Json(e) => write!(f, "{e}"),
            Self::NotFeatureCollection => write!(f, "input is not a GeoJSON FeatureCollection"),
            Self::Atlas(errs) => {
                write!(f, "atlas invalid:")?;
                for e in errs {
                    write!(f, "\n  {e}")?;
                }
                Ok(())
            }
        }
    }
}

impl std::error::Error for ImportError {}

/// One excluded feature.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Exclusion {
    /// Record id (or `feature-<index>`).
    pub record: String,
    /// Reason.
    pub reason: String,
}

/// What happened during the import.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct ImportReport {
    /// Features in the input.
    pub features: usize,
    /// Features imported as polity assertions (with or without territory).
    pub imported: usize,
    /// Excluded features with reasons, in input order.
    pub excluded: Vec<Exclusion>,
    /// Imported features whose territory is missing because the geometry is
    /// invalid; the polity assertion is kept so the gap is explicit.
    pub missing_territory: Vec<Exclusion>,
    /// Imported features whose degenerate parts were removed: (record, rings removed).
    pub repaired: Vec<(String, usize)>,
    /// Polity key → assigned id (ids follow the sorted keys, starting at 1).
    pub polity_ids: BTreeMap<String, PolityId>,
}

impl fmt::Display for ImportReport {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        writeln!(f, "features: {}", self.features)?;
        writeln!(f, "imported: {}", self.imported)?;
        writeln!(f, "polities: {}", self.polity_ids.len())?;
        writeln!(f, "repaired: {}", self.repaired.len())?;
        for (record, rings) in &self.repaired {
            writeln!(f, "  {record}: removed {rings} degenerate ring(s)")?;
        }
        writeln!(f, "missing territory: {}", self.missing_territory.len())?;
        for e in &self.missing_territory {
            writeln!(f, "  {}: {}", e.record, e.reason)?;
        }
        writeln!(f, "excluded: {}", self.excluded.len())?;
        for e in &self.excluded {
            writeln!(f, "  {}: {}", e.record, e.reason)?;
        }
        Ok(())
    }
}

struct Candidate {
    dropped: usize,
    key: String,
    record: String,
    name: String,
    interval: ValidityInterval,
    /// `Err(reason)` when the geometry is invalid: the polity still exists in
    /// this interval, but its territory is missing and reported.
    geometry: Result<MultiPolygon, String>,
}

/// Imports a GeoJSON FeatureCollection.
pub fn import_geojson(
    input: &str,
    cfg: &ImportConfig,
) -> Result<(Atlas, ImportReport), ImportError> {
    let doc = json::parse(input).map_err(ImportError::Json)?;
    if doc.get("type").and_then(Value::as_str) != Some("FeatureCollection") {
        return Err(ImportError::NotFeatureCollection);
    }
    let features = doc
        .get("features")
        .and_then(Value::as_arr)
        .ok_or(ImportError::NotFeatureCollection)?;
    let mut report = ImportReport {
        features: features.len(),
        ..ImportReport::default()
    };
    let mut candidates = Vec::new();
    for (i, f) in features.iter().enumerate() {
        let props = f.get("properties").unwrap_or(&Value::Null);
        let record = cfg
            .fields
            .record
            .as_deref()
            .and_then(|k| props.get(k))
            .and_then(scalar)
            .unwrap_or_else(|| format!("feature-{i}"));
        if let Some((field, value)) = &cfg.filter {
            let actual = props.get(field).and_then(scalar).unwrap_or_default();
            if actual != *value {
                report.excluded.push(Exclusion {
                    record,
                    reason: format!("filtered: {field} = {actual:?}, expected {value:?}"),
                });
                continue;
            }
        }
        match candidate(f, props, cfg, record.clone()) {
            Ok(c) => {
                if c.dropped > 0 {
                    report.repaired.push((c.record.clone(), c.dropped));
                }
                candidates.push(c);
            }
            Err(reason) => report.excluded.push(Exclusion { record, reason }),
        }
    }

    for (n, key) in candidates
        .iter()
        .map(|c| c.key.clone())
        .collect::<std::collections::BTreeSet<_>>()
        .into_iter()
        .enumerate()
    {
        let id = u32::try_from(n + 1).expect("polity count fits u32");
        report.polity_ids.insert(key, PolityId::new(id));
    }
    candidates
        .sort_by(|a, b| (&a.key, a.interval, &a.record).cmp(&(&b.key, b.interval, &b.record)));

    let mut polities = Vec::new();
    let mut borders = Vec::new();
    let mut last: Option<(String, ValidityInterval, String)> = None;
    for c in candidates {
        if let Some((key, iv, rec)) = &last
            && *key == c.key
            && iv.overlaps(c.interval)
        {
            report.excluded.push(Exclusion {
                record: c.record,
                reason: format!(
                    "interval [{}, {}) overlaps record {rec} of the same polity",
                    c.interval.from(),
                    c.interval.to()
                ),
            });
            continue;
        }
        let polity = report.polity_ids[&c.key];
        let source = SourceRef {
            source: cfg.source.id.clone(),
            record: c.record.clone(),
            license: cfg.record_license.clone(),
        };
        let layer = match &cfg.de_jure_name_prefix {
            Some(prefix) if c.name.starts_with(prefix.as_str()) => Layer::DeJure,
            _ => Layer::DeFacto,
        };
        polities.push(PolityAssertion {
            polity,
            name: c.name,
            interval: c.interval,
            quality: cfg.quality,
            source: source.clone(),
        });
        let geometry = match c.geometry {
            Ok(g) => g,
            Err(reason) => {
                report.missing_territory.push(Exclusion {
                    record: c.record.clone(),
                    reason,
                });
                last = Some((c.key, c.interval, c.record));
                continue;
            }
        };
        let id = BorderId::new(u32::try_from(borders.len() + 1).expect("border count fits u32"));
        borders.push(BorderVersion {
            id,
            polity,
            layer,
            interval: c.interval,
            certainty: Certainty::Certain,
            precision: cfg.precision,
            geometry,
            source,
        });
        last = Some((c.key, c.interval, c.record));
    }
    report.imported = polities.len();
    let manifest = SourceManifest {
        sources: vec![cfg.source.clone()],
    };
    let atlas = Atlas::new(
        cfg.dataset_id.clone(),
        cfg.dataset_version.clone(),
        manifest,
        polities,
        borders,
        cfg.gaps.clone(),
    )
    .map_err(ImportError::Atlas)?;
    Ok((atlas, report))
}

fn scalar(v: &Value) -> Option<String> {
    match v {
        Value::Str(s) if !s.trim().is_empty() => Some(s.clone()),
        Value::Num(n) => Some(n.clone()),
        _ => None,
    }
}

fn year(props: &Value, field: &str, conv: YearConvention) -> Result<i32, String> {
    let text = props
        .get(field)
        .and_then(Value::as_num)
        .ok_or_else(|| format!("missing numeric {field}"))?;
    let y = to_int(text).ok_or_else(|| format!("{field} is not an integer year: {text}"))?;
    match conv {
        YearConvention::Astronomical => Ok(y),
        YearConvention::Historical if y == 0 => {
            Err(format!("{field} is year 0, which does not exist"))
        }
        YearConvention::Historical if y < 0 => Ok(y + 1),
        YearConvention::Historical => Ok(y),
    }
}

fn candidate(
    f: &Value,
    props: &Value,
    cfg: &ImportConfig,
    record: String,
) -> Result<Candidate, String> {
    let key = props
        .get(&cfg.fields.key)
        .and_then(scalar)
        .ok_or_else(|| format!("missing {}", cfg.fields.key))?;
    let name = props
        .get(&cfg.fields.name)
        .and_then(Value::as_str)
        .filter(|s| !s.trim().is_empty())
        .ok_or_else(|| format!("missing {}", cfg.fields.name))?
        .to_string();
    let from = year(props, &cfg.fields.from, cfg.years)?;
    let mut to = year(props, &cfg.fields.to, cfg.years)?;
    if cfg.to_inclusive {
        to = to.checked_add(1).ok_or("to year overflow")?;
    }
    let interval =
        ValidityInterval::new(from, to).ok_or_else(|| format!("empty interval [{from}, {to})"))?;
    let mut geometry = geometry(f.get("geometry").ok_or("missing geometry")?)?;
    let dropped = drop_degenerate(&mut geometry);
    let geometry = if geometry.0.is_empty() {
        Err("only degenerate parts (fewer than 3 distinct points or zero area)".to_string())
    } else {
        geometry
            .validate()
            .map(|()| geometry)
            .map_err(|e| format!("invalid geometry after rounding: {e}"))
    };
    Ok(Candidate {
        key,
        record,
        name,
        interval,
        geometry,
        dropped,
    })
}

fn degenerate(r: &Ring) -> bool {
    r.0.len() < 4 || r.doubled_signed_area() == 0
}

/// Removes parts that collapsed to a line or point after rounding (or were
/// degenerate in the source). Returns how many rings were removed; the caller
/// reports this as a repair.
fn drop_degenerate(g: &mut MultiPolygon) -> usize {
    let mut dropped = 0;
    g.0.retain_mut(|poly| {
        if degenerate(&poly.exterior) {
            dropped += 1 + poly.holes.len();
            return false;
        }
        let before = poly.holes.len();
        poly.holes.retain(|h| !degenerate(h));
        dropped += before - poly.holes.len();
        true
    });
    dropped
}

fn geometry(g: &Value) -> Result<MultiPolygon, String> {
    let coords = g
        .get("coordinates")
        .and_then(Value::as_arr)
        .ok_or("geometry without coordinates")?;
    match g.get("type").and_then(Value::as_str) {
        Some("Polygon") => Ok(MultiPolygon(vec![polygon(coords)?])),
        Some("MultiPolygon") => coords
            .iter()
            .map(|p| polygon(p.as_arr().ok_or("polygon is not an array")?))
            .collect::<Result<Vec<_>, _>>()
            .map(MultiPolygon),
        other => Err(format!("unsupported geometry type {other:?}")),
    }
}

fn polygon(rings: &[Value]) -> Result<Polygon, String> {
    let mut rings = rings.iter().map(ring);
    let exterior = rings.next().ok_or("polygon without rings")??;
    let holes = rings.collect::<Result<Vec<_>, _>>()?;
    Ok(Polygon { exterior, holes })
}

/// Rounds to micro-degrees and drops consecutive duplicates created by rounding.
fn ring(v: &Value) -> Result<Ring, String> {
    let mut pts: Vec<Point> = Vec::new();
    for p in v.as_arr().ok_or("ring is not an array")? {
        let xy = p
            .as_arr()
            .filter(|a| a.len() >= 2)
            .ok_or("position needs two numbers")?;
        let num = |i: usize| {
            xy[i]
                .as_num()
                .and_then(to_micro)
                .ok_or_else(|| format!("invalid coordinate {:?}", xy[i]))
        };
        let pt = Point::new(num(0)?, num(1)?);
        if pts.last() != Some(&pt) {
            pts.push(pt);
        }
    }
    Ok(Ring(pts))
}

/// Result of a basemap (land) import.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct LandReport {
    /// Features in the input.
    pub features: usize,
    /// Features kept.
    pub imported: usize,
    /// Features whose degenerate parts were removed: (record, rings removed).
    pub repaired: Vec<(String, usize)>,
    /// Excluded features with reasons.
    pub excluded: Vec<Exclusion>,
}

impl fmt::Display for LandReport {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        writeln!(f, "land features: {}", self.features)?;
        writeln!(f, "land imported: {}", self.imported)?;
        writeln!(f, "land repaired: {}", self.repaired.len())?;
        writeln!(f, "land excluded: {}", self.excluded.len())?;
        for e in &self.excluded {
            writeln!(f, "  {}: {}", e.record, e.reason)?;
        }
        Ok(())
    }
}

/// Adds a land basemap (#87) from a GeoJSON FeatureCollection of land polygons
/// (e.g. Natural Earth `ne_50m_land`). Same rules as polity geometry: rounding
/// to micro-degrees, degenerate parts removed and reported, invalid features
/// excluded and reported.
pub fn add_land(
    atlas: Atlas,
    input: &str,
    source: SourceEntry,
    record_license: &str,
) -> Result<(Atlas, LandReport), ImportError> {
    let doc = json::parse(input).map_err(ImportError::Json)?;
    if doc.get("type").and_then(Value::as_str) != Some("FeatureCollection") {
        return Err(ImportError::NotFeatureCollection);
    }
    let features = doc
        .get("features")
        .and_then(Value::as_arr)
        .ok_or(ImportError::NotFeatureCollection)?;
    let mut report = LandReport {
        features: features.len(),
        ..LandReport::default()
    };
    let mut basemap = Vec::new();
    for (i, f) in features.iter().enumerate() {
        let record = format!("feature-{i}");
        let parsed = f
            .get("geometry")
            .ok_or_else(|| "missing geometry".to_string())
            .and_then(geometry);
        let mut g = match parsed {
            Ok(g) => g,
            Err(reason) => {
                report.excluded.push(Exclusion { record, reason });
                continue;
            }
        };
        let dropped = drop_degenerate(&mut g);
        if dropped > 0 {
            report.repaired.push((record.clone(), dropped));
        }
        if g.0.is_empty() {
            report.excluded.push(Exclusion {
                record,
                reason: "only degenerate parts".into(),
            });
            continue;
        }
        if let Err(e) = g.validate() {
            report.excluded.push(Exclusion {
                record,
                reason: format!("invalid geometry after rounding: {e}"),
            });
            continue;
        }
        basemap.push(kod_atlas::BasemapFeature {
            geometry: g,
            source: SourceRef {
                source: source.id.clone(),
                record,
                license: record_license.to_string(),
            },
        });
    }
    report.imported = basemap.len();
    let atlas = atlas
        .with_basemap(vec![source], basemap)
        .map_err(ImportError::Atlas)?;
    Ok((atlas, report))
}
