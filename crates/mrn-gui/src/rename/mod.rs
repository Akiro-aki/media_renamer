//! The Rename screen: sources, options, preview table, match picker, apply.
//! State lives here; [`update`] changes it and [`view`] draws it.

mod update;
mod view;

use std::collections::{HashMap, HashSet};
use std::fmt;
use std::path::PathBuf;
use std::sync::Arc;

use mrn_core::MediaKind;
use mrn_core::config::{Config, EpisodeOrder, TitlePreference, expand_tilde};
use mrn_core::format::presets::PRESETS;
use mrn_core::history::History;
use mrn_core::ops::{Action, Conflict};
use mrn_core::pipeline::Override;
use mrn_core::preview::Preview;

use crate::saved::Saved;
use crate::worker::{Event, Finished, Job, LogKind, Prompt, Request};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct KindOpt(pub Option<MediaKind>);

pub const KINDS: [KindOpt; 6] = [
    KindOpt(None),
    KindOpt(Some(MediaKind::Movie)),
    KindOpt(Some(MediaKind::Tv)),
    KindOpt(Some(MediaKind::Anime)),
    KindOpt(Some(MediaKind::Comic)),
    KindOpt(Some(MediaKind::Manga)),
];

impl fmt::Display for KindOpt {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self.0 {
            None => "Detect",
            Some(k) => kind_label(k),
        })
    }
}

pub fn kind_label(k: MediaKind) -> &'static str {
    match k {
        MediaKind::Movie => "Movie",
        MediaKind::Tv => "TV",
        MediaKind::Anime => "Anime",
        MediaKind::Comic => "Comic",
        MediaKind::Manga => "Manga",
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ActionOpt(pub Action);

pub const ACTIONS: [ActionOpt; 4] = [
    ActionOpt(Action::Move),
    ActionOpt(Action::Copy),
    ActionOpt(Action::Hardlink),
    ActionOpt(Action::Symlink),
];

impl fmt::Display for ActionOpt {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self.0 {
            Action::Move => "Move or rename",
            Action::Copy => "Copy",
            Action::Hardlink => "Hard link",
            Action::Symlink => "Symbolic link",
        })
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ConflictOpt(pub Conflict);

pub const CONFLICTS: [ConflictOpt; 3] = [
    ConflictOpt(Conflict::Skip),
    ConflictOpt(Conflict::Index),
    ConflictOpt(Conflict::Override),
];

impl fmt::Display for ConflictOpt {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self.0 {
            Conflict::Skip => "Skip the file",
            Conflict::Index => "Add a number",
            Conflict::Override => "Replace it",
        })
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct OrderOpt(pub EpisodeOrder);

pub const ORDERS: [OrderOpt; 3] = [
    OrderOpt(EpisodeOrder::Aired),
    OrderOpt(EpisodeOrder::Dvd),
    OrderOpt(EpisodeOrder::Absolute),
];

impl fmt::Display for OrderOpt {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self.0 {
            EpisodeOrder::Aired => "As aired",
            EpisodeOrder::Dvd => "DVD",
            EpisodeOrder::Absolute => "Absolute",
        })
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TitleOpt(pub TitlePreference);

pub const TITLES: [TitleOpt; 3] = [
    TitleOpt(TitlePreference::Romaji),
    TitleOpt(TitlePreference::English),
    TitleOpt(TitlePreference::Native),
];

impl fmt::Display for TitleOpt {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self.0 {
            TitlePreference::Romaji => "Romaji",
            TitlePreference::English => "English",
            TitlePreference::Native => "Native",
        })
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FormatOpt {
    Config,
    Preset(&'static str),
    Custom,
}

impl FormatOpt {
    fn saved(&self) -> Option<String> {
        match self {
            FormatOpt::Config => None,
            FormatOpt::Preset(p) => Some(p.to_string()),
            FormatOpt::Custom => Some("custom".into()),
        }
    }

    fn from_saved(s: Option<&str>) -> FormatOpt {
        match s {
            None => FormatOpt::Config,
            Some("custom") => FormatOpt::Custom,
            Some(p) => PRESETS
                .iter()
                .find(|x| **x == p)
                .map_or(FormatOpt::Config, |x| FormatOpt::Preset(x)),
        }
    }
}

impl fmt::Display for FormatOpt {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            FormatOpt::Config => f.write_str("From settings"),
            FormatOpt::Preset(p) => f.write_str(&capitalize(p)),
            FormatOpt::Custom => f.write_str("Custom template"),
        }
    }
}

pub fn capitalize(s: &str) -> String {
    let mut c = s.chars();
    match c.next() {
        Some(first) => first.to_uppercase().chain(c).collect(),
        None => String::new(),
    }
}

#[derive(Debug, Clone, Copy)]
pub enum Flag {
    Recursive,
    Offline,
    Nfo,
    Artwork,
    ComicInfo,
    EmbedCover,
    Clean,
}

#[derive(Debug, Clone)]
pub enum Msg {
    AddFiles,
    AddFolder,
    Picked(Vec<PathBuf>),
    RemoveSource(usize),
    ClearSources,
    BrowseOutput,
    OutputPicked(Option<PathBuf>),
    OutputChanged(String),
    Kind(KindOpt),
    Format(FormatOpt),
    Template(String),
    Action(ActionOpt),
    Conflict(ConflictOpt),
    Order(OrderOpt),
    Title(TitleOpt),
    Toggle(Flag, bool),
    ShowOptions(bool),
    Preview,
    Apply,
    Cancel,
    StartOver,
    Worker(u64, Event),
    /// Include (true) or leave out a row, by analysis item.
    Include(usize, bool),
    IncludeAll(bool),
    /// Look this file's match up again and ask.
    MatchAgain(usize),
    Pick(usize),
    SearchText(String),
    Search,
    Skip,
    Undo(i64),
    Undone(Result<String, String>),
    Stored,
}

pub enum Phase {
    Idle,
    Analyzing,
    Previewed(Arc<Preview>),
    Applying(Arc<Preview>),
    Done(Finished),
}

pub struct State {
    sources: Vec<PathBuf>,
    output: String,
    kind: KindOpt,
    format: FormatOpt,
    formats: Vec<FormatOpt>,
    template: String,
    action: ActionOpt,
    conflict: ConflictOpt,
    order: OrderOpt,
    title: TitleOpt,
    recursive: bool,
    offline: bool,
    nfo: bool,
    artwork: bool,
    comicinfo: bool,
    embed_cover: bool,
    clean: bool,
    /// Options are shown in full (else as one summary line after a preview).
    options_open: bool,

    phase: Phase,
    job: Option<Job>,
    job_id: u64,
    status: String,
    error: Option<String>,
    warnings: Vec<String>,
    prompt: Option<Arc<Prompt>>,
    search: String,
    /// Picks and "match again" requests, kept across previews of the same sources.
    overrides: HashMap<PathBuf, Override>,
    /// Rows the user left out, by analysis item.
    left_out: HashSet<usize>,
    progress: (usize, usize, String),
    log: Vec<(LogKind, String)>,
    undo_message: Option<Result<String, String>>,
}

impl State {
    /// Start from the saved options; `sources` (from the command line) win
    /// over the saved ones when given.
    pub fn new(saved: Saved, sources: Vec<PathBuf>) -> State {
        let config = Config::load(None).unwrap_or_default();
        let mut formats = vec![FormatOpt::Config];
        formats.extend(PRESETS.iter().map(|p| FormatOpt::Preset(p)));
        formats.push(FormatOpt::Custom);
        State {
            sources: if sources.is_empty() { saved.sources } else { sources },
            output: saved.output,
            kind: KindOpt(saved.kind),
            format: FormatOpt::from_saved(saved.format.as_deref()),
            formats,
            template: saved.template,
            action: ActionOpt(saved.action.unwrap_or(config.general.action)),
            conflict: ConflictOpt(saved.conflict.unwrap_or(config.general.conflict)),
            order: OrderOpt(saved.order.unwrap_or(config.general.episode_order)),
            title: TitleOpt(saved.title.unwrap_or(config.general.anime_title)),
            recursive: saved.recursive,
            offline: saved.offline,
            nfo: saved.nfo.unwrap_or(config.extras.nfo),
            artwork: saved.artwork.unwrap_or(config.extras.artwork),
            comicinfo: saved.comicinfo.unwrap_or(config.extras.comicinfo),
            embed_cover: saved.embed_cover.unwrap_or(config.extras.embed_cover),
            clean: saved.clean,
            options_open: true,
            phase: Phase::Idle,
            job: None,
            job_id: 0,
            status: String::new(),
            error: None,
            warnings: Vec::new(),
            prompt: None,
            search: String::new(),
            overrides: HashMap::new(),
            left_out: HashSet::new(),
            progress: (0, 0, String::new()),
            log: Vec::new(),
            undo_message: None,
        }
    }

    /// What to remember for next time.
    fn saved(&self) -> Saved {
        Saved {
            sources: self.sources.clone(),
            output: self.output.clone(),
            kind: self.kind.0,
            format: self.format.saved(),
            template: self.template.clone(),
            action: Some(self.action.0),
            conflict: Some(self.conflict.0),
            recursive: self.recursive,
            offline: self.offline,
            nfo: Some(self.nfo),
            artwork: Some(self.artwork),
            comicinfo: Some(self.comicinfo),
            embed_cover: Some(self.embed_cover),
            clean: self.clean,
            order: Some(self.order.0),
            title: Some(self.title.0),
        }
    }

    fn busy(&self) -> bool {
        matches!(self.phase, Phase::Analyzing | Phase::Applying(_))
    }

    /// Options changed: an existing preview no longer matches them.
    fn invalidate(&mut self) {
        if matches!(self.phase, Phase::Analyzing | Phase::Previewed(_) | Phase::Done(_)) {
            self.reset();
        }
    }

    fn reset(&mut self) {
        self.job = None;
        self.phase = Phase::Idle;
        self.prompt = None;
        self.status.clear();
        self.error = None;
        self.warnings.clear();
        self.left_out.clear();
        self.log.clear();
        self.undo_message = None;
        self.options_open = true;
    }

    fn request(&self) -> Request {
        let format = match &self.format {
            FormatOpt::Config => None,
            FormatOpt::Preset(p) => Some(p.to_string()),
            FormatOpt::Custom => Some(self.template.trim().to_string()).filter(|t| !t.is_empty()),
        };
        let output = self.output.trim();
        Request {
            paths: self.sources.clone(),
            recursive: self.recursive,
            kind: self.kind.0,
            format,
            output: (!output.is_empty()).then(|| expand_tilde(std::path::Path::new(output))),
            action: self.action.0,
            conflict: self.conflict.0,
            offline: self.offline,
            nfo: self.nfo,
            artwork: self.artwork,
            comicinfo: self.comicinfo,
            embed_cover: self.embed_cover,
            clean: self.clean,
            order: Some(self.order.0),
            title: Some(self.title.0),
            overrides: self.overrides.clone(),
        }
    }
}

/// Undo a batch and describe the result.
pub fn undo(batch: i64) -> anyhow::Result<String> {
    undo_with(batch, false)
}

pub fn undo_with(batch: i64, force: bool) -> anyhow::Result<String> {
    let h = History::open_default()?;
    let r = h.undo(batch, force)?;
    let mut parts = vec![format!("Batch {batch} undone: {} restored", r.restored.len())];
    if !r.removed.is_empty() {
        parts.push(format!("{} removed", r.removed.len()));
    }
    if !r.skipped.is_empty() {
        parts.push(format!(
            "{} kept because they changed since (undo again from History with “Undo anyway”)",
            r.skipped.len()
        ));
    }
    let mut msg = parts.join(", ") + ".";
    for w in r.warnings.iter().take(3) {
        msg.push_str(&format!("\n{w}"));
    }
    Ok(msg)
}
