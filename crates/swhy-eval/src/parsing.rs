//! E2, step 7: «Замер на HEAD всех репозиториев E1: доля файлов без `ERROR`,
//! время разбора на файл.» After the narrowing of the E1 dataset this is
//! Signal-iOS at the SHA of `eval/repos.toml`.
//!
//! Acceptance criterion: «Доля Swift-файлов без `ERROR` ≥ 98% (иначе —
//! запасной вариант из «Рисков»); медиана разбора ≤ 20 мс на файл.» The
//! measurement reports tree-sitter alone and tree-sitter with the SwiftSyntax
//! fallback (docs/decisions.md ADR-15), and checks on files that tree-sitter
//! parses without errors that the fallback front-end gives the same symbols.

use std::{path::Path, time::Instant};

use serde::Serialize;
use swhy_core::parse::{self, Frontend, ParsedFile, Parser};

use crate::{
    gitx::{Git, GitError},
    measure::{MeasuredRepo, share, tree_paths},
};

/// Thresholds of the acceptance criterion.
pub const MIN_SHARE_WITHOUT_ERROR: f64 = 0.98;
pub const MAX_MEDIAN_MS: f64 = 20.0;

/// How many differing files the agreement check lists.
const LISTED_DIFFERENCES: usize = 20;

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct ParseParams {
    pub repo: MeasuredRepo,
    pub parser_version: u32,
    pub git_version: String,
    /// The SwiftSyntax helper, relative to the workspace root; `None` —
    /// tree-sitter only.
    pub swiftsyntax_helper: Option<String>,
    pub min_share_without_error: f64,
    pub max_median_ms: f64,
    /// How the time is taken.
    pub timing: String,
}

/// Distribution of per-file parse times in milliseconds.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct TimeStats {
    pub files: usize,
    pub median_ms: f64,
    pub p90_ms: f64,
    pub max_ms: f64,
    pub mean_ms: f64,
}

fn round3(x: f64) -> f64 {
    (x * 1000.0).round() / 1000.0
}

/// Median is the middle element (the mean of the two middle ones for an
/// even count); p90 — the element at `ceil(0.9 n) - 1`.
pub fn time_stats(times: &[f64]) -> TimeStats {
    let mut t = times.to_vec();
    t.sort_by(f64::total_cmp);
    let n = t.len();
    if n == 0 {
        return TimeStats {
            files: 0,
            median_ms: 0.0,
            p90_ms: 0.0,
            max_ms: 0.0,
            mean_ms: 0.0,
        };
    }
    let median = if n % 2 == 1 {
        t[n / 2]
    } else {
        (t[n / 2 - 1] + t[n / 2]) / 2.0
    };
    let p90 = t[((n as f64 * 0.9).ceil() as usize).clamp(1, n) - 1];
    TimeStats {
        files: n,
        median_ms: round3(median),
        p90_ms: round3(p90),
        max_ms: round3(t[n - 1]),
        mean_ms: round3(t.iter().sum::<f64>() / n as f64),
    }
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct TreeSitterSwift {
    /// Files where the root has no `ERROR` and no `MISSING` node
    /// (`root.has_error()` is false). The main number.
    pub without_error: usize,
    pub without_error_share: f64,
    /// Files without an `ERROR` node (`MISSING` nodes allowed).
    pub without_error_node: usize,
    pub without_error_node_share: f64,
    pub symbols: usize,
    pub degraded_symbols: usize,
    pub time: TimeStats,
    /// Files with an error, in path order.
    pub files_with_error: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct FallbackSwift {
    /// Files whose symbols come from a parse without errors: tree-sitter
    /// without errors, or the helper without errors.
    pub without_error: usize,
    pub without_error_share: f64,
    /// Files parsed by the helper (tree-sitter reported an error).
    pub fallback_files: usize,
    /// Of them: the helper failed, tree-sitter symbols were kept.
    pub fallback_failed: usize,
    /// Of them: the helper reported an error too.
    pub fallback_with_error: usize,
    pub symbols: usize,
    pub degraded_symbols: usize,
    /// All files, the time of `Parser::parse` including the helper process.
    pub time: TimeStats,
    /// Only the files that went through the helper.
    pub fallback_time: TimeStats,
}

/// The two front-ends on files tree-sitter parses without errors.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Agreement {
    pub compared_files: usize,
    /// Files whose symbols are equal (keys, kinds, lines, hashes, anchors,
    /// skeletons, marks).
    pub identical_files: usize,
    pub identical_share: f64,
    /// The helper failed on the file.
    pub helper_failed: usize,
    /// First differing files with the first difference.
    pub differences: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct SwiftMetrics {
    pub files: usize,
    pub tree_sitter: TreeSitterSwift,
    pub with_fallback: Option<FallbackSwift>,
    pub agreement: Option<Agreement>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct ObjcMetrics {
    pub files: usize,
    pub without_error: usize,
    pub without_error_share: f64,
    pub symbols: usize,
    pub time: TimeStats,
    pub files_with_error: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Criteria {
    /// tree-sitter alone: share ≥ 0.98.
    pub tree_sitter_share_ok: bool,
    /// With the fallback: share ≥ 0.98.
    pub with_fallback_share_ok: Option<bool>,
    /// tree-sitter alone: median ≤ 20 ms.
    pub tree_sitter_median_ok: bool,
    /// With the fallback: median ≤ 20 ms.
    pub with_fallback_median_ok: Option<bool>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct ParseMetrics {
    pub swift: SwiftMetrics,
    pub objc: ObjcMetrics,
    pub criteria: Criteria,
}

/// Whether the tree of `src` has an `ERROR` node.
fn has_error_node(parser: &mut tree_sitter::Parser, src: &[u8]) -> bool {
    let Some(tree) = parser.parse(src, None) else {
        return true;
    };
    let root = tree.root_node();
    if !root.has_error() {
        return false;
    }
    let mut stack = vec![root];
    while let Some(node) = stack.pop() {
        if node.is_error() {
            return true;
        }
        if node.has_error() {
            let mut c = node.walk();
            stack.extend(node.children(&mut c));
        }
    }
    false
}

fn timed(parser: &mut Parser, path: &str, src: &[u8]) -> (ParsedFile, f64) {
    let start = Instant::now();
    let file = parser.parse(path, src);
    (file, start.elapsed().as_secs_f64() * 1000.0)
}

fn degraded(file: &ParsedFile) -> usize {
    file.symbols.iter().filter(|s| s.degraded).count()
}

/// First difference between two symbol lists, for the report.
fn first_difference(a: &ParsedFile, b: &ParsedFile) -> String {
    if a.symbols.len() != b.symbols.len() {
        let ka: Vec<&str> = a.symbols.iter().map(|s| s.snapshot.key.as_str()).collect();
        let kb: Vec<&str> = b.symbols.iter().map(|s| s.snapshot.key.as_str()).collect();
        let missing: Vec<&&str> = ka.iter().filter(|k| !kb.contains(k)).take(3).collect();
        let extra: Vec<&&str> = kb.iter().filter(|k| !ka.contains(k)).take(3).collect();
        return format!(
            "{}: {} vs {} symbols; only tree-sitter {missing:?}; only helper {extra:?}",
            a.path,
            a.symbols.len(),
            b.symbols.len()
        );
    }
    for (x, y) in a.symbols.iter().zip(&b.symbols) {
        if x != y {
            let field = if x.snapshot.key != y.snapshot.key {
                "key"
            } else if x.snapshot.lines != y.snapshot.lines {
                "lines"
            } else if x.signature_text != y.signature_text {
                "signature"
            } else if x.body_text != y.body_text {
                "body"
            } else if x.anchors != y.anchors {
                "anchors"
            } else if x.conditional != y.conditional {
                "conditional"
            } else {
                "other"
            };
            return format!("{}: {} differs in {field}", a.path, x.snapshot.key);
        }
    }
    format!("{}: file fields differ", a.path)
}

/// Runs the measurement on `rev` of `git`.
///
/// # Panics
///
/// When the tree-sitter grammar cannot be loaded.
pub fn measure(
    git: &Git,
    repo: MeasuredRepo,
    helper: Option<&Path>,
    helper_display: Option<String>,
) -> Result<(ParseParams, ParseMetrics), GitError> {
    let rev = repo.sha.clone();
    let mut paths: Vec<String> = tree_paths(git, &rev)?
        .into_iter()
        .filter(|p| parse::lang_for_path(p).is_some())
        .collect();
    paths.sort();
    let specs: Vec<String> = paths.iter().map(|p| format!("{rev}:{p}")).collect();
    let blobs: Vec<(String, Vec<u8>)> = paths
        .into_iter()
        .zip(git.blobs(&specs))
        .filter_map(|(p, b)| Some((p, b?)))
        .collect();

    let mut ts_parser = Parser::new();
    let mut fb_parser = helper.map(|h| Parser::with_fallback(h.to_path_buf()));
    let mut raw = tree_sitter::Parser::new();
    let lang: tree_sitter::Language = tree_sitter_swift::LANGUAGE.into();
    raw.set_language(&lang).expect("tree-sitter-swift loads");

    let mut swift_files = 0;
    let (mut ts_ok, mut ts_no_error_node, mut ts_symbols, mut ts_degraded) = (0, 0, 0, 0);
    let mut ts_times = Vec::new();
    let mut ts_errors = Vec::new();
    let (mut fb_ok, mut fb_files, mut fb_failed, mut fb_with_error) = (0, 0, 0, 0);
    let (mut fb_symbols, mut fb_degraded) = (0, 0);
    let (mut fb_times, mut fb_only_times) = (Vec::new(), Vec::new());
    let (mut compared, mut identical, mut helper_failed) = (0, 0, 0);
    let mut differences = Vec::new();
    let (mut objc_files, mut objc_ok, mut objc_symbols) = (0, 0, 0);
    let mut objc_times = Vec::new();
    let mut objc_errors = Vec::new();

    for (path, src) in &blobs {
        match parse::lang_for_path(path) {
            Some(swhy_core::model::Lang::Swift) => {
                swift_files += 1;
                let (file, ms) = timed(&mut ts_parser, path, src);
                ts_times.push(ms);
                ts_symbols += file.symbols.len();
                ts_degraded += degraded(&file);
                if file.tree_sitter_error {
                    ts_errors.push(path.clone());
                } else {
                    ts_ok += 1;
                }
                if !has_error_node(&mut raw, src) {
                    ts_no_error_node += 1;
                }
                if let Some(fb) = fb_parser.as_mut() {
                    let (with, ms) = timed(fb, path, src);
                    fb_times.push(ms);
                    fb_symbols += with.symbols.len();
                    fb_degraded += degraded(&with);
                    if !with.has_error {
                        fb_ok += 1;
                    }
                    if file.tree_sitter_error {
                        fb_files += 1;
                        fb_only_times.push(ms);
                        if with.frontend != Frontend::SwiftSyntax {
                            fb_failed += 1;
                        } else if with.has_error {
                            fb_with_error += 1;
                        }
                    } else {
                        compared += 1;
                        match fb.parse_with_helper(path, src) {
                            Ok(other) if other.symbols == file.symbols => identical += 1,
                            Ok(other) => {
                                if differences.len() < LISTED_DIFFERENCES {
                                    differences.push(first_difference(&file, &other));
                                }
                            }
                            Err(e) => {
                                helper_failed += 1;
                                if differences.len() < LISTED_DIFFERENCES {
                                    differences.push(format!("{path}: helper failed: {e}"));
                                }
                            }
                        }
                    }
                }
            }
            Some(swhy_core::model::Lang::ObjC) => {
                objc_files += 1;
                let (file, ms) = timed(&mut ts_parser, path, src);
                objc_times.push(ms);
                objc_symbols += file.symbols.len();
                if file.has_error {
                    objc_errors.push(path.clone());
                } else {
                    objc_ok += 1;
                }
            }
            None => {}
        }
    }

    let ts_time = time_stats(&ts_times);
    let tree_sitter = TreeSitterSwift {
        without_error: ts_ok,
        without_error_share: share(ts_ok, swift_files),
        without_error_node: ts_no_error_node,
        without_error_node_share: share(ts_no_error_node, swift_files),
        symbols: ts_symbols,
        degraded_symbols: ts_degraded,
        time: ts_time.clone(),
        files_with_error: ts_errors,
    };
    let with_fallback = fb_parser.as_ref().map(|_| FallbackSwift {
        without_error: fb_ok,
        without_error_share: share(fb_ok, swift_files),
        fallback_files: fb_files,
        fallback_failed: fb_failed,
        fallback_with_error: fb_with_error,
        symbols: fb_symbols,
        degraded_symbols: fb_degraded,
        time: time_stats(&fb_times),
        fallback_time: time_stats(&fb_only_times),
    });
    let agreement = fb_parser.as_ref().map(|_| Agreement {
        compared_files: compared,
        identical_files: identical,
        identical_share: share(identical, compared),
        helper_failed,
        differences,
    });
    let criteria = Criteria {
        tree_sitter_share_ok: tree_sitter.without_error_share >= MIN_SHARE_WITHOUT_ERROR,
        with_fallback_share_ok: with_fallback
            .as_ref()
            .map(|f| f.without_error_share >= MIN_SHARE_WITHOUT_ERROR),
        tree_sitter_median_ok: ts_time.median_ms <= MAX_MEDIAN_MS,
        with_fallback_median_ok: with_fallback
            .as_ref()
            .map(|f| f.time.median_ms <= MAX_MEDIAN_MS),
    };
    let metrics = ParseMetrics {
        swift: SwiftMetrics {
            files: swift_files,
            tree_sitter,
            with_fallback,
            agreement,
        },
        objc: ObjcMetrics {
            files: objc_files,
            without_error: objc_ok,
            without_error_share: share(objc_ok, objc_files),
            symbols: objc_symbols,
            time: time_stats(&objc_times),
            files_with_error: objc_errors,
        },
        criteria,
    };
    let params = ParseParams {
        repo,
        parser_version: parse::PARSER_VERSION,
        git_version: git.version(),
        swiftsyntax_helper: helper_display,
        min_share_without_error: MIN_SHARE_WITHOUT_ERROR,
        max_median_ms: MAX_MEDIAN_MS,
        timing: "wall-clock time of one Parser::parse call per file (tree-sitter parse, \
                 symbols, hashes, anchors, skeleton; with the fallback also the helper process), \
                 files in path order, one thread, release build"
            .to_string(),
    };
    Ok((params, metrics))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn time_stats_median_and_p90() {
        let s = time_stats(&[5.0, 1.0, 3.0, 2.0, 4.0]);
        assert_eq!(s.files, 5);
        assert_eq!(s.median_ms, 3.0);
        assert_eq!(s.p90_ms, 5.0);
        assert_eq!(s.max_ms, 5.0);
        assert_eq!(s.mean_ms, 3.0);
        let even = time_stats(&[1.0, 2.0, 3.0, 4.0]);
        assert_eq!(even.median_ms, 2.5);
        let ten: Vec<f64> = (1..=10).map(f64::from).collect();
        assert_eq!(time_stats(&ten).p90_ms, 9.0);
        assert_eq!(time_stats(&[]).files, 0);
    }

    #[test]
    fn measure_on_the_parse_fixture() {
        let repo = fixtures::build("fx-parse");
        let git = Git::open(&repo);
        let sha = git.resolve("HEAD").unwrap();
        let measured = MeasuredRepo {
            name: "fx-parse".into(),
            url: String::new(),
            sha,
        };
        let (params, m) = measure(&git, measured, None, None).unwrap();
        assert_eq!(params.parser_version, parse::PARSER_VERSION);
        assert_eq!(m.swift.files, 4);
        assert_eq!(m.swift.tree_sitter.without_error, 4);
        assert_eq!(m.swift.tree_sitter.without_error_share, 1.0);
        assert_eq!(m.swift.tree_sitter.without_error_node, 4);
        assert!(m.swift.tree_sitter.files_with_error.is_empty());
        assert_eq!(m.swift.tree_sitter.time.files, 4);
        assert!(m.swift.with_fallback.is_none());
        assert!(m.swift.agreement.is_none());
        assert_eq!(m.objc.files, 3);
        assert_eq!(m.objc.without_error, 3);
        assert!(m.criteria.tree_sitter_share_ok);
        assert_eq!(m.criteria.with_fallback_share_ok, None);
    }
}
