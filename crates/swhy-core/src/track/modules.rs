//! E5 module boundaries in the two historical trees, with local path overrides.
use crate::git::repo::{GitError, Repo};
use gix::ObjectId;
use std::path::Path;

#[derive(Default, serde::Deserialize)]
pub(crate) struct Rules {
    #[serde(default)]
    pub(super) ignore: super::crosslang::generated::Ignore,
    #[serde(default)]
    modules: std::collections::BTreeMap<String, String>,
}

impl Rules {
    pub fn load(repo: &Repo) -> (Self, String) {
        let config = repo
            .workdir()
            .and_then(|d| std::fs::read_to_string(d.join(".swhy.toml")).ok())
            .unwrap_or_default();
        (
            toml::from_str(&config).unwrap_or_default(),
            blake3::hash(config.as_bytes()).to_string(),
        )
    }

    pub fn resolve(
        &self,
        repo: &Repo,
        commit: ObjectId,
        path: &str,
    ) -> Result<Option<String>, GitError> {
        if let Some((_, name)) = self
            .modules
            .iter()
            .filter(|(prefix, _)| Path::new(path).starts_with(prefix.trim_end_matches("/**")))
            .max_by_key(|(prefix, _)| prefix.len())
        {
            return Ok(Some(name.clone()));
        }
        let err = |e: String| GitError::Internal(e);
        for dir in Path::new(path).ancestors().skip(1) {
            let name = dir.file_name().and_then(|n| n.to_str());
            if dir
                .parent()
                .and_then(Path::file_name)
                .is_some_and(|n| n == "Sources" || n == "Tests")
            {
                return Ok(name.map(str::to_owned));
            }
            let tree = if dir.as_os_str().is_empty() {
                repo.gix()
                    .find_commit(commit)
                    .map_err(|e| err(e.to_string()))?
                    .tree()
                    .map_err(|e| err(e.to_string()))?
            } else {
                let Some(entry) = repo.entry(commit, dir.to_str().unwrap())? else {
                    continue;
                };
                repo.gix()
                    .find_tree(entry.oid)
                    .map_err(|e| err(e.to_string()))?
            };
            for entry in tree.iter() {
                let child = entry
                    .map_err(|e| err(e.to_string()))?
                    .filename()
                    .to_string();
                if matches!(child.as_str(), "Package.swift" | "Project.swift")
                    || child.ends_with(".xcodeproj")
                {
                    return Ok(Some(name.unwrap_or(".").to_owned()));
                }
            }
        }
        Ok(None)
    }
}
