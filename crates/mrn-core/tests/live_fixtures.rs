//! Real provider responses, recorded from the live APIs (see
//! `fixtures/live/README.md`), replayed through wiremock. They pin the
//! parsing and the matcher to what the services actually send, not to
//! hand-written samples.

use std::sync::Arc;

use mrn_core::MediaKind;
use mrn_core::config::Config;
use mrn_core::pipeline::{Engine, Options};
use mrn_core::providers::anilist::Anilist;
use mrn_core::providers::http::{Http, HttpOptions};
use mrn_core::providers::mal::Mal;
use mrn_core::providers::mangabaka::Mangabaka;
use mrn_core::providers::mangadex::Mangadex;
use mrn_core::providers::{Providers, Source};
use serde_json::{Value, json};
use wiremock::matchers::{body_partial_json, method, path, query_param};
use wiremock::{Mock, MockServer, ResponseTemplate};

fn fixture(name: &str) -> Value {
    let p = format!("{}/tests/fixtures/live/{name}.json", env!("CARGO_MANIFEST_DIR"));
    serde_json::from_str(&std::fs::read_to_string(&p).unwrap()).unwrap()
}

/// An engine whose keyless providers all point at `server`; no TMDB,
/// ComicVine or TheTVDB.
fn engine(server: &MockServer) -> Engine {
    let http = Arc::new(Http::new(HttpOptions::default()).unwrap());
    let providers = Providers {
        tmdb: None,
        anilist: Arc::new(Anilist::new(http.clone(), Default::default()).with_base_url(format!("{}/graphql", server.uri()))),
        mal: Arc::new(Mal::new(http.clone(), Default::default()).with_base_url(format!("{}/jikan", server.uri()))),
        mangabaka: Arc::new(
            Mangabaka::new(http.clone(), Default::default()).with_base_url(format!("{}/mangabaka", server.uri())),
        ),
        mangadex: Arc::new(Mangadex::new(http.clone()).with_base_url(server.uri())),
        comicvine: None,
        tvdb: None,
    };
    Engine::with_providers(Config::default(), providers, http)
}

async fn anilist_replies(server: &MockServer, search: &str, kind: &str, name: &str) {
    Mock::given(method("POST"))
        .and(path("/graphql"))
        .and(body_partial_json(json!({"variables": {"search": search, "type": kind}})))
        .respond_with(ResponseTemplate::new(200).set_body_json(fixture(name)))
        .expect(1)
        .mount(server)
        .await;
}

fn opts(order: &[(&str, &[Source])]) -> Options {
    let mut o = Options::from_config(&Config::default());
    for (list, sources) in order {
        match *list {
            "anime" => o.providers.anime = sources.to_vec(),
            "manga" => o.providers.manga = sources.to_vec(),
            _ => unreachable!(),
        }
    }
    o
}

#[tokio::test]
async fn anilist_picks_the_first_season_of_a_named_show() {
    let server = MockServer::start().await;
    anilist_replies(&server, "Sousou no Frieren", "ANIME", "anilist_search_frieren").await;
    let e = engine(&server);
    let found = e
        .candidates(MediaKind::Anime, "Sousou no Frieren", None, &opts(&[("anime", &[Source::Anilist])]))
        .await
        .unwrap();
    let best = &found[0];
    assert_eq!((best.candidate.id.as_str(), best.candidate.year), ("154587", Some(2023)));
    assert_eq!(best.candidate.title, "Sousou no Frieren");
    assert_eq!(best.candidate.english_title.as_deref(), Some("Frieren: Beyond Journey’s End"));
    assert!(best.score > 0.99, "{}", best.score);
    // The sequels are listed but score lower, so the pick is sure.
    assert!(found[1].score < 0.85, "{}: {}", found[1].candidate.title, found[1].score);
}

#[tokio::test]
async fn anilist_matches_a_title_written_without_its_symbol() {
    let server = MockServer::start().await;
    anilist_replies(&server, "Spy x Family", "ANIME", "anilist_search_spy_x_family").await;
    let e = engine(&server);
    let found = e
        .candidates(MediaKind::Anime, "Spy x Family", None, &opts(&[("anime", &[Source::Anilist])]))
        .await
        .unwrap();
    assert_eq!(found[0].candidate.id, "140960");
    assert_eq!(found[0].candidate.title, "SPY×FAMILY");
    assert!(found[0].score > 0.99, "{}", found[0].score);
}

#[tokio::test]
async fn anilist_manga_search_leaves_light_novels_out() {
    let server = MockServer::start().await;
    anilist_replies(&server, "Berserk", "MANGA", "anilist_search_berserk_manga").await;
    let e = engine(&server);
    let found = e
        .candidates(MediaKind::Manga, "Berserk", None, &opts(&[("manga", &[Source::Anilist])]))
        .await
        .unwrap();
    assert_eq!((found[0].candidate.id.as_str(), found[0].candidate.year), ("30002", Some(1989)));
    let raw = fixture("anilist_search_berserk_manga");
    let novels: Vec<String> = raw["data"]["Page"]["media"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|m| m["format"] == "NOVEL")
        .map(|m| m["id"].to_string())
        .collect();
    assert!(!novels.is_empty(), "the recording should hold a novel to leave out");
    assert!(found.iter().all(|s| !novels.contains(&s.candidate.id)));
}

#[tokio::test]
async fn mangadex_reads_romanized_titles_and_covers() {
    let server = MockServer::start().await;
    for (title, name) in [
        ("Berserk", "mangadex_search_berserk"),
        ("Oyasumi Punpun", "mangadex_search_oyasumi_punpun"),
    ] {
        Mock::given(method("GET"))
            .and(path("/manga"))
            .and(query_param("title", title))
            .respond_with(ResponseTemplate::new(200).set_body_json(fixture(name)))
            .expect(1)
            .mount(&server)
            .await;
    }
    let e = engine(&server);
    let o = opts(&[("manga", &[Source::Mangadex])]);

    let berserk = e.candidates(MediaKind::Manga, "Berserk", None, &o).await.unwrap();
    let c = &berserk[0].candidate;
    assert_eq!(c.id, "801513ba-a712-498c-8f57-cae55b38cc92");
    assert_eq!((c.title.as_str(), c.year), ("Berserk", Some(1989)));
    assert!(c.poster.as_deref().is_some_and(|p| p.contains(&c.id)), "{:?}", c.poster);
    assert!(berserk[0].score > 0.99);

    let punpun = e.candidates(MediaKind::Manga, "Oyasumi Punpun", None, &o).await.unwrap();
    assert_eq!(punpun[0].candidate.id, "4301d363-ee02-43f4-ae24-4cbf29a74830");
    assert_eq!(punpun[0].candidate.year, Some(2007));
}
