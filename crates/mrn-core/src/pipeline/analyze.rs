//! [`Engine::analyze`] as a series of named stages over one [`Run`]:
//! parse and group → search → resolve → episodes → issues → book details →
//! covers → name. Each stage reads what the earlier ones left in the run.

use std::collections::btree_map::Entry;
use std::collections::{BTreeMap, HashMap};
use std::future::Future;
use std::sync::Arc;

use anyhow::Result;
use futures::StreamExt;

use super::episodes::find_episodes;
use super::fields::{build_fields, render_target};
use super::search::{Group, GroupState, SearchNeedsChoice};
use super::{Analysis, ChoiceRequest, Chooser, Engine, Item, Match, Options, Override};
use crate::MediaKind;
use crate::detect::{detect, resolve_book_numbers};
use crate::format::Formatter;
use crate::matcher::normalize;
use crate::parse::{ParsedInfo, parse_path};
use crate::providers::{Candidate, Issue};
use crate::scan::MediaFile;

/// Reports what the analysis is doing ("Looking up 3 title(s)…").
pub type Status<'a> = &'a (dyn Fn(&str) + Sync);

impl Engine {
    /// Parse, match and name every file.
    pub async fn analyze(
        &self,
        files: Vec<MediaFile>,
        opts: &Options,
        chooser: &mut dyn Chooser,
        status: Status<'_>,
    ) -> Result<Analysis> {
        let mut run = Run::new(self, opts, status, files);
        let searched = run.search().await;
        run.resolve(searched, chooser).await;
        run.episodes().await;
        let formatters = run.formatters()?;
        run.issues(&formatters).await;
        run.book_details().await;
        run.covers().await;
        Ok(run.name(&formatters))
    }
}

/// One file after parsing and detection.
struct Parsed {
    file: MediaFile,
    info: ParsedInfo,
    kind: MediaKind,
}

/// The state of one analysis, filled in stage by stage.
struct Run<'a> {
    engine: &'a Engine,
    opts: &'a Options,
    status: Status<'a>,
    concurrency: usize,
    files: Vec<Parsed>,
    groups: Vec<Group>,
    /// Each file's group; `None` when no title could be read.
    group_of: Vec<Option<usize>>,
    /// One per group, set by [`Run::resolve`].
    states: Vec<GroupState>,
    /// Comic issues by file index.
    issues: HashMap<usize, Issue>,
    warnings: Vec<String>,
}

type Searched = Vec<Result<GroupState, SearchNeedsChoice>>;

impl<'a> Run<'a> {
    /// Parse and detect every file, then group files that share a title so
    /// each title is looked up once.
    fn new(engine: &'a Engine, opts: &'a Options, status: Status<'a>, files: Vec<MediaFile>) -> Run<'a> {
        let files: Vec<Parsed> = files
            .into_iter()
            .map(|file| {
                let mut info = parse_path(&file.path);
                let kind = opts.kind.unwrap_or_else(|| detect(&info));
                resolve_book_numbers(&mut info, kind);
                Parsed { file, info, kind }
            })
            .collect();
        let keys: Vec<Option<GroupKey>> = files
            .iter()
            .map(|p| {
                let query = opts.query.clone().or_else(|| p.info.title.clone())?;
                Some(GroupKey {
                    kind: p.kind,
                    query,
                    year: p.info.year,
                })
            })
            .collect();
        let (mut groups, group_of) = group(&keys);
        for g in &mut groups {
            for &i in &g.members {
                match opts.overrides.get(&files[i].file.path) {
                    Some(Override::Id(id)) if g.forced.is_none() => g.forced = Some(id.clone()),
                    Some(Override::Ask) => g.ask = true,
                    _ => {}
                }
            }
        }
        Run {
            engine,
            opts,
            status,
            concurrency: engine.config.general.concurrency.max(1),
            files,
            groups,
            group_of,
            states: Vec::new(),
            issues: HashMap::new(),
            warnings: Vec::new(),
        }
    }

    fn status(&self, message: &str) {
        (self.status)(message);
    }

    /// Run `job` for every item, `concurrency` at a time; results in any order.
    async fn concurrently<T, R, F>(&self, jobs: Vec<T>, job: impl Fn(T) -> F) -> Vec<R>
    where
        F: Future<Output = R>,
    {
        futures::stream::iter(jobs.into_iter().map(job))
            .buffer_unordered(self.concurrency)
            .collect()
            .await
    }

    /// Matched groups that pass `filter`, with their candidate.
    fn matched_groups(&self, filter: impl Fn(&Group) -> bool) -> Vec<(usize, Arc<Candidate>)> {
        self.groups
            .iter()
            .enumerate()
            .filter_map(|(gi, g)| match &self.states[gi] {
                GroupState::Matched(m) if filter(g) => Some((gi, m.candidate.clone())),
                _ => None,
            })
            .collect()
    }

    fn matched_mut(&mut self, gi: usize) -> Option<&mut Match> {
        match &mut self.states[gi] {
            GroupState::Matched(m) => Some(m),
            _ => None,
        }
    }

    fn infos(&self, g: &Group) -> Vec<ParsedInfo> {
        g.members.iter().map(|&i| self.files[i].info.clone()).collect()
    }

    /// Search every group concurrently, in group order.
    async fn search(&self) -> Searched {
        if !self.opts.offline && !self.groups.is_empty() {
            self.status(&format!("Looking up {} title(s)…", self.groups.len()));
        }
        let (engine, opts, groups) = (self.engine, self.opts, &self.groups);
        let jobs: Vec<usize> = (0..groups.len()).collect();
        let mut outcomes = self
            .concurrently(jobs, |gi| async move { (gi, engine.search_group(&groups[gi], opts).await) })
            .await;
        outcomes.sort_by_key(|(gi, _)| *gi);
        outcomes.into_iter().map(|(_, o)| o).collect()
    }

    /// Settle uncertain matches one at a time; this may ask the user.
    async fn resolve(&mut self, searched: Searched, chooser: &mut dyn Chooser) {
        for (gi, outcome) in searched.into_iter().enumerate() {
            let state = match outcome {
                Ok(state) => state,
                Err(SearchNeedsChoice::Warn(msg, state)) => {
                    self.warnings.push(msg);
                    state
                }
                Err(SearchNeedsChoice::Ask(candidates)) => {
                    let g = &self.groups[gi];
                    let request = ChoiceRequest {
                        kind: g.kind,
                        query: g.query.clone(),
                        year: g.year,
                        files: g.members.iter().map(|&i| self.files[i].file.path.clone()).collect(),
                        candidates,
                    };
                    self.engine.resolve(request, self.opts, chooser).await
                }
            };
            self.states.push(state);
        }
    }

    /// Episode lists for matched TV and anime.
    async fn episodes(&mut self) {
        let jobs: Vec<(usize, MediaKind, Arc<Candidate>, Vec<ParsedInfo>)> = self
            .matched_groups(|g| g.kind.is_video() && g.kind != MediaKind::Movie)
            .into_iter()
            .map(|(gi, c)| {
                let g = &self.groups[gi];
                (gi, g.kind, c, self.infos(g))
            })
            .collect();
        if jobs.is_empty() {
            return;
        }
        self.status("Fetching episode lists…");
        let (engine, sources) = (self.engine, &self.opts.providers.anime_episodes);
        let results = self
            .concurrently(jobs, |(gi, kind, c, infos)| async move {
                (gi, engine.series_for(kind, &c, sources, &infos).await)
            })
            .await;
        for (gi, result) in results {
            match result {
                Ok(Some(mut s)) => {
                    for note in std::mem::take(&mut s.notes) {
                        if !self.warnings.contains(&note) {
                            self.warnings.push(note);
                        }
                    }
                    if let Some(m) = self.matched_mut(gi) {
                        m.series = Some(Arc::new(s));
                    }
                }
                Ok(None) => {}
                Err(e) => {
                    let w = format!("could not fetch episodes for '{}': {e:#}", self.groups[gi].query);
                    self.warnings.push(w);
                }
            }
        }
    }

    /// One formatter per kind present. A bad template fails the whole run.
    fn formatters(&self) -> Result<BTreeMap<MediaKind, Formatter>> {
        let mut formatters = BTreeMap::new();
        for p in &self.files {
            if let Entry::Vacant(e) = formatters.entry(p.kind) {
                e.insert(Formatter::for_kind(p.kind, self.opts.format.as_deref(), &self.engine.config)?);
            }
        }
        Ok(formatters)
    }

    /// Comic issue titles and covers, only when something uses them.
    async fn issues(&mut self, formatters: &BTreeMap<MediaKind, Formatter>) {
        let wanted = self.opts.extras.comicinfo
            || self.engine.wants_book_covers(self.opts)
            || formatters
                .get(&MediaKind::Comic)
                .is_some_and(|f| f.uses_field("t"));
        if !wanted {
            return;
        }
        let jobs: Vec<(usize, Arc<Candidate>, f64)> = self
            .files
            .iter()
            .enumerate()
            .filter_map(|(i, p)| {
                let gi = self.group_of[i]?;
                match (&self.states[gi], p.kind, p.info.issue) {
                    (GroupState::Matched(m), MediaKind::Comic, Some(n)) => Some((i, m.candidate.clone(), n)),
                    _ => None,
                }
            })
            .collect();
        if jobs.is_empty() {
            return;
        }
        self.status(&format!("Fetching {} issue(s)…", jobs.len()));
        let engine = self.engine;
        let results = self
            .concurrently(jobs, |(i, c, n)| async move {
                let r = match engine.providers.by_source(c.source()) {
                    Ok(p) => p.issue(&c, n).await,
                    Err(e) => Err(e),
                };
                (i, r)
            })
            .await;
        for (i, r) in results {
            match r {
                Ok(Some(issue)) => {
                    self.issues.insert(i, issue);
                }
                Ok(None) => {}
                Err(e) => self.warnings.push(format!("issue lookup failed: {e:#}")),
            }
        }
    }

    /// Tags, creators and totals for ComicInfo, once per book series.
    async fn book_details(&mut self) {
        if !self.opts.extras.comicinfo {
            return;
        }
        let jobs = self.matched_groups(|g| g.kind.is_book());
        if jobs.is_empty() {
            return;
        }
        self.status("Fetching series details…");
        let engine = self.engine;
        let results = self
            .concurrently(jobs, |(gi, c)| async move {
                let r = match engine.providers.by_source(c.source()) {
                    Ok(p) => p.book_details(&c).await,
                    Err(e) => Err(e),
                };
                (gi, r)
            })
            .await;
        for (gi, r) in results {
            match r {
                Ok(d) => {
                    if let Some(m) = self.matched_mut(gi) {
                        m.book = Some(Arc::new(d));
                    }
                }
                Err(e) => {
                    let w = format!("could not fetch series details for '{}': {e:#}", self.groups[gi].query);
                    self.warnings.push(w);
                }
            }
        }
    }

    /// Volume covers for manga, once per series.
    async fn covers(&mut self) {
        if !self.engine.wants_book_covers(self.opts) {
            return;
        }
        let jobs: Vec<(usize, Arc<Candidate>, bool)> = self
            .matched_groups(|g| g.kind == MediaKind::Manga)
            .into_iter()
            .map(|(gi, c)| {
                let chapters = self.groups[gi].members.iter().any(|&i| {
                    let info = &self.files[i].info;
                    info.volume.is_none() && info.chapter.is_some()
                });
                (gi, c, chapters)
            })
            .collect();
        if jobs.is_empty() {
            return;
        }
        self.status("Fetching volume covers…");
        let engine = self.engine;
        let results = self
            .concurrently(jobs, |(gi, c, chapters)| async move {
                (gi, engine.manga_covers(&c, chapters).await)
            })
            .await;
        for (gi, r) in results {
            match r {
                Ok(Some(c)) => {
                    if let Some(m) = self.matched_mut(gi) {
                        m.covers = Some(Arc::new(c));
                    }
                }
                Ok(None) => tracing::info!("no volume covers found for '{}'", self.groups[gi].query),
                Err(e) => {
                    let w = format!("could not fetch volume covers for '{}': {e:#}", self.groups[gi].query);
                    self.warnings.push(w);
                }
            }
        }
    }

    /// Fields and a target path for every file.
    fn name(mut self, formatters: &BTreeMap<MediaKind, Formatter>) -> Analysis {
        let mut items = Vec::with_capacity(self.files.len());
        for (i, Parsed { file, info, kind }) in std::mem::take(&mut self.files).into_iter().enumerate() {
            let (matched, error) = match self.group_of[i].map(|gi| &self.states[gi]) {
                None => (None, Some("could not read a title from the file name".to_string())),
                Some(GroupState::Matched(m)) => (Some(m.clone()), None),
                Some(GroupState::Local) => (None, None),
                Some(GroupState::Failed(e)) => (None, Some(e.clone())),
            };
            let episodes = matched
                .as_ref()
                .and_then(|m| m.series.as_deref())
                .map(|s| find_episodes(s, &info))
                .unwrap_or_default();
            let issue = self.issues.remove(&i);
            let fields = build_fields(&file, &info, kind, matched.as_ref(), &episodes, issue.as_ref());
            let root = self
                .opts
                .output
                .clone()
                .or_else(|| self.engine.config.output.get(kind).cloned());
            let target = match error {
                Some(e) => Err(e),
                None => render_target(&formatters[&kind], &fields, &file.path, root.as_deref())
                    .map_err(|e| format!("{e:#}")),
            };
            items.push(Item {
                file,
                info,
                kind,
                matched,
                episodes,
                issue,
                fields,
                target,
                organized: root.is_some(),
                output_root: root,
            });
        }
        Analysis {
            items,
            warnings: self.warnings,
        }
    }
}

/// What a file is looked up by.
struct GroupKey {
    kind: MediaKind,
    query: String,
    year: Option<u16>,
}

/// Group files by kind, normalized title and year. A series' files without
/// a year join its only dated group ("Show S01E01" with "Show (2019) S01E02"),
/// so the series is looked up, and maybe asked about, once. Movies keep
/// apart: an undated title may be another film of the same name.
fn group(keys: &[Option<GroupKey>]) -> (Vec<Group>, Vec<Option<usize>>) {
    let mut groups: Vec<Group> = Vec::new();
    let mut index: HashMap<(MediaKind, String, Option<u16>), usize> = HashMap::new();
    let mut group_of = Vec::with_capacity(keys.len());

    // Series titles that appear with exactly one year.
    let mut years: HashMap<(MediaKind, String), Option<u16>> = HashMap::new();
    for k in keys.iter().flatten() {
        if let Some(y) = k.year {
            years
                .entry((k.kind, normalize(&k.query)))
                .and_modify(|seen| {
                    if *seen != Some(y) {
                        *seen = None;
                    }
                })
                .or_insert(Some(y));
        }
    }

    for key in keys {
        let Some(k) = key else {
            group_of.push(None);
            continue;
        };
        let title = normalize(&k.query);
        let year = match k.year {
            None if k.kind != MediaKind::Movie => years.get(&(k.kind, title.clone())).copied().flatten(),
            y => y,
        };
        let gi = *index.entry((k.kind, title, year)).or_insert_with(|| {
            groups.push(Group {
                kind: k.kind,
                query: k.query.clone(),
                year,
                members: Vec::new(),
                forced: None,
                ask: false,
            });
            groups.len() - 1
        });
        groups[gi].members.push(group_of.len());
        group_of.push(Some(gi));
    }
    (groups, group_of)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn key(kind: MediaKind, query: &str, year: Option<u16>) -> Option<GroupKey> {
        Some(GroupKey {
            kind,
            query: query.into(),
            year,
        })
    }

    #[test]
    fn undated_series_files_join_the_dated_group() {
        let keys = [
            key(MediaKind::Tv, "Doctor Who", Some(2005)),
            key(MediaKind::Tv, "doctor who", None),
            key(MediaKind::Movie, "Dune", Some(2021)),
            key(MediaKind::Movie, "Dune", None),
            None,
        ];
        let (groups, group_of) = group(&keys);
        assert_eq!(group_of, vec![Some(0), Some(0), Some(1), Some(2), None]);
        assert_eq!(groups[0].members, vec![0, 1]);
        assert_eq!(groups[0].year, Some(2005));
        // Movies stay apart.
        assert_eq!(groups[2].year, None);
    }

    #[test]
    fn two_years_keep_undated_files_apart() {
        let keys = [
            key(MediaKind::Comic, "Batman", Some(2011)),
            key(MediaKind::Comic, "Batman", Some(2016)),
            key(MediaKind::Comic, "Batman", None),
        ];
        let (groups, group_of) = group(&keys);
        assert_eq!(groups.len(), 3);
        assert_eq!(group_of, vec![Some(0), Some(1), Some(2)]);
    }
}
