//! On-demand issue lookup. No client is opened without an enabled tracker.
mod github;
mod http;
mod jira;

use crate::{
    cache::Cache,
    classify,
    git::repo::Repo,
    model::{CommitClassification, CommitType, Confidence, Task, TaskKey},
};
use regex::Regex;
use serde::Deserialize;
use std::collections::BTreeSet;

#[derive(Default, Deserialize)]
#[serde(default)]
struct Config {
    tracker: Settings,
    summary: Summary,
}
#[derive(Default, Deserialize)]
#[serde(default)]
struct Summary {
    llm: bool,
}
#[derive(Default, Deserialize)]
#[serde(default)]
struct Settings {
    kind: String,
    base_url: String,
    key_pattern: Option<String>,
    repo: String,
    api_version: Option<u8>,
    email: Option<String>,
}

pub struct Tracker {
    settings: Settings,
    pattern: Regex,
    scope: String,
    llm: bool,
}

impl Default for Tracker {
    fn default() -> Self {
        Self::from_toml("").unwrap()
    }
}

fn summary(description: &str, title: &str) -> String {
    let desc = description.trim();
    let text = if desc.is_empty() {
        title
    } else {
        // A dot inside a URL or version is not a sentence boundary.
        desc.match_indices(['.', '!', '?', '。', '！', '？'])
            .find_map(|(i, mark)| {
                let end = i + mark.len();
                (mark.len() > 1 || desc[end..].starts_with(char::is_whitespace))
                    .then_some(&desc[..end])
            })
            .unwrap_or(desc)
    };
    text.chars().take(160).collect()
}

fn placeholder(key: String) -> Task {
    Task {
        key: TaskKey(key),
        title: String::new(),
        kind: String::new(),
        summary: String::new(),
        url: String::new(),
    }
}

#[derive(Default, serde::Serialize, Deserialize)]
pub(crate) struct Evidence {
    pub created: Option<i64>,
    pub regression: bool,
    pub causes: Vec<String>,
    pub caused_by: Vec<String>,
}

impl Evidence {
    fn parse(f: &serde_json::Value) -> Self {
        let mut result = Self {
            created: f["created"]
                .as_str()
                .or_else(|| f["created_at"].as_str())
                .and_then(|s| {
                    chrono::DateTime::parse_from_rfc3339(s)
                        .or_else(|_| chrono::DateTime::parse_from_str(s, "%Y-%m-%dT%H:%M:%S%.f%z"))
                        .ok()
                })
                .map(|t| t.timestamp()),
            regression: f["labels"].as_array().into_iter().flatten().any(|label| {
                label
                    .as_str()
                    .or_else(|| label["name"].as_str())
                    .is_some_and(|s| s.eq_ignore_ascii_case("regression"))
            }),
            ..Default::default()
        };
        for link in f["issuelinks"].as_array().into_iter().flatten() {
            for side in ["inward", "outward"] {
                if let Some(key) = link[format!("{side}Issue")]["key"].as_str() {
                    match link["type"][side]
                        .as_str()
                        .unwrap_or_default()
                        .to_lowercase()
                        .as_str()
                    {
                        "causes" => result.causes.push(key.into()),
                        "is caused by" => result.caused_by.push(key.into()),
                        _ => (),
                    }
                }
            }
        }
        result
    }
}

impl Tracker {
    fn scope(&self, repo: &Repo) -> String {
        let project = if self.settings.kind == "github" {
            self.project(repo)
        } else {
            String::new()
        };
        format!("summary3:{}:{project}", self.scope)
    }

    pub(crate) fn evidence(&self, repo: &Repo, cache: &Cache, key: &str) -> Evidence {
        cache
            .task(&self.scope(repo), key)
            .map(|(_, _, e)| e)
            .unwrap_or_default()
    }

    pub fn from_toml(text: &str) -> Result<Self, &'static str> {
        let cfg: Config = toml::from_str(text).map_err(|_| "invalid_swhy_toml")?;
        let mut settings = cfg.tracker;
        match settings.kind.as_str() {
            "github" if settings.base_url.is_empty() => {
                settings.base_url = "https://api.github.com".into()
            }
            "github" | "none" | "" => (),
            "jira"
                if !settings.base_url.is_empty()
                    && matches!(settings.api_version, None | Some(2 | 3)) => {}
            _ => return Err("invalid_tracker"),
        }
        settings.base_url = settings.base_url.trim_end_matches('/').to_owned();
        let pattern = Regex::new(
            settings
                .key_pattern
                .as_deref()
                .unwrap_or(r"[A-Z][A-Z0-9]+-\d+"),
        )
        .map_err(|_| "invalid_key_pattern")?;
        Ok(Self {
            settings,
            pattern,
            scope: blake3::hash(text.as_bytes()).to_string(),
            llm: cfg.summary.llm,
        })
    }

    pub fn for_repo(repo: &Repo) -> Result<Self, &'static str> {
        let Some(dir) = repo.workdir() else {
            return Ok(Self::default());
        };
        match std::fs::read_to_string(dir.join(".swhy.toml")) {
            Ok(text) => Self::from_toml(&text),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(Self::default()),
            _ => Err("invalid_swhy_toml"),
        }
    }

    /// Keep Jira links available offline, even if lookup yielded a placeholder.
    pub(crate) fn browser_url(&self, task: &Task) -> Option<String> {
        if self.settings.kind == "jira" {
            return Some(format!(
                "{}/browse/{}",
                self.settings.base_url,
                task.key.as_str()
            ));
        }
        (!task.url.is_empty()).then(|| task.url.clone())
    }

    pub fn classify(&self, repo: &Repo, cache: &Cache, id: gix::ObjectId) -> CommitClassification {
        let sha = id.to_string();
        let gh = self.settings.kind == "github";
        let online = gh || self.settings.kind == "jira";
        let project = if gh {
            self.project(repo)
        } else {
            String::new()
        };
        let scope = self.scope(repo);
        let old = cache.classification(&sha, &scope);
        if let Some((v, fresh)) = &old
            && (!online
                || (*fresh
                    && v.tasks.iter().all(|t| {
                        t.title.is_empty()
                            || cache
                                .task(&scope, t.key.as_str())
                                .is_some_and(|(_, fresh, _)| fresh)
                    })))
        {
            return v.clone();
        }
        let unknown = || CommitClassification {
            commit_type: CommitType::Unknown,
            confidence: Confidence::Low,
            tasks: vec![],
            warnings: vec![format!("classification_unreadable: {sha}")],
        };
        let (Ok(commit), Ok(parents)) = (repo.gix().find_commit(id), repo.parents(id)) else {
            return unknown();
        };
        let Ok(raw) = commit.message_raw() else {
            return unknown();
        };
        let message = raw.to_string();
        let mut keys = BTreeSet::new();
        let mut branches = Vec::new();
        let mut offline = false;
        for m in self.pattern.find_iter(&message) {
            keys.insert(m.as_str().to_string());
        }
        if gh
            && self
                .pulls(&project, &sha, &mut keys, &mut branches)
                .is_none()
        {
            offline = true;
            if let Some((mut v, _)) = old {
                v.warnings.push("tracker_offline".into());
                return v;
            }
        }
        // The task after "regression from" describes the cause, not the current fix.
        let causes = crate::chains::referenced_tasks(&message);
        keys.retain(|key| !causes.contains(key));
        let mut tasks = Vec::new();
        for key in keys {
            if !online || (gh && !key.contains('#')) {
                tasks.push(placeholder(key));
                continue;
            }
            let cached = cache.task(&scope, &key);
            if let Some((t, true, _)) = cached {
                tasks.push(t);
                continue;
            }
            let task = if gh {
                match self.issue(&project, &key) {
                    Some(github::Reference::Issue(task, evidence)) => Some((task, evidence)),
                    Some(github::Reference::PullRequest) => continue,
                    None => None,
                }
            } else {
                self.jira(&key)
            };
            if let Some((t, evidence)) = task {
                cache.save_task(&scope, &t, &evidence);
                tasks.push(t);
            } else {
                offline = true;
                tasks.push(
                    cached
                        .map(|(t, _, _)| t)
                        .unwrap_or_else(|| placeholder(key)),
                );
            }
        }
        tasks.sort_by_key(|t| {
            !matches!(
                t.kind.to_lowercase().as_str(),
                "bug" | "regression" | "defect" | "incident"
            )
        });
        let signal = classify::strong_signal(repo, id, &parents);
        let mut v = classify::decide(
            &message,
            parents.len() > 1,
            signal.as_ref().ok().copied().flatten(),
            &branches,
            tasks,
        );
        if self.llm && v.commit_type == CommitType::Unknown {
            if let Some(t) = self.local_model(repo, &sha, &message) {
                v.commit_type = t;
            } else {
                v.warnings.push("llm_unavailable".into());
            }
        }
        if signal.is_err() {
            v.confidence = Confidence::Low;
            v.warnings.extend(unknown().warnings);
        }
        if offline {
            v.warnings.push("tracker_offline".into());
        }
        if !offline && signal.is_ok() && !v.warnings.iter().any(|w| w == "llm_unavailable") {
            cache.save_classification(&sha, &scope, &v);
        }
        v
    }
}

#[cfg(test)]
mod evidence_tests {
    use super::Evidence;
    use serde_json::json;

    #[test]
    fn github_and_jira_use_the_same_regression_signal() {
        let github = Evidence::parse(
            &json!({"labels":[{"name":"bug"},{"name":"Regression"}],"created_at":"2024-01-02T00:00:00Z"}),
        );
        let jira = Evidence::parse(
            &json!({"labels":["regression"],"created":"2024-01-02T03:00:00.000+0300",
            "issuelinks":[{"type":{"outward":"causes"},"outwardIssue":{"key":"IOS-200"}}]}),
        );
        assert!(github.regression && jira.regression);
        assert!(github.created.is_some());
        assert_eq!(github.created, jira.created);
        assert_eq!(jira.causes, ["IOS-200"]);
        assert!(jira.caused_by.is_empty());
    }
}
