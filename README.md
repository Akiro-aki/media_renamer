# mrn: media renamer

mrn renames your movies, TV, anime, comics and manga into a clean library for Jellyfin, Plex,
Kodi, Kavita or Komga. It reads each messy file name, finds the show, film or book online, and
shows you every new name before anything moves. Every change can be undone. It runs on Linux,
from the terminal or in a window.

![The preview: each file's old name above its new path, with the match and how sure it is](docs/screenshots/preview-dark.png)

| Media  | Matched with | API key |
|--------|--------------|---------|
| Movies, TV | [TMDB](https://www.themoviedb.org/settings/api) | free key needed |
| Anime  | AniList; episode titles from [TheTVDB](https://thetvdb.com/api-information) and/or TMDB when their keys are set (MyAnimeList can be added, see [Providers](#providers)) | none to match; a TheTVDB or TMDB key for episode titles |
| Manga  | AniList, then [MangaBaka](https://mangabaka.org), then MangaDex; volume covers from MangaDex | none |
| Comics | [ComicVine](https://comicvine.gamespot.com/api/) | free key; without one, files are named from the file name |

```sh
mrn rename ~/Downloads -o ~/Media -n     # see what would happen
mrn rename ~/Downloads -o ~/Media        # do it (asks first)
mrn undo                                 # put everything back
```

## The app

`mrn-gui` (or `mrn gui`) does what `mrn rename` does, in a window.

1. Add files or folders, and optionally a library folder to move them into. Pick the media type,
   action and naming, then **Preview**. The app remembers your sources and options for next time.
2. The preview lists every file: its old name, and its new path with the file name in bold. Untick
   a row to leave it out. **Match again** looks a file up again and asks you which entry it is.
3. When mrn isn't sure of a match, a panel opens beside the preview. Pick the right entry,
   search with another title, or skip those files. Your pick is remembered for later previews.
4. Press **Move N files**. **Undo** reverts the batch; **History** lists every batch, including
   ones made from the terminal.

![Picking the right entry when a match is uncertain](docs/screenshots/match-picker-light.png)

**Settings** edits the config file for you, keeping its comments: a library folder per media
type, naming with a live example for each type, metadata language, title language and episode
order, the order sources are searched in, and API keys. The app follows your desktop's light or
dark mode.

![Settings: library folders, and naming with a live example for each type or what is wrong with a template](docs/screenshots/settings-dark.png)

## Install

### Arch Linux and CachyOS

```sh
git clone https://github.com/Akiro-aki/media_renamer
cd media_renamer/packaging/arch
makepkg -si
```

This builds the v1.0.0 release and installs `mrn`, `mrn-gui`, the menu entry, the man page and
shell completions.

### AppImage (any x86_64 distro)

One file with the command and the app. It needs glibc 2.35 or newer (Ubuntu 22.04+,
Debian 12+, Fedora 36+, Arch) and, for the app, a Vulkan or OpenGL driver. Download it from the
[releases page](https://github.com/Akiro-aki/media_renamer/releases).

```sh
install -Dm755 mrn-1.0.0-x86_64.AppImage ~/.local/bin/mrn
mrn config init          # writes ~/.config/mrn/config.toml
mrn gui                  # or double-click the AppImage
```

Started from your app menu or file manager, the AppImage opens the app; in a terminal it is the
`mrn` command. `~/.local/bin` must be on your `PATH`. For a menu entry, use AppImageLauncher or
Gear Lever, or copy `packaging/appimage/mrn.desktop` to `~/.local/share/applications/` and set its
`Exec=` to the AppImage's path. Shell completions and the man page:

```sh
mrn completions fish > ~/.config/fish/completions/mrn.fish
mrn completions bash > ~/.local/share/bash-completion/completions/mrn
mrn completions zsh  > ~/.zfunc/_mrn          # a directory in your $fpath
mrn man | man -l -
```

Without FUSE (some containers), run it with `--appimage-extract-and-run` or set
`APPIMAGE_EXTRACT_AND_RUN=1`. To build it yourself: `packaging/appimage/build.sh --container`
(podman or docker; the output goes to `dist/`).

### From source

```sh
cargo install --path crates/mrn-cli
cargo install --path crates/mrn-gui      # optional, the app
mrn config init
```

Needs Rust 1.89 or newer. The app needs a Vulkan or OpenGL driver and Wayland or X11 when it runs.

### API keys

Put your keys in the config file or the app's Settings, or set `TMDB_API_KEY`,
`COMICVINE_API_KEY`, `TVDB_API_KEY` and `TVDB_PIN`. TheTVDB keys come from your account
dashboard on thetvdb.com; the PIN is only needed for keys that ask for one.

## Usage

```sh
mrn rename ~/Downloads -o ~/Media -n     # preview (dry run)
mrn rename ~/Downloads -o ~/Media        # preview, confirm, apply
mrn rename show.s01e02.mkv               # rename in place, file name only
mrn info "[SubsPlease] Frieren - 12 (1080p).mkv"   # what mrn reads and matches
mrn history                              # past batches
mrn undo                                 # revert the last batch
```

When a match is uncertain (below `threshold`, 0.85 by default), mrn shows the
best candidates and lets you pick one, search with another title, or skip.
With `--non-interactive` (or with no terminal), uncertain files are skipped.

Useful flags for `rename`:

| Flag | Meaning |
|------|---------|
| `-o DIR` | library root; without it files are renamed in place |
| `-t TYPE` | force `movie`, `tv`, `anime`, `comic` or `manga` |
| `-q TITLE` / `--id tmdb:1399` | search a different title, or use a specific entry (`tmdb`, `anilist`, `mal`, `mangabaka`, `mangadex`, `comicvine`) |
| `--providers LIST=SOURCES` | search order for this run, e.g. `manga=mangabaka,anilist` (lists: `anime`, `manga`, `anime_episodes`) |
| `-f PRESET\|TEMPLATE` | `jellyfin` (default), `plex`, `kodi`, `anime`, `kavita`, `komga`, or a template |
| `-a ACTION` | `move` (default), `copy`, `hardlink`, `symlink` |
| `--conflict` | `skip` (default), `override` (the replaced file goes to the trash), `index` (`Name (1).mkv`) |
| `--nfo` `--artwork` `--comicinfo` `--embed-cover` | opt-in extras (see below) |
| `--order ORDER` | episode order the file numbers follow: `aired` (default), `dvd` or `absolute` |
| `--title LANG` | anime and manga titles in `romaji` (default), `english` or `native` |
| `--lang CODE` | metadata language for this run, e.g. `de` or `pt-BR` (TMDB titles, TheTVDB episode names) |
| `--offline` | no lookups; tidy names from the file name only |
| `--clean` | remove source folders left empty |
| `-n` / `-y` | dry run / don't ask for confirmation |
| `-n --json` | print the dry run as JSON |

For scripts, `mrn rename -n --json`, `mrn info --json` and `mrn history [BATCH] --json`
print JSON. Each object has a `version` field (now 1) that changes only when a field
is renamed or removed.

Subtitles and other sidecar files (`Name.en.srt`, `Name.nfo`, …) move with their video.

## Templates

```
{n} ({y})/Season {s:02}/{n} - {s00e00}[ - {t}]
```

- `{n}` name, `{y}` year, `{s}` season, `{e}` episode, `{s00e00}`, `{sxe}`, `{abs}` absolute episode,
  `{t}` episode/issue title, `{d}` air date, `{vol}`, `{ch}`, `{issue}`, `{vf}` resolution,
  `{vs}` source, `{vc}`/`{ac}` codecs, `{group}`, `{crc}`, `{id}`, `{tmdbid}`, `{anilistid}`,
  `{malid}`, `{mangabakaid}` (also filled from cross-site ids, e.g. `{malid}` for an AniList match),
  `{source}`, `{publisher}`, `{orig}` original file name.
- `{s:02}` zero-pads; `{n:upper}`, `{n:lower}`, `{n:first}` (first letter, for A–Z folders).
- `[ … ]` is optional: it's dropped when a field inside it has no value.
- `\[` `\]` `\{` `\}` are literal brackets. `/` separates folders. The extension is added for you.

Set per-kind templates under `[format]` in the config.

## Providers

Anime and manga are searched in the order set under `[providers]` in the config;
the first confident match wins. `--providers` overrides it for one run, and the
app's Settings changes it.

```toml
[providers]
anime = ["anilist"]
manga = ["anilist", "mangabaka", "mangadex"]
# Where anime episode titles ({t}) come from: each source fills the gaps of the one before.
anime_episodes = ["tvdb", "tmdb"]
```

TheTVDB numbers anime in the seasons Sonarr, Plex and Jellyfin expect, so it
comes first; sources without a key are skipped. An anime is found on TheTVDB
and TMDB by its English or romaji title.

MyAnimeList, through the unofficial [Jikan](https://jikan.moe) API, is available
but not in the defaults: add `"mal"` to `anime` (search fallback) or
`anime_episodes` (episode titles without a TMDB key). With it, later seasons
that AniList and MyAnimeList list as separate entries are found through
AniList's sequel links, so `Show S02E03` or `Show - 31` gets the right title.

A host that can't be reached is skipped for 5 minutes, so the next source
answers instead of waiting.

## Extras (off by default)

- `--nfo`: Kodi/Jellyfin `movie.nfo`/`tvshow.nfo`/episode `.nfo`.
- `--artwork`: posters, fanart, season posters, comic/manga `cover.jpg`.
- `--comicinfo`: ComicInfo.xml embedded into `.cbz` (`.cbr` can't be written), with the series'
  genres, tags, writers and artists, total count (finished series) and age rating for Kavita and Komga.
  With `-f komga` a volume's number goes in `Number`, since Komga would add `Volume` to the
  series title ("Berserk (2)"); otherwise it goes in `Volume`, as Kavita expects.
- Volume covers (manga from MangaDex, comic issues from ComicVine):
  - **Kavita:** `--embed-cover` puts the cover inside each `.cbz` as its first page (`!cover.jpg`),
    unless the archive already has a cover image. Kavita only reads covers from inside the archive.
  - **Komga:** `--artwork -f komga` saves it beside each book (`Vol 01.jpg` next to `Vol 01.cbz`),
    which Komga prefers; the archive is not touched. Don't do this for Kavita: it would list the
    image as an extra chapter.

Series-level files (`tvshow.nfo`, `poster.jpg`, `cover.jpg`) are only written
inside a library root (`-o` or `[output]`), never into your downloads folder.
Existing files are never overwritten. To turn extras on permanently, set them
under `[extras]` in the config; `--no-extras` turns them off for one run.

## Undo

Every operation is logged to `~/.local/share/mrn/history.db` before it runs.
`mrn undo [BATCH]` moves files back, deletes created links, copies and extras,
removes ComicInfo.xml it embedded (restoring an older one), and removes folders
the batch created. Files changed since the rename are left alone unless you
pass `--force`.

A file replaced with `--conflict override` is moved to the trash (the one on
the same disk, so nothing is copied), where your file manager can also restore
it. `mrn undo` puts it back.

Renames that depend on each other in one batch (A→B while B→C) run in the right
order; two files that would trade names are skipped.

Moves across filesystems (e.g. from an NTFS or network mount into your home)
fall back to copy-and-delete, and undo works the same way.

## Credits

Metadata provided by [TheTVDB](https://thetvdb.com). Please consider adding missing
information or subscribing. Also [TMDB](https://www.themoviedb.org) (this product uses the
TMDB API but is not endorsed or certified by TMDB), [AniList](https://anilist.co),
[MangaBaka](https://mangabaka.org), [MangaDex](https://mangadex.org),
[ComicVine](https://comicvine.gamespot.com) and MyAnimeList via [Jikan](https://jikan.moe).

## Development

- [docs/DEVELOPMENT.md](docs/DEVELOPMENT.md): status, known issues, roadmap, how to resume.
- [docs/ARCHITECTURE.md](docs/ARCHITECTURE.md): how it works inside.

## Layout

- `crates/mrn-core`: library (parse → detect → providers/matcher → format → ops/history, extras).
  The `pipeline` module is the API both front ends use.
- `crates/mrn-cli`: the `mrn` binary.
- `crates/mrn-gui`: the `mrn-gui` binary (iced).
- `packaging/appimage`: AppImage build script, `AppRun`, desktop entry, icon.
- `packaging/arch/PKGBUILD`: the Arch package.
- `crates/mrn-core/tests/fixtures/filenames.toml`: parser corpus. Add a case
  when you find a file name that parses wrong.

```sh
cargo test --workspace
cargo clippy --workspace --all-targets -- -D warnings
```

## License

MIT or Apache 2.0, at your option ([LICENSE-MIT](LICENSE-MIT), [LICENSE-APACHE](LICENSE-APACHE)).
