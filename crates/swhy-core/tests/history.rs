//! E3: git layer and line-range history v0. Acceptance criterion of
//! docs/TZ.md: «множество коммитов v0 совпадает с `git log -L <a>,<b>:<file>`».
//! Here it is checked on every range of every file of the fixture
//! `fx-history` (fixtures/fx-history.sh); the 100 ranges of Signal-iOS are
//! measured by `eval/e3.sh`.

use std::{
    collections::{BTreeSet, HashMap},
    path::{Path, PathBuf},
};

use gix::ObjectId;
use swhy_core::{
    cache::Cache,
    git::{
        diff::line_count,
        repo::{GitError, Repo},
        walk::{
            self, LineHistory, PathSource, TextChange, WalkOptions, find_rename, gix_path_commits,
            line_history, path_commits,
        },
    },
    model::Confidence,
};

const MAIN: &str = "Feature/CardListModel.swift";

fn fixture() -> PathBuf {
    fixtures::build("fx-history")
}

/// Full SHA of the commit with this subject.
fn sha(repo: &Path, subject: &str) -> String {
    let log = fixtures::git(repo, &["log", "--all", "--format=%H %s"]);
    let found: Vec<&str> = log
        .lines()
        .filter_map(|line| {
            let (sha, s) = line.split_once(' ')?;
            (s == subject).then_some(sha)
        })
        .collect();
    assert_eq!(found.len(), 1, "subject {subject:?} in\n{log}");
    found[0].to_string()
}

fn oid(hex: &str) -> ObjectId {
    ObjectId::from_hex(hex.as_bytes()).unwrap()
}

fn subjects(repo: &Path) -> HashMap<String, String> {
    fixtures::git(repo, &["log", "--all", "--format=%H %s"])
        .lines()
        .map(|line| {
            let (sha, s) = line.split_once(' ').unwrap();
            (sha.to_string(), s.to_string())
        })
        .collect()
}

/// `git log -L <a>,<b>:<path> <rev>`: the commits, as git prints them.
fn git_log_l(repo: &Path, rev: &str, path: &str, a: u32, b: u32) -> BTreeSet<String> {
    fixtures::git(
        repo,
        &[
            "log",
            "-L",
            &format!("{a},{b}:{path}"),
            "--format=%H",
            "--no-patch",
            rev,
        ],
    )
    .lines()
    .filter(|l| !l.is_empty())
    .map(str::to_string)
    .collect()
}

fn history(repo: &Repo, cache: Option<&Cache>, path: &str, a: u32, b: u32) -> LineHistory {
    let head = repo.resolve("HEAD").unwrap();
    line_history(repo, cache, head, path, a, b, WalkOptions::default()).unwrap()
}

fn commit_set(h: &LineHistory) -> BTreeSet<String> {
    h.commits().iter().map(ObjectId::to_string).collect()
}

#[test]
fn blob_at_reads_the_file_of_a_revision() {
    let dir = fixture();
    let repo = Repo::discover(&dir).unwrap();
    let blob = repo.blob_at("HEAD", MAIN).unwrap().unwrap();
    assert_eq!(
        blob.data,
        fixtures::git(&dir, &["show", &format!("HEAD:{MAIN}")])
            .into_bytes()
            .into_iter()
            .chain(*b"\n")
            .collect::<Vec<u8>>()
    );
    assert_eq!(
        blob.oid.to_string(),
        fixtures::git(&dir, &["rev-parse", &format!("HEAD:{MAIN}")])
    );
    assert_eq!(line_count(&blob.data), 37);

    // An older revision, by SHA and by a relative name.
    let guard = sha(&dir, "Edit reload guard");
    let old = repo
        .blob_at(&guard, "Cards/CardList.swift")
        .unwrap()
        .unwrap();
    assert!(
        String::from_utf8(old.data.clone())
            .unwrap()
            .contains("!api.isBusy")
    );
    let by_name = repo.blob_at("HEAD~5^2", MAIN).unwrap().unwrap();
    assert_eq!(
        by_name.oid.to_string(),
        fixtures::git(&dir, &["rev-parse", &format!("HEAD~5^2:{MAIN}")])
    );
}

#[test]
fn blob_at_without_a_file_is_none_and_a_bad_revision_is_an_error() {
    let dir = fixture();
    let repo = Repo::discover(&dir).unwrap();
    assert_eq!(repo.blob_at("HEAD", "Cards/CardList.swift").unwrap(), None);
    // A directory is not a file.
    assert_eq!(repo.blob_at("HEAD", "Feature").unwrap(), None);
    assert!(matches!(
        repo.blob_at("no-such-branch", MAIN),
        Err(GitError::BadRevision(_))
    ));
    let outside = std::env::temp_dir().join(format!("swhy-not-a-repo-{}", std::process::id()));
    std::fs::create_dir_all(&outside).unwrap();
    assert!(matches!(
        Repo::discover(&outside),
        Err(GitError::NotARepo(_))
    ));
    std::fs::remove_dir_all(&outside).unwrap();
}

/// Paths and start commits of every file the fixture ever had.
fn path_cases(dir: &Path) -> Vec<(String, String)> {
    let head = fixtures::head_sha(dir);
    let mut cases: Vec<(String, String)> =
        fixtures::git(dir, &["ls-tree", "-r", "--name-only", "HEAD"])
            .lines()
            .map(|p| (head.clone(), p.to_string()))
            .collect();
    cases.push((sha(dir, "Edit reload guard"), "Cards/CardList.swift".into()));
    cases.push((
        sha(dir, "Rename CardList.swift to CardListModel.swift"),
        "Cards/CardListModel.swift".into(),
    ));
    cases.push((sha(dir, "Add CardList"), "Legacy/Old.swift".into()));
    cases.push((sha(dir, "Add Badge"), "Cards/Badge.swift".into()));
    cases
}

#[test]
fn the_fast_path_and_the_gix_walk_list_the_same_commits() {
    let dir = fixture();
    let repo = Repo::discover(&dir).unwrap();
    for (start, path) in path_cases(&dir) {
        let expected: Vec<ObjectId> = fixtures::git(
            &dir,
            &["log", "--format=%H", "--full-history", &start, "--", &path],
        )
        .lines()
        .map(oid)
        .collect();
        assert!(!expected.is_empty(), "{path}");
        let mut warnings = Vec::new();
        let (fast, source) = path_commits(&repo, oid(&start), &path, true, &mut warnings).unwrap();
        assert_eq!(source, PathSource::GitLog);
        assert!(warnings.is_empty(), "{warnings:?}");
        assert_eq!(fast, expected, "git log fast path for {path}");
        let slow = gix_path_commits(&repo, oid(&start), &path).unwrap();
        assert_eq!(slow, expected, "gix walk for {path}");
        let (slow2, source) =
            path_commits(&repo, oid(&start), &path, false, &mut warnings).unwrap();
        assert_eq!(source, PathSource::Gix);
        assert_eq!(slow2, expected);
    }
}

#[test]
fn merges_are_compared_with_each_parent() {
    let dir = fixture();
    let repo = Repo::discover(&dir).unwrap();
    let head = repo.resolve("HEAD").unwrap();
    let names = subjects(&dir);
    let listed = |path: &str| -> BTreeSet<String> {
        gix_path_commits(&repo, head, path)
            .unwrap()
            .iter()
            .map(|c| names[&c.to_string()].clone())
            .collect()
    };
    // Both merges differ from both parents in the main file.
    let main = listed(MAIN);
    assert!(main.contains("Merge feature"), "{main:?}");
    assert!(main.contains("Merge evil and log reloads"), "{main:?}");
    // Badge.swift equals the second parent of "Merge badge" but is missing
    // in the first: the merge is listed.
    let badge = listed("Cards/Badge.swift");
    assert_eq!(
        badge,
        BTreeSet::from([
            "Add Badge".to_string(),
            "Badge shows up to 999".to_string(),
            "Merge badge".to_string()
        ])
    );
    // A merge that did not touch the file is not listed.
    let fresh = listed("Cards/Fresh.swift");
    assert_eq!(
        fresh,
        BTreeSet::from(["Add Fresh, drop the notes".to_string()])
    );
}

#[test]
fn the_new_name_of_a_file_is_found_when_the_path_disappears() {
    let dir = fixture();
    let repo = Repo::discover(&dir).unwrap();
    let parent = |c: &str| repo.parents(oid(c)).unwrap()[0];

    let rename = sha(&dir, "Rename CardList.swift to CardListModel.swift");
    assert_eq!(
        find_rename(
            &repo,
            oid(&rename),
            parent(&rename),
            "Cards/CardListModel.swift"
        )
        .unwrap(),
        Some("Cards/CardList.swift".to_string())
    );
    // Renamed and edited in the same commit: still more than 50% similar.
    let moved = sha(&dir, "Move to Feature and sort cards");
    assert_eq!(
        find_rename(&repo, oid(&moved), parent(&moved), MAIN).unwrap(),
        Some("Cards/CardListModel.swift".to_string())
    );
    // A new file next to an unrelated deletion is not a rename.
    let fresh = sha(&dir, "Add Fresh, drop the notes");
    assert_eq!(
        find_rename(&repo, oid(&fresh), parent(&fresh), "Cards/Fresh.swift").unwrap(),
        None
    );
    // Mostly rewritten: below 50%, the history of the path ends (E5 goes
    // further).
    let rewritten = sha(&dir, "Rewrite the old store as CardStore");
    assert_eq!(
        find_rename(
            &repo,
            oid(&rewritten),
            parent(&rewritten),
            "Cards/Rewritten.swift"
        )
        .unwrap(),
        None
    );
}

#[test]
fn v0_gives_the_commits_of_git_log_l_on_every_range_of_every_file() {
    let dir = fixture();
    let repo = Repo::discover(&dir).unwrap();
    let cache = Cache::in_memory().unwrap();
    let head = fixtures::head_sha(&dir);
    let mut ranges = 0;
    for path in fixtures::git(&dir, &["ls-tree", "-r", "--name-only", "HEAD"]).lines() {
        let n = line_count(&repo.blob_at("HEAD", path).unwrap().unwrap().data);
        for a in 1..=n {
            for b in a..=n {
                let h = history(&repo, Some(&cache), path, a, b);
                assert_eq!(
                    commit_set(&h),
                    git_log_l(&dir, &head, path, a, b),
                    "{path} {a}-{b}"
                );
                assert!(h.warnings.is_empty(), "{path} {a}-{b}: {:?}", h.warnings);
                // Every revision is readable: every event is certain.
                assert!(
                    h.events.iter().all(|e| e.confidence == Confidence::High),
                    "{path} {a}-{b}"
                );
                ranges += 1;
            }
        }
    }
    // Every range of the 37-line main file (703), Badge.swift (9 lines, 45),
    // Fresh.swift (8 lines, 36) and Rewritten.swift (12 lines, 78).
    assert_eq!(ranges, 703 + 45 + 36 + 78);
}

#[test]
fn the_history_of_reload() {
    let dir = fixture();
    let repo = Repo::discover(&dir).unwrap();
    let names = subjects(&dir);
    // reload() is lines 14-18 at HEAD.
    let h = history(&repo, None, MAIN, 14, 18);
    let events: Vec<(&str, TextChange, Vec<u32>, &str, String)> = h
        .events
        .iter()
        .map(|e| {
            (
                names[&e.info.id.to_string()].as_str(),
                e.change,
                e.head_lines.clone(),
                e.path.as_str(),
                e.info.date(),
            )
        })
        .collect();
    assert_eq!(
        events,
        vec![
            (
                "Add CardList",
                TextChange::Introduced,
                vec![14, 15, 16, 18],
                "Cards/CardList.swift",
                "2024-01-10".to_string()
            ),
            (
                "Edit reload guard",
                TextChange::Changed,
                vec![15],
                "Cards/CardList.swift",
                "2024-01-12".to_string()
            ),
            // Renamed and edited; the edited line was deleted later, between
            // lines 15 and 16.
            (
                "Move to Feature and sort cards",
                TextChange::Changed,
                vec![15, 16],
                MAIN,
                "2024-01-14".to_string()
            ),
            // The merge commit itself added line 17: it differs from both
            // parents there, so it is in the history.
            (
                "Merge evil and log reloads",
                TextChange::Introduced,
                vec![17],
                MAIN,
                "2024-01-20".to_string()
            ),
            (
                "Stop fetching in reload",
                TextChange::Changed,
                vec![15, 16],
                MAIN,
                "2024-01-21".to_string()
            ),
        ]
    );
    // Not in the history: the header above (lines only moved), the pure
    // rename, the clean merge, edits elsewhere in the file.
    let moves: Vec<(&str, &str, &str)> = h
        .moves
        .iter()
        .map(|m| {
            (
                names[&m.info.id.to_string()].as_str(),
                m.from.as_str(),
                m.to.as_str(),
            )
        })
        .collect();
    assert_eq!(
        moves,
        vec![
            (
                "Rename CardList.swift to CardListModel.swift",
                "Cards/CardList.swift",
                "Cards/CardListModel.swift"
            ),
            (
                "Move to Feature and sort cards",
                "Cards/CardListModel.swift",
                MAIN
            ),
        ]
    );
    assert!(h.warnings.is_empty(), "{:?}", h.warnings);
}

#[test]
fn a_clean_merge_follows_the_parent_that_has_the_lines() {
    let dir = fixture();
    let repo = Repo::discover(&dir).unwrap();
    let names = subjects(&dir);
    let named = |h: &LineHistory| -> Vec<String> {
        h.events
            .iter()
            .map(|e| names[&e.info.id.to_string()].clone())
            .collect()
    };
    // filter(by:) is lines 20-23; it changed on the branch `feature`. The
    // merge is untouched relative to that parent and is not shown.
    assert_eq!(
        named(&history(&repo, None, MAIN, 20, 23)),
        vec!["Add CardList", "Trim the filter query"]
    );
    // count is lines 25-27; changed on main before the merge.
    assert_eq!(
        named(&history(&repo, None, MAIN, 25, 27)),
        vec!["Add CardList", "Count without crashing"]
    );
    // Badge.swift exists only in the second parent of "Merge badge".
    assert_eq!(
        named(&history(&repo, None, "Cards/Badge.swift", 4, 6)),
        vec!["Add Badge", "Badge shows up to 999"]
    );
    // An inserted method ends at the commit that added it.
    let clear = history(&repo, None, MAIN, 33, 36);
    assert_eq!(named(&clear), vec!["Add clear()"]);
    assert_eq!(clear.events[0].change, TextChange::Introduced);
    assert_eq!(clear.events[0].head_lines, vec![33, 34, 35, 36]);
}

#[test]
fn the_list_of_commits_of_a_file_is_cached_by_start_sha() {
    let dir = fixture();
    let repo = Repo::discover(&dir).unwrap();
    let cache = Cache::in_memory().unwrap();
    let head = fixtures::head_sha(&dir);

    let first = history(&repo, Some(&cache), MAIN, 14, 18);
    // Three paths: Feature/CardListModel.swift from HEAD, then the two old
    // names from the parents of the renaming commits.
    assert_eq!(first.stats.graphs_built, 3);
    assert_eq!(first.stats.graphs_cached, 0);
    assert_eq!(first.stats.renames_looked_up, 2);
    assert_eq!(cache.rows("file_commits").unwrap(), 3);

    let graph = cache.get_file_graph(&head, MAIN).unwrap().unwrap();
    let listed: Vec<String> = fixtures::git(
        &dir,
        &["log", "--format=%H", "--full-history", &head, "--", MAIN],
    )
    .lines()
    .map(str::to_string)
    .collect();
    assert_eq!(graph.commits, listed);
    assert_eq!(graph.source, PathSource::GitLog);
    let moved = sha(&dir, "Move to Feature and sort cards");
    let rename_parent = sha(&dir, "Rename CardList.swift to CardListModel.swift");
    assert!(
        cache
            .get_file_graph(&rename_parent, "Cards/CardListModel.swift")
            .unwrap()
            .is_some()
    );
    assert_eq!(
        graph.nodes[&moved].parents,
        vec![walk::ParentEdge::Absent {
            parent: rename_parent,
            rename: Some(Some("Cards/CardListModel.swift".to_string())),
        }]
    );

    // The same query again: the result comes from the `line_history`
    // table, nothing is listed, looked up or diffed.
    assert_eq!(cache.rows("line_history").unwrap(), 1);
    assert!(!first.stats.history_cached);
    let second = history(&repo, Some(&cache), MAIN, 14, 18);
    assert!(second.stats.history_cached);
    assert_eq!(second.stats.graphs_built, 0);
    assert_eq!(second.stats.graphs_cached, 0);
    assert_eq!(second.stats.commits_diffed, 0);
    assert_eq!(second.events, first.events);
    assert_eq!(second.moves, first.moves);
    assert_eq!(second.warnings, first.warnings);

    // Another range of the same file: the cached lists of commits and the
    // cached old names are used.
    let other = history(&repo, Some(&cache), MAIN, 20, 23);
    assert!(!other.stats.history_cached);
    assert_eq!(other.stats.graphs_built, 0);
    assert_eq!(other.stats.graphs_cached, 3);
    assert_eq!(other.stats.renames_looked_up, 0);
    assert_eq!(cache.rows("line_history").unwrap(), 2);
    assert_eq!(cache.rows("file_commits").unwrap(), 3);
}

#[test]
fn the_gix_walk_gives_the_same_history_as_the_fast_path() {
    let dir = fixture();
    let repo = Repo::discover(&dir).unwrap();
    let head = repo.resolve("HEAD").unwrap();
    let slow = WalkOptions {
        fastpath: false,
        ..WalkOptions::default()
    };
    let n = line_count(&repo.blob_at("HEAD", MAIN).unwrap().unwrap().data);
    for a in 1..=n {
        let b = (a + 4).min(n);
        let fast = line_history(&repo, None, head, MAIN, a, b, WalkOptions::default()).unwrap();
        let gix = line_history(&repo, None, head, MAIN, a, b, slow).unwrap();
        assert_eq!(fast.events, gix.events, "{a}-{b}");
        assert_eq!(fast.moves, gix.moves, "{a}-{b}");
    }
}

#[test]
fn an_unreadable_revision_does_not_fail_the_request() {
    // docs/TZ.md, «Постоянные правила»: «Ошибка разбора одного файла или одной
    // ревизии не роняет запрос: событие помечается `"confidence": "low"`,
    // причина пишется в `warnings`». In a shallow clone the parents of the
    // boundary commits are missing.
    let dir = fixture();
    let shallow = fixtures::root()
        .join(".history")
        .join(format!("shallow-{}", std::process::id()));
    if shallow.exists() {
        std::fs::remove_dir_all(&shallow).unwrap();
    }
    std::fs::create_dir_all(shallow.parent().unwrap()).unwrap();
    fixtures::git(
        shallow.parent().unwrap(),
        &[
            "clone",
            "--quiet",
            "--depth",
            "4",
            &format!("file://{}", dir.display()),
            shallow.to_str().unwrap(),
        ],
    );
    let repo = Repo::discover(&shallow).unwrap();
    let head = repo.resolve("HEAD").unwrap();
    let h = line_history(&repo, None, head, MAIN, 14, 18, WalkOptions::default()).unwrap();
    // The missing parent of "Add clear()" (the boundary) is named.
    let stop = sha(&dir, "Stop fetching in reload");
    assert!(
        h.warnings
            .iter()
            .any(|w| w.starts_with(&format!("revision_unreadable: {stop}: "))),
        "{:?}",
        h.warnings
    );
    // The boundary commit "Add clear()" holds the lines, as in git, which
    // treats it as a root.
    let names = subjects(&dir);
    let named: Vec<&str> = h
        .events
        .iter()
        .map(|e| names[&e.info.id.to_string()].as_str())
        .collect();
    assert_eq!(named, vec!["Add clear()"]);
    assert_eq!(h.events[0].change, TextChange::Introduced);
    assert_eq!(h.events[0].head_lines, vec![14, 15, 16, 17, 18]);
    // Its parent could not be read, so the lines are not really known to
    // appear there: low confidence.
    assert_eq!(h.events[0].confidence, Confidence::Low);
    assert_eq!(
        commit_set(&h),
        git_log_l(&shallow, &fixtures::head_sha(&shallow), MAIN, 14, 18)
    );
    // Only the revision behind that event is named (not the missing parent
    // of the other boundary, "Badge shows up to 999").
    let missing: Vec<&String> = h
        .warnings
        .iter()
        .filter(|w| w.starts_with("revision_unreadable: "))
        .collect();
    assert_eq!(missing.len(), 1, "{missing:?}");
    // The same answer, warnings included, when the file graph comes from the
    // cache of a request on other lines, and when the whole answer comes
    // from the `line_history` table.
    let cache = Cache::in_memory().unwrap();
    let opts = WalkOptions::default;
    line_history(&repo, Some(&cache), head, MAIN, 1, 37, opts()).unwrap();
    let from_graph = line_history(&repo, Some(&cache), head, MAIN, 14, 18, opts()).unwrap();
    assert_eq!(from_graph.stats.graphs_built, 0);
    assert_eq!(
        (&from_graph.events, &from_graph.warnings),
        (&h.events, &h.warnings)
    );
    let stored = line_history(&repo, Some(&cache), head, MAIN, 14, 18, opts()).unwrap();
    assert!(stored.stats.history_cached);
    assert_eq!((&stored.events, &stored.warnings), (&h.events, &h.warnings));
    // A file added inside the clone, on a readable parent, stays certain.
    let fresh = line_history(&repo, None, head, "Cards/Fresh.swift", 1, 8, opts()).unwrap();
    let named: Vec<(&str, Confidence)> = fresh
        .events
        .iter()
        .map(|e| (names[&e.info.id.to_string()].as_str(), e.confidence))
        .collect();
    assert_eq!(named, vec![("Add Fresh, drop the notes", Confidence::High)]);
    assert!(fresh.warnings.is_empty(), "{:?}", fresh.warnings);
    std::fs::remove_dir_all(&shallow).unwrap();
}

#[test]
fn a_missing_blob_ends_the_branch_with_an_event_of_low_confidence() {
    // A revision whose file cannot be read in the middle of the history (a
    // lost object): the request goes on, the commit whose diff needs the
    // object gets an event of low confidence on the lines that reached it,
    // and the reason is in `warnings`.
    let copy = fixtures::root()
        .join(".history")
        .join(format!("lost-blob-{}", std::process::id()));
    if copy.exists() {
        std::fs::remove_dir_all(&copy).unwrap();
    }
    fixtures::build_fresh("fx-history", &copy);
    // The file of "Insert header above" is the parent's file of "Edit
    // reload guard", which changed line 15.
    let header = sha(&copy, "Insert header above");
    let blob = fixtures::git(
        &copy,
        &["rev-parse", &format!("{header}:Cards/CardList.swift")],
    );
    let blob = blob.trim();
    let loose = copy.join(".git/objects").join(&blob[..2]).join(&blob[2..]);
    assert!(loose.is_file(), "{} is not a loose object", loose.display());
    std::fs::remove_file(&loose).unwrap();

    let repo = Repo::discover(&copy).unwrap();
    let head = repo.resolve("HEAD").unwrap();
    let h = line_history(&repo, None, head, MAIN, 14, 18, WalkOptions::default()).unwrap();
    let names = subjects(&copy);
    let guard = sha(&copy, "Edit reload guard");
    assert!(
        h.warnings
            .iter()
            .any(|w| w.starts_with(&format!("revision_unreadable: {guard}: "))),
        "{:?}",
        h.warnings
    );
    let events: Vec<(&str, TextChange, Vec<u32>, Confidence)> = h
        .events
        .iter()
        .map(|e| {
            (
                names[&e.info.id.to_string()].as_str(),
                e.change,
                e.head_lines.clone(),
                e.confidence,
            )
        })
        .collect();
    assert_eq!(
        events,
        vec![
            // How it changed the lines is unknown; the branch ends here, so
            // "Add CardList" is not reached.
            (
                "Edit reload guard",
                TextChange::Changed,
                vec![14, 15, 16, 18],
                Confidence::Low
            ),
            (
                "Move to Feature and sort cards",
                TextChange::Changed,
                vec![15, 16],
                Confidence::High
            ),
            (
                "Merge evil and log reloads",
                TextChange::Introduced,
                vec![17],
                Confidence::High
            ),
            (
                "Stop fetching in reload",
                TextChange::Changed,
                vec![15, 16],
                Confidence::High
            ),
        ]
    );
    std::fs::remove_dir_all(&copy).unwrap();
}
