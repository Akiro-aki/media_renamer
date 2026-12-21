# Recorded provider responses

Real responses from the providers' public APIs, replayed by `tests/live_fixtures.rs`.
They check the parsing and the matcher against what the services actually send.

| File | Request | Recorded |
|---|---|---|
| `anilist_search_frieren.json` | AniList search, ANIME, "Sousou no Frieren" | 2026-12-21 |
| `anilist_search_spy_x_family.json` | AniList search, ANIME, "Spy x Family" | 2026-12-21 |
| `anilist_search_berserk_manga.json` | AniList search, MANGA, "Berserk" | 2026-12-21 |
| `mangadex_search_berserk.json` | MangaDex `/manga?title=Berserk` | 2026-12-21 |
| `mangadex_search_oyasumi_punpun.json` | MangaDex `/manga?title=Oyasumi Punpun` | 2026-12-21 |

To record again: `python3 -I capture.py .` in this folder. The services change their data
over time (new seasons, new entries), so a failing test after a fresh recording may be the
data, not the code. Read the diff first.

Not recorded yet: TMDB, TheTVDB and ComicVine need keys, and Jikan and MangaBaka could not be
reached from the machine used for recording (connections time out).
