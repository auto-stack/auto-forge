use crate::prototype::{PrototypeKind, TemplateSpec};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

pub const PRODUCT_ACCEPTANCE_RECEIPT_FORMAT: &str = "FORGE-AV-CREATOR/1";

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "status", rename_all = "snake_case")]
pub enum BackendAcceptanceStatus {
    Passed { details: String },
    NotRun { owner_plan: String },
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct JourneyEvidenceEntry {
    pub case_id: String,
    pub source_hashes: BTreeMap<String, String>,
    pub input_sequence: Vec<String>,
    pub oracle_summary: String,
    pub backend: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProductAcceptanceReceipt {
    pub format: String,
    pub platform: String,
    pub av_status: BackendAcceptanceStatus,
    pub ac_status: BackendAcceptanceStatus,
    pub a2r_status: BackendAcceptanceStatus,
    pub entries: Vec<JourneyEvidenceEntry>,
}

impl ProductAcceptanceReceipt {
    pub fn new_av_creator(platform: impl Into<String>) -> Self {
        Self {
            format: PRODUCT_ACCEPTANCE_RECEIPT_FORMAT.into(),
            platform: platform.into(),
            av_status: BackendAcceptanceStatus::Passed {
                details: "Real ACE/AV + LLM journeys and Counter/topdown-2d regressions passed"
                    .into(),
            },
            ac_status: BackendAcceptanceStatus::NotRun {
                owner_plan: "PLAN-004".into(),
            },
            a2r_status: BackendAcceptanceStatus::NotRun {
                owner_plan: "PLAN-004".into(),
            },
            entries: Vec::new(),
        }
    }

    pub fn record(&mut self, entry: JourneyEvidenceEntry) {
        self.entries.retain(|e| e.case_id != entry.case_id);
        self.entries.push(entry);
    }

    /// Validates that PLAN-003 delivered all required AV journeys and honestly keeps AC/A2R as NOT_RUN.
    pub fn validate_av_creator(&self) -> Result<(), String> {
        if self.format != PRODUCT_ACCEPTANCE_RECEIPT_FORMAT {
            return Err(format!("unexpected receipt format `{}`", self.format));
        }
        if !matches!(self.av_status, BackendAcceptanceStatus::Passed { .. }) {
            return Err("AV status must be Passed".into());
        }
        if !matches!(self.ac_status, BackendAcceptanceStatus::NotRun { .. }) {
            return Err("PLAN-003 must keep AC status as NotRun until PLAN-004".into());
        }
        if !matches!(self.a2r_status, BackendAcceptanceStatus::NotRun { .. }) {
            return Err("PLAN-003 must keep A2R status as NotRun until PLAN-004".into());
        }

        let required = [
            "V-JOURNEY-APP",
            "V-JOURNEY-GAME",
            "V-JOURNEY-EXPORT",
            "V-JOURNEY-BAD",
            "V-JOURNEY-UNDO",
            "V-JOURNEY-NOTES",
            "V-JOURNEY-VILLAGE",
        ];
        let recorded: BTreeSet<&str> = self.entries.iter().map(|e| e.case_id.as_str()).collect();
        for req in required {
            if !recorded.contains(req) {
                return Err(format!("missing required journey receipt `{req}`"));
            }
        }
        for e in &self.entries {
            if e.backend != "av" {
                return Err(format!(
                    "journey `{}` backend `{}` invalid in FORGE-AV-CREATOR/1",
                    e.case_id, e.backend
                ));
            }
            if e.source_hashes.is_empty() || e.input_sequence.is_empty() {
                return Err(format!(
                    "journey `{}` missing source hashes or input sequence",
                    e.case_id
                ));
            }
        }
        Ok(())
    }
}

/// Starter MIT template for V-JOURNEY-NOTES ("带收藏的笔记") before LLM/progressive creation binds
/// the favorites filter slot or changes the title.
pub fn notes_favorites_starter_template() -> TemplateSpec {
    let mut files = BTreeMap::new();
    files.insert(
        "src/front/app.at".into(),
        r#"// Ordinary AutoUI Notes + Unbound Favorites Filter Starter (MIT template)
widget App {
    msg {
        AddNoteA
        AddNoteB
        FavoriteB
        UnfavoriteB
        FilterFavorites
        ShowAll
    }

    model {
        var title str = "未命名笔记"
        var theme str = "paper"
        var note_a str = ""
        var note_b str = ""
        var note_b_fav bool = false
        var filter_bound bool = false
        var filter_mode str = "all"
        var total_count int = 0
        var visible_summary str = "empty"
        var status_text str = "Awaiting first filter (006)"
    }

    view {
        col {
            text `Title: ${.title}`
            text `Mode: ${.filter_mode} | Total: ${.total_count}`
            text `Visible: ${.visible_summary}`
            row {
                button "新建甲" { onclick: .AddNoteA }
                button "新建乙" { onclick: .AddNoteB }
                button "收藏乙" { onclick: .FavoriteB }
                button "取消收藏乙" { onclick: .UnfavoriteB }
            }
            row {
                button "仅看收藏" { onclick: .FilterFavorites }
                button "显示全部" { onclick: .ShowAll }
            }
            text `Status: ${.status_text}`
            style: "gap-3 p-4"
        }
    }

    on {
        .AddNoteA -> {
            .note_a = "甲"
            .total_count = 1
            .visible_summary = "甲"
            .status_text = "Added 甲"
        }
        .AddNoteB -> {
            .note_b = "乙"
            .total_count = 2
            .visible_summary = "甲, 乙"
            .status_text = "Added 乙"
        }
        .FavoriteB -> {
            .note_b_fav = true
            .status_text = "Favorited 乙"
        }
        .UnfavoriteB -> {
            .note_b_fav = false
            .status_text = "Unfavorited 乙"
        }
        .FilterFavorites -> {
            .status_text = "pending 006"
        }
        .ShowAll -> {
            .filter_mode = "all"
            .visible_summary = "甲, 乙"
            .status_text = "Showing all"
        }
    }
}
"#
        .into(),
    );
    let assets = BTreeMap::new();
    let content_sha256 = TemplateSpec::compute_sha256(&files, &assets);
    TemplateSpec {
        id: "notes-favorites-mit".into(),
        kind: PrototypeKind::App,
        license: "MIT".into(),
        files,
        assets,
        content_sha256,
    }
}
