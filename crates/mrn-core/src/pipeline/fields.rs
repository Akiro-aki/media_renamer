//! Template fields for one file, and its target path.

use std::path::{Path, PathBuf};

use anyhow::Result;

use super::Match;
use crate::MediaKind;
use crate::format::{Fields, Formatter};
use crate::parse::ParsedInfo;
use crate::providers::{Episode, Issue, Source};
use crate::scan::MediaFile;

/// Template fields holding an entry's id on one site, from the match itself
/// or its cross-site ids.
pub(super) const ID_FIELDS: [(&str, Source); 4] = [
    ("tmdbid", Source::Tmdb),
    ("anilistid", Source::Anilist),
    ("malid", Source::Mal),
    ("mangabakaid", Source::Mangabaka),
];

/// Template fields for one file.
pub fn build_fields(
    file: &MediaFile,
    info: &ParsedInfo,
    kind: MediaKind,
    matched: Option<&Match>,
    episodes: &[Episode],
    issue: Option<&Issue>,
) -> Fields {
    let mut f = Fields::default();
    let c = matched.map(|m| &*m.candidate);

    f.set_text(
        "n",
        c.map(|c| c.title.clone())
            .filter(|t| !t.trim().is_empty())
            .or_else(|| info.title.clone()),
    );
    f.set_num("y", c.and_then(|c| c.year).or(info.year).map(f64::from));
    f.set_text("kind", Some(kind.as_str()));
    if let Some(c) = c {
        f.set_text("id", Some(c.id.clone()));
        f.set_text("source", Some(c.source().as_str()));
        for (field, source) in ID_FIELDS {
            f.set_text(field, c.id_for(source).map(String::from));
        }
        f.set_text("publisher", c.publisher.clone());
    }

    // Episode numbers: from the filename, or mapped from absolute numbers
    // through the provider's episode list.
    let (season, numbers): (Option<u32>, Vec<u32>) = if !info.episodes.is_empty() {
        (info.season, info.episodes.clone())
    } else if !episodes.is_empty() {
        (
            Some(episodes[0].season),
            episodes.iter().map(|e| e.episode).collect(),
        )
    } else {
        (info.season, Vec::new())
    };
    if let Some(s) = season {
        f.set_num("s", Some(s as f64));
    }
    if !numbers.is_empty() {
        f.set_nums("e", &numbers.iter().map(|&n| n as f64).collect::<Vec<_>>());
        if let Some(s) = season {
            let mut code = format!("S{s:02}E{:02}", numbers[0]);
            for n in &numbers[1..] {
                code.push_str(&format!("-E{n:02}"));
            }
            f.set_text("s00e00", Some(code));
            f.set_text("sxe", Some(format!("{s}x{:02}", numbers[0])));
        }
    }

    let absolute: Vec<f64> = if !info.absolute.is_empty() {
        info.absolute.iter().map(|&a| a as f64).collect()
    } else {
        episodes.iter().filter_map(|e| e.absolute).map(f64::from).collect()
    };
    f.set_nums("abs", &absolute);

    let mut titles: Vec<&str> = Vec::new();
    for t in episodes.iter().filter_map(|e| e.title.as_deref()) {
        if !titles.contains(&t) {
            titles.push(t);
        }
    }
    let title = if titles.is_empty() {
        issue.and_then(|i| i.title.clone())
    } else {
        Some(titles.join(" & "))
    };
    f.set_text("t", title);
    f.set_text(
        "d",
        info.date
            .map(|d| d.to_string())
            .or_else(|| episodes.first().and_then(|e| e.air_date.clone())),
    );

    f.set_num("vol", info.volume);
    f.set_num("ch", info.chapter);
    f.set_num("issue", info.issue);

    f.set_text("vf", info.resolution.clone());
    f.set_text("vs", info.source.clone());
    f.set_text("vc", info.video_codec.clone());
    f.set_text("ac", info.audio_codec.clone());
    f.set_text("group", info.group.clone());
    f.set_text("crc", info.crc32.clone());
    f.set_text("ot", info.title.clone());
    f.set_text(
        "orig",
        file.path.file_stem().map(|s| s.to_string_lossy().into_owned()),
    );
    f
}

pub(super) fn render_target(fmt: &Formatter, fields: &Fields, src: &Path, root: Option<&Path>) -> Result<PathBuf> {
    let rel = fmt.render(fields, root.is_some())?;
    let base = match root {
        Some(r) => r.to_path_buf(),
        None => src.parent().map(Path::to_path_buf).unwrap_or_default(),
    };
    let mut target = base.join(rel);
    let name = target
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();
    match src.extension() {
        Some(ext) => target.set_file_name(format!("{name}.{}", ext.to_string_lossy())),
        None => target.set_file_name(name),
    }
    Ok(target)
}
