#!/usr/bin/env python3
"""Record live provider responses for tests/live_fixtures.rs.

Run from anywhere: python3 -I capture.py <this folder>. Keep the AniList
query and the MangaDex parameters in step with src/providers/. Needs no keys.
"""
import json, sys, urllib.request, urllib.parse
out = sys.argv[1]
FIELDS = """
fragment f on Media {
  id idMal type format seasonYear startDate { year }
  title { romaji english native } synonyms
  coverImage { extraLarge large } bannerImage
  description(asHtml: false) genres siteUrl
}"""
Q = """query ($search: String, $type: MediaType) {
            Page(perPage: 10) { media(search: $search, type: $type, sort: SEARCH_MATCH) { ...f } }
        }"""
def anilist(name, search, typ):
    body = json.dumps({"query": Q + "\n" + FIELDS, "variables": {"search": search, "type": typ}}).encode()
    req = urllib.request.Request("https://graphql.anilist.co", body, {"Content-Type": "application/json", "Accept": "application/json", "User-Agent": "mrn-fixture-capture"})
    save(name, json.load(urllib.request.urlopen(req, timeout=30)))
def mangadex(name, title):
    q = urllib.parse.urlencode([("title", title), ("limit", "10"), ("includes[]", "cover_art"), ("order[relevance]", "desc")])
    req = urllib.request.Request("https://api.mangadex.org/manga?" + q, headers={"User-Agent": "mrn-fixture-capture"})
    save(name, json.load(urllib.request.urlopen(req, timeout=30)))
def save(name, v):
    with open(f"{out}/{name}.json", "w") as f:
        json.dump(v, f, ensure_ascii=False, indent=1)
        f.write("\n")
    print(name, "saved")
anilist("anilist_search_frieren", "Sousou no Frieren", "ANIME")
anilist("anilist_search_spy_x_family", "Spy x Family", "ANIME")
anilist("anilist_search_berserk_manga", "Berserk", "MANGA")
mangadex("mangadex_search_berserk", "Berserk")
mangadex("mangadex_search_oyasumi_punpun", "Oyasumi Punpun")
