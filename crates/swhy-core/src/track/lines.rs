//! E7: track a range through parent edges, independent of author dates.
use super::symbol;
pub use crate::model::{LineHistory, Version};
use crate::{
    cache::Cache,
    git::{
        diff::{LineDiff, hunks},
        repo::{GitError, Repo},
    },
    model::{ChangeClass, CommitId, Confidence, SymbolKey},
    parse::ParsedSymbol,
};
use gix::ObjectId;
use std::{collections::VecDeque, ops::RangeInclusive};
pub(crate) mod statements;

pub const LINE_VERSION: u32 = 3;

struct Edge {
    parent: ObjectId,
    old: ParsedSymbol,
    links: Vec<Option<(u32, ChangeClass)>>,
}

fn bytes(repo: &Repo, id: ObjectId, s: &ParsedSymbol) -> Result<Vec<u8>, GitError> {
    repo.blob(
        repo.file_entry(id, &s.snapshot.path)?
            .ok_or_else(|| GitError::Internal("missing symbol blob".into()))?
            .oid,
    )
}

pub(crate) fn compare(
    repo: &Repo,
    id: ObjectId,
    new: &ParsedSymbol,
    parent: ObjectId,
    old: &ParsedSymbol,
) -> Result<Vec<Option<(u32, ChangeClass)>>, GitError> {
    let (a, b) = (old.snapshot.lines, new.snapshot.lines);
    if old.declaration == new.declaration {
        return Ok((b.0..=b.1)
            .map(|line| Some((a.0 + (line - b.0), ChangeClass::FormatOnly)))
            .collect());
    }
    let changes = hunks(
        &bytes(repo, parent, old)?,
        &bytes(repo, id, new)?,
        LineDiff::Histogram,
    );
    let mut links = vec![None; (b.1 - b.0 + 1) as usize];
    let mut shift = 0i64;
    let mut iter = changes.iter().peekable();
    for line in b.0..=b.1 {
        while let Some(h) = iter.next_if(|h| h.after.end < line) {
            shift = i64::from(h.before.end) - i64::from(h.after.end);
        }
        let previous = i64::from(line) + shift;
        if !iter.peek().is_some_and(|h| h.after.contains(&(line - 1)))
            && (i64::from(a.0)..=i64::from(a.1)).contains(&previous)
        {
            links[(line - b.0) as usize] = Some((previous as u32, ChangeClass::FormatOnly));
        }
    }
    if links.contains(&None) {
        statements::fill(old, new, &mut links);
    }
    Ok(links)
}

/// One chain per requested line within the symbol (1-based, inclusive).
pub fn history(
    repo: &Repo,
    start: ObjectId,
    path: &str,
    key: &SymbolKey,
    range: RangeInclusive<u32>,
    cache: Option<&Cache>,
) -> Result<Vec<LineHistory>, GitError> {
    walk(repo, start, path, key, range, cache, None)
}

/// SZZ needs only the first semantic version of each selected line.
/// Never store partial chains in the full E7 history cache.
pub(crate) fn walk(
    repo: &Repo,
    start: ObjectId,
    path: &str,
    key: &SymbolKey,
    range: RangeInclusive<u32>,
    cache: Option<&Cache>,
    selected: Option<&std::collections::BTreeSet<u32>>,
) -> Result<Vec<LineHistory>, GitError> {
    let mut ctx = symbol::Tracker::new(repo, start, cache).ctx;
    ctx.keep_anchors = true;
    let file = ctx.file(start, path)?;
    let current = file
        .symbols
        .iter()
        .find(|s| s.snapshot.key == *key)
        .ok_or_else(|| GitError::Internal(format!("symbol not found: {path}:{key}")))?;
    let mut digest = blake3::Hasher::new();
    digest.update(
        format!(
            "{LINE_VERSION}:{}:{}:{}:{}:{key}:{range:?}",
            symbol::ALGO_VERSION,
            crate::parse::PARSER_VERSION,
            crate::parse::swiftsyntax::discover().is_some(),
            super::modules::Rules::load(repo).1
        )
        .as_bytes(),
    );
    for statement in &current.anchors {
        digest.update(&statement.anchor.canon_hash);
    }
    let hash = digest.finalize();
    let sha = start.to_string();
    if let Some(rows) = cache.and_then(|c| c.origins(&sha, path, hash.as_bytes())) {
        return Ok(rows);
    }
    let (first, last) = current.snapshot.lines;
    let rows = (*range.start()).max(first)..=(*range.end()).min(last);
    let mut rows: Vec<_> = rows
        .filter(|n| selected.is_none_or(|set| set.contains(n)))
        .map(|line| LineHistory {
            line,
            origin: CommitId(String::new()),
            versions: vec![],
        })
        .collect();
    let active = rows
        .iter()
        .enumerate()
        .map(|(i, r)| (i, r.line))
        .collect::<Vec<_>>();
    let mut queue = VecDeque::from([(start, current.clone(), active)]);
    while let Some((at, new, active)) = queue.pop_front() {
        let path = &new.snapshot.path;
        let id = ctx.advance(at, path)?.first().copied().unwrap_or(at);
        let mut edges = Vec::new();
        for parent in repo.parents(id)? {
            if let Some(mut old) = ctx
                .predecessor(id, parent, &new, symbol::Options::default())?
                .0
            {
                // The cross-file index deliberately stores no E2 anchors.
                // Restore only the winning symbol, even on a giant split.
                if old.snapshot.path != new.snapshot.path
                    && old.anchors.is_empty()
                    && let Some(full) =
                        ctx.file(parent, &old.snapshot.path)?
                            .symbols
                            .iter()
                            .find(|s| {
                                s.snapshot.key == old.snapshot.key
                                    && s.snapshot.lines == old.snapshot.lines
                            })
                {
                    old.anchors.clone_from(&full.anchors);
                }
                let links = compare(repo, id, &new, parent, &old)?;
                edges.push(Edge { parent, old, links });
            }
        }
        let mut next = vec![vec![]; edges.len()];
        for (index, line) in active {
            let best = edges
                .iter()
                .enumerate()
                .filter_map(|(i, e)| {
                    e.links[(line - new.snapshot.lines.0) as usize].map(|(p, c)| (c, i, p))
                })
                .min();
            let class = best.map_or(ChangeClass::Semantic, |t| t.0);
            let mut low = new.degraded;
            if let Some((_, i, p)) = best {
                low |= edges[i].old.degraded;
                if selected.is_none() || class != ChangeClass::Semantic {
                    next[i].push((index, p));
                }
            }
            let commit = CommitId(id.to_string());
            let row = &mut rows[index];
            if row.origin.0.is_empty() && class == ChangeClass::Semantic {
                row.origin = commit.clone();
            }
            row.versions.push(Version {
                commit,
                path: path.clone(),
                line,
                class,
                confidence: if low {
                    Confidence::Low
                } else {
                    Confidence::High
                },
            });
        }
        for (edge, group) in edges.into_iter().zip(next) {
            if !group.is_empty() {
                queue.push_back((edge.parent, edge.old, group));
            }
        }
    }
    if selected.is_none()
        && let Some(cache) = cache
    {
        cache.save_origins(&sha, path, hash.as_bytes(), &rows);
    }
    Ok(rows)
}
