//! Import configuration file (JSON) plus source data from the manifest.
//!
//! ```json
//! {
//!   "dataset_id": "kod.atlas", "dataset_version": "1",
//!   "source_id": "A", "record_license": "CC-BY-4.0",
//!   "fields": {"key": "Name", "name": "Name", "from": "FromYear", "to": "ToYear", "record": "Id"},
//!   "years": "historical", "to_inclusive": true,
//!   "quality": "reconstructed", "precision": "year",
//!   "filter": {"field": "Type", "equals": "POLITY"},
//!   "gaps": [{"from": 2025, "to": 10000, "reason": "..."}]
//! }
//! ```

use kod_atlas::{Precision, SourceDecision, SourceEntry};
use kod_scenario::atlas::{CoverageGap, DataQuality};

use crate::import::{FieldMap, ImportConfig, YearConvention};
use crate::json::{self, Value};

fn str_field<'a>(v: &'a Value, key: &str) -> Result<&'a str, String> {
    v.get(key)
        .and_then(Value::as_str)
        .ok_or_else(|| format!("config: missing string {key}"))
}

/// Builds the source entry for `source_id` from `data/sources/manifest.json`.
///
/// `record_license` must appear in the manifest license of the source, so a
/// config cannot assign a license the manifest does not know.
pub fn source_from_manifest(
    manifest: &str,
    source_id: &str,
    record_license: &str,
) -> Result<SourceEntry, String> {
    let m = json::parse(manifest).map_err(|e| format!("manifest: {e}"))?;
    let src = m
        .get("sources")
        .and_then(Value::as_arr)
        .and_then(|s| {
            s.iter()
                .find(|s| s.get("id").and_then(Value::as_str) == Some(source_id))
        })
        .ok_or_else(|| format!("manifest: source {source_id} not found"))?;
    let license = str_field(src, "license")?;
    if !license.contains(record_license) {
        return Err(format!(
            "record license {record_license} is not listed for source {source_id} ({license})"
        ));
    }
    let decision =
        SourceDecision::parse(str_field(src, "decision")?).ok_or("manifest: unknown decision")?;
    // Display text for the in-game credits (#76); the obligations are instructions,
    // not credits. Required for every source whose data may ship.
    let attribution = match src.get("attribution").and_then(Value::as_str) {
        Some(text) if !text.trim().is_empty() => text,
        _ if decision.may_ship() => {
            return Err(format!(
                "manifest: source {source_id} has no attribution text"
            ));
        }
        _ => "",
    };
    let commercial_use = matches!(src.get("commercial_use"), Some(Value::Bool(true)));
    Ok(SourceEntry {
        id: source_id.to_string(),
        name: str_field(src, "name")?.to_string(),
        version: str_field(src, "version")?.to_string(),
        decision,
        commercial_use,
        shippable_licenses: vec![record_license.to_string()],
        attribution: attribution.to_string(),
    })
}

fn gap(g: &Value) -> Result<CoverageGap, String> {
    let year = |k: &str| {
        g.get(k)
            .and_then(Value::as_num)
            .and_then(crate::decimal::to_int)
            .ok_or_else(|| format!("config: gap needs integer {k}"))
    };
    Ok(CoverageGap {
        from: year("from")?,
        to: year("to")?,
        reason: str_field(g, "reason")?.to_string(),
    })
}

/// Parses the import configuration.
pub fn parse_config(config: &str, manifest: &str) -> Result<ImportConfig, String> {
    let c = json::parse(config).map_err(|e| format!("config: {e}"))?;
    let f = c.get("fields").ok_or("config: missing fields")?;
    let record_license = str_field(&c, "record_license")?;
    let mut source = source_from_manifest(manifest, str_field(&c, "source_id")?, record_license)?;
    // CC BY requires marking changes; the import config states what this import changed.
    if let Some(changes) = c.get("modifications").and_then(Value::as_str) {
        source.attribution = format!("{} Verändert: {}", source.attribution, changes);
    }
    let years = match str_field(&c, "years")? {
        "historical" => YearConvention::Historical,
        "astronomical" => YearConvention::Astronomical,
        other => return Err(format!("config: unknown years {other}")),
    };
    let quality = match str_field(&c, "quality")? {
        "synthetic" => DataQuality::Synthetic,
        "approximate" => DataQuality::Approximate,
        "reconstructed" => DataQuality::Reconstructed,
        "documented" => DataQuality::Documented,
        other => return Err(format!("config: unknown quality {other}")),
    };
    let precision = match str_field(&c, "precision")? {
        "year" => Precision::Year,
        "century" => Precision::Century,
        other => return Err(format!("config: unknown precision {other}")),
    };
    Ok(ImportConfig {
        dataset_id: str_field(&c, "dataset_id")?.to_string(),
        dataset_version: str_field(&c, "dataset_version")?.to_string(),
        source,
        record_license: record_license.to_string(),
        fields: FieldMap {
            key: str_field(f, "key")?.to_string(),
            name: str_field(f, "name")?.to_string(),
            from: str_field(f, "from")?.to_string(),
            to: str_field(f, "to")?.to_string(),
            record: f.get("record").and_then(Value::as_str).map(str::to_string),
        },
        years,
        to_inclusive: matches!(c.get("to_inclusive"), Some(Value::Bool(true))),
        quality,
        precision,
        gaps: match c.get("gaps").and_then(Value::as_arr) {
            Some(gaps) => gaps.iter().map(gap).collect::<Result<_, _>>()?,
            None => Vec::new(),
        },
        de_jure_name_prefix: c
            .get("de_jure_name_prefix")
            .and_then(Value::as_str)
            .map(str::to_string),
        filter: match c.get("filter") {
            Some(f) => Some((
                str_field(f, "field")?.to_string(),
                str_field(f, "equals")?.to_string(),
            )),
            None => None,
        },
    })
}
