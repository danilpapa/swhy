use super::{Task, TaskKey, Tracker, summary};
use regex::Regex;
use serde_json::json;
use std::collections::BTreeSet;

pub(super) enum Reference {
    Issue(Task, super::Evidence),
    PullRequest,
}

impl Tracker {
    pub(super) fn project(&self, repo: &crate::git::repo::Repo) -> String {
        if !self.settings.repo.is_empty() {
            return self.settings.repo.clone();
        }
        let url = repo
            .gix()
            .config_snapshot()
            .string("remote.origin.url")
            .unwrap_or_default()
            .to_string();
        url.trim_end_matches('/')
            .trim_end_matches(".git")
            .rsplit([':', '/'])
            .take(2)
            .collect::<Vec<_>>()
            .into_iter()
            .rev()
            .collect::<Vec<_>>()
            .join("/")
    }
    pub(super) fn pulls(
        &self,
        project: &str,
        sha: &str,
        keys: &mut BTreeSet<String>,
        branches: &mut Vec<String>,
    ) -> Option<()> {
        let (owner, name) = project.split_once('/')?;
        if [owner, name].iter().any(|s| {
            s.is_empty()
                || !s
                    .chars()
                    .all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.'))
        }) {
            return None;
        }
        let prs = self.request(&format!("/repos/{project}/commits/{sha}/pulls"), None)?;
        let numbers = Regex::new(r"(?:^|[^\w/])(#\d+)\b").unwrap();
        let mut complete = true;
        for pr in prs.as_array()? {
            if let Some(head) = pr["head"]["ref"].as_str() {
                branches.push(head.into());
            }
            for m in self
                .pattern
                .find_iter(pr["title"].as_str().unwrap_or_default())
            {
                keys.insert(m.as_str().into());
            }
            for m in numbers.captures_iter(pr["body"].as_str().unwrap_or_default()) {
                keys.insert(m[1].into());
            }
            let query = "query($owner:String!,$name:String!,$number:Int!){repository(owner:$owner,name:$name){pullRequest(number:$number){closingIssuesReferences(first:100){nodes{number repository{nameWithOwner}}}}}}";
            let payload = json!({"query":query,"variables":{"owner":owner,"name":name,"number":pr["number"]}});
            let result = self.request("/graphql", Some(payload));
            if let Some(nodes) = result
                .as_ref()
                .and_then(|r| {
                    r.pointer("/data/repository/pullRequest/closingIssuesReferences/nodes")
                })
                .and_then(|v| v.as_array())
            {
                for node in nodes {
                    let n = node["number"].as_u64()?;
                    let repo = node["repository"]["nameWithOwner"]
                        .as_str()
                        .unwrap_or(project);
                    keys.insert(if repo.eq_ignore_ascii_case(project) {
                        format!("#{n}")
                    } else {
                        format!("{repo}#{n}")
                    });
                }
            } else {
                complete = false;
            }
        }
        complete.then_some(())
    }

    pub(super) fn issue(&self, project: &str, key: &str) -> Option<Reference> {
        let (prefix, n) = key.split_once('#')?;
        let project = if prefix.is_empty() { project } else { prefix };
        let number = n.parse::<u64>().ok()?;
        let issue = self.request(&format!("/repos/{project}/issues/{number}"), None)?;
        if issue.get("pull_request").is_some() {
            return Some(Reference::PullRequest);
        }
        let title = issue["title"].as_str()?;
        let kind = issue["labels"]
            .as_array()?
            .iter()
            .filter_map(|l| l["name"].as_str())
            .find(|s| matches!(s.to_lowercase().as_str(), "bug" | "regression"))
            .unwrap_or("issue");
        Some(Reference::Issue(
            Task {
                key: TaskKey(key.into()),
                title: title.into(),
                kind: kind.into(),
                summary: summary(issue["body"].as_str().unwrap_or_default(), title),
                url: issue["html_url"].as_str().unwrap_or_default().into(),
            },
            super::Evidence::parse(&issue),
        ))
    }
}

impl Tracker {
    /// GitHub is opt-in. A PR can contain commits without any task in the message.
    pub(crate) fn sibling_commits(
        &self,
        repo: &crate::git::repo::Repo,
        fix: gix::ObjectId,
    ) -> Option<BTreeSet<gix::ObjectId>> {
        let mut ids = BTreeSet::new();
        if self.settings.kind != "github" {
            return Some(ids);
        }
        let project = self.project(repo);
        if project.split('/').count() != 2
            || !project
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || matches!(c, '/' | '_' | '-' | '.'))
        {
            return None;
        }
        let prs = self.request(&format!("/repos/{project}/commits/{fix}/pulls"), None)?;
        for pr in prs.as_array()? {
            let number = pr["number"].as_u64()?;
            for page in 1..=3 {
                let commits = self.request(
                    &format!("/repos/{project}/pulls/{number}/commits?per_page=100&page={page}"),
                    None,
                )?;
                for commit in commits.as_array()? {
                    let id = gix::ObjectId::from_hex(commit["sha"].as_str()?.as_bytes()).ok()?;
                    if repo.gix().find_commit(id).is_ok() {
                        ids.insert(id);
                    }
                }
                if commits.as_array()?.len() < 100 {
                    break;
                }
            }
        }
        Some(ids)
    }
}
