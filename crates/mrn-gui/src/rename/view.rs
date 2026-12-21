//! Rename screen: drawing.

use iced::widget::{
    Column, button, column, container, progress_bar, row, scrollable, space, text,
};
use iced::{Center, Element, Fill, Length, Shrink};
use mrn_core::preview::{Preview, PreviewRow, RowState};

use super::{ACTIONS, CONFLICTS, Flag, FormatOpt, KINDS, Msg, ORDERS, Phase, State, TITLES};
use crate::theme::{self, Tone};
use crate::widgets::{BOLD, check, chip, dim, heading, input, panel, path, select, title, truncate};
use crate::worker::{Finished, LogKind, Prompt};

/// Width of the match picker beside the table.
const PICKER_WIDTH: f32 = 360.0;

impl State {
    pub fn view(&self) -> Element<'_, Msg> {
        let mut head = row![title("Rename"), space().width(Fill)].align_y(Center).spacing(12);
        if !self.status.is_empty() {
            head = head.push(text(&self.status).size(14).style(theme::dim));
        }

        let mut page = Column::new().spacing(14).push(head);
        page = page.push(self.view_setup());
        if let Some(e) = &self.error {
            page = page.push(panel(text(e).size(14).style(theme::bad)));
        }
        if !self.warnings.is_empty() {
            page = page.push(self.view_warnings());
        }

        let main: Element<'_, Msg> = match &self.phase {
            Phase::Idle if self.sources.is_empty() => self.view_empty(),
            Phase::Idle => space().into(),
            Phase::Analyzing => container(
                text(if self.prompt.is_some() {
                    "Waiting for your choice…"
                } else {
                    "Reading file names and looking them up…"
                })
                .size(14)
                .style(theme::dim),
            )
            .padding([24, 4])
            .into(),
            Phase::Previewed(p) => self.view_preview(p, true),
            Phase::Applying(p) => column![self.view_progress(), self.view_preview(p, false)]
                .spacing(14)
                .into(),
            Phase::Done(f) => self.view_done(f),
        };
        page = page.push(main);
        let page = scrollable(page.padding(iced::Padding::ZERO.right(16))).height(Fill);

        // The match picker sits beside the page, not over it.
        match &self.prompt {
            Some(p) => row![page, self.view_picker(p)].spacing(16).into(),
            None => page.into(),
        }
    }

    /// Sources and options, or a one-line summary once a preview is shown.
    fn view_setup(&self) -> Element<'_, Msg> {
        let editable = !self.busy();
        let can_preview = !self.sources.is_empty() && editable;
        let mut actions = row![
            button(text("Preview").size(15).font(BOLD))
                .padding([8, 22])
                .style(theme::primary)
                .on_press_maybe(can_preview.then_some(Msg::Preview)),
        ]
        .spacing(10)
        .align_y(Center);
        if matches!(self.phase, Phase::Analyzing | Phase::Previewed(_)) {
            actions = actions.push(button("Cancel").padding([8, 16]).style(theme::secondary).on_press(Msg::Cancel));
        }

        if !self.options_open {
            let mut summary = row![text(self.summary()).size(14).width(Fill)].spacing(12).align_y(Center);
            // Once done, "Start over" below is the one next step.
            if !matches!(self.phase, Phase::Done(_)) {
                summary = summary
                    .push(
                        button(text("Change").size(13))
                            .style(theme::link)
                            .on_press_maybe(editable.then_some(Msg::ShowOptions(true))),
                    )
                    .push(actions);
            }
            return panel(summary);
        }
        panel(column![self.view_sources(), self.view_options(), actions].spacing(16))
    }

    /// "12 files from 2 folders, moved into ~/Media, Jellyfin naming, with .nfo files".
    fn summary(&self) -> String {
        let from = match self.sources.as_slice() {
            [one] => one.display().to_string(),
            many => format!("{} sources", many.len()),
        };
        let into = match self.output.trim() {
            "" => "renamed in place".to_string(),
            o => format!("{} into {o}", self.action.0.verbs(false).1.to_lowercase()),
        };
        let naming = match &self.format {
            FormatOpt::Config => "naming from settings".to_string(),
            FormatOpt::Preset(_) => format!("{} naming", self.format),
            FormatOpt::Custom => "custom naming".to_string(),
        };
        let mut extras = Vec::new();
        for (on, name) in [
            (self.nfo, ".nfo files"),
            (self.artwork, "artwork"),
            (self.comicinfo, "ComicInfo"),
            (self.embed_cover, "covers in .cbz"),
        ] {
            if on {
                extras.push(name);
            }
        }
        let mut s = format!("{from}, {into}, {naming}");
        if !extras.is_empty() {
            s.push_str(&format!(", with {}", extras.join(", ")));
        }
        if self.order.0 != mrn_core::config::EpisodeOrder::Aired {
            s.push_str(&format!(", {} episode order", self.order.to_string().to_lowercase()));
        }
        if self.offline {
            s.push_str(", offline");
        }
        s
    }

    fn view_sources(&self) -> Element<'_, Msg> {
        let editable = !self.busy();
        let mut list = Column::new().spacing(2);
        for (i, p) in self.sources.iter().enumerate() {
            list = list.push(
                row![
                    text(p.display().to_string()).size(14).width(Fill),
                    button(text("Remove").size(12))
                        .style(theme::link)
                        .on_press_maybe(editable.then_some(Msg::RemoveSource(i))),
                ]
                .align_y(Center),
            );
        }
        if self.sources.is_empty() {
            list = list.push(dim("Nothing added yet. Drop files on the window (X11) or add them here."));
        }
        let buttons = row![
            button("Add files…").style(theme::secondary).on_press_maybe(editable.then_some(Msg::AddFiles)),
            button("Add folder…").style(theme::secondary).on_press_maybe(editable.then_some(Msg::AddFolder)),
            button(text("Clear").size(13))
                .style(theme::link)
                .on_press_maybe((editable && !self.sources.is_empty()).then_some(Msg::ClearSources)),
            space().width(Fill),
            check(self.recursive)
                .label("Include subfolders")
                .text_size(14)
                .on_toggle_maybe(editable.then_some(|on| Msg::Toggle(Flag::Recursive, on))),
        ]
        .spacing(8)
        .align_y(Center);
        column![heading("Files to rename"), list, buttons].spacing(8).into()
    }

    fn view_options(&self) -> Element<'_, Msg> {
        let editable = !self.busy();
        // Labels sit at the top of their row, level with the first control,
        // so they stay put when the controls wrap.
        let label = |s: &'static str| container(text(s).size(14).style(theme::dim)).width(120).padding([7, 0]);
        let check_label = |s: &'static str| container(text(s).size(14).style(theme::dim)).width(120);
        let toggle = |on: bool, label: &'static str, flag: Flag| {
            check(on)
                .label(label)
                .text_size(14)
                .on_toggle_maybe(editable.then_some(move |v| Msg::Toggle(flag, v)))
        };

        let mut naming = row![
            label("Naming"),
            select(self.formats.as_slice(), Some(self.format.clone()), Msg::Format).width(190),
        ]
        .spacing(8);
        if self.format == FormatOpt::Custom {
            naming = naming.push(
                input("{n} ({y})/Season {s:02}/{n} - {s00e00}[ - {t}]", &self.template)
                    .on_input_maybe(editable.then_some(Msg::Template))
                    .font(iced::Font::MONOSPACE)
                    .width(Fill),
            );
        }

        column![
            heading("Where and how"),
            row![
                label("Library folder"),
                input("Empty: rename in place, or use the folders from Settings", &self.output)
                    .on_input_maybe(editable.then_some(Msg::OutputChanged))
                    .width(Fill),
                button("Browse…").style(theme::secondary).on_press_maybe(editable.then_some(Msg::BrowseOutput)),
            ]
            .spacing(8),
            row![
                label("Media type"),
                row![
                    select(KINDS, Some(self.kind), Msg::Kind).width(190),
                    row![
                        text("Action").size(14).style(theme::dim),
                        select(ACTIONS, Some(self.action), Msg::Action).width(170),
                    ]
                    .spacing(8)
                    .align_y(Center),
                    row![
                        text("If the name is taken").size(14).style(theme::dim),
                        select(CONFLICTS, Some(self.conflict), Msg::Conflict).width(150),
                    ]
                    .spacing(8)
                    .align_y(Center),
                ]
                .spacing(24)
                .align_y(Center)
                .wrap(),
            ]
            .spacing(8),
            naming,
            row![
                label("Episodes"),
                row![
                    select(ORDERS, Some(self.order), Msg::Order).width(190),
                    row![
                        text("Anime and manga titles").size(14).style(theme::dim),
                        select(TITLES, Some(self.title), Msg::Title).width(150),
                    ]
                    .spacing(8)
                    .align_y(Center),
                ]
                .spacing(24)
                .align_y(Center)
                .wrap(),
            ]
            .spacing(8),
            row![
                check_label("Options"),
                row![
                    toggle(self.offline, "Offline: names from file names only", Flag::Offline),
                    toggle(self.clean, "Remove emptied folders", Flag::Clean),
                ]
                .spacing(18)
                .wrap()
                .vertical_spacing(8),
            ]
            .spacing(8),
            row![
                check_label("Also write"),
                row![
                    toggle(self.nfo, ".nfo files", Flag::Nfo),
                    toggle(self.artwork, "Artwork", Flag::Artwork),
                    toggle(self.comicinfo, "ComicInfo.xml in .cbz", Flag::ComicInfo),
                    toggle(self.embed_cover, "Covers in .cbz (Kavita)", Flag::EmbedCover),
                ]
                .spacing(18)
                .wrap()
                .vertical_spacing(8),
            ]
            .spacing(8),
        ]
        .spacing(10)
        .into()
    }

    fn view_empty(&self) -> Element<'_, Msg> {
        container(
            column![
                text("Add files or folders to rename").size(18).font(BOLD),
                dim("mrn reads each name, finds the show, film or book online, and shows the new name before anything moves."),
            ]
            .spacing(8)
            .align_x(Center)
            .max_width(520),
        )
        .center_x(Fill)
        .padding([48, 0])
        .into()
    }

    fn view_warnings(&self) -> Element<'_, Msg> {
        let mut c = Column::new().spacing(4);
        for w in self.warnings.iter().take(4) {
            c = c.push(text(w.as_str()).size(13).style(theme::warn));
        }
        if self.warnings.len() > 4 {
            c = c.push(dim(format!("and {} more", self.warnings.len() - 4)));
        }
        c.into()
    }

    fn view_preview<'a>(&'a self, p: &'a Preview, editable: bool) -> Element<'a, Msg> {
        let named: Vec<&PreviewRow> = p.rows.iter().filter(|r| r.target.is_some()).collect();
        let all_in = !named.is_empty() && named.iter().all(|r| !self.left_out.contains(&r.item));

        let header = container(
            row![
                container(check(all_in).on_toggle_maybe(editable.then_some(Msg::IncludeAll))).width(30),
                text("State").size(12).style(theme::dim).width(96),
                text("File, then its new name").size(12).style(theme::dim).width(Fill),
                text("Match").size(12).style(theme::dim).width(150),
                space().width(96),
            ]
            .align_y(Center)
            .spacing(8),
        )
        .padding([6, 10]);

        let mut table = Column::new().push(header).push(container(space()).height(1).width(Fill).style(theme::hairline));
        for (i, r) in p.rows.iter().enumerate() {
            table = table.push(self.view_row(r, i % 2 == 1, editable));
        }

        let (verb, _) = self.action.0.verbs(p.in_place);
        let mut footer = row![text(format!("{} files: {}", p.rows.len(), p.summary())).size(14).width(Fill)]
            .spacing(12)
            .align_y(Center);
        if editable {
            let label = match p.ready {
                1 => format!("{verb} 1 file"),
                n => format!("{verb} {n} files"),
            };
            footer = footer.push(
                button(text(label).size(15).font(BOLD))
                    .padding([8, 22])
                    .style(theme::primary)
                    .on_press_maybe((p.ready > 0).then_some(Msg::Apply)),
            );
        }
        column![table, footer].spacing(14).into()
    }

    fn view_row<'a>(&'a self, r: &'a PreviewRow, shaded: bool, editable: bool) -> Element<'a, Msg> {
        let (label, tone) = match &r.state {
            RowState::Ready => ("Ready", Tone::Ok),
            RowState::Overwrite => ("Replaces", Tone::Warn),
            RowState::Skipped(_) => ("Skipped", Tone::Quiet),
            RowState::Unmatched(_) => ("No match", Tone::Bad),
            RowState::LeftOut => ("Left out", Tone::Quiet),
        };
        let include: Element<'_, Msg> = if r.target.is_some() {
            let item = r.item;
            check(!self.left_out.contains(&item))
                .on_toggle_maybe(editable.then_some(move |on| Msg::Include(item, on)))
                .into()
        } else {
            space().into()
        };

        let mut names = column![text(truncate(&r.from, 140)).size(12).style(theme::dim)].spacing(3);
        names = names.push(match (&r.state, r.to.as_deref()) {
            (RowState::Unmatched(reason), _) => text(reason.as_str()).size(14).style(theme::bad).into(),
            (RowState::Skipped(reason), Some(to)) => {
                column![path(to, 14), text(reason.as_str()).size(12).style(theme::dim)].spacing(2).into()
            }
            (RowState::Overwrite, Some(to)) => column![
                path(to, 14),
                text("An existing file has this name; it goes to the trash.").size(12).style(theme::warn)
            ]
            .spacing(2)
            .into(),
            (_, Some(to)) => path(to, 14),
            (_, None) => space().into(),
        });
        if r.sidecars > 0 {
            names = names.push(dim(match r.sidecars {
                1 => "and 1 subtitle or sidecar file".to_string(),
                n => format!("and {n} subtitle or sidecar files"),
            }));
        }

        let matched: Element<'_, Msg> = match (&r.matched_id, r.score) {
            (Some(id), Some(s)) => column![
                text(id.as_str()).size(13),
                text(format!("{:.0}% sure", s * 100.0)).size(12).style(if s >= 0.85 { theme::dim } else { theme::warn }),
            ]
            .spacing(2)
            .into(),
            _ if r.target.is_some() => text("From the file name").size(12).style(theme::dim).into(),
            _ => space().into(),
        };

        let again: Element<'_, Msg> = if editable && !matches!(r.state, RowState::LeftOut) {
            button(text("Match again").size(12))
                .style(theme::link)
                .on_press(Msg::MatchAgain(r.item))
                .into()
        } else {
            space().into()
        };

        container(
            row![
                container(include).width(30),
                container(chip(label, tone)).width(96),
                container(names).width(Fill),
                container(matched).width(150),
                container(again).width(96).align_right(Length::Fixed(96.0)),
            ]
            .spacing(8)
            .align_y(Center),
        )
        .padding([8, 10])
        .width(Fill)
        .style(theme::table_row(shaded))
        .into()
    }

    fn view_picker<'a>(&'a self, p: &'a Prompt) -> Element<'a, Msg> {
        let year = p.year.map(|y| format!(" ({y})")).unwrap_or_default();
        let kind = super::kind_label(p.kind).to_lowercase();
        let mut c = Column::new()
            .spacing(10)
            .push(heading(format!("Which {kind} is “{}”{year}?", p.query)))
            .push(dim("No result was a sure match. Pick one, search with another title, or skip these files."));
        let shown = p.files.len().min(3);
        let mut files = Column::new().spacing(2);
        for f in &p.files[..shown] {
            files = files.push(text(truncate(f, 60)).size(12).style(theme::dim));
        }
        if p.files.len() > shown {
            files = files.push(dim(format!("and {} more", p.files.len() - shown)));
        }
        c = c.push(files);

        if p.candidates.is_empty() {
            c = c.push(text("Nothing found. Try another title.").size(14));
        }
        let mut list = Column::new().spacing(8);
        for (i, cand) in p.candidates.iter().enumerate() {
            let mut body = column![
                row![
                    text(&cand.label).size(14).font(BOLD).width(Fill),
                    text(format!("{:.0}%", cand.score * 100.0)).size(13).style(theme::amber),
                ]
                .spacing(8),
                text(cand.id.as_str()).size(12).style(theme::dim),
            ]
            .spacing(3);
            if let Some(o) = &cand.overview {
                body = body.push(text(truncate(o, 150)).size(12).style(theme::dim));
            }
            list = list.push(button(body).width(Fill).padding([8, 10]).style(theme::candidate).on_press(Msg::Pick(i)));
        }
        c = c.push(scrollable(list).height(Shrink));
        c = c.push(
            row![
                input("Another title", &self.search)
                    .on_input(Msg::SearchText)
                    .on_submit(Msg::Search)
                    .width(Fill),
                button("Search").style(theme::secondary).on_press(Msg::Search),
            ]
            .spacing(8)
            .align_y(Center),
        );
        c = c.push(button(text("Skip these files").size(13)).style(theme::link).on_press(Msg::Skip));

        container(scrollable(c))
            .padding(16)
            .width(PICKER_WIDTH)
            .height(Fill)
            .style(theme::picker)
            .into()
    }

    fn view_progress(&self) -> Element<'_, Msg> {
        let (done, total, current) = &self.progress;
        column![
            progress_bar(0.0..=(*total).max(1) as f32, *done as f32).girth(8),
            dim(format!("{done} of {total}  {current}")),
            self.view_log(),
        ]
        .spacing(6)
        .into()
    }

    fn view_log(&self) -> Element<'_, Msg> {
        let mut c = Column::new().spacing(2);
        for (kind, line) in self.log.iter().rev().take(50) {
            c = c.push(match kind {
                LogKind::Failed => text(format!("Failed: {line}")).size(13).style(theme::bad),
                LogKind::Warning => text(line.as_str()).size(13).style(theme::warn),
                LogKind::Extra => text(format!("Wrote {line}")).size(13).style(theme::dim),
            });
        }
        c.into()
    }

    fn view_done<'a>(&'a self, f: &'a Finished) -> Element<'a, Msg> {
        let files = match f.done {
            1 => "1 file".to_string(),
            n => format!("{n} files"),
        };
        let mut c = Column::new()
            .spacing(10)
            .push(text(format!("{} {files}", f.done_verb)).size(20).font(BOLD).style(theme::ok));
        if f.extras > 0 {
            c = c.push(dim(format!("Also wrote {} extra files (.nfo, artwork, covers).", f.extras)));
        }
        if f.failed > 0 {
            c = c.push(text(format!("{} could not be changed; see below.", f.failed)).size(14).style(theme::bad));
        }
        c = c.push(self.view_log());
        let undo_done = matches!(&self.undo_message, Some(Ok(m)) if m != "Undoing…");
        c = c.push(
            row![
                button(text("Start over").font(BOLD)).padding([8, 18]).style(theme::primary).on_press(Msg::StartOver),
                button(text(format!("Undo batch {}", f.batch)))
                    .padding([8, 16])
                    .style(theme::danger)
                    .on_press_maybe((!undo_done && self.undo_message.is_none()).then_some(Msg::Undo(f.batch))),
            ]
            .spacing(10),
        );
        match &self.undo_message {
            Some(Ok(m)) => c = c.push(text(m).size(14)),
            Some(Err(e)) => c = c.push(text(e).size(14).style(theme::bad)),
            None => {}
        }
        panel(c)
    }
}
