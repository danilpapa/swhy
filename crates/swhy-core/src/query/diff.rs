//! Map HEAD lines through the E7 attribution before reading either blob.
use crate::git::{
    diff::{LineDiff, hunks},
    repo::{GitError, Repo},
};
use std::collections::{BTreeMap, BTreeSet};

#[derive(Default)]
pub(super) struct Selection(BTreeMap<String, BTreeSet<u32>>);

impl Selection {
    pub fn add(&mut self, path: &str, line: u32) {
        self.0.entry(path.into()).or_default().insert(line - 1);
    }

    pub fn render(&self, repo: &Repo, id: gix::ObjectId) -> Result<String, GitError> {
        let mut diff = Vec::new();
        let parent = repo.parents(id)?.first().copied();
        for (path, selected) in &self.0 {
            let Some(after) = repo.blob_at(&id.to_string(), path)? else {
                continue;
            };
            let before = if let Some(p) = parent {
                repo.blob_at(&p.to_string(), path)?
            } else {
                None
            };
            let before = before.as_ref().map_or(&[][..], |b| b.data.as_slice());
            let old = String::from_utf8_lossy(before);
            let new = String::from_utf8_lossy(&after.data);
            let old_lines: Vec<_> = old.lines().collect();
            let new_lines: Vec<_> = new.lines().collect();
            for h in hunks(before, &after.data, LineDiff::Histogram) {
                for &line in selected.range(h.after.clone()) {
                    let prior = h.before.start + (line - h.after.start);
                    if h.before.contains(&prior)
                        && let Some(s) = old_lines.get(prior as usize)
                    {
                        diff.push(format!("-{s}"));
                    }
                    if let Some(s) = new_lines.get(line as usize) {
                        diff.push(format!("+{s}"));
                    }
                    if diff.len() >= 30 {
                        diff.truncate(30);
                        return Ok(diff.join("\n"));
                    }
                }
            }
        }
        Ok(diff.join("\n"))
    }
}
