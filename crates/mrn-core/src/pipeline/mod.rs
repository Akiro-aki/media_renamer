//! The end-to-end flow shared by the CLI and any future GUI:
//! [`Engine::analyze`] (parse, detect, match, format) → [`Engine::plan`]
//! (conflicts) → [`Engine::execute`] (file operations, history, extras).

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use anyhow::Result;
pub use futures::future::BoxFuture;

use crate::MediaKind;
use crate::cache::Cache;
use crate::config::{Config, Extras, ProviderOrder};
use crate::format::presets;
use crate::matcher::Scored;
use crate::ops::{self, Action, Conflict, FileOp, PlanItem, Request};
use crate::parse::ParsedInfo;
use crate::providers::http::{Http, HttpOptions};
use crate::providers::{BookDetails, Candidate, Episode, ForcedId, Issue, Providers, SeriesInfo, VolumeCovers};
use crate::scan::MediaFile;
use crate::format::Fields;

mod analyze;
mod crossref;
mod episodes;
mod execute;
mod fields;
mod search;

pub use analyze::Status;
pub use fields::build_fields;

/// Per-run options (CLI flags merged over config).
#[derive(Debug, Clone)]
pub struct Options {
    /// Force the media kind instead of detecting it.
    pub kind: Option<MediaKind>,
    /// Preset name or template.
    pub format: Option<String>,
    /// Library root; without one files are renamed in place.
    pub output: Option<PathBuf>,
    pub action: Action,
    pub conflict: Conflict,
    /// Search with this title instead of the parsed one.
    pub query: Option<String>,
    /// Skip searching and use this entry.
    pub forced_id: Option<ForcedId>,
    /// Name files from the parsed filename only.
    pub offline: bool,
    /// Ask the [`Chooser`] about uncertain matches.
    pub interactive: bool,
    pub threshold: f64,
    pub extras: Extras,
    /// Remove source folders left empty after moving.
    pub clean: bool,
    /// Search order for anime and manga, and where anime episode titles come from.
    pub providers: ProviderOrder,
    /// Decisions for single files (a front end's "match again" or an
    /// earlier pick); they apply to the file's whole group.
    pub overrides: HashMap<PathBuf, Override>,
}

/// A decision about one file's match, made before the run.
#[derive(Debug, Clone, PartialEq)]
pub enum Override {
    /// Use this entry.
    Id(ForcedId),
    /// Ask the chooser even when a match is confident.
    Ask,
}

impl Options {
    pub fn from_config(config: &Config) -> Options {
        Options {
            kind: None,
            format: None,
            output: None,
            action: config.general.action,
            conflict: config.general.conflict,
            query: None,
            forced_id: None,
            offline: false,
            interactive: true,
            threshold: config.general.threshold,
            extras: config.extras.clone(),
            clean: false,
            providers: config.providers.clone(),
            overrides: HashMap::new(),
        }
    }
}

/// The answer to an uncertain match.
#[derive(Debug, Clone, PartialEq)]
pub enum Choice {
    Pick(usize),
    Skip,
    Search(String),
}

/// An uncertain match to settle: the group's title and files, and the best
/// candidates found (at most 10, best first).
#[derive(Debug, Clone)]
pub struct ChoiceRequest {
    pub kind: MediaKind,
    pub query: String,
    pub year: Option<u16>,
    pub files: Vec<PathBuf>,
    pub candidates: Vec<Scored>,
}

/// Settles uncertain matches, e.g. by asking the user. It is async, so a
/// front end can wait for an answer without blocking a thread.
pub trait Chooser: Send {
    fn choose(&mut self, request: &ChoiceRequest) -> BoxFuture<'_, Choice>;
}

/// A chooser that skips everything uncertain.
pub struct SkipUncertain;

impl Chooser for SkipUncertain {
    fn choose(&mut self, _: &ChoiceRequest) -> BoxFuture<'_, Choice> {
        Box::pin(std::future::ready(Choice::Skip))
    }
}

#[derive(Debug, Clone)]
pub struct Match {
    pub candidate: Arc<Candidate>,
    pub score: f64,
    pub series: Option<Arc<SeriesInfo>>,
    /// Tags, creators and totals for ComicInfo (books, only with `--comicinfo`).
    pub book: Option<Arc<BookDetails>>,
    /// Volume covers (manga, only when covers are embedded or saved beside books).
    pub covers: Option<Arc<VolumeCovers>>,
}

impl Match {
    /// A match with nothing fetched for it yet.
    pub fn new(candidate: Candidate, score: f64) -> Match {
        Match {
            candidate: Arc::new(candidate),
            score,
            series: None,
            book: None,
            covers: None,
        }
    }
}

/// One analyzed file.
#[derive(Debug, Clone)]
pub struct Item {
    pub file: MediaFile,
    pub info: ParsedInfo,
    pub kind: MediaKind,
    pub matched: Option<Match>,
    /// Episodes this file contains, from the provider's episode list.
    pub episodes: Vec<Episode>,
    pub issue: Option<Issue>,
    pub fields: Fields,
    /// Full destination path, or why there is none.
    pub target: Result<PathBuf, String>,
    /// Whether the target is inside a library root (folder layout applies).
    pub organized: bool,
    /// The library root used, if any.
    pub output_root: Option<PathBuf>,
}

#[derive(Debug, Default)]
pub struct Analysis {
    pub items: Vec<Item>,
    pub warnings: Vec<String>,
}

/// Progress reported while executing a plan.
pub enum ExecEvent<'a> {
    Done { op: &'a FileOp },
    Failed { op: &'a FileOp, error: String },
    Extra { path: &'a Path },
    Warning(String),
}

#[derive(Debug, Default)]
pub struct ExecReport {
    pub batch: i64,
    pub done: usize,
    pub failed: usize,
    pub extras: usize,
}


pub struct Engine {
    pub config: Config,
    pub providers: Providers,
    pub http: Arc<Http>,
}

impl Engine {
    /// Build an engine with the on-disk cache (unless `use_cache` is false).
    pub fn new(config: Config, use_cache: bool, refresh: bool) -> Result<Engine> {
        let cache = if use_cache {
            match Cache::default_path().and_then(|p| Cache::open(&p)) {
                Ok(c) => Some(Arc::new(c)),
                Err(e) => {
                    tracing::warn!("cache disabled: {e:#}");
                    None
                }
            }
        } else {
            None
        };
        let http = Arc::new(Http::new(HttpOptions {
            cache,
            ttl: Duration::from_secs(config.general.cache_ttl_hours * 3600),
            refresh,
        })?);
        let providers = Providers::new(&config, http.clone());
        Ok(Engine {
            config,
            providers,
            http,
        })
    }

    pub fn with_providers(config: Config, providers: Providers, http: Arc<Http>) -> Engine {
        Engine {
            config,
            providers,
            http,
        }
    }

    /// Ranked candidates for a title across all providers (for `mrn info`).
    pub async fn candidates(
        &self,
        kind: MediaKind,
        query: &str,
        year: Option<u16>,
        opts: &Options,
    ) -> Result<Vec<Scored>> {
        Ok(self
            .search(kind, query, year, f64::INFINITY, &opts.providers)
            .await?
            .candidates)
    }

    pub async fn lookup(&self, forced: &ForcedId, kind: MediaKind) -> Result<Candidate> {
        self.providers
            .by_source(forced.source)?
            .lookup(&forced.id, kind)
            .await
    }
    /// The naming preset in effect: `--format` if it names one, else the config's.
    fn preset<'a>(&'a self, opts: &'a Options) -> &'a str {
        opts.format
            .as_deref()
            .filter(|f| presets::PRESETS.contains(f))
            .unwrap_or(&self.config.general.preset)
    }

    /// Book covers go beside each book (`<stem>.<ext>`) for Komga, which reads
    /// them. Kavita would list them as extra chapters, so only with `komga`.
    fn book_sidecars(&self, opts: &Options) -> bool {
        opts.extras.artwork && self.preset(opts) == "komga"
    }

    fn wants_book_covers(&self, opts: &Options) -> bool {
        opts.extras.embed_cover || self.book_sidecars(opts)
    }

    /// Resolve target conflicts for every named item.
    pub fn plan(&self, analysis: &Analysis, opts: &Options) -> Vec<PlanItem> {
        self.plan_excluding(analysis, opts, &HashSet::new())
    }

    /// Like [`Engine::plan`], without the items (indexes into
    /// [`Analysis::items`]) the user left out. They are left out before
    /// conflicts are resolved, so the files they would have moved stay put.
    pub fn plan_excluding(&self, analysis: &Analysis, opts: &Options, left_out: &HashSet<usize>) -> Vec<PlanItem> {
        let requests = analysis
            .items
            .iter()
            .enumerate()
            .filter(|(i, _)| !left_out.contains(i))
            .filter_map(|(i, item)| {
                let to = item.target.as_ref().ok()?;
                Some(Request {
                    tag: i,
                    from: item.file.path.clone(),
                    to: to.clone(),
                    sidecars: item.file.sidecars.clone(),
                })
            })
            .collect();
        ops::build_plan(requests, opts.conflict, opts.action)
    }

}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::history::History;

    fn assert_send<T: Send>(_: &T) {}

    /// Front ends can run a whole job as a task on a multi-threaded runtime.
    #[allow(dead_code)]
    fn jobs_are_send(
        engine: &Engine,
        opts: &Options,
        chooser: &mut dyn Chooser,
        history: &History,
        analysis: &Analysis,
        plan: &[PlanItem],
    ) {
        let status = |_: &str| {};
        assert_send(&engine.analyze(Vec::new(), opts, chooser, &status));
        assert_send(&engine.execute(analysis, plan, opts, history, "", &mut |_| {}));
    }
}
