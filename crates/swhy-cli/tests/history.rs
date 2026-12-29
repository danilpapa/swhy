//! CLI range queries expose E4 symbol history; the E3 text walk remains
//! independently tested in swhy-core/tests/history.rs. The answer is the
//! `swhy/1` JSON of «Интерфейсы»; errors use its codes. Every answer is
//! checked against the JSON Schema `docs/schema/swhy-1.schema.json`. Every
//! test works on a private copy of the fixture `fx-history`, because a query
//! writes the cache into `<git-common-dir>/swhy/`.

use std::{
    path::{Path, PathBuf},
    process::{Command, Output},
};

use serde_json::{Value, json};

struct Repo(PathBuf);

impl Repo {
    fn fresh(tag: &str) -> Self {
        let dir = fixtures::root()
            .join(".cli")
            .join(format!("{tag}-{}", std::process::id()));
        if dir.exists() {
            std::fs::remove_dir_all(&dir).unwrap();
        }
        fixtures::build_fresh("fx-history", &dir);
        Self(dir)
    }

    fn path(&self) -> &Path {
        &self.0
    }

    fn sha(&self, subject: &str) -> String {
        fixtures::git(&self.0, &["log", "--all", "--format=%H %s"])
            .lines()
            .find_map(|l| {
                let (sha, s) = l.split_once(' ')?;
                (s == subject).then(|| sha.to_string())
            })
            .unwrap_or_else(|| panic!("no commit {subject:?}"))
    }

    fn short(&self, subject: &str) -> String {
        self.sha(subject)[..7].to_string()
    }
}

impl Drop for Repo {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn swhy(cwd: &Path, args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_swhy"))
        .args(args)
        .current_dir(cwd)
        .env_remove("SWHY_SWIFTSYNTAX")
        .output()
        .unwrap()
}

fn stdout(out: &Output) -> String {
    String::from_utf8(out.stdout.clone()).unwrap()
}

fn json_of(out: &Output) -> Value {
    serde_json::from_str(&stdout(out)).unwrap_or_else(|e| panic!("{e}: {}", stdout(out)))
}

/// A `swhy/1` answer: parsed and checked against the JSON Schema.
fn answer_of(out: &Output) -> Value {
    let body = json_of(out);
    if let Err(errors) = swhy_core::schema::validate_response(&body) {
        panic!("not a swhy/1 answer: {errors:?}\n{body}");
    }
    body
}

const MAIN: &str = "Feature/CardListModel.swift";

#[test]
fn history_of_lines_is_a_swhy_1_answer() {
    let repo = Repo::fresh("answer");
    let out = swhy(repo.path(), &[MAIN, "14-18"]);
    assert_eq!(
        out.status.code(),
        Some(0),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    let text = stdout(&out);
    assert!(
        text.ends_with('\n') && text.lines().count() == 1,
        "one JSON line"
    );
    let body = answer_of(&out);
    let event = |subject: &str, kind: &str, lines: Value| json!({"date": null, "commit": repo.short(subject), "type": if subject=="Merge evil and log reloads" {"merge"}else{"unknown"}, "kind": kind, "lines": lines});
    let mut events = body["events"].clone();
    for e in events.as_array_mut().unwrap() {
        e["date"] = Value::Null;
    }
    assert_eq!(
        events,
        json!([
            event("Add CardList", "introduced", json!([14, 15, 16, 18])),
            event("Edit reload guard", "body_changed", json!([15])),
            event(
                "Move to Feature and sort cards",
                "body_changed",
                json!([15, 16])
            ),
            event("Merge evil and log reloads", "body_changed", json!([17])),
            event("Stop fetching in reload", "body_changed", json!([15, 16])),
        ])
    );
    assert_eq!(body["schema"], "swhy/1");
    assert_eq!(body["file"], MAIN);
    assert_eq!(body["lines"], json!([14, 18]));
    assert_eq!(
        body["rev"],
        json!(fixtures::head_sha(repo.path())[..7].to_string())
    );
    assert_eq!(body["symbols"], json!(["swift:CardList.reload()"]));
    assert_eq!(body["skipped"]["moves"], 1);
    // The keys of the moves of the specification: no `commit`.
    assert_eq!(
        body["moves"],
        json!([
            {"date": "2024-01-13", "kind": "moved_file", "from": "Cards/CardList.swift",
             "to": "Cards/CardListModel.swift"},
            {"date": "2024-01-14", "kind": "moved_file", "from": "Cards/CardListModel.swift",
             "to": MAIN},
        ])
    );
    // No absolute paths, no time of generation.
    assert!(!text.contains(repo.path().to_str().unwrap()));
    // The exact bytes, key order included.
    insta::assert_snapshot!("fx_history_reload_14_18", text);
}

#[test]
fn the_same_request_twice_gives_the_same_bytes() {
    let repo = Repo::fresh("twice");
    let first = swhy(repo.path(), &[MAIN, "20-27"]);
    let second = swhy(repo.path(), &[MAIN, "20-27"]);
    assert_eq!(first.status.code(), Some(0));
    answer_of(&first);
    assert_eq!(first.stdout, second.stdout);
    // Second run answered from the cache: same bytes as a cold run in a
    // fresh copy.
    let other = Repo::fresh("twice-other");
    assert_eq!(swhy(other.path(), &[MAIN, "20-27"]).stdout, first.stdout);
}

#[test]
fn errors_use_the_codes_of_the_specification() {
    let repo = Repo::fresh("errors");
    let outside = std::env::temp_dir().join(format!("swhy-cli-outside-{}", std::process::id()));
    std::fs::create_dir_all(&outside).unwrap();
    let guard = repo.sha("Edit reload guard");
    let cases: Vec<(&Path, Vec<&str>, &str)> = vec![
        (repo.path(), vec![MAIN, "0-3"], "bad_range"),
        (repo.path(), vec![MAIN, "5-2"], "bad_range"),
        (repo.path(), vec![MAIN, "30-38"], "bad_range"),
        (repo.path(), vec![MAIN, "five-six"], "bad_range"),
        (
            repo.path(),
            vec!["Cards/Missing.swift", "1-2"],
            "not_tracked",
        ),
        (
            repo.path(),
            vec![MAIN, "1-2", "--rev", "no-such-rev"],
            "not_tracked",
        ),
        (
            repo.path(),
            vec![MAIN, "1-2", "--rev", &guard],
            "not_tracked",
        ),
        (
            repo.path(),
            vec!["../elsewhere.swift", "1-2"],
            "not_tracked",
        ),
        (
            repo.path(),
            vec!["Docs/Notes.txt", "1-2"],
            "unsupported_language",
        ),
        (&outside, vec!["A.swift", "1-2"], "not_a_repo"),
    ];
    for (cwd, args, code) in cases {
        let out = swhy(cwd, &args);
        assert_eq!(out.status.code(), Some(3), "{args:?}");
        let body = answer_of(&out);
        assert_eq!(body["schema"], "swhy/1", "{args:?}");
        assert_eq!(body["error"]["code"], code, "{args:?}: {body}");
        assert!(
            body["error"]["message"]
                .as_str()
                .is_some_and(|m| !m.is_empty())
        );
        assert_eq!(body.as_object().unwrap().len(), 2, "{body}");
    }
    std::fs::remove_dir_all(&outside).unwrap();
}

#[test]
fn rev_and_relative_paths() {
    let repo = Repo::fresh("rev");
    // At "Edit reload guard" the file was Cards/CardList.swift; reload() was
    // lines 14-19 there.
    let guard = repo.sha("Edit reload guard");
    let out = swhy(
        repo.path(),
        &["Cards/CardList.swift", "14-19", "--rev", &guard],
    );
    assert_eq!(out.status.code(), Some(0));
    let body = answer_of(&out);
    assert_eq!(body["rev"], json!(guard[..7].to_string()));
    let commits: Vec<&str> = body["events"]
        .as_array()
        .unwrap()
        .iter()
        .map(|e| e["commit"].as_str().unwrap())
        .collect();
    assert_eq!(
        commits,
        vec![repo.short("Add CardList"), repo.short("Edit reload guard")]
    );

    // A path relative to a subdirectory.
    let sub = swhy(
        &repo.path().join("Feature"),
        &["CardListModel.swift", "14-18"],
    );
    assert_eq!(sub.status.code(), Some(0));
    let top = swhy(repo.path(), &[MAIN, "14-18"]);
    assert_eq!(sub.stdout, top.stdout);
    assert_eq!(json_of(&sub)["file"], MAIN);
}

#[test]
fn the_cache_lives_in_the_git_common_dir_and_is_managed_by_swhy_cache() {
    let repo = Repo::fresh("cache");
    let file = repo.path().join(".git/swhy/cache.sqlite");
    assert!(!file.exists());

    let out = swhy(repo.path(), &[MAIN, "14-18"]);
    assert_eq!(out.status.code(), Some(0));
    assert!(file.is_file());
    let stats = json_of(&swhy(repo.path(), &["cache", "stats"]));
    // E3 range walk plus E4 history: historical parses and one symbol answer.
    // The E3 file graphs and line answer remain reusable by its baseline.
    assert_eq!(
        stats["tables"],
        json!({"test_links":0,"test_discovery":0,"commit_info":5,"tasks":0,"szz":0,"regressions":0,"parse": 12, "file_commits": 3, "line_history": 1, "symbol_history": 1, "line_origin": 1})
    );

    let cleared = swhy(repo.path(), &["cache", "clear"]);
    assert_eq!(cleared.status.code(), Some(0));
    assert_eq!(json_of(&cleared)["cleared"], true);
    assert!(!file.exists());
    let stats = json_of(&swhy(repo.path(), &["cache", "stats"]));
    assert_eq!(
        stats["tables"],
        json!({"test_links":0,"test_discovery":0,"commit_info":0,"tasks":0,"szz":0,"regressions":0,"parse": 0, "file_commits": 0, "line_history": 0, "symbol_history": 0, "line_origin": 0})
    );

    // warm: the only way to compute ahead. Four Swift files at HEAD.
    let warm = swhy(repo.path(), &["cache", "warm", "."]);
    assert_eq!(warm.status.code(), Some(0));
    assert_eq!(
        json_of(&warm),
        json!({"files": 4, "parsed": 4, "graphs": 4, "warnings": []})
    );
    let again = json_of(&swhy(repo.path(), &["cache", "warm", "Cards"]));
    assert_eq!(
        again,
        json!({"files": 3, "parsed": 0, "graphs": 0, "warnings": []})
    );
    let stats = json_of(&swhy(repo.path(), &["cache", "stats"]));
    assert_eq!(
        stats["tables"],
        json!({"test_links":0,"test_discovery":0,"commit_info":0,"tasks":0,"szz":0,"regressions":0,"parse": 4, "file_commits": 4, "line_history": 0, "symbol_history": 0, "line_origin": 0})
    );
    // A query after warm gives the same answer as a cold one.
    let warmed = swhy(repo.path(), &[MAIN, "14-18"]);
    assert_eq!(warmed.stdout, out.stdout);
}

#[test]
fn an_event_that_rests_on_an_unreadable_revision_has_low_confidence() {
    // docs/TZ.md, «Постоянные правила»: «Ошибка разбора одного файла или одной
    // ревизии не роняет запрос: событие помечается `"confidence": "low"`,
    // причина пишется в `warnings`». A shallow clone: the parent of "Add
    // clear()" is missing.
    let repo = Repo::fresh("shallow-origin");
    let shallow = repo
        .path()
        .with_file_name(format!("shallow-{}", std::process::id()));
    if shallow.exists() {
        std::fs::remove_dir_all(&shallow).unwrap();
    }
    fixtures::git(
        shallow.parent().unwrap(),
        &[
            "clone",
            "--quiet",
            "--depth",
            "4",
            &format!("file://{}", repo.path().display()),
            shallow.to_str().unwrap(),
        ],
    );
    let shallow = Repo(shallow);
    let out = swhy(shallow.path(), &[MAIN, "14-18"]);
    assert_eq!(out.status.code(), Some(0));
    let body = answer_of(&out);
    assert_eq!(
        body["events"],
        json!([{"date": "2024-01-22", "commit": repo.short("Add clear()"), "type": "unknown",
                "kind": "introduced", "lines": [14, 15, 16, 17, 18], "confidence": "low"}])
    );
    // The exact bytes, `confidence` and the warning included.
    insta::assert_snapshot!("fx_history_shallow_14_18", stdout(&out));
    let stop = repo.sha("Stop fetching in reload");
    let warnings: Vec<&str> = body["warnings"]
        .as_array()
        .unwrap()
        .iter()
        .map(|w| w.as_str().unwrap())
        .collect();
    assert_eq!(warnings.len(), 2, "{warnings:?}");
    assert_eq!(
        warnings[0],
        format!("classification_unreadable: {}", repo.sha("Add clear()"))
    );
    assert!(
        warnings[1].starts_with(&format!("revision_unreadable: {stop}: ")),
        "{warnings:?}"
    );
    // The same bytes after another request filled the cache with the file
    // graph, and from the cached answer.
    swhy(shallow.path(), &["cache", "clear"]);
    let other = swhy(shallow.path(), &[MAIN, "1-37"]);
    assert_eq!(other.status.code(), Some(0));
    answer_of(&other);
    assert_eq!(swhy(shallow.path(), &[MAIN, "14-18"]).stdout, out.stdout);
    assert_eq!(swhy(shallow.path(), &[MAIN, "14-18"]).stdout, out.stdout);

    // The full clone has one weak signal from "Count without crashing".
    // No unreadable revision contributes to that confidence.
    let full = answer_of(&swhy(repo.path(), &[MAIN, "1-37"]));
    let weak: Vec<_> = full["events"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|e| e.get("confidence").is_some())
        .collect();
    assert_eq!(weak.len(), 1);
    assert_eq!(weak[0]["commit"], repo.short("Count without crashing"));
    assert_eq!(weak[0]["type"], "bugfix");
    assert_eq!(weak[0]["confidence"], "low");
    assert_eq!(full["warnings"], json!([]));
}

#[test]
fn help_lists_the_history_and_cache_commands() {
    let out = Command::new(env!("CARGO_BIN_EXE_swhy"))
        .arg("--help")
        .output()
        .unwrap();
    let help = stdout(&out);
    assert!(help.contains("[FILE] [RANGE]"), "{help}");
    assert!(help.contains("--rev <REV>"), "{help}");
    assert!(
        help.lines().any(|l| l.trim_start().starts_with("cache ")),
        "{help}"
    );
}
