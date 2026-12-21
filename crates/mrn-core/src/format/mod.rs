//! Turn metadata into a destination path using templates.

pub mod presets;
pub mod sanitize;
pub mod template;

use std::collections::BTreeMap;
use std::path::PathBuf;

use anyhow::{Result, anyhow, bail};

use crate::MediaKind;
use crate::config::Config;
pub use template::{MissingField, Template, TemplateError};

/// Longest file stem we produce, leaving room for sidecar suffixes such as
/// `.en.forced.srt` within the usual 255-byte name limit.
const MAX_STEM_BYTES: usize = 230;
const MAX_DIR_BYTES: usize = 255;

/// What `format` (a preset name or template; `None` for the config's)
/// makes of a typical file of `kind`, e.g. to preview a template while it
/// is edited. Shows folders as if a library root were set.
pub fn sample(kind: MediaKind, format: Option<&str>, config: &Config) -> Result<String> {
    let formatter = Formatter::for_kind(kind, format, config)?;
    let (fields, ext) = sample_fields(kind);
    Ok(format!("{}.{ext}", formatter.render(&fields, true)?.display()))
}

/// Fields of a realistic file of each kind.
fn sample_fields(kind: MediaKind) -> (Fields, &'static str) {
    let mut f = Fields::default();
    f.set_text("kind", Some(kind.as_str()));
    let ext = match kind {
        MediaKind::Movie => {
            f.set_text("n", Some("Dune"));
            f.set_num("y", Some(2021.0));
            f.set_text("id", Some("438631"));
            f.set_text("source", Some("tmdb"));
            f.set_text("tmdbid", Some("438631"));
            f.set_text("vf", Some("2160p"));
            "mkv"
        }
        MediaKind::Tv => {
            f.set_text("n", Some("The Expanse"));
            f.set_num("y", Some(2015.0));
            f.set_text("id", Some("63639"));
            f.set_text("source", Some("tmdb"));
            f.set_text("tmdbid", Some("63639"));
            f.set_num("s", Some(2.0));
            f.set_nums("e", &[5.0]);
            f.set_text("s00e00", Some("S02E05"));
            f.set_text("sxe", Some("2x05"));
            f.set_nums("abs", &[18.0]);
            f.set_text("t", Some("Home"));
            f.set_text("d", Some("2017-03-01"));
            f.set_text("vf", Some("1080p"));
            "mkv"
        }
        MediaKind::Anime => {
            f.set_text("n", Some("Sousou no Frieren"));
            f.set_num("y", Some(2023.0));
            f.set_text("id", Some("154587"));
            f.set_text("source", Some("anilist"));
            f.set_text("anilistid", Some("154587"));
            f.set_text("malid", Some("52991"));
            f.set_text("tmdbid", Some("209867"));
            f.set_num("s", Some(1.0));
            f.set_nums("e", &[12.0]);
            f.set_text("s00e00", Some("S01E12"));
            f.set_text("sxe", Some("1x12"));
            f.set_nums("abs", &[12.0]);
            f.set_text("t", Some("A Real Hero"));
            f.set_text("group", Some("SubsPlease"));
            f.set_text("vf", Some("1080p"));
            "mkv"
        }
        MediaKind::Comic => {
            f.set_text("n", Some("Saga"));
            f.set_num("y", Some(2012.0));
            f.set_text("id", Some("43968"));
            f.set_text("source", Some("comicvine"));
            f.set_text("publisher", Some("Image"));
            f.set_num("issue", Some(1.0));
            f.set_text("t", Some("Chapter One"));
            "cbz"
        }
        MediaKind::Manga => {
            f.set_text("n", Some("One Piece"));
            f.set_num("y", Some(1997.0));
            f.set_text("id", Some("30013"));
            f.set_text("source", Some("anilist"));
            f.set_text("anilistid", Some("30013"));
            f.set_num("vol", Some(1.0));
            f.set_num("ch", Some(1.0));
            "cbz"
        }
    };
    f.set_text("ot", f.get("n").and_then(|v| match v {
        Value::Text(t) => Some(t.clone()),
        _ => None,
    }));
    f.set_text("orig", Some("original file name"));
    (f, ext)
}

/// A value a template field can take.
#[derive(Debug, Clone, PartialEq)]
pub enum Value {
    Text(String),
    Number(f64),
    Numbers(Vec<f64>),
}

/// Named values available to templates.
#[derive(Debug, Clone, Default)]
pub struct Fields(BTreeMap<String, Value>);

impl Fields {
    pub fn set(&mut self, name: &str, value: Value) {
        self.0.insert(name.to_string(), value);
    }

    pub fn set_text(&mut self, name: &str, value: Option<impl Into<String>>) {
        if let Some(v) = value {
            let v = v.into();
            if !v.trim().is_empty() {
                self.set(name, Value::Text(v));
            }
        }
    }

    pub fn set_num(&mut self, name: &str, value: Option<f64>) {
        if let Some(v) = value {
            self.set(name, Value::Number(v));
        }
    }

    pub fn set_nums(&mut self, name: &str, values: &[f64]) {
        if !values.is_empty() {
            self.set(name, Value::Numbers(values.to_vec()));
        }
    }

    pub fn get(&self, name: &str) -> Option<&Value> {
        self.0.get(name)
    }

    pub fn iter(&self) -> impl Iterator<Item = (&String, &Value)> {
        self.0.iter()
    }
}

/// The templates to try, in order, for one media kind.
#[derive(Debug, Clone)]
pub struct Formatter {
    templates: Vec<Template>,
    windows_safe: bool,
}

impl Formatter {
    /// Build from a `--format` value (preset name or template), the config's
    /// per-kind template, or the configured preset.
    pub fn for_kind(kind: MediaKind, format_arg: Option<&str>, config: &Config) -> Result<Formatter> {
        let sources: Vec<String> = match format_arg {
            Some(f) if presets::PRESETS.contains(&f) => preset_templates(f, kind)?,
            Some(f) => vec![f.to_string()],
            None => match config.format.get(kind) {
                Some(t) => vec![t.clone()],
                None => preset_templates(&config.general.preset, kind)?,
            },
        };
        let templates = sources
            .iter()
            .map(|s| Template::parse(s).map_err(|e| anyhow!("{e}\n  in template: {s}")))
            .collect::<Result<Vec<_>>>()?;
        Ok(Formatter {
            templates,
            windows_safe: config.general.windows_safe,
        })
    }

    pub fn uses_field(&self, name: &str) -> bool {
        self.templates.iter().any(|t| t.uses_field(name))
    }

    pub fn from_templates(templates: Vec<Template>, windows_safe: bool) -> Formatter {
        Formatter {
            templates,
            windows_safe,
        }
    }

    /// Render a relative destination path (without extension). If
    /// `keep_folders` is false only the last component (the file name) is kept.
    pub fn render(&self, fields: &Fields, keep_folders: bool) -> Result<PathBuf> {
        let mut first_missing = None;
        for t in &self.templates {
            match t.render(fields, self.windows_safe) {
                Ok(s) => return self.to_path(&s, keep_folders),
                Err(MissingField(name)) => {
                    first_missing.get_or_insert(name);
                }
            }
        }
        let name = first_missing.unwrap_or_default();
        bail!(
            "missing value for {{{name}}} (template: {})",
            self.templates
                .first()
                .map(|t| t.source())
                .unwrap_or_default()
        )
    }

    fn to_path(&self, rendered: &str, keep_folders: bool) -> Result<PathBuf> {
        let parts: Vec<&str> = rendered.split('/').collect();
        let last = parts.len() - 1;
        let mut path = PathBuf::new();
        for (i, part) in parts.iter().enumerate() {
            if !keep_folders && i != last {
                continue;
            }
            let max = if i == last { MAX_STEM_BYTES } else { MAX_DIR_BYTES };
            let clean = sanitize::component(part, self.windows_safe, max);
            if !clean.is_empty() {
                path.push(clean);
            }
        }
        if path.as_os_str().is_empty() || rendered.ends_with('/') {
            bail!("template produced an empty file name: '{rendered}'");
        }
        Ok(path)
    }
}

fn preset_templates(preset: &str, kind: MediaKind) -> Result<Vec<String>> {
    presets::templates(preset, kind)
        .map(|v| v.into_iter().map(String::from).collect())
        .ok_or_else(|| {
            anyhow!(
                "unknown preset '{preset}' (available: {})",
                presets::PRESETS.join(", ")
            )
        })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn falls_back_and_strips_folders() {
        let cfg = Config::default();
        let f = Formatter::for_kind(MediaKind::Tv, None, &cfg).unwrap();
        let mut fields = Fields::default();
        fields.set_text("n", Some("The Daily Show"));
        fields.set_text("d", Some("2024-01-02"));
        let full = f.render(&fields, true).unwrap();
        assert_eq!(full, PathBuf::from("The Daily Show/The Daily Show - 2024-01-02"));
        let flat = f.render(&fields, false).unwrap();
        assert_eq!(flat, PathBuf::from("The Daily Show - 2024-01-02"));
    }

    #[test]
    fn custom_format_and_errors() {
        let cfg = Config::default();
        assert!(Formatter::for_kind(MediaKind::Tv, Some("nope-preset {x}"), &cfg).is_err());
        let f = Formatter::for_kind(MediaKind::Movie, Some("{n} {vf}"), &cfg).unwrap();
        let mut fields = Fields::default();
        fields.set_text("n", Some("Dune"));
        let err = f.render(&fields, true).unwrap_err().to_string();
        assert!(err.contains("{vf}"), "{err}");
    }
}

#[cfg(test)]
mod sample_tests {
    use super::*;

    #[test]
    fn samples_render_presets_and_templates() {
        let config = Config::default();
        assert_eq!(
            sample(MediaKind::Tv, Some("jellyfin"), &config).unwrap(),
            "The Expanse (2015)/Season 02/The Expanse - S02E05 - Home.mkv"
        );
        assert_eq!(
            sample(MediaKind::Manga, Some("{n}/{n} v{vol:02}"), &config).unwrap(),
            "One Piece/One Piece v01.cbz"
        );
        assert!(sample(MediaKind::Movie, Some("{nope}"), &config).is_err());
    }
}
