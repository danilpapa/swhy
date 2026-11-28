//! History of a path and of a range of lines (docs/TZ.md, E3 steps 2, 3, 5).
//!
//! **Commits of a path** ([`path_commits`]). The commits reachable from the
//! start that changed the file relative to at least one parent («merge-коммиты
//! — по каждому родителю»), and root commits that contain it. Two ways, same
//! answer:
//!
//! - fast path (feature `git-cli-fastpath`, on by default, when `git` is
//!   installed): `git log --format=%H --full-history <start> -- <path>`;
//! - gix walk: every commit is compared with its parents through
//!   `tree.lookup_entry_by_path(path)`; commits where the entry's OID is the
//!   same as the parent's are skipped.
//!
//! **File graph** ([`FileGraph`]). Those commits with, for every parent, the
//! next commit down that changed the file (following first parents through
//! commits that did not touch it), or, when the parent has no file at the
//! path, the file's old name. The old name is looked up only when the path
//! disappears, with `diff_tree_to_tree` and `Rewrites { percentage:
//! Some(0.5), limit: 0, .. }`. The graph is cached per start commit and path
//! (table `file_commits`).
//!
//! **Line history v0** ([`line_history`]). `git log -L <a>,<b>:<file>` with
//! our own line mapping ([`super::diff`]): the requested lines are carried
//! from commit to parent across imara-diff hunks; a commit is in the history
//! when one of its hunks touches the lines. Merges follow git's rule: if the
//! lines are untouched relative to one parent (tried in order), only that
//! parent is followed and the merge is not shown; otherwise the merge is shown
//! and every parent is followed. Commits are processed in topological order of
//! the file graph, so a commit receives the lines of all its children first.

use std::{
    cmp::Reverse,
    collections::{BTreeMap, BinaryHeap, HashMap, HashSet, VecDeque},
};

use gix::ObjectId;
use serde::{Deserialize, Serialize};

use super::{
    diff::{self, LineDiff, Tracked},
    repo::{CommitInfo, GitError, Repo},
};
use crate::cache::Cache;

/// Version of the file graph and of the line history. Part of the key of
/// the `file_commits` cache table: any change of what [`FileGraph`] holds or
/// how it is built must increase it.
pub const WALK_VERSION: u32 = 1;

/// Similarity for the old name of a file that disappeared (docs/TZ.md, E3
/// step 3).
pub const RENAME_SIMILARITY: f32 = 0.5;

/// Where the list of commits of a path came from.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PathSource {
    /// `git log --format=%H --full-history <start> -- <path>`.
    GitLog,
    /// Walk of gix with `lookup_entry_by_path`.
    Gix,
}

/// Options of the walk.
#[derive(Debug, Clone, Copy)]
pub struct WalkOptions {
    /// Use the `git log` fast path when `git` is installed. Defaults to
    /// whether the feature `git-cli-fastpath` is on.
    pub fastpath: bool,
    /// Line diff. Queries use the default ([`LineDiff::Histogram`]).
    pub diff: LineDiff,
}

impl Default for WalkOptions {
    fn default() -> Self {
        Self {
            fastpath: cfg!(feature = "git-cli-fastpath"),
            diff: LineDiff::Histogram,
        }
    }
}

fn internal(e: impl std::fmt::Display) -> GitError {
    GitError::Internal(e.to_string())
}

/// Commits reachable from `start` that changed `path`, newest first (the
/// order of `git log`), and where the list came from. With `fastpath` and an
/// installed `git` the list comes from `git log`; if `git` fails, from the
/// gix walk, with the reason in `warnings`.
pub fn path_commits(
    repo: &Repo,
    start: ObjectId,
    path: &str,
    fastpath: bool,
    warnings: &mut Vec<String>,
) -> Result<(Vec<ObjectId>, PathSource), GitError> {
    if fastpath {
        match git_log_path(repo, start, path) {
            Some(Ok(commits)) => return Ok((commits, PathSource::GitLog)),
            Some(Err(problem)) => warnings.push(format!("git_log_failed: {problem}")),
            None => {}
        }
    }
    Ok((gix_path_commits(repo, start, path)?, PathSource::Gix))
}

/// The fast path. `None` when `git` is not installed or the feature is off.
#[cfg(feature = "git-cli-fastpath")]
fn git_log_path(repo: &Repo, start: ObjectId, path: &str) -> Option<Result<Vec<ObjectId>, String>> {
    use std::process::{Command, Stdio};

    let mut command = Command::new("git");
    for var in [
        "GIT_DIR",
        "GIT_WORK_TREE",
        "GIT_INDEX_FILE",
        "GIT_OBJECT_DIRECTORY",
        "GIT_ALTERNATE_OBJECT_DIRECTORIES",
        "GIT_COMMON_DIR",
        "GIT_NAMESPACE",
        "GIT_CONFIG_PARAMETERS",
        "GIT_CONFIG_COUNT",
    ] {
        command.env_remove(var);
    }
    command
        .arg("--git-dir")
        .arg(repo.git_dir())
        .arg("--literal-pathspecs")
        .args(["-c", "log.follow=false", "-c", "log.showSignature=false"])
        .args(["log", "--format=%H", "--full-history"])
        .arg(start.to_string())
        .arg("--")
        .arg(path)
        .env("GIT_OPTIONAL_LOCKS", "0")
        .env("GIT_TERMINAL_PROMPT", "0")
        .env("LC_ALL", "C")
        .stdin(Stdio::null());
    let output = match command.output() {
        Ok(output) => output,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return None,
        Err(e) => return Some(Err(e.to_string())),
    };
    if !output.status.success() {
        return Some(Err(format!(
            "{}: {}",
            output.status,
            String::from_utf8_lossy(&output.stderr).trim()
        )));
    }
    Some(
        String::from_utf8_lossy(&output.stdout)
            .lines()
            .filter(|line| !line.is_empty())
            .map(|line| ObjectId::from_hex(line.as_bytes()).map_err(|e| format!("{line:?}: {e}")))
            .collect(),
    )
}

#[cfg(not(feature = "git-cli-fastpath"))]
fn git_log_path(_: &Repo, _: ObjectId, _: &str) -> Option<Result<Vec<ObjectId>, String>> {
    None
}

/// The gix walk: commits newest first by commit time; a commit is kept when
/// the entry at `path` differs from the entry in at least one parent, or it
/// is a root commit with the entry.
pub fn gix_path_commits(
    repo: &Repo,
    start: ObjectId,
    path: &str,
) -> Result<Vec<ObjectId>, GitError> {
    use gix::revision::walk::Sorting;
    use gix::traverse::commit::simple::CommitTimeOrder;

    let walk = repo
        .gix()
        .rev_walk([start])
        .sorting(Sorting::ByCommitTime(CommitTimeOrder::NewestFirst))
        .all()
        .map_err(internal)?;
    let mut entries: HashMap<ObjectId, Option<super::repo::Entry>> = HashMap::new();
    let mut entry = |id: ObjectId| -> Result<Option<super::repo::Entry>, GitError> {
        if let Some(e) = entries.get(&id) {
            return Ok(*e);
        }
        let e = repo.entry(id, path)?;
        entries.insert(id, e);
        Ok(e)
    };
    let mut out = Vec::new();
    for info in walk {
        let info = info.map_err(internal)?;
        let mine = entry(info.id)?;
        let changed = if info.parent_ids.is_empty() {
            mine.is_some()
        } else {
            let mut changed = false;
            for parent in &info.parent_ids {
                if entry(*parent)? != mine {
                    changed = true;
                    break;
                }
            }
            changed
        };
        if changed {
            out.push(info.id);
        }
    }
    Ok(out)
}

/// The old name of `path` in `parent`, when `commit` has the file and
/// `parent` does not: `diff_tree_to_tree` with renames at 50% similarity and
/// no limit (docs/TZ.md, E3 step 3). `None` when nothing was renamed to
/// `path`.
pub fn find_rename(
    repo: &Repo,
    commit: ObjectId,
    parent: ObjectId,
    path: &str,
) -> Result<Option<String>, GitError> {
    use gix::object::tree::diff::ChangeDetached;

    let r = repo.gix();
    let new_tree = r
        .find_commit(commit)
        .map_err(internal)?
        .tree()
        .map_err(internal)?;
    let old_tree = r
        .find_commit(parent)
        .map_err(internal)?
        .tree()
        .map_err(internal)?;
    let rewrites = gix::diff::Rewrites {
        copies: None,
        percentage: Some(RENAME_SIMILARITY),
        limit: 0,
        track_empty: false,
    };
    let options = gix::diff::Options::default().with_rewrites(Some(rewrites));
    let changes = r
        .diff_tree_to_tree(&old_tree, &new_tree, options)
        .map_err(internal)?;
    Ok(changes.into_iter().find_map(|change| match change {
        ChangeDetached::Rewrite {
            source_location,
            location,
            copy: false,
            ..
        } if location == path => Some(source_location.to_string()),
        _ => None,
    }))
}

/// One parent of a commit in a [`FileGraph`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum ParentEdge {
    /// The parent has the file. `next`: the newest commit at or below the
    /// parent (along first parents) that changed it; its file is the
    /// parent's file.
    Same {
        parent: String,
        next: Option<String>,
    },
    /// The parent has no file at the path. `rename`: `None` — not looked
    /// for yet; `Some(None)` — no old name (the file was added);
    /// `Some(Some(p))` — renamed from `p`.
    Absent {
        parent: String,
        rename: Option<Option<String>>,
    },
}

/// A commit of a [`FileGraph`] that has the file.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct GraphNode {
    pub parents: Vec<ParentEdge>,
}

/// The history graph of one path from one start commit; cached in the table
/// `file_commits` («список коммитов файла по SHA старта»).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FileGraph {
    /// Start commit, hex.
    pub start: String,
    pub path: String,
    pub source: PathSource,
    /// Commits that changed the path, newest first, hex: the list of
    /// [`path_commits`].
    pub commits: Vec<String>,
    /// Commits of `commits` that have the file, with their parents.
    pub nodes: BTreeMap<String, GraphNode>,
    /// The commit whose file is the start's file: the start itself or the
    /// newest commit below it that changed the path. `None` when the start
    /// has no file at the path.
    pub top: Option<String>,
}

/// Builds the file graph of `path` from `start` (no cache).
pub fn build_graph(
    repo: &Repo,
    start: ObjectId,
    path: &str,
    fastpath: bool,
    warnings: &mut Vec<String>,
) -> Result<FileGraph, GitError> {
    let (commits, source) = path_commits(repo, start, path, fastpath, warnings)?;
    let changed: HashSet<ObjectId> = commits.iter().copied().collect();
    let mut chains = Chains {
        changed: &changed,
        memo: HashMap::new(),
    };
    let mut nodes = BTreeMap::new();
    for &commit in &commits {
        // A commit that cannot be read (for example beyond the boundary of a
        // shallow clone) ends the history there instead of failing it.
        match repo.file_entry(commit, path) {
            Ok(Some(_)) => {}
            Ok(None) => continue,
            Err(e) => {
                warnings.push(format!("revision_unreadable: {commit}: {e}"));
                continue;
            }
        }
        let parent_ids = repo.parents(commit).unwrap_or_else(|e| {
            warnings.push(format!("revision_unreadable: {commit}: {e}"));
            Vec::new()
        });
        let mut parents = Vec::new();
        for parent in parent_ids {
            let edge = match repo.file_entry(parent, path) {
                Ok(Some(_)) => ParentEdge::Same {
                    parent: parent.to_string(),
                    next: chains.next(repo, parent, warnings).map(|c| c.to_string()),
                },
                Ok(None) => ParentEdge::Absent {
                    parent: parent.to_string(),
                    rename: None,
                },
                Err(e) => {
                    warnings.push(format!("revision_unreadable: {parent}: {e}"));
                    continue;
                }
            };
            parents.push(edge);
        }
        nodes.insert(commit.to_string(), GraphNode { parents });
    }
    let top = match repo.file_entry(start, path)? {
        Some(_) => chains.next(repo, start, warnings).map(|c| c.to_string()),
        None => None,
    };
    Ok(FileGraph {
        start: start.to_string(),
        path: path.to_string(),
        source,
        commits: commits.iter().map(ObjectId::to_string).collect(),
        nodes,
        top,
    })
}

/// "Next commit that changed the path" along first parents, memoised.
struct Chains<'a> {
    changed: &'a HashSet<ObjectId>,
    memo: HashMap<ObjectId, Option<ObjectId>>,
}

impl Chains<'_> {
    fn next(
        &mut self,
        repo: &Repo,
        from: ObjectId,
        warnings: &mut Vec<String>,
    ) -> Option<ObjectId> {
        let mut chain = Vec::new();
        let mut current = from;
        let found = loop {
            if self.changed.contains(&current) {
                break Some(current);
            }
            if let Some(known) = self.memo.get(&current) {
                break *known;
            }
            chain.push(current);
            // Not in the list: the file is the same in every parent, and
            // `git log -L` follows the first one.
            match repo.parents(current) {
                Ok(parents) => match parents.first() {
                    Some(parent) => current = *parent,
                    None => break None,
                },
                Err(e) => {
                    warnings.push(format!("revision_unreadable: {current}: {e}"));
                    break None;
                }
            }
        };
        for commit in chain {
            self.memo.insert(commit, found);
        }
        found
    }
}

/// How the requested lines changed in a commit, at text level.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TextChange {
    /// Every touched hunk only adds lines: the lines appeared here.
    Introduced,
    /// Some touched hunk replaced or removed lines.
    Changed,
}

/// A commit of the line history.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LineEvent {
    pub info: CommitInfo,
    /// Path of the file in that commit.
    pub path: String,
    pub change: TextChange,
    /// Requested lines (start numbering, 1-based) the commit touched.
    pub head_lines: Vec<u32>,
}

/// A rename the history went through.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FileMove {
    pub info: CommitInfo,
    pub from: String,
    pub to: String,
}

/// What the walk did; for tests and measurements.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct WalkStats {
    /// File graphs built (each runs `git log` or the gix walk).
    pub graphs_built: usize,
    /// File graphs read from the cache.
    pub graphs_cached: usize,
    /// Old names looked up with `diff_tree_to_tree`.
    pub renames_looked_up: usize,
    /// Commits whose file was diffed with a parent.
    pub commits_diffed: usize,
    /// The whole history came from the `line_history` table.
    pub history_cached: bool,
}

/// Result of [`line_history`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LineHistory {
    pub start: ObjectId,
    pub path: String,
    /// Requested lines, 1-based, inclusive.
    pub lines: (u32, u32),
    /// Commits that changed the lines, oldest first (author time, then
    /// commit time, then id).
    pub events: Vec<LineEvent>,
    /// Renames the history went through, oldest first.
    pub moves: Vec<FileMove>,
    pub warnings: Vec<String>,
    pub stats: WalkStats,
}

impl LineHistory {
    /// Ids of the commits of the history.
    pub fn commits(&self) -> Vec<ObjectId> {
        self.events.iter().map(|e| e.info.id).collect()
    }
}

/// A commit as stored in the `line_history` table.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct StoredCommit {
    pub id: String,
    pub parents: Vec<String>,
    pub author: String,
    pub author_time: i64,
    pub author_offset: i32,
    pub committer_time: i64,
}

impl From<&CommitInfo> for StoredCommit {
    fn from(i: &CommitInfo) -> Self {
        Self {
            id: i.id.to_string(),
            parents: i.parents.iter().map(ObjectId::to_string).collect(),
            author: i.author.clone(),
            author_time: i.author_time,
            author_offset: i.author_offset,
            committer_time: i.committer_time,
        }
    }
}

impl StoredCommit {
    fn info(&self) -> Result<CommitInfo, GitError> {
        Ok(CommitInfo {
            id: parse_id(&self.id)?,
            parents: self
                .parents
                .iter()
                .map(|p| parse_id(p))
                .collect::<Result<_, _>>()?,
            author: self.author.clone(),
            author_time: self.author_time,
            author_offset: self.author_offset,
            committer_time: self.committer_time,
        })
    }
}

/// An event as stored in the `line_history` table.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct StoredEvent {
    pub commit: StoredCommit,
    pub path: String,
    pub change: TextChange,
    pub head_lines: Vec<u32>,
}

/// A rename as stored in the `line_history` table.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct StoredMove {
    pub commit: StoredCommit,
    pub from: String,
    pub to: String,
}

/// The result of one history request, cached in the table `line_history`
/// («Всё считается по запросу, результат кешируется»).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct StoredHistory {
    pub events: Vec<StoredEvent>,
    pub moves: Vec<StoredMove>,
    /// Warnings about the history itself (not about the cache or `git`).
    pub warnings: Vec<String>,
}

impl StoredHistory {
    fn of(h: &LineHistory) -> Self {
        Self {
            events: h
                .events
                .iter()
                .map(|e| StoredEvent {
                    commit: (&e.info).into(),
                    path: e.path.clone(),
                    change: e.change,
                    head_lines: e.head_lines.clone(),
                })
                .collect(),
            moves: h
                .moves
                .iter()
                .map(|m| StoredMove {
                    commit: (&m.info).into(),
                    from: m.from.clone(),
                    to: m.to.clone(),
                })
                .collect(),
            warnings: h
                .warnings
                .iter()
                .filter(|w| !is_transient(w))
                .cloned()
                .collect(),
        }
    }

    fn history(
        &self,
        start: ObjectId,
        path: &str,
        lines: (u32, u32),
    ) -> Result<LineHistory, GitError> {
        Ok(LineHistory {
            start,
            path: path.to_string(),
            lines,
            events: self
                .events
                .iter()
                .map(|e| {
                    Ok(LineEvent {
                        info: e.commit.info()?,
                        path: e.path.clone(),
                        change: e.change,
                        head_lines: e.head_lines.clone(),
                    })
                })
                .collect::<Result<_, GitError>>()?,
            moves: self
                .moves
                .iter()
                .map(|m| {
                    Ok(FileMove {
                        info: m.commit.info()?,
                        from: m.from.clone(),
                        to: m.to.clone(),
                    })
                })
                .collect::<Result<_, GitError>>()?,
            warnings: self.warnings.clone(),
            stats: WalkStats {
                history_cached: true,
                ..WalkStats::default()
            },
        })
    }
}

/// Warnings about this run (the cache, `git`), not about the history.
fn is_transient(warning: &str) -> bool {
    warning.starts_with("cache_unavailable") || warning.starts_with("git_log_failed")
}

/// Name of the line diff in the key of the `line_history` table; `None`
/// for an external diff, whose results are not cached.
pub fn line_diff_name(diff: LineDiff) -> Option<&'static str> {
    match diff {
        LineDiff::Histogram => Some("histogram"),
        LineDiff::Myers => Some("myers"),
        LineDiff::External(_) => None,
    }
}

/// Lines to follow along one path from one commit.
struct Task {
    path: String,
    /// The commit whose version of the file holds the lines.
    commit: ObjectId,
    tracked: Tracked,
}

struct Walk<'a> {
    repo: &'a Repo,
    cache: Option<&'a Cache>,
    opts: WalkOptions,
    events: BTreeMap<ObjectId, LineEvent>,
    moves: BTreeMap<(ObjectId, String), FileMove>,
    infos: HashMap<ObjectId, CommitInfo>,
    warnings: Vec<String>,
    stats: WalkStats,
}

/// Graph of one path with ids parsed, plus whether it gained rename answers.
struct LoadedGraph {
    graph: FileGraph,
    index: HashMap<ObjectId, usize>,
    nodes: HashMap<ObjectId, Vec<Edge>>,
    top: Option<ObjectId>,
    dirty: bool,
}

#[derive(Debug, Clone)]
enum Edge {
    Same {
        parent: ObjectId,
        next: Option<ObjectId>,
    },
    Absent {
        parent: ObjectId,
        rename: Option<Option<String>>,
    },
}

fn parse_id(hex: &str) -> Result<ObjectId, GitError> {
    ObjectId::from_hex(hex.as_bytes()).map_err(|e| internal(format!("cached id {hex:?}: {e}")))
}

impl LoadedGraph {
    fn new(graph: FileGraph) -> Result<Self, GitError> {
        let mut index = HashMap::new();
        for (i, c) in graph.commits.iter().enumerate() {
            index.entry(parse_id(c)?).or_insert(i);
        }
        let mut nodes = HashMap::new();
        for (c, node) in &graph.nodes {
            let edges = node
                .parents
                .iter()
                .map(|e| {
                    Ok(match e {
                        ParentEdge::Same { parent, next } => Edge::Same {
                            parent: parse_id(parent)?,
                            next: next.as_deref().map(parse_id).transpose()?,
                        },
                        ParentEdge::Absent { parent, rename } => Edge::Absent {
                            parent: parse_id(parent)?,
                            rename: rename.clone(),
                        },
                    })
                })
                .collect::<Result<Vec<_>, GitError>>()?;
            nodes.insert(parse_id(c)?, edges);
        }
        let top = graph.top.as_deref().map(parse_id).transpose()?;
        Ok(Self {
            graph,
            index,
            nodes,
            top,
            dirty: false,
        })
    }

    /// Records the answer of a rename lookup in the serialisable graph.
    fn set_rename(&mut self, commit: ObjectId, edge: usize, rename: Option<String>) {
        if let Some(Edge::Absent { rename: r, .. }) =
            self.nodes.get_mut(&commit).and_then(|e| e.get_mut(edge))
        {
            *r = Some(rename.clone());
        }
        if let Some(ParentEdge::Absent { rename: r, .. }) = self
            .graph
            .nodes
            .get_mut(&commit.to_string())
            .and_then(|n| n.parents.get_mut(edge))
        {
            *r = Some(rename);
        }
        self.dirty = true;
    }
}

/// Where the lines of one parent go.
enum Target {
    /// The next commit of the graph, if any.
    Next(Option<ObjectId>),
    /// The parent, under another path.
    Renamed { parent: ObjectId, from: String },
}

impl Target {
    /// `None` when there is nowhere to go or nothing to carry.
    fn out(self, tracked: Tracked) -> Option<Out> {
        if tracked.is_empty() {
            return None;
        }
        match self {
            Target::Next(next) => next.map(|n| Out::Next(n, tracked)),
            Target::Renamed { parent, from } => Some(Out::Renamed {
                parent,
                from,
                tracked,
            }),
        }
    }
}

/// Where the lines go after one commit.
enum Out {
    /// Same path, to the next commit of the graph.
    Next(ObjectId, Tracked),
    /// Another path (a rename) from the parent.
    Renamed {
        parent: ObjectId,
        from: String,
        tracked: Tracked,
    },
}

impl<'a> Walk<'a> {
    fn info(&mut self, id: ObjectId) -> Result<CommitInfo, GitError> {
        if let Some(info) = self.infos.get(&id) {
            return Ok(info.clone());
        }
        let info = self.repo.commit_info(id)?;
        self.infos.insert(id, info.clone());
        Ok(info)
    }

    fn graph(&mut self, start: ObjectId, path: &str) -> Result<LoadedGraph, GitError> {
        let key = start.to_string();
        if let Some(cache) = self.cache {
            match cache.get_file_graph(&key, path) {
                Ok(Some(graph)) => {
                    self.stats.graphs_cached += 1;
                    return LoadedGraph::new(graph);
                }
                Ok(None) => {}
                Err(e) => self.warnings.push(format!("cache_unavailable: {e}")),
            }
        }
        let graph = build_graph(
            self.repo,
            start,
            path,
            self.opts.fastpath,
            &mut self.warnings,
        )?;
        self.stats.graphs_built += 1;
        let mut loaded = LoadedGraph::new(graph)?;
        loaded.dirty = true;
        Ok(loaded)
    }

    fn save(&mut self, graph: &LoadedGraph) {
        if !graph.dirty {
            return;
        }
        if let Some(cache) = self.cache
            && let Err(e) = cache.put_file_graph(&graph.graph)
        {
            self.warnings.push(format!("cache_unavailable: {e}"));
        }
    }

    fn file(&self, commit: ObjectId, path: &str) -> Result<Vec<u8>, GitError> {
        match self.repo.file_entry(commit, path)? {
            Some(entry) => self.repo.blob(entry.oid),
            None => Err(internal(format!("no file {path} in {commit}"))),
        }
    }

    fn report(
        &mut self,
        commit: ObjectId,
        path: &str,
        sides: &[&diff::Mapped],
    ) -> Result<(), GitError> {
        let mut head_lines: Vec<u32> = sides.iter().flat_map(|m| m.origin()).collect();
        head_lines.sort_unstable();
        head_lines.dedup();
        let introduced = sides.iter().flat_map(|m| &m.touched).all(|t| t.insertion);
        let change = if introduced {
            TextChange::Introduced
        } else {
            TextChange::Changed
        };
        let info = self.info(commit)?;
        match self.events.get_mut(&commit) {
            // The same commit reached again along another path or with lines
            // that arrived late: merge.
            Some(event) => {
                event.head_lines.extend(head_lines);
                event.head_lines.sort_unstable();
                event.head_lines.dedup();
                if change == TextChange::Changed {
                    event.change = TextChange::Changed;
                }
            }
            None => {
                self.events.insert(
                    commit,
                    LineEvent {
                        info,
                        path: path.to_string(),
                        change,
                        head_lines,
                    },
                );
            }
        }
        Ok(())
    }

    /// Diffs the file of `commit` with its parents and maps `tracked`.
    fn process(
        &mut self,
        graph: &mut LoadedGraph,
        commit: ObjectId,
        path: &str,
        tracked: &Tracked,
    ) -> Result<Vec<Out>, GitError> {
        let edges = graph.nodes.get(&commit).cloned().unwrap_or_default();
        let new = self.file(commit, path)?;
        self.stats.commits_diffed += 1;
        if edges.is_empty() {
            // A root commit: everything was added here.
            let mapped = tracked.map(&diff::hunks(b"", &new, self.opts.diff));
            if !mapped.touched.is_empty() {
                self.report(commit, path, &[&mapped])?;
            }
            return Ok(Vec::new());
        }
        let merge = edges.len() > 1;
        let mut sides: Vec<(diff::Mapped, Target)> = Vec::new();
        for (i, edge) in edges.iter().enumerate() {
            let (old, target) = match edge {
                Edge::Same { parent, next } => {
                    if next.is_none() {
                        self.warnings.push(format!(
                            "history_incomplete: no commit below {parent} changed {path}"
                        ));
                    }
                    (self.file(*parent, path)?, Target::Next(*next))
                }
                Edge::Absent { parent, rename } => {
                    let rename = match rename {
                        Some(known) => known.clone(),
                        None => {
                            self.stats.renames_looked_up += 1;
                            let found = find_rename(self.repo, commit, *parent, path)?;
                            graph.set_rename(commit, i, found.clone());
                            found
                        }
                    };
                    match rename {
                        Some(from) => (
                            self.file(*parent, &from)?,
                            Target::Renamed {
                                parent: *parent,
                                from,
                            },
                        ),
                        // The file was added here: nothing to follow.
                        None => (Vec::new(), Target::Next(None)),
                    }
                }
            };
            let mapped = tracked.map(&diff::hunks(&old, &new, self.opts.diff));
            if merge && mapped.touched.is_empty() {
                // This parent takes all the blame: follow only it.
                return Ok(target.out(mapped.parent).into_iter().collect());
            }
            sides.push((mapped, target));
        }
        let touched: Vec<&diff::Mapped> = sides
            .iter()
            .map(|(m, _)| m)
            .filter(|m| !m.touched.is_empty())
            .collect();
        if !touched.is_empty() {
            self.report(commit, path, &touched)?;
        }
        Ok(sides
            .into_iter()
            .filter_map(|(mapped, target)| target.out(mapped.parent))
            .collect())
    }

    /// Follows one task through its file graph, in topological order.
    /// Returns the tasks for renamed paths.
    fn run(&mut self, task: Task) -> Result<Vec<Task>, GitError> {
        let mut graph = self.graph(task.commit, &task.path)?;
        let Some(top) = graph.top else {
            self.save(&graph);
            return Ok(Vec::new());
        };
        // In-degrees over the part of the graph reachable from the top.
        let mut indegree: HashMap<ObjectId, usize> = HashMap::new();
        let mut seen = HashSet::from([top]);
        let mut stack = vec![top];
        while let Some(c) = stack.pop() {
            for edge in graph.nodes.get(&c).map(Vec::as_slice).unwrap_or_default() {
                if let Edge::Same { next: Some(n), .. } = edge {
                    *indegree.entry(*n).or_default() += 1;
                    if seen.insert(*n) {
                        stack.push(*n);
                    }
                }
            }
        }
        let index = graph.index.clone();
        let order = |c: &ObjectId| index.get(c).copied().unwrap_or(usize::MAX);
        let mut ready = BinaryHeap::from([Reverse((order(&top), top))]);
        let mut pending: HashMap<ObjectId, Tracked> = HashMap::from([(top, task.tracked)]);
        let mut renamed: Vec<Task> = Vec::new();
        while let Some(Reverse((_, commit))) = ready.pop() {
            if let Some(tracked) = pending.remove(&commit)
                && !tracked.is_empty()
            {
                // A revision that cannot be read stops this branch of the
                // history; the request goes on (docs/TZ.md, «Постоянные
                // правила»).
                let outs = match self.process(&mut graph, commit, &task.path, &tracked) {
                    Ok(outs) => outs,
                    Err(e) => {
                        self.warnings
                            .push(format!("revision_unreadable: {commit}: {e}"));
                        Vec::new()
                    }
                };
                for out in outs {
                    match out {
                        Out::Next(next, t) => {
                            let slot = pending.entry(next).or_default();
                            *slot = slot.union(&t);
                        }
                        Out::Renamed {
                            parent,
                            from,
                            tracked,
                        } => {
                            let info = self.info(commit)?;
                            self.moves
                                .entry((commit, from.clone()))
                                .or_insert_with(|| FileMove {
                                    info,
                                    from: from.clone(),
                                    to: task.path.clone(),
                                });
                            renamed.push(Task {
                                path: from,
                                commit: parent,
                                tracked,
                            });
                        }
                    }
                }
            }
            for edge in graph.nodes.get(&commit).cloned().unwrap_or_default() {
                if let Edge::Same { next: Some(n), .. } = edge
                    && let Some(d) = indegree.get_mut(&n)
                {
                    *d -= 1;
                    if *d == 0 {
                        ready.push(Reverse((order(&n), n)));
                    }
                }
            }
        }
        if !pending.is_empty() {
            self.warnings.push(format!(
                "history_incomplete: lines left unvisited in {}",
                task.path
            ));
        }
        self.save(&graph);
        Ok(renamed)
    }
}

/// History of lines `first..=last` (1-based) of `path` at commit `start`:
/// the commits that changed them, with the requested lines each one touched.
/// The file must exist at `start` and have at least `last` lines.
pub fn line_history(
    repo: &Repo,
    cache: Option<&Cache>,
    start: ObjectId,
    path: &str,
    first: u32,
    last: u32,
    opts: WalkOptions,
) -> Result<LineHistory, GitError> {
    let mut cache_warnings = Vec::new();
    let variant = line_diff_name(opts.diff);
    if let (Some(cache), Some(variant)) = (cache, variant) {
        match cache.get_line_history(&start.to_string(), path, first, last, variant) {
            Ok(Some(stored)) => return stored.history(start, path, (first, last)),
            Ok(None) => {}
            Err(e) => cache_warnings.push(format!("cache_unavailable: {e}")),
        }
    }
    let mut walk = Walk {
        repo,
        cache,
        opts,
        events: BTreeMap::new(),
        moves: BTreeMap::new(),
        infos: HashMap::new(),
        warnings: Vec::new(),
        stats: WalkStats::default(),
    };
    let mut queue: VecDeque<Task> = VecDeque::from([Task {
        path: path.to_string(),
        commit: start,
        tracked: Tracked::start(first, last),
    }]);
    while let Some(task) = queue.pop_front() {
        // Lines that reach the same path at the same commit from several
        // places are followed together.
        let mut task = task;
        let mut rest = VecDeque::new();
        for other in queue.drain(..) {
            if other.path == task.path && other.commit == task.commit {
                task.tracked = task.tracked.union(&other.tracked);
            } else {
                rest.push_back(other);
            }
        }
        queue = rest;
        queue.extend(walk.run(task)?);
    }
    let order = |i: &CommitInfo| (i.author_time, i.committer_time, i.id);
    let mut events: Vec<LineEvent> = walk.events.into_values().collect();
    events.sort_by_key(|e| order(&e.info));
    let mut moves: Vec<FileMove> = walk.moves.into_values().collect();
    moves.sort_by(|a, b| {
        order(&a.info)
            .cmp(&order(&b.info))
            .then(a.from.cmp(&b.from))
    });
    let mut warnings = walk.warnings;
    warnings.extend(cache_warnings);
    warnings.sort();
    warnings.dedup();
    let history = LineHistory {
        start,
        path: path.to_string(),
        lines: (first, last),
        events,
        moves,
        warnings,
        stats: walk.stats,
    };
    if let (Some(cache), Some(variant)) = (cache, variant) {
        let stored = StoredHistory::of(&history);
        if let Err(e) =
            cache.put_line_history(&start.to_string(), path, first, last, variant, &stored)
        {
            let mut history = history;
            history.warnings.push(format!("cache_unavailable: {e}"));
            history.warnings.sort();
            return Ok(history);
        }
    }
    Ok(history)
}
