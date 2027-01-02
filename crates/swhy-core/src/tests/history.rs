//! History requires an actual change inside a test. Names only affect priority.
use super::discover::Test;
use crate::{
    cache::Cache,
    git::{
        diff,
        repo::{GitError, Repo},
    },
    model::SymbolKind,
    parse,
    track::symbol,
    tracker::Tracker,
};
use gix::ObjectId;
use std::{collections::BTreeSet, process::Command};

fn git(repo: &Repo, args: &[&str]) -> Result<String, GitError> {
    let output = Command::new("git")
        .current_dir(repo.workdir().unwrap_or(repo.git_dir()))
        .args(args)
        .output()
        .map_err(|e| GitError::Internal(e.to_string()))?;
    if !output.status.success() {
        return Err(GitError::Internal(format!(
            "test_history: git {} failed",
            args[0]
        )));
    }
    Ok(String::from_utf8_lossy(&output.stdout).into_owned())
}

fn related(
    repo: &Repo,
    cache: &Cache,
    tracker: &Tracker,
    start: ObjectId,
    fix: ObjectId,
    warnings: &mut Vec<String>,
) -> Result<BTreeSet<ObjectId>, GitError> {
    let mut ids = tracker.sibling_commits(repo, fix).unwrap_or_else(|| {
        warnings.push(format!("test_pr_unavailable: {fix}"));
        BTreeSet::new()
    });
    ids.insert(fix);
    let keys = tracker.classify(repo, cache, fix).tasks;
    if keys.is_empty() {
        return Ok(ids);
    }
    let time = repo.commit_info(fix)?.committer_time;
    let window = 14 * 86400;
    let log = git(
        repo,
        &[
            "log",
            "--format=%H%x00%ct%x00%B%x00",
            "--no-show-signature",
            &format!("--since-as-filter=@{}", time - window),
            &format!("--until=@{}", time + window),
            &start.to_string(),
            "--",
        ],
    )?;
    let patterns: Vec<_> = keys
        .iter()
        .filter_map(|task| {
            regex::Regex::new(&format!(
                r"(?:^|[^\w]){}(?:$|[^\w])",
                regex::escape(task.key.as_str())
            ))
            .ok()
        })
        .collect();
    let mut fields = log.split('\0');
    while let (Some(sha), Some(date), Some(message)) = (fields.next(), fields.next(), fields.next())
    {
        if date
            .parse::<i64>()
            .is_ok_and(|v| v.abs_diff(time) <= window as u64)
            && patterns.iter().any(|re| re.is_match(message))
            && let Ok(id) = ObjectId::from_hex(sha.trim().as_bytes())
        {
            ids.insert(id);
        }
    }
    Ok(ids)
}

// Stop at the known fix when the exact declaration survives along a
// file rename. Ambiguous histories fall back to the full symbol walk.
fn continuous(repo: &Repo, start: ObjectId, test: &Test, fix: &str, old_path: &str) -> bool {
    let Ok(log) = git(
        repo,
        &[
            "--literal-pathspecs",
            "log",
            "--follow",
            "--name-only",
            "-z",
            "--no-show-signature",
            "-32",
            "--format=%H",
            &start.to_string(),
            "--",
            &test.path,
        ],
    ) else {
        return false;
    };
    let mut fields = log.split_terminator('\0');
    while let (Some(sha), Some(raw)) = (fields.next(), fields.next()) {
        let Some(path) = raw.strip_prefix('\n') else {
            return false;
        };
        if sha == fix {
            return path == old_path;
        }
        let Ok(Some(blob)) = repo.blob_at(sha, path) else {
            return false;
        };
        let parsed = parse::parse_source(path, &blob.data);
        if parsed
            .symbols
            .iter()
            .filter(|s| s.snapshot.key == test.key)
            .count()
            != 1
        {
            return false;
        }
    }
    false
}

pub(super) fn linked(
    repo: &Repo,
    cache: &Cache,
    tracker: &Tracker,
    start: ObjectId,
    fix: ObjectId,
    tests: &[Test],
    warnings: &mut Vec<String>,
) -> Result<BTreeSet<String>, GitError> {
    if tests.is_empty() {
        return Ok(BTreeSet::new());
    }
    let mut changed = BTreeSet::new();
    for id in related(repo, cache, tracker, start, fix, warnings)? {
        changed.extend(changed_tests(repo, id)?);
    }
    let mut result = BTreeSet::new();
    // Resolve direct matches first. Only unmatched historical declarations need
    // a cross-file walk of other current tests.
    if changed.is_empty() {
        return Ok(result);
    }
    for test in tests {
        changed.retain(|(fix, path, key)| {
            if key == &test.key.0 && continuous(repo, start, test, fix, path) {
                result.insert(test.id.clone());
                false
            } else {
                true
            }
        });
        if changed.is_empty() {
            return Ok(result);
        }
    }
    let mut ranked: Vec<_> = tests.iter().collect();
    ranked.sort_by_cached_key(|t| {
        changed
            .iter()
            .map(|(_, path, key)| {
                let same_file = path.rsplit('/').next() == t.path.rsplit('/').next();
                let same_suite =
                    key.rsplit_once('.').map(|x| x.0) == t.key.0.rsplit_once('.').map(|x| x.0);
                (key != &t.key.0, !same_file, !same_suite)
            })
            .min()
    });
    for t in ranked {
        if changed.is_empty() {
            break;
        }
        let events = match symbol::history(
            repo,
            start,
            &t.path,
            &t.key,
            Some(cache),
            Default::default(),
        ) {
            Ok(h) => h.events,
            Err(e) => {
                warnings.push(format!("test_history: {}: {e}", t.id));
                continue;
            }
        };
        for e in events {
            if changed.remove(&(e.commit.0, e.path, e.key.0)) {
                result.insert(t.id.clone());
            }
        }
    }
    Ok(result)
}

pub(crate) fn changed_tests(
    repo: &Repo,
    id: ObjectId,
) -> Result<BTreeSet<(String, String, String)>, GitError> {
    let mut changed = BTreeSet::new();
    let parent = repo.parents(id)?.first().copied();
    let paths = git(
        repo,
        &[
            "diff-tree",
            "--root",
            "--no-commit-id",
            "--name-only",
            "--diff-filter=AM",
            "--no-renames",
            "--first-parent",
            "-m",
            "-r",
            "-z",
            &id.to_string(),
            "--",
            "*.swift",
        ],
    )?;
    for path in paths.split('\0').filter(|p| !p.is_empty()) {
        let Some(blob) = repo.blob_at(&id.to_string(), path)? else {
            continue;
        };
        if !blob.data.windows(5).any(|s| s == b"@Test" || s == b" test") {
            continue;
        }
        let old = match parent {
            Some(p) => repo
                .blob_at(&p.to_string(), path)?
                .map(|b| b.data)
                .unwrap_or_default(),
            None => vec![],
        };
        let hunks = diff::hunks(&old, &blob.data, Default::default());
        let file = parse::parse_source(path, &blob.data);
        for s in file.symbols {
            if !matches!(s.snapshot.kind, SymbolKind::Function | SymbolKind::Method) {
                continue;
            }
            let (first, last) = s.snapshot.lines;
            let signature = s.base_key.rsplit('.').next().unwrap_or("");
            if !(signature.starts_with("test") && signature.ends_with("()")
                || s.signature_text.contains("@Test"))
            {
                continue;
            }
            if hunks
                .iter()
                .any(|h| h.after.start < last && h.after.end > first - 1)
            {
                changed.insert((id.to_string(), path.to_owned(), s.snapshot.key.0));
            }
        }
    }

    Ok(changed)
}
