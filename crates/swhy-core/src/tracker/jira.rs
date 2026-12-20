use super::{Task, TaskKey, Tracker, summary};
use serde_json::Value;

fn text(node: &Value, out: &mut String) {
    if node["type"] == "text" {
        out.push_str(node["text"].as_str().unwrap_or_default());
    }
    if let Some(children) = node["content"].as_array() {
        for child in children {
            text(child, out);
        }
    }
    if node["type"] == "paragraph" {
        out.push(' ');
    }
}

impl Tracker {
    pub(super) fn jira(&self, key: &str) -> Option<(Task, super::Evidence)> {
        if !key
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_'))
        {
            return None;
        }
        let path = if self.settings.api_version == Some(2) {
            format!("/rest/api/2/issue/{key}")
        } else {
            format!(
                "/rest/api/3/issue/{key}?fields=summary,issuetype,status,created,description,issuelinks,labels"
            )
        };
        let body = self.request(&path, None)?;
        let f = &body["fields"];
        let title = f["summary"].as_str()?;
        let mut desc = f["description"].as_str().unwrap_or_default().to_owned();
        text(&f["description"], &mut desc);
        Some((
            Task {
                key: TaskKey(key.to_owned()),
                title: title.into(),
                kind: f["issuetype"]["name"].as_str()?.into(),
                summary: summary(&desc, title),
                url: format!("{}/browse/{key}", self.settings.base_url),
            },
            super::Evidence::parse(f),
        ))
    }
}
