//! The Rename screen's last sources and options, kept between runs in
//! `~/.local/share/mrn/gui.json`. Only the GUI reads it; a missing or
//! unreadable file just means defaults.

use std::path::PathBuf;

use mrn_core::MediaKind;
use mrn_core::config::{EpisodeOrder, TitlePreference};
use mrn_core::ops::{Action, Conflict};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Saved {
    pub sources: Vec<PathBuf>,
    pub output: String,
    pub kind: Option<MediaKind>,
    /// `None`: the config's naming; a preset name; or `custom`.
    pub format: Option<String>,
    pub template: String,
    pub action: Option<Action>,
    pub conflict: Option<Conflict>,
    pub recursive: bool,
    pub offline: bool,
    pub nfo: Option<bool>,
    pub artwork: Option<bool>,
    pub comicinfo: Option<bool>,
    pub embed_cover: Option<bool>,
    pub clean: bool,
    pub order: Option<EpisodeOrder>,
    pub title: Option<TitlePreference>,
}

impl Default for Saved {
    fn default() -> Self {
        Saved {
            sources: Vec::new(),
            output: String::new(),
            kind: None,
            format: None,
            template: String::new(),
            action: None,
            conflict: None,
            recursive: true,
            offline: false,
            nfo: None,
            artwork: None,
            comicinfo: None,
            embed_cover: None,
            clean: false,
            order: None,
            title: None,
        }
    }
}

fn file() -> Option<PathBuf> {
    mrn_core::config::dirs().ok().map(|d| d.data.join("gui.json"))
}

impl Saved {
    pub fn load() -> Saved {
        file()
            .and_then(|f| std::fs::read(f).ok())
            .and_then(|b| serde_json::from_slice(&b).ok())
            .unwrap_or_default()
    }

    /// Write through a temporary file; errors are only logged.
    pub fn store(&self) {
        let Some(path) = file() else { return };
        let write = || -> std::io::Result<()> {
            if let Some(dir) = path.parent() {
                std::fs::create_dir_all(dir)?;
            }
            let tmp = path.with_extension("json.part");
            std::fs::write(&tmp, serde_json::to_vec_pretty(self)?)?;
            std::fs::rename(tmp, &path)
        };
        if let Err(e) = write() {
            eprintln!("mrn-gui: could not save {}: {e}", path.display());
        }
    }
}
