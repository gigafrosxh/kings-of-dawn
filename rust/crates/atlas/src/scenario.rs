//! Bridge to the F-01 scenario selection ([`AtlasSource`], #11).
//!
//! F-01 expects one [`PolityRecord`] per polity. A polity may have several
//! assertions (e.g. renamed); they are merged only when they are contiguous,
//! so the scenario selection never shows a polity in years without data.

use std::fmt;

use kod_scenario::atlas::{
    AtlasSource, CoverageGap, DatasetVersion, PolityId, PolityRecord, content_checksum,
};

use crate::atlas::Atlas;

/// Why an atlas cannot be offered to the scenario selection.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ScenarioViewError {
    /// The polity's assertions leave a gap; merging would invent years.
    NonContiguous {
        /// Affected polity.
        polity: PolityId,
        /// End of the earlier assertion.
        gap_from: i32,
        /// Start of the next assertion.
        gap_to: i32,
    },
}

impl fmt::Display for ScenarioViewError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NonContiguous {
                polity,
                gap_from,
                gap_to,
            } => {
                write!(f, "{polity} has no assertion in [{gap_from}, {gap_to})")
            }
        }
    }
}

/// F-01 view of an [`Atlas`]: one record per polity.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ScenarioView {
    dataset_id: String,
    dataset_version: String,
    polities: Vec<PolityRecord>,
    gaps: Vec<CoverageGap>,
}

impl ScenarioView {
    /// Builds the view. Contiguous assertions of a polity are merged: the
    /// record spans all of them, carries the most recent name and the weakest
    /// data quality.
    pub fn new(atlas: &Atlas) -> Result<Self, Vec<ScenarioViewError>> {
        let mut polities: Vec<PolityRecord> = Vec::new();
        let mut errors = Vec::new();
        // Assertions are sorted by (polity, interval) and never overlap.
        for a in atlas.polities() {
            match polities.last_mut() {
                Some(rec) if rec.id == a.polity => {
                    if rec.valid_to != a.interval.from() {
                        errors.push(ScenarioViewError::NonContiguous {
                            polity: a.polity,
                            gap_from: rec.valid_to,
                            gap_to: a.interval.from(),
                        });
                    }
                    rec.valid_to = a.interval.to();
                    rec.name = a.name.clone();
                    rec.quality = rec.quality.min(a.quality);
                }
                _ => polities.push(PolityRecord {
                    id: a.polity,
                    name: a.name.clone(),
                    valid_from: a.interval.from(),
                    valid_to: a.interval.to(),
                    quality: a.quality,
                }),
            }
        }
        if !errors.is_empty() {
            return Err(errors);
        }
        Ok(Self {
            dataset_id: atlas.dataset_id().to_string(),
            dataset_version: atlas.dataset_version().to_string(),
            polities,
            gaps: atlas.gaps().to_vec(),
        })
    }
}

impl AtlasSource for ScenarioView {
    /// The checksum follows the F-01 contract (records + gaps), so
    /// `AtlasSnapshot::capture` can verify it.
    fn dataset(&self) -> DatasetVersion {
        DatasetVersion {
            id: self.dataset_id.clone(),
            version: self.dataset_version.clone(),
            checksum: content_checksum(&self.polities, &self.gaps),
        }
    }

    fn polities(&self) -> Vec<PolityRecord> {
        self.polities.clone()
    }

    fn gaps(&self) -> Vec<CoverageGap> {
        self.gaps.clone()
    }
}
