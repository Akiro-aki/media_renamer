//! The History screen: past batches, with undo.

use iced::widget::{Column, button, column, container, row, scrollable, space, text};
use iced::{Center, Element, Fill, Font, Task};
use mrn_core::history::{BatchSummary, History};
use mrn_core::preview::ago;

use crate::rename::{capitalize, undo_with};
use crate::theme::{self, Tone};
use crate::widgets::{BOLD, chip, dim, panel, title, truncate};
use crate::worker::blocking;

#[derive(Debug, Clone)]
pub enum Msg {
    Reload,
    Loaded(Result<Vec<BatchSummary>, String>),
    Ask(i64),
    Keep,
    Undo(i64, bool),
    Undone(i64, Result<String, String>),
}

#[derive(Default)]
pub struct State {
    batches: Vec<BatchSummary>,
    loading: bool,
    error: Option<String>,
    confirm: Option<i64>,
    working: Option<i64>,
    /// Last undo result, and whether "Undo anyway" makes sense.
    message: Option<(i64, Result<String, String>)>,
}

impl State {
    pub fn reload(&mut self) -> Task<Msg> {
        self.loading = true;
        Task::perform(
            blocking(|| {
                History::open_default()
                    .and_then(|h| h.batches(100))
                    .map_err(|e| format!("{e:#}"))
            }),
            Msg::Loaded,
        )
    }

    pub fn update(&mut self, msg: Msg) -> Task<Msg> {
        match msg {
            Msg::Reload => return self.reload(),
            Msg::Loaded(r) => {
                self.loading = false;
                match r {
                    Ok(b) => {
                        self.batches = b;
                        self.error = None;
                    }
                    Err(e) => self.error = Some(e),
                }
            }
            Msg::Ask(id) => self.confirm = Some(id),
            Msg::Keep => self.confirm = None,
            Msg::Undo(id, force) => {
                self.confirm = None;
                self.working = Some(id);
                return Task::perform(
                    blocking(move || undo_with(id, force).map_err(|e| format!("{e:#}"))),
                    move |r| Msg::Undone(id, r),
                );
            }
            Msg::Undone(id, r) => {
                self.working = None;
                self.message = Some((id, r));
                return self.reload();
            }
        }
        Task::none()
    }

    pub fn view(&self) -> Element<'_, Msg> {
        let mut page = Column::new().spacing(14).push(
            row![
                title("History"),
                space().width(Fill),
                button("Refresh")
                    .style(theme::secondary)
                    .on_press_maybe((!self.loading).then_some(Msg::Reload)),
            ]
            .align_y(Center),
        );
        page = page.push(dim("Every change mrn makes is recorded here and can be undone, newest first."));
        if let Some(e) = &self.error {
            page = page.push(text(e).size(14).style(theme::bad));
        }
        if let Some((id, r)) = &self.message {
            let mut c = Column::new().spacing(8);
            match r {
                Ok(m) => {
                    c = c.push(text(m).size(14));
                    if m.contains("kept because") {
                        c = c.push(
                            button("Undo anyway, including changed files")
                                .style(theme::danger)
                                .on_press(Msg::Undo(*id, true)),
                        );
                    }
                }
                Err(e) => c = c.push(text(e).size(14).style(theme::bad)),
            }
            page = page.push(panel(c));
        }
        if self.batches.is_empty() && !self.loading && self.error.is_none() {
            page = page.push(
                container(dim("Nothing yet. Batches appear here after the first rename."))
                    .center_x(Fill)
                    .padding([40, 0]),
            );
        }

        let mut table = Column::new();
        for (i, b) in self.batches.iter().enumerate() {
            table = table.push(self.view_batch(b, i % 2 == 1));
        }
        page = page.push(table);
        scrollable(page.padding(iced::Padding::ZERO.right(16))).height(Fill).into()
    }

    fn view_batch<'a>(&'a self, b: &'a BatchSummary, shaded: bool) -> Element<'a, Msg> {
        let files = match (b.done, b.failed) {
            (1, 0) => "1 file".to_string(),
            (n, 0) => format!("{n} files"),
            (n, f) => format!("{n} files, {f} failed"),
        };
        let (status, tone) = match b.status.as_str() {
            "done" => ("Done", Tone::Ok),
            "undone" => ("Undone", Tone::Quiet),
            "partial" => ("Partly undone", Tone::Warn),
            "running" => ("Interrupted", Tone::Bad),
            other => (other, Tone::Quiet),
        };
        let controls: Element<'_, Msg> = if self.working == Some(b.id) {
            dim("Undoing…")
        } else if self.confirm == Some(b.id) {
            row![
                text("Undo this batch?").size(14),
                button("Undo").style(theme::danger).on_press(Msg::Undo(b.id, false)),
                button("Keep").style(theme::secondary).on_press(Msg::Keep),
            ]
            .spacing(8)
            .align_y(Center)
            .into()
        } else if b.status != "undone" {
            button("Undo")
                .style(theme::secondary)
                .on_press_maybe(self.working.is_none().then_some(Msg::Ask(b.id)))
                .into()
        } else {
            space().into()
        };
        container(
            row![
                text(b.id.to_string()).size(15).font(BOLD).width(44),
                column![
                    row![
                        text(capitalize(&b.action)).size(14).font(BOLD),
                        text(files).size(14),
                        chip(status, tone),
                        text(ago(b.created)).size(13).style(theme::dim),
                    ]
                    .spacing(12)
                    .align_y(Center),
                    text(truncate(&b.args, 160)).size(12).font(Font::MONOSPACE).style(theme::dim),
                ]
                .spacing(4)
                .width(Fill),
                controls,
            ]
            .spacing(12)
            .align_y(Center),
        )
        .padding([10, 12])
        .width(Fill)
        .style(theme::table_row(shaded))
        .into()
    }
}
