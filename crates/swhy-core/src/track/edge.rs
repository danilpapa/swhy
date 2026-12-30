//! Build the two sides once, without git rename detection or file-pair scans.
use super::moves::SymbolIndex;
use crate::{
    cache::Cache,
    git::repo::{GitError, Repo},
    model::{Lang, SymbolKey, SymbolKind},
    parse::{ParsedSymbol, Parser, lang_for_path},
};
use gix::{ObjectId, object::tree::diff::ChangeDetached};
use rayon::prelude::*;
use std::collections::{HashMap, HashSet};

// Canonicalization recursively visits the Swift syntax tree. In particular,
// generated chains encountered while following historical moves can exceed
// the default worker stack. Keep this local to the parser, including in MCP.
static PARSERS: std::sync::LazyLock<Result<rayon::ThreadPool, String>> =
    std::sync::LazyLock::new(|| {
        rayon::ThreadPoolBuilder::new()
            .stack_size(32 * 1024 * 1024)
            .build()
            .map_err(|e| e.to_string())
    });

pub(super) struct Edge {
    pub pure: HashMap<String, String>,
    pub removed: SymbolIndex,
    pub live: Vec<(SymbolKind, bool, String, SymbolKey)>,
    added: SymbolIndex,
    pub warnings: Vec<String>,
}

impl Edge {
    pub fn destinations(&self, old: &[ParsedSymbol], threshold: f64) -> Vec<String> {
        self.added.destinations(old.iter(), threshold)
    }

    pub fn build(
        repo: &Repo,
        cache: Option<&Cache>,
        commit: ObjectId,
        parent: ObjectId,
        lang: Lang,
    ) -> Result<Self, GitError> {
        let git = repo.gix();
        let tree = |id: ObjectId| {
            git.find_commit(id)
                .map_err(|e| GitError::Internal(e.to_string()))?
                .tree()
                .map_err(|e| GitError::Internal(e.to_string()))
        };
        let changes = git
            .diff_tree_to_tree(
                &tree(parent)?,
                &tree(commit)?,
                gix::diff::Options::default().with_rewrites(None),
            )
            .map_err(|e| GitError::Internal(e.to_string()))?;
        let mut deleted = HashMap::<_, Vec<_>>::new();
        let mut additions = Vec::new();
        let mut files = Vec::new();
        for change in changes {
            let (location, old, new) = match change {
                ChangeDetached::Deletion { location, .. } => (location, true, false),
                ChangeDetached::Addition { location, .. } => (location, false, true),
                ChangeDetached::Modification { location, .. } => (location, true, true),
                _ => continue,
            };
            let path = location.to_string();
            if lang_for_path(&path) != Some(lang) {
                continue;
            }
            if old && let Some(entry) = repo.file_entry(parent, &path)? {
                if !new {
                    deleted.entry(entry.oid).or_default().push(path.clone());
                }
                files.push((false, path.clone(), entry.oid));
            }
            if new && let Some(entry) = repo.file_entry(commit, &path)? {
                if !old {
                    additions.push((path.clone(), entry.oid));
                }
                files.push((true, path, entry.oid));
            }
        }
        let mut pure = HashMap::new();
        let mut consumed = HashSet::new();
        for (path, oid) in additions {
            if let Some(from) = deleted.get_mut(&oid).and_then(Vec::pop) {
                consumed.insert(from.clone());
                pure.insert(path, from);
            }
        }
        // Keep tree traversal order for deterministic tie breaks.
        files.retain(|(new, path, _)| {
            if *new {
                !pure.contains_key(path)
            } else {
                !consumed.contains(path)
            }
        });
        let shared = repo.shared();
        let fallback = Parser::from_env().fallback().is_some();
        let full = cache.is_some();
        let mut sides = [Vec::new(), Vec::new()];
        let mut warnings = Vec::new();
        // SQLite stays on the owning thread. Only cache misses enter the parser pool.
        for chunk in files.chunks(256) {
            let mut pending = Vec::new();
            let mut slots = vec![None; chunk.len()];
            for (i, (_, path, oid)) in chunk.iter().enumerate() {
                if let Some(mut file) =
                    cache.and_then(|c| c.get_parse(&oid.to_string(), lang, fallback).ok().flatten())
                {
                    file.set_path(path);
                    slots[i] = Some(file);
                } else {
                    pending.push((i, path, *oid));
                }
            }
            let parsed = PARSERS
                .as_ref()
                .map_err(|e| GitError::Internal(format!("parser pool: {e}")))?
                .install(|| {
                    pending
                        .into_par_iter()
                        .map_init(
                            || (Repo::from_shared(shared.clone()), Parser::from_env()),
                            |(local, parser), (i, path, oid)| {
                                let bytes = local.blob(oid)?;
                                let file = if full {
                                    parser.parse(path, &bytes)
                                } else {
                                    parser.parse_for_history(path, &bytes)
                                };
                                Ok((i, oid, file))
                            },
                        )
                        .collect::<Result<Vec<_>, GitError>>()
                })?;
            for (i, oid, file) in parsed {
                if let Some(cache) = cache {
                    let _ = cache.put_parse(&oid.to_string(), fallback, &file);
                }
                slots[i] = Some(file);
            }
            for ((new, path, oid), file) in chunk.iter().zip(slots) {
                let mut file = file.expect("cache hit or completed parse");
                warnings.extend(file.warnings.iter().map(|w| format!("{oid}:{path}: {w}")));
                for symbol in &mut file.symbols {
                    symbol.anchors.clear();
                }
                sides[*new as usize].extend(file.symbols);
            }
        }
        let [before, after] = sides;
        let id = |s: &ParsedSymbol| (s.snapshot.path.clone(), s.snapshot.key.clone(), s.decl_only);
        let old_ids: HashSet<_> = before.iter().map(id).collect();
        let new_ids: HashSet<_> = after.iter().map(id).collect();
        let (live, removed): (Vec<_>, Vec<_>) =
            before.into_iter().partition(|s| new_ids.contains(&id(s)));
        let added = after
            .into_iter()
            .filter(|s| !old_ids.contains(&id(s)))
            .collect();
        Ok(Self {
            pure,
            removed: SymbolIndex::new(removed),
            added: SymbolIndex::new(added),
            live: live
                .into_iter()
                .map(|s| (s.snapshot.kind, s.decl_only, s.body_text, s.snapshot.key))
                .collect(),
            warnings,
        })
    }
}
