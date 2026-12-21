//! Machine-readable views of a preview, one file's analysis and the history,
//! printed by `--json` and meant for scripts and front ends.
//!
//! Every report carries [`SCHEMA_VERSION`]. Fields may be added within a
//! version; renaming or removing one bumps it. Paths are shown as UTF-8
//! (lossy for names that aren't).

use std::collections::BTreeMap;
use std::path::Path;

use serde::Serialize;

use crate::MediaKind;
use crate::history::{BatchSummary, OpRecord};
use crate::matcher::Scored;
use crate::parse::ParsedInfo;
use crate::pipeline::{Analysis, Item};
use crate::preview::{Preview, PreviewRow, RowState};
use crate::providers::{Candidate, Episode, Source};

pub const SCHEMA_VERSION: u32 = 1;

fn path(p: &Path) -> String {
    p.to_string_lossy().into_owned()
}

/// `mrn rename --json`: what would happen to every file.
#[derive(Debug, Serialize)]
pub struct PreviewReport {
    pub version: u32,
    /// `move`, `copy`, `hardlink` or `symlink`.
    pub action: String,
    pub in_place: bool,
    pub files: usize,
    pub ready: usize,
    pub skipped: usize,
    pub unmatched: usize,
    pub rows: Vec<RowReport>,
    /// Files given on the command line that aren't media.
    pub ignored: Vec<String>,
    pub warnings: Vec<String>,
}

#[derive(Debug, Serialize)]
pub struct RowReport {
    pub kind: MediaKind,
    pub source: String,
    /// Source relative to the scanned folder.
    pub from: String,
    /// Target relative to the library root (or the source folder).
    pub to: Option<String>,
    pub target: Option<String>,
    /// `ready`, `overwrite`, `skipped`, `unmatched` or `left_out`.
    pub state: &'static str,
    /// Why a row is skipped or unmatched.
    pub reason: Option<String>,
    pub sidecars: usize,
    pub matched: Option<String>,
    pub matched_id: Option<String>,
    pub score: Option<f64>,
}

impl RowReport {
    fn new(row: &PreviewRow) -> RowReport {
        let (state, reason) = match &row.state {
            RowState::Ready => ("ready", None),
            RowState::Overwrite => ("overwrite", None),
            RowState::Skipped(r) => ("skipped", Some(r.clone())),
            RowState::Unmatched(r) => ("unmatched", Some(r.clone())),
            RowState::LeftOut => ("left_out", None),
        };
        RowReport {
            kind: row.kind,
            source: path(&row.source),
            from: row.from.clone(),
            to: row.to.clone(),
            target: row.target.as_deref().map(path),
            state,
            reason,
            sidecars: row.sidecars,
            matched: row.matched.clone(),
            matched_id: row.matched_id.clone(),
            score: row.score.map(round),
        }
    }
}

impl PreviewReport {
    pub fn new(
        preview: &Preview,
        analysis: &Analysis,
        action: &str,
        ignored: &[std::path::PathBuf],
    ) -> PreviewReport {
        PreviewReport {
            version: SCHEMA_VERSION,
            action: action.to_string(),
            in_place: preview.in_place,
            files: analysis.items.len(),
            ready: preview.ready,
            skipped: preview.skipped,
            unmatched: preview.unmatched,
            rows: preview.rows.iter().map(RowReport::new).collect(),
            ignored: ignored.iter().map(|p| path(p)).collect(),
            warnings: analysis.warnings.clone(),
        }
    }
}

/// A provider entry, without the long text fields.
#[derive(Debug, Serialize)]
pub struct CandidateReport {
    pub source: Source,
    pub id: String,
    pub title: String,
    pub year: Option<u16>,
    pub english_title: Option<String>,
    pub ext_ids: BTreeMap<Source, String>,
    pub url: Option<String>,
    pub score: Option<f64>,
}

impl CandidateReport {
    pub fn new(c: &Candidate, score: Option<f64>) -> CandidateReport {
        CandidateReport {
            source: c.source(),
            id: c.id.clone(),
            title: c.title.clone(),
            year: c.year,
            english_title: c.english_title.clone(),
            ext_ids: c.ext_ids.clone(),
            url: c.url.clone(),
            score: score.map(round),
        }
    }
}

/// `mrn info --json`: what mrn reads from one file and what it matches.
#[derive(Debug, Serialize)]
pub struct InfoReport<'a> {
    pub version: u32,
    pub file: String,
    pub kind: MediaKind,
    /// True when the kind came from `--type`.
    pub kind_forced: bool,
    pub parsed: &'a ParsedInfo,
    /// Search results, best first (only when mrn searched).
    pub candidates: Vec<CandidateReport>,
    /// Error from the search, if it failed.
    pub candidates_error: Option<String>,
    #[serde(rename = "match")]
    pub matched: Option<CandidateReport>,
    pub episodes: &'a [Episode],
    pub target: Option<String>,
    /// Why there is no target.
    pub error: Option<String>,
    pub sidecars: Vec<String>,
    pub warnings: &'a [String],
}

impl<'a> InfoReport<'a> {
    pub fn new(
        item: &'a Item,
        analysis: &'a Analysis,
        kind_forced: bool,
        candidates: Result<&[Scored], String>,
    ) -> InfoReport<'a> {
        let (candidates, candidates_error) = match candidates {
            Ok(c) => (
                c.iter()
                    .map(|s| CandidateReport::new(&s.candidate, Some(s.score)))
                    .collect(),
                None,
            ),
            Err(e) => (Vec::new(), Some(e)),
        };
        InfoReport {
            version: SCHEMA_VERSION,
            file: path(&item.file.path),
            kind: item.kind,
            kind_forced,
            parsed: &item.info,
            candidates,
            candidates_error,
            matched: item
                .matched
                .as_ref()
                .map(|m| CandidateReport::new(&m.candidate, Some(m.score))),
            episodes: &item.episodes,
            target: item.target.as_deref().ok().map(path),
            error: item.target.as_ref().err().cloned(),
            sidecars: item.file.sidecars.iter().map(|(p, _)| path(p)).collect(),
            warnings: &analysis.warnings,
        }
    }
}

/// `mrn history --json`: past batches, newest first.
#[derive(Debug, Serialize)]
pub struct HistoryReport {
    pub version: u32,
    pub batches: Vec<BatchReport>,
}

impl HistoryReport {
    pub fn new(batches: &[BatchSummary]) -> HistoryReport {
        HistoryReport {
            version: SCHEMA_VERSION,
            batches: batches.iter().map(BatchReport::from).collect(),
        }
    }
}

/// `mrn history BATCH --json`: the operations of one batch, in order.
#[derive(Debug, Serialize)]
pub struct BatchOpsReport {
    pub version: u32,
    pub batch: i64,
    pub ops: Vec<OpReport>,
}

impl BatchOpsReport {
    pub fn new(batch: i64, ops: &[OpRecord]) -> BatchOpsReport {
        BatchOpsReport {
            version: SCHEMA_VERSION,
            batch,
            ops: ops.iter().map(OpReport::from).collect(),
        }
    }
}

/// One past batch.
#[derive(Debug, Serialize)]
pub struct BatchReport {
    pub id: i64,
    /// Unix seconds.
    pub created: i64,
    pub action: String,
    /// `running`, `done`, `partial` or `undone`.
    pub status: String,
    pub done: i64,
    pub failed: i64,
    /// The command line that made the batch.
    pub command: String,
}

impl From<&BatchSummary> for BatchReport {
    fn from(b: &BatchSummary) -> BatchReport {
        BatchReport {
            id: b.id,
            created: b.created,
            action: b.action.clone(),
            status: b.status.clone(),
            done: b.done,
            failed: b.failed,
            command: b.args.clone(),
        }
    }
}

/// `mrn history BATCH --json`: one operation.
#[derive(Debug, Serialize)]
pub struct OpReport {
    pub id: i64,
    /// `move`, `copy`, `hardlink`, `symlink`, `create`, `embed` or `cover`.
    pub kind: &'static str,
    pub from: Option<String>,
    pub to: String,
    /// `pending`, `done`, `failed` or `undone`.
    pub status: String,
    pub error: Option<String>,
    /// Where the file this op replaced went (in the trash).
    pub replaced: Option<String>,
}

impl From<&OpRecord> for OpReport {
    fn from(o: &OpRecord) -> OpReport {
        OpReport {
            id: o.id,
            kind: o.kind.as_str(),
            from: o.from.as_deref().map(path),
            to: path(&o.to),
            status: o.status.clone(),
            error: o.error.clone(),
            replaced: o.backup.as_deref().map(path),
        }
    }
}

/// Scores to 4 decimals, so the JSON doesn't show float noise.
fn round(x: f64) -> f64 {
    (x * 10_000.0).round() / 10_000.0
}
