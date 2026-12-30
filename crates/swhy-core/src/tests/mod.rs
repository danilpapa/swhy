//! E12. Test links are computed on demand. Only explicit verification executes code.
pub mod coverage;
pub mod discover;
pub mod guarding;
pub mod history;

use crate::{
    cache::Cache,
    git::repo::{GitError, Repo},
    model::{CommitId, TestLink, TestStrength},
    parse::ParsedFile,
    response::{ProtectedLineOut, TestOut},
    track::modules::Rules,
    tracker::Tracker,
};
use discover::Test;
use gix::ObjectId;
use std::{collections::BTreeMap, process::Command};

pub(crate) struct Context<'a> {
    pub repo: &'a Repo,
    pub cache: &'a Cache,
    pub tracker: &'a Tracker,
    pub start: ObjectId,
    pub parsed: &'a ParsedFile,
}

fn name_match(test: &Test, key: &str) -> bool {
    let key = key
        .trim_start_matches("swift:")
        .split('(')
        .next()
        .unwrap_or("");
    let mut names = key.rsplit('.');
    let method = names.next().unwrap_or("");
    let suite = names.next().unwrap_or("");
    let mut parts = test.id.rsplit('/');
    let function = parts.next().unwrap_or("").split('(').next().unwrap_or("");
    let class = parts.next().unwrap_or("");
    (!suite.is_empty() && class.trim_end_matches("Tests") == suite)
        || (!method.is_empty()
            && function
                .trim_start_matches("test")
                .trim_start_matches('_')
                .eq_ignore_ascii_case(method))
}

impl Context<'_> {
    fn stale(&self, link: &TestLink) -> bool {
        let Some(at) = &link.verified_at else {
            return false;
        };
        let start = self.start.to_string();
        if at.0 == start {
            return false;
        }
        let paths = [self.parsed.path.as_str(), link.path.as_str()];
        let run = |args: &[&str]| {
            Command::new("git")
                .current_dir(self.repo.workdir().unwrap_or(self.repo.git_dir()))
                .args(args)
                .output()
        };
        if !run(&["merge-base", "--is-ancestor", &at.0, &start]).is_ok_and(|o| o.status.success()) {
            return true;
        }
        !run(&[
            "--literal-pathspecs",
            "log",
            "-1",
            "--format=%H",
            &format!("{}..{}", at.0, start),
            "--",
            paths[0],
            paths[1],
        ])
        .is_ok_and(|o| o.status.success() && o.stdout.is_empty())
    }

    pub(crate) fn populate(
        &self,
        lines: &mut [ProtectedLineOut],
        warnings: &mut Vec<String>,
        fixes: &[String],
        limit: Option<usize>,
    ) -> Result<Vec<guarding::Candidate>, GitError> {
        let mut candidates_to_run = Vec::new();
        let (rules, config) = Rules::load(self.repo);
        let scope = format!("E12-1:{}:{config}", self.start);
        let tests = if let Some((tests, saved_warnings)) = self.cache.discovered(&scope) {
            warnings.extend(saved_warnings);
            tests
        } else {
            let count = warnings.len();
            let tests = discover::discover(self.repo, self.start, &rules, warnings)?;
            self.cache
                .save_discovered(&scope, &tests, &warnings[count..]);
            tests
        };
        if tests.is_empty() {
            return Ok(candidates_to_run);
        }
        let file = &self.parsed.path;
        let module = rules
            .resolve(self.repo, self.start, file)?
            .map(|s| format!("{s}Tests"));
        let root = self.repo.workdir().unwrap_or(self.repo.git_dir());
        let mut histories = BTreeMap::new();
        let mut xcode = None;
        for (line, fix) in lines.iter_mut().zip(fixes) {
            let id = ObjectId::from_hex(fix.as_bytes())
                .map_err(|e| GitError::Internal(e.to_string()))?;
            if !histories.contains_key(fix) {
                histories.insert(
                    fix,
                    history::linked(
                        self.repo,
                        self.cache,
                        self.tracker,
                        self.start,
                        id,
                        &tests,
                        warnings,
                    )?,
                );
            }
            let linked = &histories[fix];
            let symbol = self
                .parsed
                .symbols
                .iter()
                .filter(|s| {
                    let (first, last) = s.snapshot.lines;
                    (first..=last).contains(&line.line)
                })
                .min_by_key(|s| s.bytes.1 - s.bytes.0);
            let key = symbol.map_or("", |s| s.base_key.as_str());
            let statement = symbol.and_then(|s| {
                s.anchors
                    .iter()
                    .filter(|a| (a.lines.0..=a.lines.1).contains(&line.line))
                    .min_by_key(|a| a.lines.1 - a.lines.0)
            });
            let location = match statement {
                Some(a) => format!(
                    "{:?}:{:?}:{}",
                    a.anchor.tree_path,
                    a.anchor.canon_hash,
                    line.line - a.lines.0
                ),
                None => line.line.to_string(),
            };
            let anchor =
                blake3::hash(format!("E12-1:{fix}:{file}:{key}:{location}").as_bytes()).to_string();
            let mut strengths = BTreeMap::new();
            for t in tests.iter().filter(|t| linked.contains(&t.id)) {
                strengths.insert(t.id.clone(), TestStrength::History);
            }
            match self.cache.test_links(&anchor) {
                Ok(links) => {
                    for link in links {
                        let strength = if self.stale(&link) {
                            TestStrength::Stale
                        } else {
                            link.strength
                        };
                        strengths.insert(link.test_id, strength);
                    }
                }
                Err(e) => warnings.push(e.to_string()),
            }
            let mut ranked: Vec<_> = tests.iter().collect();
            ranked.sort_by_key(|t| (!linked.contains(&t.id), !name_match(t, key)));
            if let Some(limit) = limit {
                if self.repo.resolve("HEAD")? != self.start {
                    return Err(GitError::Internal("verification requires HEAD".into()));
                }
                let candidates: Vec<_> = ranked
                    .iter()
                    .filter(|t| {
                        linked.contains(&t.id)
                            || name_match(t, key)
                            || module.as_ref() == Some(&t.target)
                    })
                    .take(limit)
                    .map(|t| guarding::Candidate {
                        id: t.id.clone(),
                        framework: t.framework,
                        history: linked.contains(&t.id),
                    })
                    .collect();
                match guarding::verify(root, file, line.line, fix, &candidates) {
                    Ok(results) => {
                        for outcome in results {
                            let strength = match outcome.strength {
                                "guarding" => Some(TestStrength::Guarding),
                                "covered" => Some(TestStrength::Covered),
                                "stale" => Some(TestStrength::Stale),
                                "history" => Some(TestStrength::History),
                                "none" => None,
                                other => {
                                    warnings.push(format!("{other}: {}", outcome.id));
                                    (other != "flaky" && linked.contains(&outcome.id))
                                        .then_some(TestStrength::History)
                                }
                            };
                            let Some(t) = tests.iter().find(|t| t.id == outcome.id) else {
                                continue;
                            };
                            let saved = if let Some(strength) = strength {
                                strengths.insert(t.id.clone(), strength);
                                let version = xcode.get_or_insert_with(|| {
                                    Command::new("xcodebuild")
                                        .arg("-version")
                                        .output()
                                        .ok()
                                        .map(|o| {
                                            String::from_utf8_lossy(&o.stdout).trim().to_owned()
                                        })
                                        .unwrap_or_default()
                                });
                                let link = TestLink {
                                    test_id: t.id.clone(),
                                    framework: t.framework,
                                    path: t.path.clone(),
                                    strength,
                                    added_in: None,
                                    verified_at: Some(CommitId(self.start.to_string())),
                                    run: coverage::run_command(root, &t.id, t.framework),
                                };
                                self.cache.save_test_link(&anchor, &link, version)
                            } else {
                                strengths.remove(&t.id);
                                self.cache.remove_test_link(&anchor, &t.id)
                            };
                            if let Err(e) = saved {
                                warnings.push(e.to_string())
                            }
                        }
                    }
                    Err(e) => warnings.push(format!("test_verification: {e}")),
                }
            }
            for t in ranked {
                if let Some(strength) = strengths.remove(&t.id) {
                    if matches!(strength, TestStrength::Guarding | TestStrength::History) {
                        candidates_to_run.push(guarding::Candidate {
                            id: t.id.clone(),
                            framework: t.framework,
                            history: strength == TestStrength::History,
                        });
                    }
                    line.tests.push(TestOut {
                        id: t.id.clone(),
                        strength,
                        run: coverage::run_command(root, &t.id, t.framework),
                    });
                }
            }
        }
        Ok(candidates_to_run)
    }
}
