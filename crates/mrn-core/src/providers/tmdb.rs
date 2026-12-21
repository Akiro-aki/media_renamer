//! TMDB v3: movies and TV (also used for anime episode titles).

use std::sync::Arc;

use anyhow::{Context, Result};
use async_trait::async_trait;
use serde::Deserialize;
use serde_json::Value;

use super::{Candidate, Episode, Http, Provider, SeriesInfo, Source, year_of};
use crate::MediaKind;
use crate::config::EpisodeOrder;

const BASE: &str = "https://api.themoviedb.org/3";
const IMAGE_BASE: &str = "https://image.tmdb.org/t/p/original";

pub struct Tmdb {
    http: Arc<Http>,
    key: String,
    language: String,
    base: String,
    order: EpisodeOrder,
}

#[derive(Deserialize)]
struct Page<T> {
    #[serde(default = "Vec::new")]
    results: Vec<T>,
}

#[derive(Deserialize)]
struct MovieJson {
    id: u64,
    title: Option<String>,
    original_title: Option<String>,
    release_date: Option<String>,
    overview: Option<String>,
    poster_path: Option<String>,
    backdrop_path: Option<String>,
    #[serde(default)]
    genres: Vec<Genre>,
}

#[derive(Deserialize)]
struct TvJson {
    id: u64,
    name: Option<String>,
    original_name: Option<String>,
    first_air_date: Option<String>,
    overview: Option<String>,
    poster_path: Option<String>,
    backdrop_path: Option<String>,
    #[serde(default)]
    genres: Vec<Genre>,
    #[serde(default)]
    seasons: Vec<SeasonSummary>,
}

#[derive(Deserialize)]
struct Genre {
    name: String,
}

#[derive(Deserialize)]
struct SeasonSummary {
    season_number: u32,
    poster_path: Option<String>,
}

#[derive(Deserialize)]
struct SeasonJson {
    #[serde(default)]
    episodes: Vec<EpisodeJson>,
}

#[derive(Deserialize)]
struct EpisodeJson {
    season_number: u32,
    episode_number: u32,
    name: Option<String>,
    air_date: Option<String>,
    overview: Option<String>,
}

/// One of a show's episode groups (`/tv/{id}/episode_groups`): an alternative
/// order. TMDB's types: 1 original air date, 2 absolute, 3 DVD, 4 digital,
/// 5 story arc, 6 production, 7 TV.
#[derive(Deserialize)]
struct GroupSummary {
    id: String,
    #[serde(rename = "type")]
    kind: u8,
    #[serde(default)]
    episode_count: u32,
}

#[derive(Deserialize)]
struct GroupJson {
    #[serde(default)]
    groups: Vec<GroupSeason>,
}

/// A "season" of an episode group, holding aired episodes in its own order.
#[derive(Deserialize)]
struct GroupSeason {
    #[serde(default)]
    name: String,
    #[serde(default)]
    order: u32,
    #[serde(default)]
    episodes: Vec<GroupEpisode>,
}

#[derive(Deserialize)]
struct GroupEpisode {
    season_number: u32,
    episode_number: u32,
    #[serde(default)]
    order: u32,
}

const GROUP_ABSOLUTE: u8 = 2;
const GROUP_DVD: u8 = 3;

impl Tmdb {
    pub fn new(http: Arc<Http>, key: String, language: String) -> Tmdb {
        Tmdb {
            http,
            key,
            language,
            base: BASE.to_string(),
            order: EpisodeOrder::Aired,
        }
    }

    /// Number episodes in this order, through the show's episode groups.
    pub fn with_order(mut self, order: EpisodeOrder) -> Tmdb {
        self.order = order;
        self
    }

    /// The show's largest episode group of `kind`, if it has one.
    async fn episode_group(&self, id: &str, kind: u8) -> Result<Option<Vec<GroupSeason>>> {
        let v = self.get(&format!("/tv/{id}/episode_groups"), vec![]).await?;
        let list: Page<GroupSummary> = serde_json::from_value(v).context("TMDB episode groups")?;
        let Some(best) = list
            .results
            .into_iter()
            .filter(|g| g.kind == kind)
            .max_by_key(|g| g.episode_count)
        else {
            return Ok(None);
        };
        let v = self.get(&format!("/tv/episode_group/{}", best.id), vec![]).await?;
        let group: GroupJson = serde_json::from_value(v).context("TMDB episode group")?;
        Ok(Some(group.groups))
    }

    /// Point at a different API root (tests).
    pub fn with_base_url(mut self, base: impl Into<String>) -> Tmdb {
        self.base = base.into();
        self
    }

    async fn get(&self, path: &str, mut query: Vec<(&str, String)>) -> Result<Value> {
        query.push(("language", self.language.clone()));
        let mut headers = Vec::new();
        // v4 read access tokens are JWTs; v3 keys are 32 hex chars.
        if self.key.starts_with("eyJ") {
            headers.push(("Authorization", format!("Bearer {}", self.key)));
        } else {
            query.push(("api_key", self.key.clone()));
        }
        self.http
            .get_json(&format!("{}{path}", self.base), &query, &headers, &["api_key"])
            .await
    }

    fn image(path: Option<&String>) -> Option<String> {
        path.filter(|p| !p.is_empty())
            .map(|p| format!("{IMAGE_BASE}{p}"))
    }

    fn movie_candidate(m: MovieJson) -> Candidate {
        let title = m.title.clone().unwrap_or_default();
        let alt = m.original_title.into_iter().filter(|t| *t != title).collect();
        Candidate {
            source: Some(Source::Tmdb),
            id: m.id.to_string(),
            kind: Some(MediaKind::Movie),
            alt_titles: alt,
            year: year_of(m.release_date.as_deref()),
            overview: m.overview.filter(|o| !o.is_empty()),
            poster: Self::image(m.poster_path.as_ref()),
            backdrop: Self::image(m.backdrop_path.as_ref()),
            genres: m.genres.into_iter().map(|g| g.name).collect(),
            url: Some(format!("https://www.themoviedb.org/movie/{}", m.id)),
            title,
            ..Default::default()
        }
    }

    fn tv_candidate(t: TvJson) -> Candidate {
        let title = t.name.clone().unwrap_or_default();
        let alt = t.original_name.into_iter().filter(|n| *n != title).collect();
        Candidate {
            source: Some(Source::Tmdb),
            id: t.id.to_string(),
            kind: Some(MediaKind::Tv),
            alt_titles: alt,
            year: year_of(t.first_air_date.as_deref()),
            overview: t.overview.filter(|o| !o.is_empty()),
            poster: Self::image(t.poster_path.as_ref()),
            backdrop: Self::image(t.backdrop_path.as_ref()),
            genres: t.genres.into_iter().map(|g| g.name).collect(),
            url: Some(format!("https://www.themoviedb.org/tv/{}", t.id)),
            title,
            ..Default::default()
        }
    }

    async fn search_once(&self, query: &str, year: Option<u16>, kind: MediaKind) -> Result<Vec<Candidate>> {
        let mut q = vec![("query", query.to_string())];
        if kind == MediaKind::Movie {
            if let Some(y) = year {
                q.push(("year", y.to_string()));
            }
            let v = self.get("/search/movie", q).await?;
            let page: Page<MovieJson> = serde_json::from_value(v).context("TMDB movie search")?;
            Ok(page.results.into_iter().take(10).map(Self::movie_candidate).collect())
        } else {
            if let Some(y) = year {
                q.push(("first_air_date_year", y.to_string()));
            }
            let v = self.get("/search/tv", q).await?;
            let page: Page<TvJson> = serde_json::from_value(v).context("TMDB TV search")?;
            Ok(page.results.into_iter().take(10).map(Self::tv_candidate).collect())
        }
    }
}

#[async_trait]
impl Provider for Tmdb {
    fn source(&self) -> Source {
        Source::Tmdb
    }

    async fn search(&self, query: &str, year: Option<u16>, kind: MediaKind) -> Result<Vec<Candidate>> {
        let results = self.search_once(query, year, kind).await?;
        // A wrong year in the filename should not hide the right show.
        if results.is_empty() && year.is_some() {
            return self.search_once(query, None, kind).await;
        }
        Ok(results)
    }

    async fn lookup(&self, id: &str, kind: MediaKind) -> Result<Candidate> {
        if kind == MediaKind::Movie {
            let v = self.get(&format!("/movie/{id}"), vec![]).await?;
            Ok(Self::movie_candidate(serde_json::from_value(v).context("TMDB movie")?))
        } else {
            let v = self.get(&format!("/tv/{id}"), vec![]).await?;
            let mut c = Self::tv_candidate(serde_json::from_value(v).context("TMDB TV show")?);
            c.kind = Some(kind);
            Ok(c)
        }
    }

    async fn series(&self, candidate: &Candidate) -> Result<SeriesInfo> {
        let id = &candidate.id;
        let v = self.get(&format!("/tv/{id}"), vec![]).await?;
        let show: TvJson = serde_json::from_value(v).context("TMDB TV show")?;

        let mut info = SeriesInfo::default();
        let mut numbers: Vec<u32> = show.seasons.iter().map(|s| s.season_number).collect();
        numbers.sort_unstable();
        for s in &show.seasons {
            if let Some(p) = Self::image(s.poster_path.as_ref()) {
                info.season_posters.insert(s.season_number, p);
            }
        }

        let seasons = futures::future::try_join_all(numbers.iter().map(|n| async move {
            let v = self.get(&format!("/tv/{id}/season/{n}"), vec![]).await?;
            serde_json::from_value::<SeasonJson>(v).context("TMDB season")
        }))
        .await?;

        // Absolute numbering counts regular seasons in order; specials (0) have none.
        let mut absolute = 0;
        for season in seasons {
            for e in season.episodes {
                let abs = if e.season_number > 0 {
                    absolute += 1;
                    Some(absolute)
                } else {
                    None
                };
                info.episodes.push(Episode {
                    season: e.season_number,
                    episode: e.episode_number,
                    absolute: abs,
                    title: e.name.filter(|n| !n.is_empty()),
                    air_date: e.air_date.filter(|d| !d.is_empty()),
                    overview: e.overview.filter(|o| !o.is_empty()),
                });
            }
        }

        let (kind, label) = match self.order {
            EpisodeOrder::Aired => return Ok(info),
            EpisodeOrder::Dvd => (GROUP_DVD, "DVD"),
            EpisodeOrder::Absolute => (GROUP_ABSOLUTE, "absolute"),
        };
        match self.episode_group(id, kind).await? {
            Some(groups) => Ok(reorder(info, groups, self.order)),
            None => {
                let name = show.name.as_deref().unwrap_or(id);
                info.notes.push(format!("TMDB has no {label} order for '{name}'; using the aired order"));
                Ok(info)
            }
        }
    }
}

/// The aired list renumbered by an episode group. For the DVD order each
/// group is a season (one named like "Specials" is season 0) and episodes are
/// numbered by their place in it. For the absolute order only the absolute
/// numbers change: files with a season keep the aired numbers. Titles and
/// dates come from the aired list, which is in the configured language.
fn reorder(aired: SeriesInfo, mut groups: Vec<GroupSeason>, order: EpisodeOrder) -> SeriesInfo {
    groups.sort_by_key(|g| g.order);
    let find = |e: &GroupEpisode| {
        aired
            .episodes
            .iter()
            .find(|a| a.season == e.season_number && a.episode == e.episode_number)
    };
    let special = |g: &GroupSeason| g.name.to_lowercase().contains("special");

    let mut out = SeriesInfo {
        episodes: Vec::new(),
        season_posters: aired.season_posters.clone(),
        single_entry: aired.single_entry,
        notes: aired.notes.clone(),
    };
    match order {
        EpisodeOrder::Aired => return aired,
        EpisodeOrder::Dvd => {
            let (mut season, mut absolute) = (0, 0);
            for g in &mut groups {
                let number = if special(g) {
                    0
                } else {
                    season += 1;
                    season
                };
                g.episodes.sort_by_key(|e| e.order);
                for (i, e) in g.episodes.iter().enumerate() {
                    let base = find(e).cloned().unwrap_or_default();
                    let abs = (number > 0).then(|| {
                        absolute += 1;
                        absolute
                    });
                    out.episodes.push(Episode {
                        season: number,
                        episode: i as u32 + 1,
                        absolute: abs,
                        ..base
                    });
                }
            }
        }
        EpisodeOrder::Absolute => {
            let mut numbers = Vec::new();
            for g in groups.iter_mut().filter(|g| !special(g)) {
                g.episodes.sort_by_key(|e| e.order);
                numbers.extend(g.episodes.iter().map(|e| (e.season_number, e.episode_number)));
            }
            out.episodes = aired.episodes;
            for e in &mut out.episodes {
                e.absolute = numbers
                    .iter()
                    .position(|&(s, n)| s == e.season && n == e.episode)
                    .map(|i| i as u32 + 1);
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::providers::http::HttpOptions;
    use serde_json::json;
    use wiremock::matchers::{method, path, query_param};
    use wiremock::{Mock, MockServer, ResponseTemplate};

    async fn tmdb(server: &MockServer) -> Tmdb {
        let http = Arc::new(Http::new(HttpOptions::default()).unwrap());
        Tmdb::new(http, "k".into(), "en-US".into()).with_base_url(server.uri())
    }

    #[tokio::test]
    async fn search_movie_retries_without_year() {
        let server = MockServer::start().await;
        Mock::given(method("GET"))
            .and(path("/search/movie"))
            .and(query_param("year", "1999"))
            .respond_with(ResponseTemplate::new(200).set_body_json(json!({"results": []})))
            .mount(&server)
            .await;
        Mock::given(method("GET"))
            .and(path("/search/movie"))
            .respond_with(ResponseTemplate::new(200).set_body_json(json!({"results": [
                {"id": 438631, "title": "Dune", "original_title": "Dune",
                 "release_date": "2021-09-15", "poster_path": "/p.jpg"}
            ]})))
            .mount(&server)
            .await;
        let r = tmdb(&server).await.search("Dune", Some(1999), MediaKind::Movie).await.unwrap();
        assert_eq!(r.len(), 1);
        assert_eq!(r[0].id, "438631");
        assert_eq!(r[0].year, Some(2021));
        assert_eq!(r[0].poster.as_deref(), Some("https://image.tmdb.org/t/p/original/p.jpg"));
        assert!(r[0].alt_titles.is_empty());
    }

    #[tokio::test]
    async fn series_absolute_numbering() {
        let server = MockServer::start().await;
        Mock::given(method("GET"))
            .and(path("/tv/1"))
            .respond_with(ResponseTemplate::new(200).set_body_json(json!({
                "id": 1, "name": "Show", "first_air_date": "2020-01-01",
                "seasons": [{"season_number": 0}, {"season_number": 1, "poster_path": "/s1.jpg"}, {"season_number": 2}]
            })))
            .mount(&server)
            .await;
        for (n, eps) in [(0, 1), (1, 2), (2, 2)] {
            let episodes: Vec<_> = (1..=eps)
                .map(|e| json!({"season_number": n, "episode_number": e, "name": format!("S{n}E{e}")}))
                .collect();
            Mock::given(method("GET"))
                .and(path(format!("/tv/1/season/{n}")))
                .respond_with(ResponseTemplate::new(200).set_body_json(json!({"episodes": episodes})))
                .mount(&server)
                .await;
        }
        let t = tmdb(&server).await;
        let c = t.lookup("1", MediaKind::Tv).await.unwrap();
        let s = t.series(&c).await.unwrap();
        assert_eq!(s.episodes.len(), 5);
        assert_eq!(s.by_absolute(3).unwrap().title.as_deref(), Some("S2E1"));
        assert_eq!(s.by_season_episode(0, 1).unwrap().absolute, None);
        assert!(s.season_posters.contains_key(&1));
    }

    /// A show with seasons 1 (E1, E2) and 2 (E1, E2) in aired order, and
    /// these episode groups.
    async fn show_with_groups(server: &MockServer, groups: serde_json::Value) {
        Mock::given(method("GET"))
            .and(path("/tv/7"))
            .respond_with(ResponseTemplate::new(200).set_body_json(json!({
                "id": 7, "name": "Firefly", "first_air_date": "2002-09-20",
                "seasons": [{"season_number": 1}, {"season_number": 2}]
            })))
            .mount(server)
            .await;
        for n in [1, 2] {
            let episodes: Vec<_> = (1..=2)
                .map(|e| json!({"season_number": n, "episode_number": e, "name": format!("Aired S{n}E{e}")}))
                .collect();
            Mock::given(method("GET"))
                .and(path(format!("/tv/7/season/{n}")))
                .respond_with(ResponseTemplate::new(200).set_body_json(json!({"episodes": episodes})))
                .mount(server)
                .await;
        }
        Mock::given(method("GET"))
            .and(path("/tv/7/episode_groups"))
            .respond_with(ResponseTemplate::new(200).set_body_json(groups))
            .mount(server)
            .await;
    }

    fn ep(season: u32, episode: u32, order: u32) -> serde_json::Value {
        json!({"season_number": season, "episode_number": episode, "order": order})
    }

    #[tokio::test]
    async fn dvd_order_renumbers_from_the_largest_dvd_group() {
        let server = MockServer::start().await;
        show_with_groups(
            &server,
            json!({"results": [
                {"id": "small", "type": 3, "episode_count": 2},
                {"id": "dvd", "type": 3, "episode_count": 4},
                {"id": "abs", "type": 2, "episode_count": 4}
            ]}),
        )
        .await;
        // The DVD set swaps the first two episodes and puts S2E2 among the specials.
        Mock::given(method("GET"))
            .and(path("/tv/episode_group/dvd"))
            .respond_with(ResponseTemplate::new(200).set_body_json(json!({"groups": [
                {"name": "Specials", "order": 0, "episodes": [ep(2, 2, 0)]},
                {"name": "Volume 1", "order": 1, "episodes": [ep(1, 2, 0), ep(1, 1, 1), ep(2, 1, 2)]}
            ]})))
            .expect(1)
            .mount(&server)
            .await;
        let t = tmdb(&server).await.with_order(EpisodeOrder::Dvd);
        let c = t.lookup("7", MediaKind::Tv).await.unwrap();
        let s = t.series(&c).await.unwrap();
        let title = |season, e| s.by_season_episode(season, e).and_then(|x| x.title.clone());
        assert_eq!(title(1, 1).as_deref(), Some("Aired S1E2"));
        assert_eq!(title(1, 2).as_deref(), Some("Aired S1E1"));
        assert_eq!(title(1, 3).as_deref(), Some("Aired S2E1"));
        assert_eq!(title(0, 1).as_deref(), Some("Aired S2E2"));
        assert_eq!(s.by_absolute(3).and_then(|x| x.title.clone()).as_deref(), Some("Aired S2E1"));
        assert!(s.notes.is_empty());
    }

    #[tokio::test]
    async fn absolute_order_only_changes_absolute_numbers() {
        let server = MockServer::start().await;
        show_with_groups(&server, json!({"results": [{"id": "abs", "type": 2, "episode_count": 4}]})).await;
        Mock::given(method("GET"))
            .and(path("/tv/episode_group/abs"))
            .respond_with(ResponseTemplate::new(200).set_body_json(json!({"groups": [
                {"name": "Part 1", "order": 0, "episodes": [ep(1, 1, 0), ep(2, 1, 1), ep(1, 2, 2), ep(2, 2, 3)]}
            ]})))
            .mount(&server)
            .await;
        let t = tmdb(&server).await.with_order(EpisodeOrder::Absolute);
        let c = t.lookup("7", MediaKind::Tv).await.unwrap();
        let s = t.series(&c).await.unwrap();
        assert_eq!(s.by_absolute(2).and_then(|x| x.title.clone()).as_deref(), Some("Aired S2E1"));
        assert_eq!(s.by_season_episode(1, 2).unwrap().absolute, Some(3));
        assert_eq!(s.by_season_episode(1, 2).unwrap().title.as_deref(), Some("Aired S1E2"));
    }

    #[tokio::test]
    async fn a_missing_order_falls_back_to_aired_with_a_note() {
        let server = MockServer::start().await;
        show_with_groups(&server, json!({"results": [{"id": "abs", "type": 2, "episode_count": 4}]})).await;
        let t = tmdb(&server).await.with_order(EpisodeOrder::Dvd);
        let c = t.lookup("7", MediaKind::Tv).await.unwrap();
        let s = t.series(&c).await.unwrap();
        assert_eq!(s.by_season_episode(1, 1).unwrap().title.as_deref(), Some("Aired S1E1"));
        assert_eq!(s.notes, ["TMDB has no DVD order for 'Firefly'; using the aired order"]);
    }
}
