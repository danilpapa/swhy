//! E3 acceptance criteria of docs/TZ.md:
//!
//! - «На 100 случайных диапазонах из Signal-iOS на SHA из `eval/repos.toml`
//!   … множество коммитов v0 совпадает с `git log -L <a>,<b>:<file>`
//!   (расхождения разобраны в `docs/decisions.md`)»;
//! - «На Signal-iOS на SHA из `eval/repos.toml` …: первый запрос ≤ 10 с,
//!   повторный ≤ 200 мс».
//!
//! Ranges are drawn with a fixed seed: a line uniformly among all lines of
//! the Swift and Objective-C files of the pinned commit, then a length from 1
//! to [`MAX_RANGE_LINES`], cut at the end of the file. For every range:
//!
//! 1. `swhy cache clear`, then the first query through the `swhy` binary
//!    (wall-clock time of the process), then the same query again (repeated);
//! 2. the commits of v0 with full ids through the library
//!    (`swhy_core::query::run_history`, the function behind the binary);
//! 3. `git log -L <a>,<b>:<file> <sha> --format=%H --no-patch`;
//! 4. for a range where the sets differ, v0 again with two other line
//!    diffs: imara-diff's Myers, and git's own xdiff — the hunks of
//!    `git diff --no-index -U0 --no-indent-heuristic --diff-algorithm=myers`,
//!    the same diff (Myers, no indent heuristic, no context) that
//!    `git log -L` computes. When v0 on git's hunks gives git's commits, the
//!    difference comes from the line diff alone; then the first commit of
//!    git's history where the two diffs carry git's lines differently is
//!    recorded with both sets of hunks ([`Divergence`]).
//!
//! The clone is only read, except for the cache file of `swhy` in
//! `.git/swhy/`, which is cleared at the end.

use std::{
    collections::BTreeSet,
    path::{Path, PathBuf},
    process::{Command, Output},
    sync::atomic::{AtomicUsize, Ordering},
    time::Instant,
};

use serde::Serialize;
use swhy_core::{
    git::{
        diff::{Hunk, LineDiff},
        walk::WalkOptions,
    },
    query::{CacheLocation, Request, run_history},
};

use crate::{
    gitx::{Git, GitError},
    measure::MeasuredRepo,
    parsing::{TimeStats, time_stats},
    rng::SplitMix64,
};

/// Seed of the range sample.
pub const E3_SEED: u64 = 20_261_129;
/// Number of ranges (docs/TZ.md, E3: «100 случайных диапазонах»).
pub const RANGES: usize = 100;
/// Longest range drawn.
pub const MAX_RANGE_LINES: u32 = 40;
/// docs/TZ.md, E3: «первый запрос ≤ 10 с».
pub const MAX_FIRST_MS: f64 = 10_000.0;
/// docs/TZ.md, E3: «повторный ≤ 200 мс».
pub const MAX_REPEATED_MS: f64 = 200.0;
/// Files the ranges are drawn from: the languages of swhy.
pub const EXTENSIONS: [&str; 4] = ["swift", "m", "h", "mm"];

/// A range of lines of one file, 1-based, inclusive.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct SampledRange {
    pub id: usize,
    pub path: String,
    pub start: u32,
    pub end: u32,
}

fn is_source(path: &str) -> bool {
    path.rsplit_once('.')
        .is_some_and(|(_, ext)| EXTENSIONS.contains(&ext))
}

/// Draws `n` ranges from the Swift and Objective-C files of `sha`.
pub fn sample_ranges(
    git: &Git,
    sha: &str,
    n: usize,
    max_len: u32,
    seed: u64,
) -> Result<Vec<SampledRange>, GitError> {
    let mut paths: Vec<String> = git
        .text(&["ls-tree", "-r", "--name-only", "-z", sha])?
        .split('\0')
        .filter(|p| is_source(p))
        .map(str::to_string)
        .collect();
    paths.sort();
    let specs: Vec<String> = paths.iter().map(|p| format!("{sha}:{p}")).collect();
    let counts: Vec<u64> = git
        .blobs(&specs)
        .iter()
        .map(|b| {
            b.as_deref()
                .map_or(0, |d| u64::from(swhy_core::git::diff::line_count(d)))
        })
        .collect();
    let total: u64 = counts.iter().sum();
    let mut rng = SplitMix64::new(seed);
    let mut out = Vec::with_capacity(n);
    for id in 0..n {
        let mut line = rng.below(total);
        let mut file = 0;
        while line >= counts[file] {
            line -= counts[file];
            file += 1;
        }
        let lines = u32::try_from(counts[file]).unwrap_or(u32::MAX);
        let start = u32::try_from(line).unwrap_or(u32::MAX) + 1;
        let len = u32::try_from(rng.below(u64::from(max_len))).unwrap_or(0) + 1;
        out.push(SampledRange {
            id,
            path: paths[file].clone(),
            start,
            end: (start + len - 1).min(lines),
        });
    }
    Ok(out)
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct E3Params {
    pub repo: MeasuredRepo,
    pub seed: u64,
    pub ranges: usize,
    pub max_range_lines: u32,
    pub extensions: Vec<String>,
    pub git_version: String,
    pub machine: String,
    /// The binary whose queries are timed, relative to the workspace.
    pub swhy_binary: String,
    pub swiftsyntax_helper: Option<String>,
    pub baseline: String,
    pub max_first_ms: f64,
    pub max_repeated_ms: f64,
    pub timing: String,
}

/// One range: the two commit sets and the times.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct RangeResult {
    pub id: usize,
    pub path: String,
    pub start: u32,
    pub end: u32,
    /// Commits of `git log -L`, sorted.
    pub git: Vec<String>,
    /// Commits of v0, sorted.
    pub v0: Vec<String>,
    pub matches: bool,
    /// In `git` only.
    pub missing: Vec<String>,
    /// In `v0` only.
    pub extra: Vec<String>,
    /// For a range that does not match: whether v0 with imara-diff's Myers
    /// gives the commits of git.
    pub myers_matches: Option<bool>,
    /// For a range that does not match: whether v0 on git's own xdiff hunks
    /// gives the commits of git.
    pub xdiff_matches: Option<bool>,
    /// For a range that does not match: where the two diffs part.
    pub divergence: Option<Divergence>,
    pub first_ms: f64,
    pub repeated_ms: f64,
    pub git_ms: f64,
    /// The first and the repeated answer are the same bytes.
    pub answers_identical: bool,
    /// The binary's answer lists the commits of the library run.
    pub binary_agrees: bool,
    pub warnings: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct E3Criteria {
    /// Every range has the commit set of `git log -L`.
    pub all_ranges_match: bool,
    /// Slowest first query ≤ 10 s.
    pub first_query_ok: bool,
    /// Slowest repeated query ≤ 200 ms.
    pub repeated_query_ok: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct E3Metrics {
    pub ranges: usize,
    pub matching_ranges: usize,
    pub matching_share: f64,
    /// Ids of the ranges whose sets differ.
    pub mismatched_ranges: Vec<usize>,
    /// Of those, ranges where v0 with imara-diff's Myers matches git.
    pub mismatches_explained_by_myers: Vec<usize>,
    /// Of those, ranges where v0 on git's own xdiff hunks matches git.
    pub mismatches_explained_by_xdiff: Vec<usize>,
    pub git_commits: usize,
    pub v0_commits: usize,
    pub common_commits: usize,
    pub first_query: TimeStats,
    pub repeated_query: TimeStats,
    pub git_log_l: TimeStats,
    /// Every first answer equals its repeated answer byte for byte.
    pub answers_identical: bool,
    pub binary_agrees: bool,
    pub criteria: E3Criteria,
    pub results: Vec<RangeResult>,
}

fn ms(start: Instant) -> f64 {
    (start.elapsed().as_secs_f64() * 1_000_000.0).round() / 1000.0
}

fn swhy(binary: &Path, clone: &Path, helper: Option<&Path>, args: &[&str]) -> Output {
    let mut command = Command::new(binary);
    command.args(args).current_dir(clone);
    match helper {
        Some(h) => command.env("SWHY_SWIFTSYNTAX", h),
        None => command.env_remove("SWHY_SWIFTSYNTAX"),
    };
    command.output().expect("run swhy")
}

/// `git log -L <a>,<b>:<path> <sha>`, without the machine's configuration.
fn git_log_l(clone: &Path, sha: &str, r: &SampledRange) -> Result<Vec<String>, String> {
    let out = Command::new("git")
        .current_dir(clone)
        .env("GIT_CONFIG_GLOBAL", "/dev/null")
        .env("GIT_CONFIG_SYSTEM", "/dev/null")
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .env("GIT_OPTIONAL_LOCKS", "0")
        .env("LC_ALL", "C")
        .args(["--no-pager", "log", "-L"])
        .arg(format!("{},{}:{}", r.start, r.end, r.path))
        .args([sha, "--format=%H", "--no-patch"])
        .output()
        .map_err(|e| e.to_string())?;
    if !out.status.success() {
        return Err(String::from_utf8_lossy(&out.stderr).into_owned());
    }
    let mut commits: Vec<String> = String::from_utf8_lossy(&out.stdout)
        .lines()
        .filter(|l| !l.is_empty())
        .map(str::to_string)
        .collect();
    commits.sort();
    Ok(commits)
}

fn v0_commits(
    clone: &Path,
    sha: &str,
    r: &SampledRange,
    diff: LineDiff,
) -> Result<(Vec<String>, Vec<String>), String> {
    let mut request = Request::new(clone, r.path.clone(), (r.start, r.end));
    request.rev = sha.to_string();
    request.cache = CacheLocation::Repository;
    let opts = WalkOptions {
        diff,
        ..WalkOptions::default()
    };
    let out = run_history(&request, opts).map_err(|e| format!("{:?}: {}", e.code, e.message))?;
    let mut commits: Vec<String> = out
        .history
        .commits()
        .iter()
        .map(ToString::to_string)
        .collect();
    commits.sort();
    Ok((commits, out.warnings))
}

/// The first commit of git's history (newest first, merges skipped) where
/// Histogram and git's xdiff carry the lines git tracks there differently.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Divergence {
    pub commit: String,
    pub date: String,
    pub path: String,
    /// Lines git tracks in that commit, `a-b`, 1-based.
    pub tracked: Vec<String>,
    /// Touched hunks, `-<old start>,<count> +<new start>,<count>`.
    pub histogram_touched: Vec<String>,
    /// The lines in the parent.
    pub histogram_parent: Vec<String>,
    pub xdiff_touched: Vec<String>,
    pub xdiff_parent: Vec<String>,
}

/// A commit of `git log -L` with the lines it tracks.
struct GitStep {
    commit: String,
    parents: Vec<String>,
    old_path: Option<String>,
    new_path: Option<String>,
    /// 0-based, half-open.
    tracked: Vec<std::ops::Range<u32>>,
}

/// Commits of `git log -L` with paths and tracked lines, from its patch
/// output (`--- a/…`, `+++ b/…`, `@@ -p,n +t,m @@` per tracked range).
fn git_steps(clone: &Path, sha: &str, r: &SampledRange) -> Result<Vec<GitStep>, String> {
    let out = Command::new("git")
        .current_dir(clone)
        .env("GIT_CONFIG_GLOBAL", "/dev/null")
        .env("GIT_CONFIG_SYSTEM", "/dev/null")
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .env("LC_ALL", "C")
        .args([
            "--no-pager",
            "-c",
            "core.quotePath=false",
            "log",
            "--no-color",
            "-L",
        ])
        .arg(format!("{},{}:{}", r.start, r.end, r.path))
        .args([sha, "--format=COMMIT %H %P"])
        .output()
        .map_err(|e| e.to_string())?;
    let mut steps: Vec<GitStep> = Vec::new();
    for line in String::from_utf8_lossy(&out.stdout).lines() {
        if let Some(rest) = line.strip_prefix("COMMIT ") {
            let mut ids = rest.split_whitespace().map(str::to_string);
            steps.push(GitStep {
                commit: ids.next().unwrap_or_default(),
                parents: ids.collect(),
                old_path: None,
                new_path: None,
                tracked: Vec::new(),
            });
        } else if let Some(step) = steps.last_mut() {
            if let Some(p) = line.strip_prefix("--- a/") {
                step.old_path = Some(p.to_string());
            } else if let Some(p) = line.strip_prefix("+++ b/") {
                step.new_path = Some(p.to_string());
            } else if line.starts_with("@@ ")
                && let Some(h) = parse_hunk_header(line)
            {
                step.tracked.push(h.after);
            }
        }
    }
    Ok(steps)
}

fn hunk_text(h: &Hunk) -> String {
    format!(
        "-{},{} +{},{}",
        h.before.start + 1,
        h.before.end - h.before.start,
        h.after.start + 1,
        h.after.end - h.after.start
    )
}

fn ranges_text(rs: &swhy_core::git::diff::RangeSet) -> Vec<String> {
    rs.ranges()
        .iter()
        .map(|r| format!("{}-{}", r.start + 1, r.end))
        .collect()
}

/// Finds the [`Divergence`] of a range.
fn divergence(clone: &Path, sha: &str, r: &SampledRange) -> Result<Option<Divergence>, String> {
    use swhy_core::git::{
        diff::{RangeSet, hunks, map_across},
        repo::Repo,
    };
    let repo = Repo::discover(clone).map_err(|e| e.to_string())?;
    let oid = |hex: &str| repo.resolve(hex).map_err(|e| e.to_string());
    for step in git_steps(clone, sha, r)? {
        let (Some(new_path), [parent]) = (&step.new_path, step.parents.as_slice()) else {
            continue;
        };
        if step.tracked.is_empty() {
            continue;
        }
        let commit = oid(&step.commit)?;
        let parent = oid(parent)?;
        let read = |id, path: &str| -> Result<Vec<u8>, String> {
            match repo.file_entry(id, path).map_err(|e| e.to_string())? {
                Some(e) => repo.blob(e.oid).map_err(|e| e.to_string()),
                None => Ok(Vec::new()),
            }
        };
        let new = read(commit, new_path)?;
        let old = match &step.old_path {
            Some(p) => read(parent, p)?,
            None => Vec::new(),
        };
        let rs = RangeSet::new(step.tracked.iter().cloned());
        let mapped = |how| {
            let h = hunks(&old, &new, how);
            let (parent, touched) = map_across(&rs, &h);
            (
                touched
                    .iter()
                    .map(|&i| hunk_text(&h[i]))
                    .collect::<Vec<_>>(),
                ranges_text(&parent),
            )
        };
        let (ht, hp) = mapped(LineDiff::Histogram);
        let (xt, xp) = mapped(LineDiff::External(git_xdiff_hunks));
        if (&ht, &hp) != (&xt, &xp) {
            let info = repo.commit_info(commit).map_err(|e| e.to_string())?;
            return Ok(Some(Divergence {
                commit: step.commit.clone(),
                date: info.date(),
                path: new_path.clone(),
                tracked: ranges_text(&rs),
                histogram_touched: ht,
                histogram_parent: hp,
                xdiff_touched: xt,
                xdiff_parent: xp,
            }));
        }
    }
    Ok(None)
}

/// Hunks of git's own diff between two texts: `git diff --no-index -U0
/// --no-indent-heuristic --diff-algorithm=myers`, which runs xdiff with the
/// options of `git log -L` (Myers, no indent heuristic, no context, common
/// tail trimmed).
pub fn git_xdiff_hunks(before: &[u8], after: &[u8]) -> Vec<Hunk> {
    static COUNTER: AtomicUsize = AtomicUsize::new(0);
    let dir = std::env::temp_dir().join(format!("swhy-eval-xdiff-{}", std::process::id()));
    std::fs::create_dir_all(&dir).expect("create the xdiff scratch directory");
    let n = COUNTER.fetch_add(1, Ordering::Relaxed);
    let (a, b) = (dir.join(format!("{n}.a")), dir.join(format!("{n}.b")));
    std::fs::write(&a, before).expect("write the old text");
    std::fs::write(&b, after).expect("write the new text");
    let out = Command::new("git")
        .env("GIT_CONFIG_GLOBAL", "/dev/null")
        .env("GIT_CONFIG_SYSTEM", "/dev/null")
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .env("LC_ALL", "C")
        .args([
            "diff",
            "--no-index",
            "--no-ext-diff",
            "--no-textconv",
            "--no-color",
            "--no-indent-heuristic",
            "--diff-algorithm=myers",
            "-U0",
        ])
        .arg(&a)
        .arg(&b)
        .output()
        .expect("run git diff --no-index");
    let _ = std::fs::remove_file(&a);
    let _ = std::fs::remove_file(&b);
    // Exit code 1 means "the files differ".
    assert!(
        matches!(out.status.code(), Some(0 | 1)),
        "git diff --no-index: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    String::from_utf8_lossy(&out.stdout)
        .lines()
        .filter_map(parse_hunk_header)
        .collect()
}

/// `@@ -a,b +c,d @@` → 0-based half-open ranges. A count is 1 when
/// omitted; with a count of 0 the number is the line *before* the change.
fn parse_hunk_header(line: &str) -> Option<Hunk> {
    let rest = line.strip_prefix("@@ -")?;
    let (old, rest) = rest.split_once(" +")?;
    let (new, _) = rest.split_once(" @@")?;
    let side = |text: &str| -> Option<std::ops::Range<u32>> {
        let (start, count) = match text.split_once(',') {
            Some((s, c)) => (s.parse::<u32>().ok()?, c.parse::<u32>().ok()?),
            None => (text.parse::<u32>().ok()?, 1),
        };
        let first = if count == 0 { start } else { start - 1 };
        Some(first..first + count)
    };
    Some(Hunk {
        before: side(old)?,
        after: side(new)?,
    })
}

/// Short ids of the events of a `swhy` answer.
fn answer_commits(out: &Output) -> Option<Vec<String>> {
    let body: serde_json::Value = serde_json::from_slice(&out.stdout).ok()?;
    body["events"]
        .as_array()?
        .iter()
        .map(|e| e["commit"].as_str().map(str::to_string))
        .collect()
}

pub fn measure(
    git: &Git,
    repo: MeasuredRepo,
    binary: &Path,
    binary_display: String,
    helper: Option<&Path>,
    helper_display: Option<String>,
) -> Result<(E3Params, E3Metrics), String> {
    let clone: PathBuf = git.repo().to_path_buf();
    let ranges = sample_ranges(git, &repo.sha, RANGES, MAX_RANGE_LINES, E3_SEED)
        .map_err(|e| e.to_string())?;
    let mut results = Vec::with_capacity(ranges.len());
    for r in &ranges {
        let range = format!("{}-{}", r.start, r.end);
        let args = [r.path.as_str(), range.as_str(), "--rev", repo.sha.as_str()];
        let cleared = swhy(binary, &clone, helper, &["cache", "clear"]);
        if !cleared.status.success() {
            return Err(format!(
                "swhy cache clear: {}",
                String::from_utf8_lossy(&cleared.stdout)
            ));
        }
        let t = Instant::now();
        let first = swhy(binary, &clone, helper, &args);
        let first_ms = ms(t);
        let t = Instant::now();
        let repeated = swhy(binary, &clone, helper, &args);
        let repeated_ms = ms(t);
        if !first.status.success() {
            return Err(format!(
                "range {} {} {range}: {}",
                r.id,
                r.path,
                String::from_utf8_lossy(&first.stdout)
            ));
        }
        let (v0, warnings) = v0_commits(&clone, &repo.sha, r, LineDiff::Histogram)?;
        let t = Instant::now();
        let git_set = git_log_l(&clone, &repo.sha, r)?;
        let git_ms = ms(t);
        let binary_agrees = answer_commits(&first).is_some_and(|short| {
            short.len() == v0.len()
                && short.iter().all(|s| {
                    v0.iter()
                        .filter(|full| full.starts_with(s.as_str()))
                        .count()
                        == 1
                })
        });
        let (g, v): (BTreeSet<&String>, BTreeSet<&String>) =
            (git_set.iter().collect(), v0.iter().collect());
        let missing: Vec<String> = g.difference(&v).map(|s| (*s).clone()).collect();
        let extra: Vec<String> = v.difference(&g).map(|s| (*s).clone()).collect();
        let matches = missing.is_empty() && extra.is_empty();
        let myers_matches = if matches {
            None
        } else {
            Some(v0_commits(&clone, &repo.sha, r, LineDiff::Myers)?.0 == git_set)
        };
        let xdiff_matches = if matches {
            None
        } else {
            Some(
                v0_commits(&clone, &repo.sha, r, LineDiff::External(git_xdiff_hunks))?.0 == git_set,
            )
        };
        let divergence = if matches {
            None
        } else {
            divergence(&clone, &repo.sha, r)?
        };
        eprintln!(
            "swhy-eval: range {:3} {}:{range} git {} v0 {} {} first {:.0} ms repeated {:.0} ms",
            r.id,
            r.path,
            git_set.len(),
            v0.len(),
            if matches { "=" } else { "≠" },
            first_ms,
            repeated_ms
        );
        results.push(RangeResult {
            id: r.id,
            path: r.path.clone(),
            start: r.start,
            end: r.end,
            git: git_set,
            v0,
            matches,
            missing,
            extra,
            myers_matches,
            xdiff_matches,
            divergence,
            first_ms,
            repeated_ms,
            git_ms,
            answers_identical: first.stdout == repeated.stdout,
            binary_agrees,
            warnings,
        });
    }
    let cleared = swhy(binary, &clone, helper, &["cache", "clear"]);
    if !cleared.status.success() {
        return Err("swhy cache clear at the end failed".to_string());
    }

    let times = |f: fn(&RangeResult) -> f64| time_stats(&results.iter().map(f).collect::<Vec<_>>());
    let first_query = times(|r| r.first_ms);
    let repeated_query = times(|r| r.repeated_ms);
    let git_log_l = times(|r| r.git_ms);
    let mismatched_ranges: Vec<usize> = results
        .iter()
        .filter(|r| !r.matches)
        .map(|r| r.id)
        .collect();
    let mismatches_explained_by_myers = results
        .iter()
        .filter(|r| r.myers_matches == Some(true))
        .map(|r| r.id)
        .collect();
    let mismatches_explained_by_xdiff = results
        .iter()
        .filter(|r| r.xdiff_matches == Some(true))
        .map(|r| r.id)
        .collect();
    let matching = results.iter().filter(|r| r.matches).count();
    let metrics = E3Metrics {
        ranges: results.len(),
        matching_ranges: matching,
        matching_share: (matching as f64 / results.len().max(1) as f64 * 10_000.0).round()
            / 10_000.0,
        mismatched_ranges,
        mismatches_explained_by_myers,
        mismatches_explained_by_xdiff,
        git_commits: results.iter().map(|r| r.git.len()).sum(),
        v0_commits: results.iter().map(|r| r.v0.len()).sum(),
        common_commits: results.iter().map(|r| r.git.len() - r.missing.len()).sum(),
        answers_identical: results.iter().all(|r| r.answers_identical),
        binary_agrees: results.iter().all(|r| r.binary_agrees),
        criteria: E3Criteria {
            all_ranges_match: matching == results.len(),
            first_query_ok: first_query.max_ms <= MAX_FIRST_MS,
            repeated_query_ok: repeated_query.max_ms <= MAX_REPEATED_MS,
        },
        first_query,
        repeated_query,
        git_log_l,
        results,
    };
    let machine = Command::new("sysctl")
        .args(["-n", "machdep.cpu.brand_string"])
        .output()
        .ok()
        .filter(|o| o.status.success())
        .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string())
        .unwrap_or_default();
    let params = E3Params {
        repo,
        seed: E3_SEED,
        ranges: RANGES,
        max_range_lines: MAX_RANGE_LINES,
        extensions: EXTENSIONS.iter().map(ToString::to_string).collect(),
        git_version: git.version(),
        machine,
        swhy_binary: binary_display,
        swiftsyntax_helper: helper_display,
        baseline: "git log -L <start>,<end>:<path> <sha> --format=%H --no-patch (GIT_CONFIG_GLOBAL=/dev/null, GIT_CONFIG_SYSTEM=/dev/null)".to_string(),
        max_first_ms: MAX_FIRST_MS,
        max_repeated_ms: MAX_REPEATED_MS,
        timing: "wall-clock time of one `swhy <path> <start>-<end> --rev <sha>` process, release build, run in the clone; first = right after `swhy cache clear`, repeated = the same command once more".to_string(),
    };
    Ok((params, metrics))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hunk_headers() {
        assert_eq!(
            parse_hunk_header("@@ -5,0 +6 @@ import Foundation"),
            Some(Hunk {
                before: 5..5,
                after: 5..6
            })
        );
        assert_eq!(
            parse_hunk_header("@@ -100,5 +122,0 @@"),
            Some(Hunk {
                before: 99..104,
                after: 122..122
            })
        );
        assert_eq!(
            parse_hunk_header("@@ -0,0 +1,3 @@"),
            Some(Hunk {
                before: 0..0,
                after: 0..3
            })
        );
        assert_eq!(parse_hunk_header("+let x = 1"), None);
    }

    #[test]
    fn git_xdiff_hunks_are_the_hunks_of_imara_myers_on_simple_input() {
        let before = b"a\nb\nc\nd\n";
        let after = b"a\nB\nc\nd\ne\n";
        assert_eq!(
            git_xdiff_hunks(before, after),
            swhy_core::git::diff::hunks(before, after, LineDiff::Myers)
        );
        assert_eq!(
            git_xdiff_hunks(b"", b"x\ny\n"),
            vec![Hunk {
                before: 0..0,
                after: 0..2
            }]
        );
        assert_eq!(git_xdiff_hunks(before, before), vec![]);
    }

    #[test]
    fn steps_of_git_log_l_and_no_divergence_on_simple_edits() {
        let repo = fixtures::build("fx-history");
        let sha = fixtures::head_sha(&repo);
        let r = SampledRange {
            id: 0,
            path: "Feature/CardListModel.swift".into(),
            start: 14,
            end: 18,
        };
        let steps = git_steps(&repo, &sha, &r).unwrap();
        let listed: Vec<String> = fixtures::git(
            &repo,
            &[
                "log",
                "-L",
                "14,18:Feature/CardListModel.swift",
                &sha,
                "--format=%H",
                "--no-patch",
            ],
        )
        .lines()
        .map(str::to_string)
        .collect();
        assert_eq!(
            steps.iter().map(|s| s.commit.clone()).collect::<Vec<_>>(),
            listed
        );
        // "Stop fetching in reload": the lines are 14-18 there, as at HEAD.
        assert_eq!(steps[0].tracked, vec![13..18]);
        assert_eq!(
            steps[0].new_path.as_deref(),
            Some("Feature/CardListModel.swift")
        );
        assert_eq!(steps[0].parents.len(), 1);
        // The oldest step is the root commit that adds the file.
        assert_eq!(steps.last().unwrap().old_path, None);
        assert!(steps.last().unwrap().parents.is_empty());
        assert_eq!(divergence(&repo, &sha, &r).unwrap(), None);
    }

    #[test]
    fn source_files_by_extension() {
        assert!(is_source("A/B.swift"));
        assert!(is_source("A/B.m"));
        assert!(is_source("A/B.h"));
        assert!(is_source("A/B.mm"));
        assert!(!is_source("A/B.c"));
        assert!(!is_source("Makefile"));
    }

    #[test]
    fn ranges_lie_inside_their_files_and_repeat_with_the_seed() {
        let repo = fixtures::build("fx-history");
        let git = Git::open(&repo);
        let sha = fixtures::head_sha(&repo);
        let a = sample_ranges(&git, &sha, 50, MAX_RANGE_LINES, 7).unwrap();
        let b = sample_ranges(&git, &sha, 50, MAX_RANGE_LINES, 7).unwrap();
        assert_eq!(a, b);
        assert_eq!(a.len(), 50);
        for r in &a {
            let text = git.blob_text(&sha, &r.path).unwrap();
            let lines = swhy_core::git::diff::line_count(text.as_bytes());
            assert!(r.start >= 1 && r.start <= r.end && r.end <= lines, "{r:?}");
            assert!(r.end - r.start < MAX_RANGE_LINES);
            assert!(is_source(&r.path));
        }
    }
}
