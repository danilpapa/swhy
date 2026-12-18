//! Candidate revisions for git blame. Every changed path has to pass;
//! additions, mode changes, merges and unsupported languages are excluded.
use super::repo::{GitError, Repo};
use crate::{
    model::Lang,
    parse::{canon, lang_for_path},
};
use gix::{ObjectId, object::tree::diff::ChangeDetached};
use std::collections::BTreeSet;

pub(crate) fn formatting(lang: Lang, before: &[u8], after: &[u8]) -> bool {
    if std::str::from_utf8(before).is_err() || std::str::from_utf8(after).is_err() {
        return false;
    }
    if lang != Lang::Swift {
        return canon::tokens(lang, before, 0..before.len())
            .iter()
            .map(|t| t.text(before))
            .eq(canon::tokens(lang, after, 0..after.len())
                .iter()
                .map(|t| t.text(after)));
    }
    let a = canon::tree(before);
    let b = canon::tree(after);
    !a.root_node().has_error()
        && !b.root_node().has_error()
        && canon::swift_tokens(a.root_node(), before) == canon::swift_tokens(b.root_node(), after)
        && canon::Form::new(before).render(a.root_node())
            == canon::Form::new(after).render(b.root_node())
}

/// Full, sorted object names reachable from HEAD, one per ignore-file line.
pub fn ignore_revs(repo: &Repo) -> Result<Vec<ObjectId>, GitError> {
    let git = repo.gix();
    let mut pending = vec![repo.resolve("HEAD")?];
    let mut visited = BTreeSet::new();
    let mut result = Vec::new();
    while let Some(commit) = pending.pop() {
        if !visited.insert(commit) {
            continue;
        }
        let parents = repo.parents(commit)?;
        pending.extend(parents.iter().copied());
        let [parent] = parents.as_slice() else {
            continue;
        };
        let tree = |id: ObjectId| {
            git.find_commit(id)
                .map_err(|e| GitError::Internal(e.to_string()))?
                .tree()
                .map_err(|e| GitError::Internal(e.to_string()))
        };
        let changes = git
            .diff_tree_to_tree(
                &tree(*parent)?,
                &tree(commit)?,
                gix::diff::Options::default().with_rewrites(None),
            )
            .map_err(|e| GitError::Internal(e.to_string()))?;
        let mut pure = !changes.is_empty();
        for change in changes {
            let ChangeDetached::Modification {
                location,
                previous_entry_mode,
                previous_id,
                entry_mode,
                id,
            } = change
            else {
                pure = false;
                break;
            };
            let Some(lang) = lang_for_path(&location.to_string()) else {
                pure = false;
                break;
            };
            if !entry_mode.is_blob()
                || entry_mode != previous_entry_mode
                || !formatting(lang, &repo.blob(previous_id)?, &repo.blob(id)?)
            {
                pure = false;
                break;
            }
        }
        if pure {
            result.push(commit)
        }
    }
    result.sort_unstable();
    Ok(result)
}
