//! Finding an entry from one site on another by title (anime on TheTVDB and
//! TMDB for episode titles, manga on MangaDex for volume covers).

use anyhow::Result;

use super::Engine;
use crate::MediaKind;
use crate::matcher;
use crate::providers::{Candidate, Provider, SeriesInfo, Source, VolumeCovers};

/// Minimum title similarity for accepting an entry on another site.
pub(super) const CROSS_REF_THRESHOLD: f64 = 0.85;

impl Engine {
    /// TheTVDB episode list for an anime from another source, found by title
    /// like on TMDB. Skipped without a TheTVDB key.
    pub(super) async fn tvdb_series_by_title(&self, c: &Candidate) -> Result<Option<SeriesInfo>> {
        let Some(tvdb) = &self.providers.tvdb else {
            return Ok(None);
        };
        let mut queries: Vec<&str> = Vec::new();
        for q in c.english_title.iter().chain(std::iter::once(&c.title)) {
            if !queries.contains(&q.as_str()) {
                queries.push(q);
            }
        }
        for q in queries {
            let found = tvdb.search_series(q).await?;
            let ranked = matcher::rank(q, c.year, found);
            if let Some(best) = ranked.first()
                && best.score >= CROSS_REF_THRESHOLD
            {
                tracing::debug!("anime '{}' → TheTVDB '{}'", c.title, best.candidate.label());
                return Ok(Some(tvdb.series(&best.candidate.id).await?));
            }
        }
        Ok(None)
    }

    /// TMDB episode list for an anime from another source, found by title.
    pub(super) async fn tmdb_series_by_title(&self, c: &Candidate) -> Result<Option<SeriesInfo>> {
        let Some(tmdb) = &self.providers.tmdb else {
            return Ok(None);
        };
        let mut queries: Vec<&str> = Vec::new();
        for q in c.english_title.iter().chain(std::iter::once(&c.title)) {
            if !queries.contains(&q.as_str()) {
                queries.push(q);
            }
        }
        for q in queries {
            let found = tmdb.search(q, c.year, MediaKind::Tv).await?;
            let ranked = matcher::rank(q, c.year, found);
            if let Some(best) = ranked.first()
                && best.score >= CROSS_REF_THRESHOLD
            {
                tracing::debug!("anime '{}' → TMDB '{}'", c.title, best.candidate.label());
                return Ok(Some(tmdb.series(&best.candidate).await?));
            }
        }
        Ok(None)
    }


    /// MangaDex volume covers for a manga matched on any source. `None` when
    /// it isn't on MangaDex or has no volume covers.
    pub(super) async fn manga_covers(&self, c: &Candidate, chapters: bool) -> Result<Option<VolumeCovers>> {
        let id = match c.id_for(Source::Mangadex) {
            Some(id) => id.to_string(),
            None => match self.mangadex_by_title(c).await? {
                Some(id) => id,
                None => return Ok(None),
            },
        };
        let covers = self.providers.mangadex.volume_covers(&id, chapters).await?;
        Ok((!covers.volumes.is_empty()).then_some(covers))
    }

    /// Find a manga from another source on MangaDex. A shared AniList or MAL
    /// id settles it either way; otherwise the title must score at least
    /// [`CROSS_REF_THRESHOLD`].
    pub(super) async fn mangadex_by_title(&self, c: &Candidate) -> Result<Option<String>> {
        let same = |m: &Candidate, s: Source| match (c.id_for(s), m.id_for(s)) {
            (Some(a), Some(b)) => Some(a == b),
            _ => None,
        };
        let mut queries: Vec<&str> = Vec::new();
        for q in c.english_title.iter().chain(std::iter::once(&c.title)) {
            if !queries.contains(&q.as_str()) {
                queries.push(q);
            }
        }
        for q in queries {
            let found = self.providers.mangadex.search(q, c.year, MediaKind::Manga).await?;
            if let Some(m) = found
                .iter()
                .find(|m| same(m, Source::Anilist) == Some(true) || same(m, Source::Mal) == Some(true))
            {
                return Ok(Some(m.id.clone()));
            }
            let unrelated = |m: &Candidate| same(m, Source::Anilist) == Some(false) || same(m, Source::Mal) == Some(false);
            let found: Vec<Candidate> = found.into_iter().filter(|m| !unrelated(m)).collect();
            let ranked = matcher::rank(q, c.year, found);
            if let Some(best) = ranked.first()
                && best.score >= CROSS_REF_THRESHOLD
            {
                tracing::debug!("manga '{}' → MangaDex '{}'", c.title, best.candidate.label());
                return Ok(Some(best.candidate.id.clone()));
            }
        }
        Ok(None)
    }

}
