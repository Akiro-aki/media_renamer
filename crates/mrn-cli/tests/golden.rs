//! Golden tests: the `--json` output of the real binary, offline, compared
//! with the files in `tests/golden/`. They pin what mrn decides for every
//! file name in the parser corpus, under every preset, so a refactor can't
//! change a result unnoticed.
//!
//! After an intended change, rewrite the files and review the diff:
//! `MRN_BLESS=1 cargo test -p mrn-cli --test golden`

use std::fs;
use std::path::{Path, PathBuf};

use assert_cmd::Command;
use serde_json::Value;

const CORPUS: &str = include_str!("../../mrn-core/tests/fixtures/filenames.toml");

fn mrn(home: &Path) -> Command {
    let mut c = Command::cargo_bin("mrn").unwrap();
    c.env("XDG_CONFIG_HOME", home.join("config"))
        .env("XDG_DATA_HOME", home.join("data"))
        .env("XDG_CACHE_HOME", home.join("cache"))
        .env("MRN_CONFIG", home.join("config/mrn/config.toml"))
        .env_remove("TMDB_API_KEY")
        .env_remove("COMICVINE_API_KEY")
        .current_dir(home);
    c
}

/// Run `mrn` and parse its stdout as JSON.
fn json(home: &Path, args: &[&str]) -> Value {
    let out = mrn(home).args(args).output().unwrap();
    let stdout = String::from_utf8(out.stdout).unwrap();
    serde_json::from_str(&stdout).unwrap_or_else(|e| {
        panic!(
            "mrn {args:?} printed no JSON ({e}):\n{stdout}\n{}",
            String::from_utf8_lossy(&out.stderr)
        )
    })
}

/// Make output independent of the temp dir and the clock.
fn normalize(v: &mut Value, home: &Path) {
    let homes: Vec<String> = [home.to_path_buf(), home.canonicalize().unwrap()]
        .iter()
        .map(|p| p.display().to_string())
        .collect();
    fn walk(v: &mut Value, homes: &[String]) {
        match v {
            Value::String(s) => {
                for h in homes {
                    if s.contains(h.as_str()) {
                        *s = s.replace(h.as_str(), "$HOME");
                    }
                }
            }
            Value::Array(a) => a.iter_mut().for_each(|x| walk(x, homes)),
            Value::Object(m) => {
                for (k, x) in m.iter_mut() {
                    if k == "created" {
                        *x = Value::from(0);
                    } else {
                        walk(x, homes);
                    }
                }
            }
            _ => {}
        }
    }
    walk(v, &homes);
}

fn golden_path(name: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/golden").join(name)
}

/// Compare `actual` with `tests/golden/<name>`, or rewrite it with `MRN_BLESS=1`.
fn check(name: &str, actual: &str) {
    let path = golden_path(name);
    if std::env::var_os("MRN_BLESS").is_some() {
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(&path, actual).unwrap();
        return;
    }
    let expected = fs::read_to_string(&path).unwrap_or_else(|_| {
        panic!("{} is missing; run with MRN_BLESS=1 to create it", path.display())
    });
    if expected != actual {
        let diff: Vec<String> = expected
            .lines()
            .zip(actual.lines())
            .enumerate()
            .filter(|(_, (e, a))| e != a)
            .take(20)
            .map(|(i, (e, a))| format!("line {}:\n  - {e}\n  + {a}", i + 1))
            .collect();
        panic!(
            "{name} changed ({} vs {} lines). First differences:\n{}\n\
             If this is intended, rerun with MRN_BLESS=1 and review the diff.",
            expected.lines().count(),
            actual.lines().count(),
            diff.join("\n")
        );
    }
}

fn pretty(v: &Value) -> String {
    serde_json::to_string_pretty(v).unwrap() + "\n"
}

/// Create every corpus path as a 1-byte file under `home/in`.
fn corpus_files(home: &Path) {
    let doc: toml::Table = toml::from_str(CORPUS).unwrap();
    for case in doc["case"].as_array().unwrap() {
        let rel = case["path"].as_str().unwrap();
        let p = home.join("in").join(rel);
        fs::create_dir_all(p.parent().unwrap()).unwrap();
        fs::write(p, b"x").unwrap();
    }
}

/// One line per row: `from => to` plus the state when it isn't ready.
fn compact(report: &Value) -> String {
    let mut out = String::new();
    for row in report["rows"].as_array().unwrap() {
        let to = row["to"].as_str().unwrap_or("-");
        let state = row["state"].as_str().unwrap();
        out.push_str(&format!("{} => {to}", row["from"].as_str().unwrap()));
        if state != "ready" {
            out.push_str(&format!("  [{state}: {}]", row["reason"].as_str().unwrap_or("")));
        }
        out.push('\n');
    }
    out
}

#[test]
fn corpus_jellyfin_library() {
    let d = tempfile::tempdir().unwrap();
    let home = d.path();
    corpus_files(home);
    let mut v = json(home, &["rename", "in", "-o", "lib", "--offline", "-n", "--json"]);
    normalize(&mut v, home);
    assert_eq!(v["version"], 1);
    check("corpus-jellyfin.json", &pretty(&v));
    // Nothing was touched.
    assert!(!home.join("lib").exists());
}

#[test]
fn corpus_presets_and_in_place() {
    let d = tempfile::tempdir().unwrap();
    let home = d.path();
    corpus_files(home);
    for preset in ["plex", "kodi", "anime", "kavita", "komga"] {
        let v = json(
            home,
            &["rename", "in", "-o", "lib", "-f", preset, "--offline", "-n", "--json"],
        );
        check(&format!("corpus-{preset}.txt"), &compact(&v));
    }
    let v = json(home, &["rename", "in", "--offline", "-n", "--json"]);
    assert_eq!(v["in_place"], true);
    check("corpus-in-place.txt", &compact(&v));
}

#[test]
fn info_offline() {
    let d = tempfile::tempdir().unwrap();
    let home = d.path();
    let files = [
        "[SubsPlease] Sousou no Frieren - 12 (1080p) [ABCD1234].mkv",
        "The.Daily.Show.2024.01.02.Guest.Name.720p.WEB.mkv",
        "Show Name/Season 02/03 - Title.mkv",
        "Saga (2012)/Saga 054.cbz",
        "Chainsaw Man v11 c097.cbz",
    ];
    let mut all = Vec::new();
    for f in files {
        let p = home.join(f);
        fs::create_dir_all(p.parent().unwrap()).unwrap();
        fs::write(&p, b"x").unwrap();
        all.push(json(home, &["info", f, "--offline", "--json"]));
    }
    // A forced type.
    all.push(json(home, &["info", files[2], "--offline", "-t", "anime", "--json"]));
    let mut v = Value::Array(all);
    normalize(&mut v, home);
    check("info-offline.json", &pretty(&v));
}

#[test]
fn history_json() {
    let d = tempfile::tempdir().unwrap();
    let home = d.path();
    fs::create_dir_all(home.join("in")).unwrap();
    fs::write(home.join("in/The.Expanse.S02E05.1080p.mkv"), b"x").unwrap();
    fs::write(home.join("in/The.Expanse.S02E05.1080p.en.srt"), b"x").unwrap();
    fs::write(home.join("in/One Piece v01.cbz"), b"x").unwrap();

    let empty = json(home, &["history", "--json"]);
    mrn(home)
        .args(["rename", "in", "-o", "lib", "--offline", "-y"])
        .assert()
        .success();
    let after = json(home, &["history", "--json"]);
    let ops = json(home, &["history", "1", "--json"]);
    mrn(home).args(["undo", "-y"]).assert().success();
    let undone = json(home, &["history", "--json"]);
    let undone_ops = json(home, &["history", "1", "--json"]);

    let mut v = serde_json::json!({
        "empty": empty,
        "after_rename": after,
        "ops": ops,
        "after_undo": undone,
        "ops_after_undo": undone_ops,
    });
    normalize(&mut v, home);
    check("history.json", &pretty(&v));
}

#[test]
fn json_needs_dry_run() {
    let d = tempfile::tempdir().unwrap();
    mrn(d.path())
        .args(["rename", ".", "--json"])
        .assert()
        .failure()
        .stderr(predicates::str::contains("--dry-run"));
}
