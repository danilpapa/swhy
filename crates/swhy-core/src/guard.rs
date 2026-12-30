//! E13. The old side of a patch determines both line numbers and the history horizon.
use crate::{
    git::repo::Repo,
    model::{ChangeClass, Confidence},
    parse::{self, ParsedFile},
    query::{self, CacheLocation},
    response::ProtectedLineOut,
    tracker::Tracker,
};
use serde::Serialize;
use std::{
    collections::{BTreeMap, BTreeSet},
    fs,
    io::Write,
    path::Path,
    process::Command,
};

pub enum Input<'a> {
    Staged,
    Range(&'a str),
    Unified(&'a str),
}
#[derive(Default, Serialize, schemars::JsonSchema)]
pub struct Report {
    pub warnings: Vec<Warning>,
    pub tests: Vec<TestResult>,
    pub diagnostics: Vec<String>,
}
#[derive(Serialize, schemars::JsonSchema)]
pub struct Warning {
    pub file: String,
    pub confidence: Confidence,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub parse_warnings: Vec<String>,
    #[serde(flatten)]
    pub protection: ProtectedLineOut,
}
#[derive(Serialize, schemars::JsonSchema)]
pub struct TestResult {
    pub id: String,
    pub passed: bool,
}

fn err(e: impl std::fmt::Display) -> String {
    e.to_string()
}

pub fn install(cwd: &Path) -> Result<bool, String> {
    let repo = Repo::discover(cwd).map_err(err)?;
    let dir = repo.common_dir().join("hooks");
    fs::create_dir_all(&dir).map_err(err)?;
    let mut options = fs::OpenOptions::new();
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o755);
    let mut file = match options
        .write(true)
        .create_new(true)
        .open(dir.join("pre-commit"))
    {
        Ok(f) => f,
        Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => return Ok(false),
        Err(e) => return Err(err(e)),
    };
    file.write_all(b"#!/bin/sh\nexec swhy guard\n")
        .map_err(err)?;
    Ok(true)
}

struct Patch<'a> {
    path: String,
    hunks: Vec<Hunk<'a>>,
}
struct Hunk<'a> {
    before: usize,
    after: usize,
    rows: Vec<&'a str>,
}
fn span(s: &str) -> Result<(usize, usize), String> {
    let (start, count) = s.split_once(',').unwrap_or((s, "1"));
    let count = count.parse::<usize>().map_err(err)?;
    let first = start
        .parse::<usize>()
        .map_err(err)?
        .checked_sub(usize::from(count > 0))
        .ok_or("bad diff offset")?;
    Ok((first, count))
}

// Count both sides so a removed line starting with "-- " is data, never a header.
fn patches(text: &str) -> Result<Vec<Patch<'_>>, String> {
    let mut files = Vec::<Patch>::new();
    let mut lines = text.split_terminator('\n');
    while let Some(line) = lines.next() {
        if let Some(name) = line.strip_prefix("--- ") {
            let path = name.split('\t').next().unwrap();
            let (decoded, _) = gix::quote::ansi_c::undo(path.into()).map_err(err)?;
            let path = std::str::from_utf8(&decoded).map_err(err)?;
            let path = path.strip_prefix("a/").unwrap_or(path).to_owned();
            if !lines.next().is_some_and(|l| l.starts_with("+++ ")) {
                return Err("missing +++ header".into());
            }
            files.push(Patch {
                path,
                hunks: vec![],
            });
        } else if let Some(header) = line.strip_prefix("@@ -") {
            let file = files.last_mut().ok_or("missing --- header")?;
            let (left, right) = header.split_once(" +").ok_or("bad hunk")?;
            let (offset, mut old) = span(left)?;
            let (after, mut new) = span(right.split_once(" @@").ok_or("bad hunk")?.0)?;
            let mut rows = vec![];
            while old != 0 || new != 0 {
                let row = lines.next().ok_or("truncated diff")?;
                match row.as_bytes().first() {
                    Some(b' ') if old > 0 && new > 0 => {
                        old -= 1;
                        new -= 1;
                    }
                    Some(b'-') if old > 0 => old -= 1,
                    Some(b'+') if new > 0 => new -= 1,
                    Some(b'\\') => continue,
                    _ => return Err("bad diff row".into()),
                }
                rows.push(row);
            }
            file.hunks.push(Hunk {
                before: offset,
                after,
                rows,
            });
        } else if line.starts_with("@@") || line.starts_with(['+', '-']) {
            return Err("unexpected diff row".into());
        }
    }
    if files.iter().any(|f| f.hunks.is_empty())
        || (files.is_empty() && !text.trim().is_empty() && !text.starts_with("diff --git "))
    {
        return Err("expected unified diff".into());
    }
    Ok(files)
}

impl Patch<'_> {
    fn apply(&self, source: &str) -> Result<(String, BTreeSet<u32>), String> {
        let original: Vec<_> = source.split_terminator('\n').collect();
        let mut out = vec![];
        let mut removed = BTreeSet::new();
        let mut at = 0;
        for Hunk {
            before: start,
            after,
            rows,
        } in &self.hunks
        {
            out.extend_from_slice(original.get(at..*start).ok_or("bad hunk offset")?);
            if out.len() != *after {
                return Err("bad destination hunk offset".into());
            }
            at = *start;
            for row in rows {
                let value = &row[1..];
                if !row.starts_with('+') {
                    if original.get(at) != Some(&value) {
                        return Err(format!("diff does not match {}:{}", self.path, at + 1));
                    }
                    at += 1;
                }
                if row.starts_with('-') {
                    removed.insert(at as u32);
                } else {
                    out.push(value);
                }
            }
        }
        out.extend_from_slice(&original[at..]);
        Ok((out.join("\n"), removed))
    }
}

fn semantic(old: &ParsedFile, new: &ParsedFile, changed: &mut BTreeSet<u32>) {
    use ChangeClass::{FormatOnly, RenameOnly};
    let mut seen = BTreeSet::new();
    for &line in changed.clone().iter() {
        let Some(a) = old
            .symbols
            .iter()
            .filter(|s| (s.snapshot.lines.0..=s.snapshot.lines.1).contains(&line))
            .min_by_key(|s| s.bytes.1 - s.bytes.0)
        else {
            continue;
        };
        if !seen.insert(&a.snapshot.key) {
            continue;
        }
        let Some(b) = new
            .symbols
            .iter()
            .find(|s| s.snapshot.key == a.snapshot.key)
        else {
            // A rename changes the symbol key. Only accept an unambiguous
            // replacement, never an unchanged sibling of the deleted method.
            let mut candidates = new.symbols.iter().filter(|s| {
                s.snapshot.kind == a.snapshot.kind
                    && !old.symbols.iter().any(|o| o.snapshot.key == s.snapshot.key)
                    && crate::classify::symbols(a, s).class == RenameOnly
            });
            if candidates.next().is_some() && candidates.next().is_none() {
                changed.retain(|n| !(a.snapshot.lines.0..=a.snapshot.lines.1).contains(n));
            }
            continue;
        };
        if matches!(
            crate::classify::symbols(a, b).class,
            FormatOnly | RenameOnly
        ) {
            changed.retain(|n| !(a.snapshot.lines.0..=a.snapshot.lines.1).contains(n));
        } else {
            let mut links = vec![None; (b.snapshot.lines.1 - b.snapshot.lines.0 + 1) as usize];
            crate::track::lines::statements::fill(a, b, &mut links);
            for (n, class) in links.into_iter().flatten() {
                if matches!(class, FormatOnly | RenameOnly) {
                    changed.remove(&n);
                }
            }
        }
    }
}

pub fn check(cwd: &Path, input: Input<'_>, run_tests: bool, quiet: bool) -> Result<Report, String> {
    let repo = Repo::discover(cwd).map_err(err)?;
    let root = repo.workdir().ok_or("guard needs a working tree")?;
    let mut cmd = Command::new("git");
    cmd.current_dir(root).args([
        "-c",
        "core.quotePath=false",
        "diff",
        "--no-color",
        "--no-ext-diff",
        "--no-textconv",
        "--src-prefix=a/",
        "--dst-prefix=b/",
        "-U0",
    ]);
    let mut start = "HEAD".to_string();
    let output;
    let text = match input {
        Input::Unified(diff) => diff,
        _ => {
            if let Input::Range(range) = input {
                let (a, b) = range.split_once("..").ok_or("expected a..b")?;
                start = repo.resolve(a).map_err(err)?.to_string();
                cmd.arg(&start)
                    .arg(repo.resolve(b).map_err(err)?.to_string());
            } else {
                cmd.arg("--cached");
            }
            output = cmd.arg("--").output().map_err(err)?;
            if !output.status.success() {
                return Err(String::from_utf8_lossy(&output.stderr).into_owned());
            }
            std::str::from_utf8(&output.stdout).map_err(err)?
        }
    };
    let mut report = Report::default();
    let cache = query::open_cache(&repo, &CacheLocation::Repository, &mut report.diagnostics);
    let tracker = Tracker::for_repo(&repo).unwrap_or_else(|e| {
        report.diagnostics.push(e.into());
        Tracker::default()
    });
    let mut selected = BTreeMap::new();
    for patch in patches(text)? {
        let path = patch.path.as_str();
        if parse::lang_for_path(path).is_none()
            || patch
                .hunks
                .iter()
                .all(|h| !h.rows.iter().any(|r| r.starts_with('-')))
        {
            continue;
        }
        let base = repo.resolve(&start).map_err(err)?;
        let blob = repo
            .blob_at(&start, path)
            .map_err(err)?
            .ok_or_else(|| format!("missing {path} at {start}"))?;
        let (after, mut changed) = patch.apply(std::str::from_utf8(&blob.data).map_err(err)?)?;
        let old = parse::parse_source(path, &blob.data);
        let new = parse::parse_source(path, after.as_bytes());
        let parse_warnings: Vec<_> = old
            .warnings
            .iter()
            .chain(&new.warnings)
            .cloned()
            .collect::<BTreeSet<_>>()
            .into_iter()
            .collect();
        report
            .diagnostics
            .extend(parse_warnings.iter().map(|w| format!("{path}: {w}")));
        semantic(&old, &new, &mut changed);
        if changed.is_empty() {
            continue;
        }
        let protected = crate::protect::analyze_selected(
            &repo,
            &cache,
            &tracker,
            base,
            &old,
            &blob.data,
            crate::protect::Selection::Changed {
                lines: &changed,
                first_only: quiet && !run_tests,
            },
        );
        report.diagnostics.extend(protected.warnings);

        if protected.protected_lines.is_empty() {
            continue;
        }
        let mut lines = vec![];
        let mut fixes = vec![];
        let mut confidences = vec![];
        for hit in protected.protected_lines {
            for line in hit.line..=hit.end {
                fixes.push(hit.introduced_by.clone());
                let confidence = if old.has_error || new.has_error {
                    Confidence::Low
                } else {
                    hit.confidence
                };
                confidences.push(confidence);
                lines.push(ProtectedLineOut {
                    line,
                    protects: hit.protects.clone(),
                    reason: hit.reason.clone(),
                    broke_before: vec![],
                    tests: vec![],
                });
                if quiet && !run_tests {
                    report.warnings.push(Warning {
                        file: path.into(),
                        confidence,
                        parse_warnings,
                        protection: lines.remove(0),
                    });
                    return Ok(report);
                }
            }
        }
        let ids = fixes
            .iter()
            .filter_map(|s| gix::ObjectId::from_hex(s.as_bytes()).ok())
            .collect::<BTreeSet<_>>();
        let links = crate::chains::links(&repo, &cache, &tracker, ids, &mut report.diagnostics);
        let context = crate::tests::Context {
            repo: &repo,
            cache: &cache,
            tracker: &tracker,
            start: base,
            parsed: &old,
        };
        match context.populate(&mut lines, &mut report.diagnostics, &fixes, None) {
            Ok(candidates) => {
                for test in candidates {
                    selected.insert(test.id.clone(), test);
                }
            }
            Err(e) if run_tests => return Err(err(e)),
            Err(e) => report.diagnostics.push(err(e)),
        }
        for ((mut protection, fix), confidence) in lines.into_iter().zip(fixes).zip(confidences) {
            protection.broke_before = crate::chains::related(&links, &fix, false);
            report.warnings.push(Warning {
                file: path.into(),
                confidence,
                parse_warnings: parse_warnings.clone(),
                protection,
            });
        }
    }
    if run_tests && !selected.is_empty() {
        let scratch = tempfile::tempdir().map_err(err)?;
        let mut runner = crate::tests::coverage::Runner::new(root, root, scratch.path())?;
        if !runner.build(false)? {
            return Err("test build failed".into());
        }
        for (id, test) in selected {
            let passed = runner.run(&test, None)?.0;
            report.tests.push(TestResult { id, passed });
        }
    }
    report.diagnostics.sort();
    report.diagnostics.dedup();
    Ok(report)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn malformed_input_is_not_a_clean_change() {
        for diff in [
            "not a patch",
            "--- a/A.swift\n+++ b/A.swift",
            "@@ -1 +1 @@\n-a\n+b",
            "--- a/A.swift\n+++ b/A.swift\n@@ -1 +1 @@\n-a",
        ] {
            assert!(patches(diff).is_err());
        }
    }
    #[test]
    fn hunks_apply_to_the_base_without_shifting_old_line_numbers() {
        let diff =
            "--- a/A.swift\n+++ b/A.swift\n@@ -0,0 +1 @@\n+added\n@@ -2,2 +3 @@\n--- old\n tail\n";
        let files = patches(diff).unwrap();
        assert_eq!(
            files[0].apply("first\n-- old\ntail\n").unwrap(),
            ("added\nfirst\ntail".into(), BTreeSet::from([2]))
        );
        assert!(files[0].apply("first\nwrong\ntail\n").is_err());
    }
}
