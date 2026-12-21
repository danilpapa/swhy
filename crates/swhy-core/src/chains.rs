//! E11. Trace a fix against its first parent, then join origins with E8 tasks.
use crate::{
    cache::{self, Cache},
    git::{
        diff::{self, LineDiff},
        repo::Repo,
    },
    model::{Anchor, CommitId, CommitType, Confidence, RegressionLink, TaskKey},
    parse::{self, ParsedSymbol, Parser},
    track::lines,
    tracker::Tracker,
};
use gix::ObjectId;
use std::collections::{BTreeMap, BTreeSet};

type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;

#[derive(Clone, Debug, serde::Serialize, serde::Deserialize)]
pub struct Candidate {
    pub path: String,
    pub line: u32,
    pub origin: String,
    pub anchor: Option<Anchor>,
    pub low: bool,
}

// Paths ending in Stmt(i) share a block exactly when their prefixes match.
// Map surviving siblings through all insertions, including earlier hunks.
fn neighbors(symbols: &[ParsedSymbol], hunks: &[diff::Hunk]) -> BTreeSet<u32> {
    let mut result = BTreeSet::new();
    for symbol in symbols {
        for h in hunks {
            let inserted = symbol
                .anchors
                .iter()
                .filter(|s| h.after.contains(&(s.lines.0 - 1)));
            for statement in inserted {
                let Some((_, block)) = statement.anchor.tree_path.split_last() else {
                    continue;
                };
                let siblings = symbol.anchors.iter().filter(|s| {
                    s.anchor
                        .tree_path
                        .split_last()
                        .is_some_and(|(_, path)| path == block)
                        && !hunks
                            .iter()
                            .any(|change| change.after.contains(&(s.lines.0 - 1)))
                });
                let before = siblings
                    .clone()
                    .rev()
                    .filter(|s| s.lines.1 <= h.after.start)
                    .take(3);
                let after = siblings.filter(|s| s.lines.0 > h.after.end).take(3);
                for sibling in before.chain(after) {
                    let line = sibling.lines.0;
                    let shift: u32 = hunks
                        .iter()
                        .filter(|change| change.after.end < line)
                        .map(|change| change.after.end - change.after.start)
                        .sum();
                    result.insert(line - shift);
                }
            }
        }
    }
    result
}

fn contains(s: &ParsedSymbol, line: u32) -> bool {
    let (a, b) = s.snapshot.lines;
    a <= line && line <= b
}

fn trace_file(
    repo: &Repo,
    cache: &Cache,
    id: ObjectId,
    parent: ObjectId,
    path: &str,
    added: bool,
    warnings: &mut Vec<String>,
) -> Result<Vec<Candidate>> {
    let Some(entry) = repo.file_entry(parent, path)? else {
        return Ok(vec![]);
    };
    let old = repo.blob(entry.oid)?;
    let mut parser = Parser::from_env();
    let (before, _) = cache::parse_blob(&mut parser, cache, &entry.oid.to_string(), path, &old);
    warnings.extend(
        before
            .warnings
            .iter()
            .map(|w| format!("szz: {parent} {path}: {w}")),
    );
    let mut new = vec![];
    let mut updated = vec![];
    if let Some(entry) = repo.file_entry(id, path)? {
        new = repo.blob(entry.oid)?;
        let (after, _) = cache::parse_blob(&mut parser, cache, &entry.oid.to_string(), path, &new);
        warnings.extend(
            after
                .warnings
                .iter()
                .map(|w| format!("szz: {id} {path}: {w}")),
        );
        updated = after.symbols;
    }
    let hunks = diff::hunks(&old, &new, LineDiff::Histogram);
    let mut selected: BTreeMap<usize, BTreeSet<u32>> = BTreeMap::new();
    let rows = if added {
        neighbors(&updated, &hunks)
    } else {
        hunks
            .iter()
            .flat_map(|h| h.before.clone().map(|n| n + 1))
            .collect()
    };
    for line in rows {
        if let Some((i, _)) = before
            .symbols
            .iter()
            .enumerate()
            .filter(|(_, s)| contains(s, line))
            .min_by_key(|(_, s)| s.bytes.1 - s.bytes.0)
        {
            selected.entry(i).or_default().insert(line);
        }
    }
    let mut result = vec![];
    for (i, mut rows) in selected {
        let symbol = &before.symbols[i];
        if !added
            && let Some(next) = updated
                .iter()
                .find(|s| s.snapshot.key == symbol.snapshot.key)
        {
            for (line, class) in lines::compare(repo, id, next, parent, symbol)?
                .into_iter()
                .flatten()
            {
                if class != crate::model::ChangeClass::Semantic {
                    rows.remove(&line);
                }
            }
        }
        let Some((&a, &b)) = rows.first().zip(rows.last()) else {
            continue;
        };
        for row in lines::walk(
            repo,
            parent,
            path,
            &symbol.snapshot.key,
            a..=b,
            Some(cache),
            Some(&rows),
        )? {
            if !rows.contains(&row.line) || row.origin.0.is_empty() {
                continue;
            }
            let anchor = symbol
                .anchors
                .iter()
                .filter(|s| s.lines.0 <= row.line && row.line <= s.lines.1)
                .min_by_key(|s| s.lines.1 - s.lines.0)
                .map(|s| s.anchor.clone());
            result.push(Candidate {
                path: path.into(),
                line: row.line,
                origin: row.origin.0,
                anchor,
                low: added
                    || symbol.degraded
                    || row
                        .versions
                        .iter()
                        .take_while(|v| v.class != crate::model::ChangeClass::Semantic)
                        .any(|v| v.confidence == Confidence::Low)
                    || row
                        .versions
                        .iter()
                        .find(|v| v.class == crate::model::ChangeClass::Semantic)
                        .is_some_and(|v| v.confidence == Confidence::Low),
            });
        }
    }
    Ok(result)
}

fn analysis_version(repo: &Repo) -> String {
    let config = repo
        .workdir()
        .and_then(|d| std::fs::read(d.join(".swhy.toml")).ok())
        .unwrap_or_default();
    format!(
        "2:{}:{}:{}:{}:{}",
        lines::LINE_VERSION,
        crate::track::symbol::ALGO_VERSION,
        parse::PARSER_VERSION,
        parse::swiftsyntax::discover().is_some(),
        blake3::hash(&config)
    )
}

/// Raw E7 results are independent of issue dates and tracker availability.
pub fn candidates(
    repo: &Repo,
    cache: &Cache,
    id: ObjectId,
    warnings: &mut Vec<String>,
) -> Result<Vec<Candidate>> {
    let sha = id.to_string();
    let version = analysis_version(repo);
    let cached = cache.candidates(&sha, &version);
    let Some(parent) = repo.parents(id)?.first().copied() else {
        return Ok(vec![]);
    };
    let git = repo.gix();
    let changes = git.diff_tree_to_tree(
        &git.find_commit(parent)?.tree()?,
        &git.find_commit(id)?.tree()?,
        gix::diff::Options::default().with_rewrites(None),
    )?;
    let mut paths = vec![];
    let mut added = true;
    for c in changes {
        let path = c.location().to_string();
        if c.entry_mode().is_tree() || parse::lang_for_path(&path).is_none() {
            continue;
        }
        if let Some(old) = repo.file_entry(parent, &path)? {
            added &= match repo.file_entry(id, &path)? {
                Some(new) => diff::hunks(
                    &repo.blob(old.oid)?,
                    &repo.blob(new.oid)?,
                    LineDiff::Histogram,
                )
                .iter()
                .all(|h| h.before.is_empty()),
                None => false,
            };
            paths.push(path);
        }
    }
    // A cached origin does not imply a clean parse. Replay diagnostics from
    // both revisions even when no line in a damaged file had a usable origin.
    if let Some(rows) = cached {
        let mut parser = Parser::from_env();
        for path in &paths {
            for rev in [parent, id] {
                if let Some(entry) = repo.file_entry(rev, path)? {
                    let (file, _) = cache::parse_blob(
                        &mut parser,
                        cache,
                        &entry.oid.to_string(),
                        path,
                        &repo.blob(entry.oid)?,
                    );
                    warnings.extend(
                        file.warnings
                            .iter()
                            .map(|w| format!("szz: {rev} {path}: {w}")),
                    );
                }
            }
        }
        return Ok(rows);
    }
    let start = warnings.len();
    let mut rows = vec![];
    for path in paths {
        match trace_file(repo, cache, id, parent, &path, added, warnings) {
            Ok(found) => rows.extend(found),
            Err(e) => warnings.push(format!("szz: {sha} {path}: {e}")),
        }
    }
    if warnings.len() == start {
        cache.save_candidates(&sha, &version, &rows)
    }
    Ok(rows)
}

/// R-SZZ selects the latest origin before checking its commit type.
pub fn latest(repo: &Repo, rows: &[Candidate], created: Option<i64>) -> Option<ObjectId> {
    rows.iter()
        .filter_map(|row| {
            let id = ObjectId::from_hex(row.origin.as_bytes()).ok()?;
            let time = repo.commit_info(id).ok()?.committer_time;
            created
                .is_none_or(|date| time <= date)
                .then_some((time, id))
        })
        .max()
        .map(|(_, id)| id)
}

#[derive(Default)]
struct Hints {
    keys: BTreeSet<String>,
    commits: BTreeSet<ObjectId>,
}

pub(crate) fn referenced_tasks(message: &str) -> BTreeSet<String> {
    use std::sync::LazyLock;
    static PATTERN: LazyLock<regex::Regex> = LazyLock::new(|| {
        regex::Regex::new(r"(?i)\b(?:regression from|caused by)\s+([a-z]\w*-\d+|#\d+)\b").unwrap()
    });
    PATTERN
        .captures_iter(message)
        .map(|hit| hit[1].to_ascii_uppercase())
        .collect()
}

fn hints(repo: &Repo, id: ObjectId) -> Hints {
    use std::sync::LazyLock;
    static PATTERN: LazyLock<regex::Regex> = LazyLock::new(|| {
        regex::Regex::new(r"(?i)\b(?:introduced in|fixes:)\s+([0-9a-f]{7,40})\b").unwrap()
    });
    let mut hints = Hints::default();
    if let Ok(commit) = repo.gix().find_commit(id)
        && let Ok(raw) = commit.message_raw()
    {
        let message = raw.to_string();
        hints.keys = referenced_tasks(&message);
        hints.commits = PATTERN
            .captures_iter(&message)
            .filter_map(|hit| repo.resolve(&hit[1]).ok())
            .collect();
    }
    hints
}

struct Fix {
    task: TaskKey,
    evidence: crate::tracker::Evidence,
    hints: Hints,
}

fn fix(
    repo: &Repo,
    cache: &Cache,
    tracker: &Tracker,
    id: ObjectId,
    warnings: &mut Vec<String>,
) -> Option<Fix> {
    let class = tracker.classify(repo, cache, id);
    warnings.extend(class.warnings);
    if class.commit_type != CommitType::Bugfix {
        return None;
    }
    let hints = hints(repo, id);
    let task = class
        .tasks
        .into_iter()
        .find(|t| !hints.keys.contains(t.key.as_str()))?
        .key;
    let evidence = tracker.evidence(repo, cache, task.as_str());
    Some(Fix {
        task,
        evidence,
        hints,
    })
}

/// Direct links only. Explicit references may identify a different fix than SZZ.
pub fn links(
    repo: &Repo,
    cache: &Cache,
    tracker: &Tracker,
    ids: impl IntoIterator<Item = ObjectId>,
    warnings: &mut Vec<String>,
) -> Vec<RegressionLink> {
    links_with_status(repo, cache, tracker, ids, warnings, &mut BTreeSet::new())
}

pub(crate) fn links_with_status(
    repo: &Repo,
    cache: &Cache,
    tracker: &Tracker,
    ids: impl IntoIterator<Item = ObjectId>,
    warnings: &mut Vec<String>,
    degraded_fixes: &mut BTreeSet<ObjectId>,
) -> Vec<RegressionLink> {
    let fixes: BTreeMap<_, _> = ids
        .into_iter()
        .filter_map(|id| fix(repo, cache, tracker, id, warnings).map(|f| (id, f)))
        .collect();
    // A reference by key can resolve differently for a different symbol set.
    let mut digest = blake3::Hasher::new();
    digest.update(analysis_version(repo).as_bytes());
    digest.update(&crate::classify::CLASSIFIER_VERSION.to_le_bytes());
    for (id, f) in &fixes {
        digest.update(id.as_bytes());
        digest.update(
            &serde_json::to_vec(&(&f.task, &f.evidence)).expect("serializable task evidence"),
        );
    }
    let version = format!("1:{}", digest.finalize());
    let mut links = vec![];
    for (&id, c) in &fixes {
        let sha_c = id.to_string();
        if let Some(hit) = cache.regressions(&sha_c, &version) {
            links.extend(hit);
            continue;
        }
        let offset = links.len();
        let initial = warnings.len();
        let rows = candidates(repo, cache, id, warnings).unwrap_or_else(|e| {
            warnings.push(format!("szz: {id}: {e}"));
            vec![]
        });
        let degraded = warnings.len() != initial;
        if degraded {
            degraded_fixes.insert(id);
        }
        let selected = latest(repo, &rows, c.evidence.created);
        let mut sources = c.hints.commits.clone();
        sources.extend(selected);
        for (&sha, a) in &fixes {
            if c.hints.keys.contains(a.task.as_str())
                || c.evidence.caused_by.contains(&a.task.0)
                || a.evidence.causes.contains(&c.task.0)
            {
                sources.insert(sha);
            }
        }
        let sources_in_scope = sources.iter().all(|sha| fixes.contains_key(sha));
        for sha in sources {
            if sha == id {
                continue;
            }
            let inferred = selected == Some(sha);
            if !inferred
                && !matches!(repo.gix().merge_base(sha,id),Ok(Some(base)) if base.detach()==sha)
            {
                continue;
            }
            let other;
            let a = match fixes.get(&sha) {
                Some(a) => a,
                None => {
                    other = fix(repo, cache, tracker, sha, warnings);
                    let Some(a) = other.as_ref() else { continue };
                    a
                }
            };
            if a.task == c.task {
                continue;
            }
            let confirmed = c.evidence.regression
                || c.hints.commits.contains(&sha)
                || c.hints.keys.contains(a.task.as_str())
                || c.evidence.caused_by.contains(&a.task.0)
                || a.evidence.causes.contains(&c.task.0);
            let origin = sha.to_string();
            let mut shared_anchors = vec![];
            let mut low = true;
            for row in rows.iter().filter(|r| r.origin == origin) {
                low &= row.low;
                if let Some(anchor) = &row.anchor
                    && !shared_anchors.contains(anchor)
                {
                    shared_anchors.push(anchor.clone())
                }
            }
            links.push(RegressionLink {
                fix_a: CommitId(origin),
                task_a: Some(a.task.clone()),
                bug_b: Some(c.task.clone()),
                fix_c: CommitId(id.to_string()),
                task_c: Some(c.task.clone()),
                shared_anchors,
                confidence: if degraded {
                    Confidence::Low
                } else if inferred && confirmed {
                    Confidence::High
                } else if inferred && low {
                    Confidence::Low
                } else {
                    Confidence::Medium
                },
            });
        }
        // External sources may have tracker evidence outside this query's digest.
        if warnings.len() == initial && sources_in_scope {
            cache.save_regressions(&sha_c, &version, &links[offset..]);
        }
    }
    links
}

/// Walk the direct graph by SHA. Unrelated commits can reuse a task key.
pub fn related(links: &[RegressionLink], sha: &str, forward: bool) -> Vec<String> {
    let mut seen = BTreeSet::from([sha]);
    let mut queue = vec![sha];
    let mut tasks = BTreeSet::new();
    while let Some(current) = queue.pop() {
        for link in links {
            let (from, to, key) = if forward {
                (&link.fix_a, &link.fix_c, &link.bug_b)
            } else {
                (&link.fix_c, &link.fix_a, &link.task_a)
            };
            if from.as_str() == current && seen.insert(to.as_str()) {
                queue.push(to.as_str());
                if let Some(key) = key {
                    tasks.insert(key.0.clone());
                }
            }
        }
    }
    tasks.into_iter().collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_three_statements_each_way_in_the_same_block() {
        let file = parse::parse_source(
            "A.swift",
            b"func f() {
    outside()
    if ready {
        a()
        b()
        c()
        d()
        inserted()
        e()
        f()
        g()
        h()
    }
    outside()
}",
        );
        let h = diff::Hunk {
            before: 7..7,
            after: 7..8,
        };
        assert_eq!(
            neighbors(&file.symbols, &[h]),
            BTreeSet::from([5, 6, 7, 8, 9, 10])
        );
    }

    #[test]
    fn hints_do_not_reverse_issue_direction() {
        assert_eq!(
            referenced_tasks("Fix IOS-222 regression from IOS-111, caused by #123"),
            BTreeSet::from(["IOS-111".to_owned(), "#123".to_owned()])
        );
    }
}
