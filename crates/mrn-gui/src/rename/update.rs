//! Rename screen: messages and worker events.

use iced::Task;
use mrn_core::pipeline::{Choice, Override};

use super::{Flag, Msg, Phase, State};
use crate::worker::{self, Command, Event, LogKind};

impl State {
    pub fn update(&mut self, msg: Msg) -> Task<Msg> {
        match msg {
            Msg::AddFiles => {
                return Task::perform(
                    rfd::AsyncFileDialog::new().set_title("Add media files").pick_files(),
                    |files| Msg::Picked(files.unwrap_or_default().iter().map(|f| f.path().to_path_buf()).collect()),
                );
            }
            Msg::AddFolder => {
                return Task::perform(
                    rfd::AsyncFileDialog::new().set_title("Add folders").pick_folders(),
                    |dirs| Msg::Picked(dirs.unwrap_or_default().iter().map(|f| f.path().to_path_buf()).collect()),
                );
            }
            Msg::Picked(paths) => {
                if self.busy() || paths.is_empty() {
                    return Task::none();
                }
                for p in paths {
                    if !self.sources.contains(&p) {
                        self.sources.push(p);
                    }
                }
                self.sources_changed();
            }
            Msg::RemoveSource(i) => {
                if i < self.sources.len() && !self.busy() {
                    self.sources.remove(i);
                    self.sources_changed();
                }
            }
            Msg::ClearSources => {
                if !self.busy() {
                    self.sources.clear();
                    self.sources_changed();
                }
            }
            Msg::BrowseOutput => {
                return Task::perform(
                    rfd::AsyncFileDialog::new().set_title("Library folder").pick_folder(),
                    |dir| Msg::OutputPicked(dir.map(|d| d.path().to_path_buf())),
                );
            }
            Msg::OutputPicked(Some(p)) => {
                self.output = p.display().to_string();
                self.invalidate();
            }
            Msg::OutputPicked(None) => {}
            Msg::OutputChanged(s) => {
                self.output = s;
                self.invalidate();
            }
            Msg::Kind(k) => {
                self.kind = k;
                // An entry picked for one type means nothing for another.
                self.overrides.clear();
                self.invalidate();
            }
            Msg::Format(f) => {
                self.format = f;
                self.invalidate();
            }
            Msg::Template(t) => {
                self.template = t;
                self.invalidate();
            }
            Msg::Action(a) => {
                self.action = a;
                self.invalidate();
            }
            Msg::Conflict(c) => {
                self.conflict = c;
                self.invalidate();
            }
            Msg::Order(o) => {
                self.order = o;
                self.invalidate();
            }
            Msg::Title(t) => {
                self.title = t;
                self.invalidate();
            }
            Msg::Toggle(flag, on) => {
                let slot = match flag {
                    Flag::Recursive => &mut self.recursive,
                    Flag::Offline => &mut self.offline,
                    Flag::Nfo => &mut self.nfo,
                    Flag::Artwork => &mut self.artwork,
                    Flag::ComicInfo => &mut self.comicinfo,
                    Flag::EmbedCover => &mut self.embed_cover,
                    Flag::Clean => &mut self.clean,
                };
                *slot = on;
                self.invalidate();
            }
            Msg::ShowOptions(open) => self.options_open = open,
            Msg::Preview => {
                if self.sources.is_empty() || self.busy() {
                    return Task::none();
                }
                return self.start();
            }
            Msg::Apply => {
                if let Phase::Previewed(p) = &self.phase
                    && let Some(job) = &self.job
                {
                    job.send(Command::Apply);
                    let total = p.rows.iter().filter(|r| r.state.is_runnable()).map(|r| 1 + r.sidecars).sum();
                    self.progress = (0, total, String::new());
                    self.phase = Phase::Applying(p.clone());
                }
            }
            Msg::Cancel => {
                if !matches!(self.phase, Phase::Applying(_)) {
                    self.reset();
                    self.status = "Cancelled.".into();
                }
            }
            Msg::StartOver => {
                self.reset();
                self.sources.clear();
                self.overrides.clear();
            }
            Msg::Worker(id, event) => {
                if id == self.job_id {
                    self.on_event(event);
                }
            }
            Msg::Include(item, on) => {
                if on {
                    self.left_out.remove(&item);
                } else {
                    self.left_out.insert(item);
                }
                self.replan();
            }
            Msg::IncludeAll(on) => {
                if let Phase::Previewed(p) = &self.phase {
                    if on {
                        self.left_out.clear();
                    } else {
                        self.left_out = p.rows.iter().filter(|r| r.target.is_some()).map(|r| r.item).collect();
                    }
                }
                self.replan();
            }
            Msg::MatchAgain(item) => return self.match_again(item),
            Msg::Pick(i) => {
                // Remember the pick, so a later preview doesn't ask again.
                if let Some(p) = &self.prompt
                    && let Some(forced) = p.candidates.get(i).and_then(|c| c.forced.clone())
                {
                    for path in &p.paths {
                        self.overrides.insert(path.clone(), Override::Id(forced.clone()));
                    }
                }
                self.answer(Choice::Pick(i));
            }
            Msg::SearchText(s) => self.search = s,
            Msg::Search => {
                let q = self.search.trim().to_string();
                if !q.is_empty() {
                    self.answer(Choice::Search(q));
                }
            }
            Msg::Skip => self.answer(Choice::Skip),
            Msg::Undo(batch) => {
                self.undo_message = Some(Ok("Undoing…".into()));
                return Task::perform(
                    worker::blocking(move || super::undo(batch).map_err(|e| format!("{e:#}"))),
                    Msg::Undone,
                );
            }
            Msg::Undone(r) => self.undo_message = Some(r),
            Msg::Stored => {}
        }
        Task::none()
    }

    /// Start a new preview job, remembering the options for next time.
    fn start(&mut self) -> Task<Msg> {
        let overrides = std::mem::take(&mut self.overrides);
        self.reset();
        self.overrides = overrides;
        self.job_id += 1;
        let id = self.job_id;
        let (job, events) = worker::start(self.request());
        self.job = Some(job);
        self.phase = Phase::Analyzing;
        self.status = "Starting…".into();
        let saved = self.saved();
        Task::batch([
            Task::run(events, move |e| Msg::Worker(id, e)),
            Task::perform(worker::blocking(move || saved.store()), |()| Msg::Stored),
        ])
    }

    /// Ask about one row's match again: preview anew with that file marked,
    /// dropping earlier picks for its series.
    fn match_again(&mut self, item: usize) -> Task<Msg> {
        let Phase::Previewed(p) = &self.phase else {
            return Task::none();
        };
        let Some(row) = p.rows.iter().find(|r| r.item == item) else {
            return Task::none();
        };
        let same_series: Vec<_> = p
            .rows
            .iter()
            .filter(|r| r.matched_id.is_some() && r.matched_id == row.matched_id)
            .map(|r| r.source.clone())
            .collect();
        for s in &same_series {
            self.overrides.remove(s);
        }
        self.overrides.insert(row.source.clone(), Override::Ask);
        let task = self.start();
        // Only this file should be asked about; the others are remembered.
        if let Some(path) = self.overrides.iter().find_map(|(p, o)| (*o == Override::Ask).then(|| p.clone())) {
            self.overrides.remove(&path);
        }
        task
    }

    fn sources_changed(&mut self) {
        self.overrides.clear();
        self.invalidate();
    }

    fn replan(&mut self) {
        if let (Phase::Previewed(_), Some(job)) = (&self.phase, &self.job) {
            job.send(Command::Replan(self.left_out.clone()));
        }
    }

    fn answer(&mut self, choice: Choice) {
        if let Some(job) = &self.job {
            job.send(Command::Choice(choice));
        }
        self.prompt = None;
        self.status = "Looking up…".into();
    }

    fn on_event(&mut self, event: Event) {
        match event {
            Event::Status(s) => self.status = s,
            Event::Warning(w) => self.warnings.push(w),
            Event::Choose(p) => {
                self.status.clear();
                self.search = p.query.clone();
                self.prompt = Some(p);
            }
            Event::Preview(p) => {
                self.status.clear();
                self.options_open = false;
                self.phase = Phase::Previewed(p);
            }
            Event::Progress { done, total, current } => self.progress = (done, total, current),
            Event::Log(kind, line) => {
                if matches!(kind, LogKind::Failed) {
                    self.progress.0 += 1;
                }
                self.log.push((kind, line));
            }
            Event::Finished(f) => {
                self.job = None;
                self.overrides.clear();
                self.phase = Phase::Done(f);
            }
            Event::Error(e) => {
                self.job = None;
                self.prompt = None;
                self.phase = Phase::Idle;
                self.status.clear();
                self.error = Some(e);
            }
        }
    }
}
