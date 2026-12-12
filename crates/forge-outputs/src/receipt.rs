use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

pub const AC_PHASE_RECEIPT_FORMAT: &str = "FORGE-AC-OUTPUT/1";
pub const THREE_BACKEND_RECEIPT_FORMAT: &str = "FORGE-OUTPUTS-3/1";

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "status", rename_all = "snake_case")]
pub enum PhaseStatus {
    Passed { details: String },
    NotRun { owner: String, reason: String },
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct BackendRunRecord {
    pub project_id: String,
    pub backend: String,
    pub source_hashes: BTreeMap<String, String>,
    pub uses_av_fallback: bool,
    pub oracle_summary: String,
    pub platform: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct AcOutputReceipt {
    pub format: String,
    pub platform: String,
    pub ac_status: PhaseStatus,
    pub a2r_status: PhaseStatus,
    pub records: Vec<BackendRunRecord>,
}

impl AcOutputReceipt {
    pub fn new(platform: impl Into<String>, records: Vec<BackendRunRecord>) -> Self {
        Self {
            format: AC_PHASE_RECEIPT_FORMAT.into(),
            platform: platform.into(),
            ac_status: PhaseStatus::Passed {
                details: "Real AC machine modules compiled and cold-verified".into(),
            },
            a2r_status: PhaseStatus::NotRun {
                owner: "PLAN-004-A2R".into(),
                reason: "A2R phase has not executed yet".into(),
            },
            records,
        }
    }

    pub fn validate(&self) -> Result<(), String> {
        if self.format != AC_PHASE_RECEIPT_FORMAT {
            return Err(format!("unexpected AC receipt format `{}`", self.format));
        }
        if !matches!(self.ac_status, PhaseStatus::Passed { .. }) {
            return Err("AC phase receipt requires ac_status == Passed".into());
        }
        if !matches!(self.a2r_status, PhaseStatus::NotRun { .. }) {
            return Err("AC phase receipt must keep a2r_status == NotRun".into());
        }
        if self.records.len() < 4 {
            return Err("AC phase receipt requires all 4 projects".into());
        }
        for r in &self.records {
            if r.backend != "ac" || r.uses_av_fallback {
                return Err(format!(
                    "AC record `{}` invalid backend/fallback flag",
                    r.project_id
                ));
            }
        }
        Ok(())
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ThreeBackendReceipt {
    pub format: String,
    pub platform: String,
    pub av_status: PhaseStatus,
    pub ac_status: PhaseStatus,
    pub a2r_status: PhaseStatus,
    pub records: Vec<BackendRunRecord>,
}

impl ThreeBackendReceipt {
    pub fn assemble(
        platform: impl Into<String>,
        av_status: PhaseStatus,
        ac_status: PhaseStatus,
        a2r_status: PhaseStatus,
        records: Vec<BackendRunRecord>,
    ) -> Result<Self, String> {
        if !matches!(av_status, PhaseStatus::Passed { .. }) {
            return Err("cannot sign FORGE-OUTPUTS-3/1 while AV is not Passed".into());
        }
        if !matches!(ac_status, PhaseStatus::Passed { .. }) {
            return Err("cannot sign FORGE-OUTPUTS-3/1 while AC is not Passed".into());
        }
        if !matches!(a2r_status, PhaseStatus::Passed { .. }) {
            return Err("cannot sign FORGE-OUTPUTS-3/1 while A2R is not Passed".into());
        }
        let receipt = Self {
            format: THREE_BACKEND_RECEIPT_FORMAT.into(),
            platform: platform.into(),
            av_status,
            ac_status,
            a2r_status,
            records,
        };
        receipt.validate()?;
        Ok(receipt)
    }

    pub fn validate(&self) -> Result<(), String> {
        if self.format != THREE_BACKEND_RECEIPT_FORMAT {
            return Err(format!("unexpected receipt format `{}`", self.format));
        }
        let mut by_project: BTreeMap<&str, BTreeMap<&str, &BackendRunRecord>> = BTreeMap::new();
        for rec in &self.records {
            if (rec.backend == "ac" || rec.backend == "a2r") && rec.uses_av_fallback {
                return Err(format!(
                    "{}/{} used AV fallback illegally",
                    rec.project_id, rec.backend
                ));
            }
            if rec.source_hashes.is_empty() {
                return Err(format!(
                    "{}/{} has empty source_hashes",
                    rec.project_id, rec.backend
                ));
            }
            by_project
                .entry(&rec.project_id)
                .or_default()
                .insert(&rec.backend, rec);
        }
        if by_project.len() < 4 {
            return Err(format!(
                "FORGE-OUTPUTS-3/1 requires 4 projects, found {}",
                by_project.len()
            ));
        }
        let required_backends: BTreeSet<&str> = ["av", "ac", "a2r"].into_iter().collect();
        for (pid, map) in &by_project {
            let keys: BTreeSet<&str> = map.keys().copied().collect();
            if keys != required_backends {
                return Err(format!(
                    "project `{pid}` missing backends: found {keys:?}, need {required_backends:?}"
                ));
            }
            let av_hashes = &map["av"].source_hashes;
            let ac_hashes = &map["ac"].source_hashes;
            let a2r_hashes = &map["a2r"].source_hashes;
            if av_hashes != ac_hashes || av_hashes != a2r_hashes {
                return Err(format!("source hash mismatch across AV/AC/A2R for `{pid}`"));
            }
        }
        Ok(())
    }
}
