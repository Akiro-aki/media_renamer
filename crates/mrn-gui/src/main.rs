//! `mrn-gui`: a graphical front end for mrn. It drives the same
//! `mrn_core::pipeline` as the CLI: pick files, preview the new names,
//! resolve uncertain matches, apply, and undo from the history.

mod history_tab;
mod rename;
mod saved;
mod settings_tab;
mod theme;
mod widgets;
mod worker;

use std::path::PathBuf;

use iced::theme::Mode;
use iced::widget::{button, column, container, row, space, text};
use iced::{Element, Fill, Size, Subscription, Task, Theme, window};

use crate::saved::Saved;
use crate::widgets::BOLD;

fn main() -> iced::Result {
    iced::application(App::new, App::update, App::view)
        .title(App::title)
        .theme(App::theme)
        .subscription(App::subscription)
        .window(window::Settings {
            size: Size::new(1180.0, 800.0),
            min_size: Some(Size::new(860.0, 560.0)),
            #[cfg(target_os = "linux")]
            platform_specific: window::settings::PlatformSpecific {
                application_id: "mrn-gui".into(),
                ..Default::default()
            },
            ..Default::default()
        })
        .run()
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Screen {
    Rename,
    History,
    Settings,
}

#[derive(Debug, Clone)]
pub enum Message {
    Go(Screen),
    Rename(rename::Msg),
    History(history_tab::Msg),
    Settings(settings_tab::Msg),
    FileDropped(PathBuf),
    /// The system switched between light and dark.
    Mode(Mode),
}

struct App {
    screen: Screen,
    mode: Mode,
    rename: rename::State,
    history: history_tab::State,
    settings: settings_tab::State,
}

impl App {
    fn new() -> (App, Task<Message>) {
        // Paths given on the command line (e.g. from a file manager) are preloaded.
        let paths: Vec<PathBuf> = std::env::args_os().skip(1).map(PathBuf::from).collect();
        let app = App::with(Saved::load(), paths);
        (app, iced::system::theme().map(Message::Mode))
    }

    fn with(saved: Saved, paths: Vec<PathBuf>) -> App {
        App {
            screen: Screen::Rename,
            mode: Mode::Dark,
            rename: rename::State::new(saved, paths),
            history: history_tab::State::default(),
            settings: settings_tab::State::new(),
        }
    }

    fn title(&self) -> String {
        "mrn: media renamer".into()
    }

    fn theme(&self) -> Theme {
        theme::for_mode(self.mode)
    }

    fn update(&mut self, message: Message) -> Task<Message> {
        match message {
            Message::Go(screen) => {
                self.screen = screen;
                match screen {
                    Screen::History => self.history.reload().map(Message::History),
                    Screen::Settings => {
                        self.settings.reload();
                        Task::none()
                    }
                    Screen::Rename => Task::none(),
                }
            }
            Message::Rename(m) => self.rename.update(m).map(Message::Rename),
            Message::History(m) => self.history.update(m).map(Message::History),
            Message::Settings(m) => self.settings.update(m).map(Message::Settings),
            Message::FileDropped(p) => {
                self.screen = Screen::Rename;
                self.rename.update(rename::Msg::Picked(vec![p])).map(Message::Rename)
            }
            Message::Mode(mode) => {
                // `None` (unknown) keeps the dark palette.
                if mode != Mode::None {
                    self.mode = mode;
                }
                Task::none()
            }
        }
    }

    fn view(&self) -> Element<'_, Message> {
        let body = match self.screen {
            Screen::Rename => self.rename.view().map(Message::Rename),
            Screen::History => self.history.view().map(Message::History),
            Screen::Settings => self.settings.view().map(Message::Settings),
        };
        row![
            self.view_sidebar(),
            container(body).width(Fill).height(Fill).padding(iced::Padding::new(22.0).right(6.0)),
        ]
        .into()
    }

    fn view_sidebar(&self) -> Element<'_, Message> {
        let item = |label: &'static str, screen: Screen| {
            let current = self.screen == screen;
            row![
                container(space()).width(3).height(22).style(theme::marker(current)),
                button(text(label).size(15).font(if current { BOLD } else { iced::Font::DEFAULT }))
                    .padding([7, 12])
                    .width(Fill)
                    .style(theme::nav(current))
                    .on_press(Message::Go(screen)),
            ]
            .spacing(6)
            .align_y(iced::Center)
        };
        container(
            column![
                column![
                    text("mrn").size(24).font(BOLD).style(theme::amber),
                    text("media renamer").size(12).style(theme::dim),
                ]
                .spacing(0)
                .padding(iced::Padding::ZERO.left(9)),
                space().height(22),
                item("Rename", Screen::Rename),
                item("History", Screen::History),
                item("Settings", Screen::Settings),
                space().height(Fill),
                text(concat!("v", env!("CARGO_PKG_VERSION"))).size(12).style(theme::dim),
            ]
            .spacing(4)
            .padding([20, 12]),
        )
        .width(180)
        .height(Fill)
        .style(theme::sidebar)
        .into()
    }

    fn subscription(&self) -> Subscription<Message> {
        Subscription::batch([
            // Works on X11; winit does not deliver Wayland drag and drop yet.
            iced::event::listen_with(|event, _, _| match event {
                iced::Event::Window(window::Event::FileDropped(p)) => Some(Message::FileDropped(p)),
                _ => None,
            }),
            iced::system::theme_changes().map(Message::Mode),
        ])
    }
}

/// Renders every screen with sample data to PNG, dark and light, headless:
/// `MRN_GUI_SNAPSHOTS=/tmp/shots cargo test -p mrn-gui -- --ignored snapshots`
#[cfg(test)]
mod snapshots {
    use std::sync::Arc;

    use iced::{Font, Settings};
    use iced_test::Simulator;
    use mrn_core::MediaKind;
    use mrn_core::history::BatchSummary;
    use mrn_core::preview::{Preview, PreviewRow, RowState};

    use super::*;
    use crate::worker::{CandidateView, Event, Finished, Prompt};

    fn row(item: usize, from: &str, to: Option<&str>, id: Option<&str>, score: Option<f64>, state: RowState) -> PreviewRow {
        PreviewRow {
            item,
            kind: MediaKind::Tv,
            source: format!("/home/me/Downloads/{from}").into(),
            from: from.into(),
            to: to.map(Into::into),
            target: to.map(Into::into),
            sidecars: usize::from(from.contains("S02E05")),
            matched: None,
            matched_id: id.map(Into::into),
            score,
            state,
        }
    }

    fn shoot(app: &App, name: &str) {
        let dir = std::env::var("MRN_GUI_SNAPSHOTS").unwrap_or_else(|_| "snapshots".into());
        let settings = Settings {
            default_font: Font::with_name("Noto Sans"),
            ..Settings::default()
        };
        for mode in [Mode::Dark, Mode::Light] {
            let suffix = if mode == Mode::Dark { "dark" } else { "light" };
            let mut ui = Simulator::with_size(settings.clone(), (1180.0, 800.0), app.view());
            let shot = ui.snapshot(&theme::for_mode(mode)).unwrap();
            let _ = std::fs::remove_file(format!("{dir}/{name}-{suffix}-tiny-skia.png"));
            assert!(shot.matches_image(format!("{dir}/{name}-{suffix}.png")).unwrap());
        }
    }

    fn preview() -> Preview {
        Preview {
            rows: vec![
                row(
                    0,
                    "The.Expanse.S02E05.1080p.WEB.x264.mkv",
                    Some("The Expanse (2015)/Season 02/The Expanse - S02E05 - Home.mkv"),
                    Some("tmdb:63639"),
                    Some(0.97),
                    RowState::Ready,
                ),
                row(
                    1,
                    "The.Expanse.S02E06.1080p.WEB.x264.mkv",
                    Some("The Expanse (2015)/Season 02/The Expanse - S02E06 - Paradigm Shift.mkv"),
                    Some("tmdb:63639"),
                    Some(0.97),
                    RowState::Ready,
                ),
                row(
                    2,
                    "[SubsPlease] Sousou no Frieren - 12 (1080p) [ABCD1234].mkv",
                    Some("Sousou no Frieren (2023)/Season 01/Sousou no Frieren - S01E12 - A Real Hero.mkv"),
                    Some("anilist:154587"),
                    Some(1.0),
                    RowState::Overwrite,
                ),
                row(
                    3,
                    "Dune.2021.2160p.mkv",
                    Some("Dune (2021) [tmdbid-438631]/Dune (2021).mkv"),
                    Some("tmdb:438631"),
                    Some(0.93),
                    RowState::Skipped("a file with this name already exists".into()),
                ),
                row(
                    4,
                    "Severance.S02E01.2160p.mkv",
                    Some("Severance (2022)/Season 02/Severance - S02E01 - Hello, Ms. Cobel.mkv"),
                    Some("tmdb:95396"),
                    Some(0.99),
                    RowState::LeftOut,
                ),
                row(5, "random_clip.mkv", None, None, None, RowState::Unmatched("no match found for 'random clip'".into())),
            ],
            ready: 3,
            skipped: 1,
            unmatched: 1,
            left_out: 1,
            in_place: false,
        }
    }

    #[test]
    #[ignore = "writes PNGs; run on demand"]
    fn snapshots() {
        // Settings and History read the config and history: keep them empty.
        let home = tempfile::tempdir().unwrap();
        unsafe {
            std::env::set_var("XDG_CONFIG_HOME", home.path().join("config"));
            std::env::set_var("XDG_DATA_HOME", home.path().join("data"));
            std::env::set_var("XDG_CACHE_HOME", home.path().join("cache"));
            std::env::remove_var("MRN_CONFIG");
        }
        let sources = vec!["/home/me/Downloads/TV".into(), "/home/me/Downloads/Comics".into()];

        let mut app = App::with(Saved::default(), Vec::new());
        shoot(&app, "1-empty");

        app.rename = rename::State::new(Saved::default(), sources.clone());
        shoot(&app, "2-ready");

        let _ = app.rename.update(rename::Msg::Preview);
        let _ = app.rename.update(rename::Msg::Worker(1, Event::Preview(Arc::new(preview()))));
        let _ = app.rename.update(rename::Msg::Include(4, false));
        shoot(&app, "3-preview");

        let prompt = Prompt {
            kind: MediaKind::Movie,
            query: "Dune".into(),
            year: None,
            files: vec!["Dune.2160p.UHD.BluRay.mkv".into()],
            paths: vec!["/home/me/Downloads/Movies/Dune.2160p.UHD.BluRay.mkv".into()],
            candidates: vec![
                CandidateView {
                    label: "Dune (2021)".into(),
                    id: "tmdb:438631".into(),
                    score: 0.82,
                    overview: Some("Paul Atreides, a brilliant and gifted young man born into a great destiny beyond his understanding, must travel to the most dangerous planet in the universe.".into()),
                    forced: None,
                },
                CandidateView {
                    label: "Dune (1984)".into(),
                    id: "tmdb:841".into(),
                    score: 0.80,
                    overview: Some("In the year 10,191, the most precious substance in the universe is the spice Melange.".into()),
                    forced: None,
                },
                CandidateView {
                    label: "Dune: Part Two (2024)".into(),
                    id: "tmdb:693134".into(),
                    score: 0.61,
                    overview: None,
                    forced: None,
                },
            ],
        };
        let mut asking = App::with(Saved::default(), vec!["/home/me/Downloads/Movies".into()]);
        let _ = asking.rename.update(rename::Msg::Preview);
        let _ = asking.rename.update(rename::Msg::Worker(1, Event::Choose(Arc::new(prompt))));
        shoot(&asking, "4-uncertain");

        let _ = app.rename.update(rename::Msg::Worker(
            1,
            Event::Finished(Finished {
                batch: 12,
                done: 4,
                failed: 0,
                extras: 2,
                done_verb: "Moved",
            }),
        ));
        shoot(&app, "5-done");

        app.screen = Screen::History;
        let now = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_secs() as i64;
        let _ = app.history.update(history_tab::Msg::Loaded(Ok(vec![
            BatchSummary {
                id: 12,
                created: now - 120,
                action: "move".into(),
                args: "mrn-gui rename /home/me/Downloads/TV -o /home/me/Media -a move".into(),
                status: "done".into(),
                done: 4,
                failed: 0,
            },
            BatchSummary {
                id: 11,
                created: now - 7200,
                action: "copy".into(),
                args: "mrn rename ~/Downloads/Comics -o ~/Media/Comics -a copy --comicinfo".into(),
                status: "undone".into(),
                done: 9,
                failed: 1,
            },
            BatchSummary {
                id: 10,
                created: now - 3 * 86400,
                action: "move".into(),
                args: "mrn rename ~/Downloads/Anime -o ~/Media/Anime".into(),
                status: "partial".into(),
                done: 24,
                failed: 0,
            },
        ])));
        shoot(&app, "6-history");

        app.screen = Screen::Settings;
        app.settings = settings_tab::State::new();
        let _ = app.settings.update(settings_tab::Msg::Template(MediaKind::Manga, "{n}/{n} v{vol:02}".into()));
        let _ = app.settings.update(settings_tab::Msg::Template(MediaKind::Comic, "{n} ({y})/{n} #{nope}".into()));
        shoot(&app, "7-settings");
    }
}
