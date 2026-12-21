//! [`Engine::execute`]: file operations, embedded ComicInfo and covers,
//! extras, all recorded in the history.

use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use anyhow::Result;

use super::{Analysis, Engine, ExecEvent, ExecReport, Item, Options};
use crate::MediaKind;
use crate::extras::{self, ExtraContent, ExtraContext, comicinfo, cover};
use crate::history::{History, OpKind};
use crate::ops::{self, Action, ItemStatus, PlanItem};

impl Engine {
    /// Carry out a plan, recording every step in `history`.
    pub async fn execute(
        &self,
        analysis: &Analysis,
        plan: &[PlanItem],
        opts: &Options,
        history: &History,
        args: &str,
        on_event: &mut (dyn FnMut(ExecEvent<'_>) + Send),
    ) -> Result<ExecReport> {
        let batch = history.begin_batch(opts.action.as_str(), args)?;
        let mut report = ExecReport {
            batch,
            ..Default::default()
        };
        let mut written: HashSet<PathBuf> = HashSet::new();
        let mut warned_comicinfo = false;
        let mut warned_cover = false;
        // Chapter files of one volume share its cover: download it once.
        let mut images: HashMap<String, Arc<Vec<u8>>> = HashMap::new();

        for item in plan.iter().filter(|p| p.status.is_runnable()) {
            let meta = &analysis.items[item.tag];
            // Files replaced with `--conflict override` go to the trash.
            let replace = (item.status == ItemStatus::Overwrite).then(|| history.trash());

            let main = &item.main;
            let op_id = history.start_op(batch, opts.action.into(), Some(&main.from), &main.to)?;
            match ops::apply(main, opts.action, replace) {
                Ok(applied) => {
                    history.add_dirs(batch, &applied.dirs)?;
                    history.finish_op(op_id, &main.to, applied.replaced.as_deref())?;
                    // General notices ("not embedded with --action ...") are shown once;
                    // per-file failures every time.
                    if let Some(w) = self.embed_comicinfo(meta, &main.to, opts, history, batch)? {
                        let general = w.starts_with("ComicInfo");
                        if !(general && warned_comicinfo) {
                            on_event(ExecEvent::Warning(w));
                        }
                        warned_comicinfo |= general;
                    }
                    if let Some((w, general)) = self
                        .embed_book_cover(meta, &main.to, opts, history, batch, &mut images)
                        .await?
                    {
                        if !(general && warned_cover) {
                            on_event(ExecEvent::Warning(w));
                        }
                        warned_cover |= general;
                    }
                    report.done += 1;
                    on_event(ExecEvent::Done { op: main });
                }
                Err(e) => {
                    history.fail_op(op_id, &e.to_string())?;
                    report.failed += 1;
                    on_event(ExecEvent::Failed {
                        op: main,
                        error: e.to_string(),
                    });
                    continue;
                }
            }

            for op in &item.sidecars {
                let id = history.start_op(batch, opts.action.into(), Some(&op.from), &op.to)?;
                match ops::apply(op, opts.action, replace) {
                    Ok(applied) => {
                        history.add_dirs(batch, &applied.dirs)?;
                        history.finish_op(id, &op.to, applied.replaced.as_deref())?;
                        report.done += 1;
                        on_event(ExecEvent::Done { op });
                    }
                    Err(e) => {
                        history.fail_op(id, &e.to_string())?;
                        report.failed += 1;
                        on_event(ExecEvent::Failed {
                            op,
                            error: e.to_string(),
                        });
                    }
                }
            }

            self.write_extras(meta, &main.to, opts, history, batch, &mut written, &mut report, on_event)
                .await?;

            if opts.clean
                && opts.action == Action::Move
                && let Some(dir) = main.from.parent()
            {
                ops::prune_empty_dirs(dir, &meta.file.root);
            }
        }

        history.finish_batch(batch)?;
        Ok(report)
    }

    /// Embed ComicInfo.xml if enabled, recorded as an `embed` op so undo can
    /// revert it. Returns a warning when it is skipped or fails.
    pub(super) fn embed_comicinfo(
        &self,
        item: &Item,
        target: &Path,
        opts: &Options,
        history: &History,
        batch: i64,
    ) -> Result<Option<String>> {
        if !opts.extras.comicinfo || !item.kind.is_book() {
            return Ok(None);
        }
        let Some(m) = item.matched.as_ref() else { return Ok(None) };
        if !matches!(opts.action, Action::Move | Action::Copy) {
            return Ok(Some(format!(
                "ComicInfo.xml is not embedded with --action {} (it would modify the original)",
                opts.action
            )));
        }
        if !comicinfo::supported(target) {
            return Ok(Some("ComicInfo.xml can only be embedded in .cbz files; skipped others".into()));
        }
        let reader = if self.preset(opts) == "komga" {
            comicinfo::Reader::Komga
        } else {
            comicinfo::Reader::Kavita
        };
        let xml = comicinfo::build(
            item.kind,
            &m.candidate,
            &item.info,
            item.issue.as_ref(),
            m.book.as_deref(),
            reader,
        );
        let id = history.start_op(batch, OpKind::Embed, None, target)?;
        match comicinfo::inject(target, &xml) {
            Ok(previous) => {
                history.finish_embed(id, target, previous.as_deref())?;
                Ok(None)
            }
            Err(e) => {
                history.fail_op(id, &format!("{e:#}"))?;
                Ok(Some(format!("{}: {e:#}", target.display())))
            }
        }
    }

    /// Embed the book's cover (Kavita) if enabled, recorded as a `cover` op so
    /// undo can remove it. Returns a warning, and whether it is a general one
    /// (shown once), when it is skipped or fails.
    pub(super) async fn embed_book_cover(
        &self,
        item: &Item,
        target: &Path,
        opts: &Options,
        history: &History,
        batch: i64,
        images: &mut HashMap<String, Arc<Vec<u8>>>,
    ) -> Result<Option<(String, bool)>> {
        if !opts.extras.embed_cover || !item.kind.is_book() {
            return Ok(None);
        }
        let Some(url) = book_cover(item) else { return Ok(None) };
        if !matches!(opts.action, Action::Move | Action::Copy) {
            let w = format!(
                "covers are not embedded with --action {} (it would modify the original)",
                opts.action
            );
            return Ok(Some((w, true)));
        }
        if !comicinfo::supported(target) {
            return Ok(Some(("covers can only be embedded in .cbz files; skipped others".into(), true)));
        }
        match cover::has_cover(target) {
            Ok(true) => return Ok(None),
            Ok(false) => {}
            Err(e) => return Ok(Some((format!("{}: {e:#}", target.display()), false))),
        }
        let bytes = match images.get(url) {
            Some(b) => b.clone(),
            None => match self.http.get_bytes(url).await {
                Ok(b) => {
                    let b = Arc::new(b);
                    images.insert(url.to_string(), b.clone());
                    b
                }
                Err(e) => {
                    let w = format!("could not download the cover for {}: {e:#}", target.display());
                    return Ok(Some((w, false)));
                }
            },
        };
        let id = history.start_op(batch, OpKind::Cover, None, target)?;
        match cover::embed(target, &bytes, extras::image_ext(url)) {
            Ok(Some(entry)) => {
                history.finish_embed(id, target, Some(entry.as_bytes()))?;
                Ok(None)
            }
            Ok(None) => {
                history.fail_op(id, "the archive already has a cover")?;
                Ok(None)
            }
            Err(e) => {
                history.fail_op(id, &format!("{e:#}"))?;
                Ok(Some((format!("{}: {e:#}", target.display()), false)))
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    pub(super) async fn write_extras(
        &self,
        item: &Item,
        target: &Path,
        opts: &Options,
        history: &History,
        batch: i64,
        written: &mut HashSet<PathBuf>,
        report: &mut ExecReport,
        on_event: &mut (dyn FnMut(ExecEvent<'_>) + Send),
    ) -> Result<()> {
        let Some(m) = &item.matched else { return Ok(()) };
        let ctx = ExtraContext {
            kind: item.kind,
            target,
            organized: item.organized,
            candidate: &m.candidate,
            series: m.series.as_deref(),
            episode: item.episodes.first(),
            season: item.episodes.first().map(|e| e.season).or(item.info.season),
            episode_numbers: &item.info.episodes,
            book_cover: book_cover(item),
            book_sidecar: self.book_sidecars(opts),
        };
        for extra in extras::plan(&ctx, &opts.extras) {
            if written.contains(&extra.path) || fs::symlink_metadata(&extra.path).is_ok() {
                continue;
            }
            written.insert(extra.path.clone());
            let result = match &extra.content {
                ExtraContent::Text(text) => write_text(&extra.path, text),
                ExtraContent::Download(url) => self.http.download(url, &extra.path).await,
            };
            match result {
                Ok(()) => {
                    let id = history.start_op(batch, OpKind::Create, None, &extra.path)?;
                    history.finish_op(id, &extra.path, None)?;
                    report.extras += 1;
                    on_event(ExecEvent::Extra { path: &extra.path });
                }
                Err(e) => on_event(ExecEvent::Warning(format!(
                    "could not write {}: {e:#}",
                    extra.path.display()
                ))),
            }
        }
        Ok(())
    }
}

/// A book's own cover: the comic issue's, or the manga volume's.
pub(super) fn book_cover(item: &Item) -> Option<&str> {
    match item.kind {
        MediaKind::Comic => item.issue.as_ref()?.cover.as_deref(),
        MediaKind::Manga => item
            .matched
            .as_ref()?
            .covers
            .as_ref()?
            .for_book(item.info.volume, item.info.chapter),
        _ => None,
    }
}

pub(super) fn write_text(path: &Path, text: &str) -> Result<()> {
    if let Some(dir) = path.parent() {
        fs::create_dir_all(dir)?;
    }
    let tmp = path.with_extension("mrn-part");
    fs::write(&tmp, text)?;
    fs::rename(&tmp, path)?;
    Ok(())
}
