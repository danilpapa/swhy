use super::{Mode, Weights, select};
use crate::{
    git::repo::GitError,
    model::{Confidence, Lang, SymbolKind},
    parse::{ParsedSymbol, lang_for_path},
    track::{edge::Edge, symbol::Context},
};
use gix::ObjectId;
use std::{
    collections::{BTreeMap, HashSet, VecDeque},
    path::Path,
};

const WINDOW: i64 = 180 * 86400;

#[derive(Default)]
struct Candidates {
    methods: Vec<ParsedSymbol>,
    roots: Vec<ObjectId>,
    by_key: BTreeMap<String, usize>,
}

impl Candidates {
    fn add(&mut self, old: &ParsedSymbol, root: ObjectId) {
        if old.snapshot.kind != SymbolKind::ObjCMethod {
            return;
        }
        // Prefer a definition to its interface, and the version nearest S.
        if let Some(&i) = self.by_key.get(old.snapshot.key.as_str()) {
            if self.methods[i].decl_only && !old.decl_only {
                self.methods[i] = old.clone();
                self.roots[i] = root;
            }
        } else {
            self.by_key
                .insert(old.snapshot.key.0.clone(), self.methods.len());
            self.methods.push(old.clone());
            self.roots.push(root);
        }
    }
    fn best(
        &self,
        current: &ParsedSymbol,
        nsobject: bool,
    ) -> Option<(ObjectId, ParsedSymbol, Confidence)> {
        let (i, c) = select(
            current,
            nsobject,
            &self.methods,
            Mode::Combined,
            Weights::default(),
        )?;
        Some((self.roots[i], self.methods[i].clone(), c))
    }
}

impl Context<'_> {
    pub(in crate::track) fn rewrite(
        &mut self,
        commit: ObjectId,
        parent: ObjectId,
        current: &ParsedSymbol,
    ) -> Result<Option<(ObjectId, ParsedSymbol, Confidence)>, GitError> {
        let repo = self.repo;
        let path = &current.snapshot.path;
        if current.snapshot.lang != Lang::Swift
            || !matches!(current.snapshot.kind, SymbolKind::Method | SymbolKind::Init)
            || self.rules.ignore.generated(repo, commit, path)?
        {
            return Ok(None);
        }
        let file = self.file(commit, path)?;
        let nsobject = super::is_nsobject(current, &file);
        let mut candidates = Candidates::default();
        let paths = repo.files(parent, "")?;
        let mut others = Vec::new();
        let mut coexistence = false;
        // Fast path for A and B. Matching the basename narrows the pool
        // before common selectors such as init can create false ties.
        for (old, _) in paths {
            if lang_for_path(&old) != Some(Lang::ObjC) {
                continue;
            }
            coexistence = true;
            if Path::new(&old).file_stem() != Path::new(path).file_stem() {
                others.push(old);
                continue;
            }
            if !self.rules.ignore.generated(repo, parent, &old)? {
                for s in &self.file(parent, &old)?.symbols {
                    if !self.live(commit, s)? || self.live(self.start, s)? {
                        candidates.add(s, parent);
                    }
                }
            }
        }
        if let Some(hit) = candidates.best(current, nsobject)
            && hit.2 == Confidence::High
        {
            return Ok(Some(hit));
        }
        // A live method may be in a different module or implementation file.
        for path in others {
            if repo.file_entry(self.start, &path)?.is_none()
                || self.rules.ignore.generated(repo, parent, &path)?
            {
                continue;
            }
            for s in &self.file(parent, &path)?.symbols {
                if s.snapshot.kind == SymbolKind::ObjCMethod && self.live(self.start, s)? {
                    candidates.add(s, parent);
                }
            }
        }
        // E5's changed-symbol index catches removals from surviving files.
        // Walk only ancestors of the requested revision. Retain the parent
        // of each deletion so E4 resumes on a tree that contains the method.
        let time = repo.commit_info(commit)?.committer_time;
        let mut queue = VecDeque::from([commit]);
        if coexistence {
            queue.push_back(self.start);
        }
        let mut seen = HashSet::new();
        while let Some(id) = queue.pop_front() {
            if !seen.insert(id) {
                continue;
            }
            let info = repo.commit_info(id)?;
            if info.committer_time < time - WINDOW {
                continue;
            }
            for before in info.parents {
                if id == commit && before != parent {
                    continue;
                }
                queue.push_back(before);
                if info.committer_time > time + WINDOW {
                    continue;
                }
                let index = Edge::build(repo, self.cache, id, before, Lang::ObjC)?;
                if index.removed.symbols.is_empty() {
                    continue;
                }
                let future = if id == commit {
                    false
                } else {
                    match repo.gix().merge_base(id, commit) {
                        Ok(Some(base)) if base == id => false,
                        Ok(Some(base)) if base == commit => true,
                        _ => continue,
                    }
                };
                for old in &index.removed.symbols {
                    if old.snapshot.kind != SymbolKind::ObjCMethod
                        || self
                            .rules
                            .ignore
                            .generated(repo, before, &old.snapshot.path)?
                    {
                        continue;
                    }
                    if self.live(parent, old)? {
                        if !self
                            .rules
                            .ignore
                            .generated(repo, parent, &old.snapshot.path)?
                            && let Some(s) = self
                                .file(parent, &old.snapshot.path)?
                                .symbols
                                .iter()
                                .find(|s| {
                                    s.snapshot.key == old.snapshot.key
                                        && s.decl_only == old.decl_only
                                })
                        {
                            candidates.add(s, parent);
                        }
                    } else if !future {
                        candidates.add(old, before);
                    }
                }
            }
        }
        Ok(candidates.best(current, nsobject))
    }
}
