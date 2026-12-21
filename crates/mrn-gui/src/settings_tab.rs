//! The Settings screen: library folders, naming (with a live sample per
//! type), search order and API keys, saved into the config file with its
//! comments kept.

use std::fmt;
use std::path::PathBuf;

use iced::widget::{Column, button, column, container, row, scrollable, space, text};
use iced::{Center, Element, Fill, Font, Task};
use mrn_core::MediaKind;
use mrn_core::config::{Config, Edit, OrderList, ProviderOrder, TomlArray, TomlValue, normalize_language, save_values};
use mrn_core::format::presets::PRESETS;
use mrn_core::providers::Source;

use crate::rename::{ORDERS, OrderOpt, TITLES, TitleOpt, capitalize, kind_label};
use crate::theme;
use crate::widgets::{BOLD, check, dim, heading, input, panel, select, title};
use crate::worker::blocking;

#[derive(Debug, Clone)]
pub enum Msg {
    Folder(MediaKind, String),
    BrowseFolder(MediaKind),
    FolderPicked(MediaKind, Option<PathBuf>),
    Preset(PresetOpt),
    Template(MediaKind, String),
    Language(String),
    Title(TitleOpt),
    Order(OrderOpt),
    Up(OrderList, usize),
    Down(OrderList, usize),
    Remove(OrderList, usize),
    Add(OrderList, SourceOpt),
    Key(KeyName, String),
    ShowKeys(bool),
    Save,
    Saved(Result<(), String>),
    Revert,
    OpenConfig,
    Opened(Result<(), String>),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum KeyName {
    Tmdb,
    ComicVine,
    Tvdb,
    TvdbPin,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PresetOpt(pub String);

impl fmt::Display for PresetOpt {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&capitalize(&self.0))
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SourceOpt(pub Source);

impl fmt::Display for SourceOpt {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(source_label(self.0))
    }
}

fn source_label(s: Source) -> &'static str {
    match s {
        Source::Tmdb => "TMDB",
        Source::Anilist => "AniList",
        Source::Mal => "MyAnimeList (Jikan)",
        Source::Mangadex => "MangaDex",
        Source::Mangabaka => "MangaBaka",
        Source::Comicvine => "ComicVine",
        Source::Tvdb => "TheTVDB",
        Source::Local => "File name",
    }
}

fn list_label(l: OrderList) -> &'static str {
    match l {
        OrderList::Anime => "Anime search",
        OrderList::Manga => "Manga search",
        OrderList::AnimeEpisodes => "Anime episode titles",
    }
}

/// Everything the screen edits, as it is in the file or as edited.
#[derive(Debug, Clone, PartialEq)]
struct Values {
    folders: [String; 5],
    preset: String,
    templates: [String; 5],
    language: String,
    title: TitleOpt,
    episode_order: OrderOpt,
    order: ProviderOrder,
    tmdb: String,
    comicvine: String,
    tvdb: String,
    tvdb_pin: String,
}

impl Values {
    fn from_config(c: &Config) -> Values {
        let per = |get: &dyn Fn(MediaKind) -> Option<String>| MediaKind::ALL.map(|k| get(k).unwrap_or_default());
        Values {
            folders: per(&|k| c.output.get(k).map(|p| p.display().to_string())),
            preset: c.general.preset.clone(),
            templates: per(&|k| c.format.get(k).cloned()),
            language: c.general.language.clone(),
            title: TitleOpt(c.general.anime_title),
            episode_order: OrderOpt(c.general.episode_order),
            order: c.providers.clone(),
            tmdb: c.api.tmdb.clone().unwrap_or_default(),
            comicvine: c.api.comicvine.clone().unwrap_or_default(),
            tvdb: c.api.tvdb.clone().unwrap_or_default(),
            tvdb_pin: c.api.tvdb_pin.clone().unwrap_or_default(),
        }
    }

    fn list_mut(&mut self, l: OrderList) -> &mut Vec<Source> {
        match l {
            OrderList::Anime => &mut self.order.anime,
            OrderList::Manga => &mut self.order.manga,
            OrderList::AnimeEpisodes => &mut self.order.anime_episodes,
        }
    }

    /// The config with these values, for samples.
    fn apply(&self, base: &Config) -> Config {
        let mut c = base.clone();
        c.general.preset = self.preset.clone();
        for (i, k) in MediaKind::ALL.iter().enumerate() {
            let t = self.templates[i].trim();
            let slot = match k {
                MediaKind::Movie => &mut c.format.movie,
                MediaKind::Tv => &mut c.format.tv,
                MediaKind::Anime => &mut c.format.anime,
                MediaKind::Comic => &mut c.format.comic,
                MediaKind::Manga => &mut c.format.manga,
            };
            *slot = (!t.is_empty()).then(|| t.to_string());
        }
        c
    }

    /// The file edits that turn `old` into `self`.
    fn edits(&self, old: &Values) -> Vec<Edit<'static>> {
        let text = |s: &str| -> Option<TomlValue> {
            let s = s.trim();
            (!s.is_empty()).then(|| s.into())
        };
        let mut e: Vec<Edit<'static>> = Vec::new();
        for (i, k) in MediaKind::ALL.iter().enumerate() {
            if self.folders[i] != old.folders[i] {
                e.push(("output", k.as_str(), text(&self.folders[i])));
            }
            if self.templates[i] != old.templates[i] {
                e.push(("format", k.as_str(), text(&self.templates[i])));
            }
        }
        if self.preset != old.preset {
            e.push(("general", "preset", Some(self.preset.as_str().into())));
        }
        if self.language != old.language {
            let code = normalize_language(&self.language).unwrap_or_else(|_| self.language.trim().to_string());
            e.push(("general", "language", Some(code.into())));
        }
        if self.title != old.title {
            e.push(("general", "anime_title", Some(self.title.0.as_str().into())));
        }
        if self.episode_order != old.episode_order {
            e.push(("general", "episode_order", Some(self.episode_order.0.as_str().into())));
        }
        for l in OrderList::ALL {
            if self.order.get(l) != old.order.get(l) {
                let list = TomlArray::from_iter(self.order.get(l).iter().map(|s| s.as_str()));
                e.push(("providers", l.as_str(), Some(list.into())));
            }
        }
        for (name, new, before) in [
            ("tmdb", &self.tmdb, &old.tmdb),
            ("comicvine", &self.comicvine, &old.comicvine),
            ("tvdb", &self.tvdb, &old.tvdb),
            ("tvdb_pin", &self.tvdb_pin, &old.tvdb_pin),
        ] {
            if new != before {
                e.push(("api", name, Some(new.trim().into())));
            }
        }
        e
    }
}

pub struct State {
    path: Option<PathBuf>,
    base: Config,
    saved: Values,
    edit: Values,
    /// What each type's naming makes of a sample file, or why it fails.
    samples: [Result<String, String>; 5],
    show_keys: bool,
    message: Option<Result<String, String>>,
}

impl State {
    pub fn new() -> State {
        let base = Config::default();
        let values = Values::from_config(&base);
        let mut s = State {
            path: None,
            samples: MediaKind::ALL.map(|_| Ok(String::new())),
            base,
            saved: values.clone(),
            edit: values,
            show_keys: false,
            message: None,
        };
        s.reload();
        s
    }

    /// Re-read the config file (not the environment).
    pub fn reload(&mut self) {
        self.path = Config::default_path().ok();
        match Config::load_file(None) {
            Ok(c) => {
                self.saved = Values::from_config(&c);
                self.edit = self.saved.clone();
                self.base = c;
                self.message = None;
            }
            Err(e) => self.message = Some(Err(format!("{e:#}"))),
        }
        self.update_samples();
    }

    fn update_samples(&mut self) {
        let config = self.edit.apply(&self.base);
        self.samples = MediaKind::ALL
            .map(|k| mrn_core::format::sample(k, None, &config).map_err(|e| format!("{e:#}")));
    }

    fn changed(&self) -> bool {
        self.edit != self.saved
    }

    pub fn update(&mut self, msg: Msg) -> Task<Msg> {
        let idx = |k: MediaKind| MediaKind::ALL.iter().position(|x| *x == k).unwrap_or(0);
        match msg {
            Msg::Folder(k, s) => self.edit.folders[idx(k)] = s,
            Msg::BrowseFolder(k) => {
                return Task::perform(
                    rfd::AsyncFileDialog::new()
                        .set_title(format!("{} library folder", kind_label(k)))
                        .pick_folder(),
                    move |d| Msg::FolderPicked(k, d.map(|d| d.path().to_path_buf())),
                );
            }
            Msg::FolderPicked(k, Some(p)) => self.edit.folders[idx(k)] = p.display().to_string(),
            Msg::FolderPicked(_, None) => {}
            Msg::Preset(p) => {
                self.edit.preset = p.0;
                self.update_samples();
            }
            Msg::Template(k, t) => {
                self.edit.templates[idx(k)] = t;
                self.update_samples();
            }
            Msg::Language(l) => self.edit.language = l,
            Msg::Title(t) => self.edit.title = t,
            Msg::Order(o) => self.edit.episode_order = o,
            Msg::Up(l, i) => {
                let list = self.edit.list_mut(l);
                if i > 0 && i < list.len() {
                    list.swap(i - 1, i);
                }
            }
            Msg::Down(l, i) => {
                let list = self.edit.list_mut(l);
                if i + 1 < list.len() {
                    list.swap(i, i + 1);
                }
            }
            Msg::Remove(l, i) => {
                let list = self.edit.list_mut(l);
                if i < list.len() {
                    list.remove(i);
                }
            }
            Msg::Add(l, s) => {
                let list = self.edit.list_mut(l);
                if !list.contains(&s.0) {
                    list.push(s.0);
                }
            }
            Msg::Key(name, v) => match name {
                KeyName::Tmdb => self.edit.tmdb = v,
                KeyName::ComicVine => self.edit.comicvine = v,
                KeyName::Tvdb => self.edit.tvdb = v,
                KeyName::TvdbPin => self.edit.tvdb_pin = v,
            },
            Msg::ShowKeys(on) => self.show_keys = on,
            Msg::Save => {
                let Some(path) = self.path.clone() else {
                    self.message = Some(Err("No config location: is $HOME set?".into()));
                    return Task::none();
                };
                if let Err(e) = self.edit.order.validate() {
                    self.message = Some(Err(e));
                    return Task::none();
                }
                if let Err(e) = normalize_language(&self.edit.language) {
                    self.message = Some(Err(format!("{e:#}")));
                    return Task::none();
                }
                let edits = self.edit.edits(&self.saved);
                return Task::perform(
                    blocking(move || save_values(&path, &edits).map_err(|e| format!("{e:#}"))),
                    Msg::Saved,
                );
            }
            Msg::Saved(Ok(())) => {
                self.reload();
                self.message = Some(Ok("Saved. Changes apply to the next preview.".into()));
            }
            Msg::Saved(Err(e)) => self.message = Some(Err(e)),
            Msg::Revert => {
                self.edit = self.saved.clone();
                self.update_samples();
                self.message = None;
            }
            Msg::OpenConfig => {
                let Some(path) = self.path.clone() else {
                    return Task::none();
                };
                return Task::perform(blocking(move || open_config(path)), Msg::Opened);
            }
            Msg::Opened(r) => {
                if let Err(e) = r {
                    self.message = Some(Err(e));
                }
            }
        }
        Task::none()
    }

    pub fn view(&self) -> Element<'_, Msg> {
        let mut save = row![space().width(Fill)].spacing(10).align_y(Center);
        match &self.message {
            Some(Ok(m)) => save = save.push(text(m).size(14).style(theme::ok)),
            Some(Err(e)) => save = save.push(text(e).size(14).style(theme::bad)),
            None if self.changed() => save = save.push(text("Unsaved changes").size(14).style(theme::dim)),
            None => {}
        }
        save = save
            .push(
                button("Revert")
                    .style(theme::secondary)
                    .on_press_maybe(self.changed().then_some(Msg::Revert)),
            )
            .push(
                button(text("Save settings").font(BOLD))
                    .padding([8, 18])
                    .style(theme::primary)
                    .on_press_maybe(self.changed().then_some(Msg::Save)),
            );

        let page = column![
            row![title("Settings"), save].align_y(Center),
            self.view_folders(),
            self.view_naming(),
            self.view_metadata(),
            self.view_order(),
            self.view_keys(),
            self.view_file(),
        ]
        .spacing(14);
        scrollable(page.padding(iced::Padding::ZERO.right(16))).height(Fill).into()
    }

    fn view_folders(&self) -> Element<'_, Msg> {
        let mut c = Column::new()
            .spacing(8)
            .push(heading("Library folders"))
            .push(dim("Where each type goes when the Rename screen's library folder is empty. Leave one empty to rename those files in place."));
        for (i, k) in MediaKind::ALL.into_iter().enumerate() {
            c = c.push(
                row![
                    text(kind_label(k)).size(14).width(90),
                    input("Rename in place", &self.edit.folders[i])
                        .on_input(move |s| Msg::Folder(k, s))
                        .width(Fill),
                    button("Browse…").style(theme::secondary).on_press(Msg::BrowseFolder(k)),
                ]
                .spacing(8)
                .align_y(Center),
            );
        }
        panel(c)
    }

    fn view_naming(&self) -> Element<'_, Msg> {
        let presets: Vec<PresetOpt> = PRESETS.iter().map(|p| PresetOpt(p.to_string())).collect();
        let mut c = Column::new().spacing(10).push(heading("Naming")).push(
            row![
                text("Preset").size(14).width(90),
                select(presets, Some(PresetOpt(self.edit.preset.clone())), Msg::Preset).width(200),
                dim("A layout your media server reads. A template below replaces it for one type."),
            ]
            .spacing(8)
            .align_y(Center),
        );
        for (i, k) in MediaKind::ALL.into_iter().enumerate() {
            let sample: Element<'_, Msg> = match &self.samples[i] {
                Ok(s) => row![text("e.g.").size(12).style(theme::dim), crate::widgets::path(s, 13)]
                    .spacing(6)
                    .align_y(Center)
                    .into(),
                Err(e) => text(e.as_str()).size(12).style(theme::bad).into(),
            };
            c = c.push(
                column![
                    row![
                        text(kind_label(k)).size(14).width(90),
                        input("Use the preset", &self.edit.templates[i])
                            .on_input(move |s| Msg::Template(k, s))
                            .font(Font::MONOSPACE)
                            .width(Fill),
                    ]
                    .spacing(8)
                    .align_y(Center),
                    container(sample).padding(iced::Padding::ZERO.left(98)),
                ]
                .spacing(4),
            );
        }
        c = c.push(dim(
            "Fields: {n} title, {y} year, {s} {e} season and episode, {s00e00}, {t} episode title, \
             {abs} absolute number, {vol} {ch} {issue}. [ … ] is left out when a field inside is missing.",
        ));
        panel(c)
    }

    fn view_metadata(&self) -> Element<'_, Msg> {
        let label = |s: &'static str| text(s).size(14).width(170);
        panel(
            column![
                heading("Metadata"),
                row![
                    label("Language"),
                    input("en-US", &self.edit.language).on_input(Msg::Language).width(120),
                    dim("For TMDB titles and TheTVDB episode names, e.g. de or pt-BR."),
                ]
                .spacing(8)
                .align_y(Center),
                row![
                    label("Anime and manga titles"),
                    select(TITLES, Some(self.edit.title), Msg::Title).width(160),
                    dim("Romaji: Sousou no Frieren. English: Frieren: Beyond Journey’s End."),
                ]
                .spacing(8)
                .align_y(Center),
                row![
                    label("Episode order"),
                    select(ORDERS, Some(self.edit.episode_order), Msg::Order).width(160),
                    dim("Which numbering your files follow. DVD suits some box sets; absolute counts across seasons."),
                ]
                .spacing(8)
                .align_y(Center),
            ]
            .spacing(10),
        )
    }

    fn view_order(&self) -> Element<'_, Msg> {
        let mut c = Column::new()
            .spacing(12)
            .push(heading("Search order"))
            .push(dim("Sources are tried top to bottom; a later one is only asked when the earlier ones find no sure match. Movies and TV always use TMDB, comics ComicVine."));
        for l in OrderList::ALL {
            let list = self.edit.order.get(l);
            let mut items = Column::new().spacing(4);
            for (i, s) in list.iter().enumerate() {
                items = items.push(
                    row![
                        text(format!("{}.", i + 1)).size(13).style(theme::dim).width(22),
                        text(source_label(*s)).size(14).width(Fill),
                        button(text("Up").size(12)).style(theme::link).on_press_maybe((i > 0).then_some(Msg::Up(l, i))),
                        button(text("Down").size(12))
                            .style(theme::link)
                            .on_press_maybe((i + 1 < list.len()).then_some(Msg::Down(l, i))),
                        button(text("Remove").size(12)).style(theme::link).on_press(Msg::Remove(l, i)),
                    ]
                    .spacing(6)
                    .align_y(Center),
                );
            }
            if list.is_empty() {
                items = items.push(dim(if l == OrderList::AnimeEpisodes {
                    "None: anime keep absolute numbers and get no episode titles."
                } else {
                    "Empty: add a source."
                }));
            }
            let addable: Vec<SourceOpt> = l
                .allowed()
                .into_iter()
                .filter(|s| !list.contains(s))
                .map(SourceOpt)
                .collect();
            let add: Element<'_, Msg> = if addable.is_empty() {
                space().into()
            } else {
                select(addable, None::<SourceOpt>, move |s| Msg::Add(l, s))
                    .placeholder("Add a source")
                    .width(220)
                    .into()
            };
            c = c.push(
                row![
                    text(list_label(l)).size(14).width(170),
                    column![items, add].spacing(6).width(Fill),
                ]
                .spacing(8),
            );
        }
        panel(c)
    }

    fn view_keys<'a>(&'a self) -> Element<'a, Msg> {
        let secure = !self.show_keys;
        let field = |label: &'static str, hint: &'static str, value: &'a String, name: KeyName| {
            row![
                text(label).size(14).width(90),
                input(hint, value)
                    .on_input(move |s| Msg::Key(name, s))
                    .secure(secure)
                    .width(Fill),
            ]
            .spacing(8)
            .align_y(Center)
        };
        let env_note = |var: &str| -> Option<Element<'a, Msg>> {
            std::env::var_os(var).is_some().then(|| {
                text(format!("{var} is set in the environment and is used instead."))
                    .size(13)
                    .style(theme::warn)
                    .into()
            })
        };
        let mut c = Column::new()
            .spacing(8)
            .push(heading("API keys"))
            .push(field("TMDB", "Needed for movies and TV", &self.edit.tmdb, KeyName::Tmdb))
            .push(dim("Free at themoviedb.org, Settings, API. A v3 key or a v4 read token both work."));
        c = c.push(env_note("TMDB_API_KEY"));
        c = c
            .push(field("ComicVine", "Optional, for western comics", &self.edit.comicvine, KeyName::ComicVine))
            .push(dim("Free at comicvine.gamespot.com/api. Without one, comics are named from the file name."));
        c = c.push(env_note("COMICVINE_API_KEY"));
        c = c.push(
            row![
                field("TheTVDB", "Optional, anime episode titles", &self.edit.tvdb, KeyName::Tvdb),
                input("PIN", &self.edit.tvdb_pin)
                    .on_input(|s| Msg::Key(KeyName::TvdbPin, s))
                    .secure(secure)
                    .width(110),
            ]
            .spacing(8)
            .align_y(Center),
        );
        c = c.push(dim("From thetvdb.com, Dashboard, API keys. The PIN is only for keys that ask for one."));
        c = c.push(env_note("TVDB_API_KEY"));
        c = c.push(check(self.show_keys).label("Show keys").text_size(14).on_toggle(Msg::ShowKeys));
        panel(c)
    }

    fn view_file(&self) -> Element<'_, Msg> {
        let path = self
            .path
            .as_ref()
            .map(|p| p.display().to_string())
            .unwrap_or_else(|| "unknown".into());
        panel(
            column![
                heading("Configuration file"),
                text(path).size(13).font(Font::MONOSPACE),
                dim("Everything above is saved here, with its comments kept. Other defaults (threshold, concurrency, cache time) are edited in the file."),
                button("Open in editor").style(theme::secondary).on_press(Msg::OpenConfig),
            ]
            .spacing(8),
        )
    }
}

/// Open the config file with the desktop's default handler, creating it from
/// the starter template first.
fn open_config(path: PathBuf) -> Result<(), String> {
    if !path.exists() {
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
        }
        std::fs::write(&path, Config::template()).map_err(|e| e.to_string())?;
    }
    std::process::Command::new("xdg-open")
        .arg(&path)
        .spawn()
        .map(|_| ())
        .map_err(|e| format!("could not run xdg-open: {e}"))
}
