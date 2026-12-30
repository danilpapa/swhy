//! E10. Follow live E7 rows, including insertions without a parent line.
use std::collections::{BTreeMap, BTreeSet};

use crate::{
    cache::Cache,
    git::repo::Repo,
    model::{
        ChangeClass, CommitClassification, CommitType, Confidence, Lang, LineHistory,
        ProtectedRange, Protection, Version,
    },
    parse::{
        ParsedFile,
        canon::{TokenKind, tokens},
    },
    track::lines,
    tracker::Tracker,
};

#[derive(Default, serde::Deserialize)]
#[serde(default)]
struct Config {
    protect: Rules,
}

#[derive(Default, serde::Deserialize)]
#[serde(default)]
struct Rules {
    logging: Vec<String>,
}

impl Rules {
    fn load(repo: &Repo, warnings: &mut Vec<String>) -> Self {
        let Some(text) = repo
            .workdir()
            .and_then(|d| std::fs::read_to_string(d.join(".swhy.toml")).ok())
        else {
            return Self::default();
        };
        match toml::from_str::<Config>(&text) {
            Ok(c) => c.protect,
            Err(_) => {
                warnings.push("invalid_swhy_toml".into());
                Self::default()
            }
        }
    }

    fn logger(&self, name: &str) -> bool {
        ["print", "os_log", "Logger.*", "NSLog"]
            .into_iter()
            .chain(self.logging.iter().map(String::as_str))
            .any(|s| {
                name == s
                    || s.strip_suffix(".*").is_some_and(|p| {
                        name.strip_prefix(p)
                            .is_some_and(|tail| tail.starts_with('.'))
                    })
            })
    }
}

// Scan the whole blob so multiline comments and strings keep their lexical context.
#[derive(Default)]
struct SourceLine {
    code: Vec<String>,
    keys: BTreeSet<String>,
}

fn scan(lang: Lang, bytes: &[u8]) -> BTreeMap<u32, SourceLine> {
    let mut result = BTreeMap::<u32, SourceLine>::new();
    let (mut offset, mut line) = (0, 1);
    for token in tokens(lang, bytes, 0..bytes.len()) {
        line += bytes[offset..token.range.start]
            .iter()
            .filter(|&&b| b == b'\n')
            .count() as u32;
        offset = token.range.start;
        let row = result.entry(line).or_default();
        let text = token.text(bytes);
        row.code.push(text.to_string());
        if token.kind != TokenKind::Punct
            && !matches!(
                text,
                "guard"
                    | "if"
                    | "else"
                    | "let"
                    | "var"
                    | "return"
                    | "func"
                    | "in"
                    | "for"
                    | "while"
                    | "switch"
                    | "case"
                    | "break"
                    | "continue"
                    | "try"
                    | "throw"
                    | "await"
                    | "do"
                    | "catch"
                    | "as"
                    | "is"
                    | "weak"
                    | "self"
                    | "_"
                    | "class"
                    | "struct"
                    | "enum"
                    | "private"
                    | "public"
                    | "static"
                    | "void"
                    | "int"
                    | "const"
            )
        {
            row.keys.insert(text.to_string());
        }
    }
    result
}

// Keep balanced call depth across lines, including when a query starts in
// the middle of a log statement. Preserve executable code after the call.
fn eligible_lines<'a>(
    source: &'a BTreeMap<u32, SourceLine>,
    rules: &'a Rules,
) -> impl Iterator<Item = u32> + 'a {
    let mut depth = 0;
    source.iter().filter_map(move |(&line, row)| {
        let mut code = &row.code[..];
        while !code.is_empty() {
            if depth == 0 {
                if code
                    .iter()
                    .any(|s| matches!(s.as_str(), "import" | "#import" | "@import"))
                    || code.iter().all(|s| matches!(s.as_str(), "}" | ";"))
                {
                    return None;
                }
                let Some(open) = code.iter().position(|s| s == "(") else {
                    return Some(line);
                };
                if !rules.logger(&code[..open].concat()) {
                    return Some(line);
                }
                code = &code[open..];
            }
            let close = code.iter().position(|s| {
                match s.as_str() {
                    "(" => depth += 1,
                    ")" => depth -= 1,
                    _ => {}
                }
                depth == 0
            })?;
            code = &code[close + 1..];
            if code.first().is_some_and(|s| s == ";") {
                code = &code[1..]
            }
        }
        None
    })
}

impl SourceLine {
    fn retains(&self, old: &Self) -> bool {
        !old.keys.is_empty()
            && 10 * self.keys.intersection(&old.keys).count()
                >= 7 * old.keys.union(&self.keys).count()
    }
}

struct Detector<'a> {
    repo: &'a Repo,
    cache: &'a Cache,
    tracker: &'a Tracker,
    commits: BTreeMap<String, CommitClassification>,
    historical: BTreeMap<(String, String), BTreeMap<u32, SourceLine>>,
}

impl Detector<'_> {
    fn retained(&mut self, current: &SourceLine, v: &Version, warnings: &mut Vec<String>) -> bool {
        let old = self
            .historical
            .entry((v.commit.0.clone(), v.path.clone()))
            .or_insert_with(|| {
                let Ok(Some(blob)) = self.repo.blob_at(v.commit.as_str(), &v.path) else {
                    warnings.push(format!("protection_unreadable: {}", v.commit));
                    return BTreeMap::new();
                };
                scan(
                    crate::parse::lang_for_path(&v.path).unwrap_or(Lang::Swift),
                    &blob.data,
                )
            });
        old.get(&v.line).is_some_and(|line| current.retains(line))
    }

    fn detect(
        &mut self,
        row: &LineHistory,
        current: &SourceLine,
        warnings: &mut Vec<String>,
    ) -> Option<ProtectedRange> {
        let mut latest = true;
        let mut degraded = false;
        for version in &row.versions {
            if version.confidence == Confidence::Low && !degraded {
                warnings.push(format!("protection_degraded: {}", version.commit));
                degraded = true;
            }
            if version.class != ChangeClass::Semantic {
                continue;
            }
            let sha = version.commit.as_str();
            let id = gix::ObjectId::from_hex(sha.as_bytes()).ok()?;
            let class = self.commits.entry(sha.to_owned()).or_insert_with(|| {
                let c = self.tracker.classify(self.repo, self.cache, id);
                warnings.extend_from_slice(&c.warnings);
                c
            });
            if class.commit_type != CommitType::Bugfix {
                latest = false;
                continue;
            }
            let class = class.clone();
            if !latest && !self.retained(current, version, warnings) {
                continue;
            }
            let mut result = describe(&class, sha, row.line, latest && !degraded);
            if result.reason.is_empty() {
                result.reason = self
                    .repo
                    .gix()
                    .find_commit(id)
                    .ok()
                    .and_then(|c| c.message_raw().ok().map(|m| m.to_string()))
                    .and_then(|s| s.lines().next().map(str::to_owned))
                    .unwrap_or_default();
            }
            return Some(result);
        }
        None
    }
}

fn describe(class: &CommitClassification, sha: &str, line: u32, direct: bool) -> ProtectedRange {
    let task = class
        .tasks
        .iter()
        .find(|t| {
            matches!(
                t.kind.to_lowercase().as_str(),
                "bug" | "defect" | "incident" | "regression"
            )
        })
        .or_else(|| class.tasks.first());
    ProtectedRange {
        line,
        end: line,
        introduced_by: sha.to_owned(),
        protects: task.map_or_else(|| sha.to_string(), |t| t.key.0.clone()),
        reason: task.map(|t| t.summary.clone()).unwrap_or_default(),
        confidence: if !direct {
            Confidence::Low
        } else if class.confidence == Confidence::High {
            Confidence::High
        } else {
            Confidence::Medium
        },
    }
}

fn append(ranges: &mut Vec<ProtectedRange>, next: ProtectedRange) {
    if let Some(last) = ranges.last_mut()
        && last.end + 1 == next.line
        && last.introduced_by == next.introduced_by
    {
        last.end = next.end;
        last.confidence = last.confidence.max(next.confidence);
    } else {
        ranges.push(next)
    }
}

/// Select the innermost symbol separately for each eligible line, even in a file query.
pub(crate) fn analyze(
    repo: &Repo,
    cache: &Cache,
    tracker: &Tracker,
    start: gix::ObjectId,
    parsed: &ParsedFile,
    bytes: &[u8],
    range: (u32, u32),
) -> Protection {
    analyze_selected(
        repo,
        cache,
        tracker,
        start,
        parsed,
        bytes,
        Selection::Range(range),
    )
}

pub(crate) enum Selection<'a> {
    Range((u32, u32)),
    Changed {
        lines: &'a BTreeSet<u32>,
        first_only: bool,
    },
}

pub(crate) fn analyze_selected(
    repo: &Repo,
    cache: &Cache,
    tracker: &Tracker,
    start: gix::ObjectId,
    parsed: &ParsedFile,
    bytes: &[u8],
    selection: Selection<'_>,
) -> Protection {
    let mut result = Protection::default();
    let rules = Rules::load(repo, &mut result.warnings);
    let source = scan(parsed.lang, bytes);
    let mut groups = BTreeMap::<_, Vec<u32>>::new();
    let selected = |n: &u32| match &selection {
        Selection::Range((a, b)) => (a..=b).contains(&n),
        Selection::Changed { lines, .. } => lines.contains(n),
    };
    for line in eligible_lines(&source, &rules).filter(selected) {
        if let Some(s) = parsed
            .symbols
            .iter()
            .filter(|s| s.snapshot.lines.0 <= line && line <= s.snapshot.lines.1)
            .min_by_key(|s| s.bytes.1 - s.bytes.0)
        {
            groups.entry(&s.snapshot.key).or_default().push(line);
        }
    }
    let mut detector = Detector {
        repo,
        cache,
        tracker,
        commits: BTreeMap::new(),
        historical: BTreeMap::new(),
    };
    let mut found = Vec::new();
    for (key, requested) in groups {
        match lines::history(
            repo,
            start,
            &parsed.path,
            key,
            match selection {
                // A history query reuses this exact range for attribution.
                Selection::Range((a, b)) => a..=b,
                Selection::Changed { .. } => requested[0]..=requested[requested.len() - 1],
            },
            Some(cache),
        ) {
            Ok(rows) => {
                for row in rows {
                    if requested.binary_search(&row.line).is_ok()
                        && let Some(hit) =
                            detector.detect(&row, &source[&row.line], &mut result.warnings)
                    {
                        if matches!(
                            selection,
                            Selection::Changed {
                                first_only: true,
                                ..
                            }
                        ) {
                            result.protected_lines.push(hit);
                            return result;
                        }
                        found.push(hit)
                    }
                }
            }
            Err(e) => result.warnings.push(format!("line_attribution: {e}")),
        }
    }
    found.sort_by_key(|hit| hit.line);
    for hit in found {
        append(&mut result.protected_lines, hit)
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{Task, TaskKey};

    #[test]
    fn threshold_is_inclusive_and_empty_sets_do_not_match() {
        let old = scan(Lang::Swift, b"a b c d e f g h i j\n//x");
        let current = scan(Lang::Swift, b"a b c d e f g\na b c d e f\nif let {");
        assert!(current[&1].retains(&old[&1]));
        assert!(!current[&2].retains(&old[&1]));
        assert!(!current[&3].retains(&current[&3]));
    }

    #[test]
    fn only_logging_lines_are_filtered_even_across_line_breaks() {
        let source=scan(Lang::Swift,b"import Foundation\n//x\n/*\ncomment\n*/\n}\nprint(\n f(x)\n)\nLogger.error(x); os_log(x)\nNSLog(x)\nprint(x); use(x)\ncheck(x)\n");
        assert_eq!(
            eligible_lines(&source, &Rules::default()).collect::<Vec<_>>(),
            [12, 13]
        );
    }

    #[test]
    fn use_bug_summary_not_first_unrelated_task() {
        let task = |kind: &str| Task {
            key: TaskKey(kind.into()),
            title: String::new(),
            kind: kind.into(),
            summary: format!("{kind} summary"),
            url: String::new(),
        };
        let class = CommitClassification {
            commit_type: CommitType::Bugfix,
            confidence: Confidence::High,
            tasks: vec![task("Story"), task("Incident")],
            warnings: vec![],
        };
        let hit = describe(&class, "sha", 10, true);
        assert_eq!(hit.confidence, Confidence::High);
        assert_eq!(hit.reason, "Incident summary");
        assert_eq!(hit.protects, "Incident");
        let mut ranges = vec![hit];
        append(&mut ranges, describe(&class, "sha", 11, false));
        append(&mut ranges, describe(&class, "other", 12, true));
        assert_eq!(ranges.len(), 2);
        assert_eq!(ranges[0].end, 11);
        assert_eq!(ranges[0].confidence, Confidence::Low);
    }
}
