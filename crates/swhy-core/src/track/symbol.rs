//! E4: breadth-first symbol history, comparing every merge parent.
use std::{
    collections::{BTreeMap, BTreeSet, HashMap, HashSet, VecDeque},
    sync::Arc,
};

use gix::ObjectId;

use crate::{
    cache::{Cache, parse_blob},
    git::repo::{GitError, Repo},
    model::{
        ChangeClass, Classification, CommitId, Confidence, EventKind, FileSplit, Lang,
        SignatureChange, SymbolEvent, SymbolHistory, SymbolKey,
    },
    parse::{ParsedFile, ParsedSymbol, Parser},
};

/// Increment on any change of the history algorithm or stored result.
pub const ALGO_VERSION: u32 = 13;
/// Selected by the E4 10x10 train-only commit-F1 grid (25 methods).
/// See eval/results/E4-tune-2026-12-14.json and ADR-35/ADR-36.
pub const T_SAME: f64 = 0.75;
pub const T_OTHER: f64 = 0.90;

#[derive(Debug, Clone, Copy)]
pub struct Options {
    pub same: f64,
    pub other: f64,
}
impl Default for Options {
    fn default() -> Self {
        Self {
            same: T_SAME,
            other: T_OTHER,
        }
    }
}

/// Ordered lexical groups, preserving attribute arguments and typed throws.
pub fn signature_changes(before: &ParsedSymbol, after: &ParsedSymbol) -> Vec<SignatureChange> {
    if before.snapshot.lang != Lang::Swift || after.snapshot.lang != Lang::Swift {
        return Vec::new();
    }
    let mut out = Vec::new();
    let a = &before.signature_text;
    let b = &after.signature_text;
    let labels = |s: &ParsedSymbol| s.base_key.split_once('(').map(|(_, rest)| rest.to_owned());
    if labels(before) != labels(after) {
        out.push(SignatureChange::Labels);
    }
    let group = |s: &str, words: &[&str]| -> Vec<String> {
        let lexical = crate::parse::canon::tokens(before.snapshot.lang, s.as_bytes(), 0..s.len());
        let tokens: Vec<_> = lexical.iter().map(|t| t.text(s.as_bytes())).collect();
        let mut result = Vec::new();
        for (i, token) in tokens.iter().enumerate() {
            if words.contains(token)
                || (words.contains(&"@*") && token.starts_with('@') && *token != "@Sendable")
            {
                let mut value = token.to_string();
                if tokens.get(i + 1) == Some(&"(") {
                    let mut depth = 0;
                    for next in tokens.iter().skip(i + 1) {
                        value.push_str(next);
                        if *next == "(" {
                            depth += 1;
                        }
                        if *next == ")" {
                            depth -= 1;
                            if depth == 0 {
                                break;
                            }
                        }
                    }
                }
                result.push(value);
            }
        }
        result
    };
    for (kind, words) in [
        (
            SignatureChange::Effects,
            vec!["async", "throws", "rethrows"],
        ),
        (SignatureChange::Attributes, vec!["@*"]),
        (
            SignatureChange::Access,
            vec![
                "private",
                "fileprivate",
                "internal",
                "public",
                "open",
                "package",
            ],
        ),
        (
            SignatureChange::Isolation,
            vec![
                "nonisolated",
                "isolated",
                "Sendable",
                "@Sendable",
                "sending",
            ],
        ),
    ] {
        if group(a, &words) != group(b, &words) {
            out.push(kind);
        }
    }
    if !before.in_extension && after.in_extension {
        out.push(SignatureChange::Container);
    }
    out
}

type CrossKey = (ObjectId, ObjectId, Lang);
pub(super) struct Context<'a> {
    pub(super) keep_anchors: bool,
    pub(super) repo: &'a Repo,
    pub(super) start: ObjectId,
    cross_indexes: HashMap<CrossKey, super::edge::Edge>,
    pub(super) rules: super::modules::Rules,
    live_keys: HashMap<(ObjectId, String), HashSet<(SymbolKey, bool)>>,
    changed: HashMap<String, HashSet<ObjectId>>,
    graph_roots: HashMap<String, ObjectId>,
    slow_paths: HashSet<String>,
    path_warnings: HashMap<String, Vec<String>>,
    jumps: HashMap<(ObjectId, String), Vec<ObjectId>>,
    pub(super) cache: Option<&'a Cache>,
    parser: Parser,
    files: HashMap<(ObjectId, String), Arc<ParsedFile>>,
    warnings: BTreeSet<String>,
}
type Match = (
    Option<ParsedSymbol>,
    Vec<EventKind>,
    Vec<SignatureChange>,
    Option<SymbolKey>,
);
impl Context<'_> {
    pub(super) fn predecessor(
        &mut self,
        commit: ObjectId,
        parent: ObjectId,
        current: &ParsedSymbol,
        options: Options,
    ) -> Result<Match, GitError> {
        let repo = self.repo;
        let ctx = self;
        if repo.file_entry(commit, &current.snapshot.path)?
            == repo.file_entry(parent, &current.snapshot.path)?
        {
            return Ok((Some(current.clone()), Vec::new(), Vec::new(), None));
        }
        let before = ctx.file(parent, &current.snapshot.path)?;
        if let Some(old) = before
            .symbols
            .iter()
            .find(|s| s.snapshot.key == current.snapshot.key && s.decl_only == current.decl_only)
        {
            let (kinds, subtypes) = changes(old, current);
            return Ok((Some(old.clone()), kinds, subtypes, None));
        }
        let mut removed = Vec::new();
        for old in &before.symbols {
            if old.snapshot.kind == current.snapshot.kind
                && old.decl_only == current.decl_only
                && !ctx.live(commit, old)?
            {
                removed.push(old.clone());
            }
        }
        let mut found = choose(removed.iter(), current, options.same);
        let mut cross_extraction = None;
        if found.is_none() {
            (found, cross_extraction) = ctx.cross_find(commit, parent, current, options.other)?;
        }
        // Extraction must be checked even when similarity fell below the
        // rename threshold. Require a larger, still-live enclosing body.
        let after = ctx.file(commit, &current.snapshot.path)?;
        let mut extraction = cross_extraction;
        let inner = body_inner(&current.body_text);
        let candidates = before.symbols.iter();
        for old in candidates {
            if old.base_key != current.base_key
                && old.snapshot.kind == current.snapshot.kind
                && old.body_text.len() > current.body_text.len()
                && !inner.is_empty()
                && old.body_text.contains(inner)
            {
                let live = if old.snapshot.path == current.snapshot.path {
                    after.clone()
                } else {
                    ctx.file(commit, &old.snapshot.path)?
                };
                if live.symbols.iter().any(|s| s.base_key == old.base_key) {
                    extraction = Some(old.snapshot.key.clone());
                    break;
                }
            }
        }
        if extraction.is_some() {
            return Ok((None, vec![EventKind::Introduced], Vec::new(), extraction));
        }
        match found {
            Some(old) => {
                let (kinds, subtypes) = changes(&old, current);
                Ok((Some(old), kinds, subtypes, None))
            }
            None => Ok((None, vec![EventKind::Introduced], Vec::new(), None)),
        }
    }
    pub(super) fn advance(
        &mut self,
        start: ObjectId,
        path: &str,
    ) -> Result<Vec<ObjectId>, GitError> {
        if let Some(warnings) = self.path_warnings.get(path) {
            self.warnings.extend(warnings.iter().cloned());
        }
        if self.slow_paths.contains(path) {
            return Ok(vec![start]);
        }
        let lookup = (start, path.to_owned());
        if let Some(next) = self.jumps.get(&lookup) {
            return Ok(next.clone());
        }
        // Old paths first become relevant at the move's parent, often years
        // before the request. Avoid scanning their irrelevant newer history.
        // If a later BFS branch is outside that root, rebuild from the global
        // start; a partial path graph must never hide a sibling branch.
        let outside_scope = self.graph_roots.get(path).is_some_and(|root| {
            *root != self.start && *root != start
                && !matches!(self.repo.gix().merge_base(start, *root), Ok(Some(base)) if base == start)
        });
        if outside_scope {
            self.changed.remove(path);
            self.jumps.retain(|(_, p), _| p != path);
        }
        if !self.changed.contains_key(path) {
            let root = if outside_scope { self.start } else { start };
            let mut warnings = Vec::new();
            let listed = crate::git::walk::path_commits(
                self.repo,
                root,
                path,
                cfg!(feature = "git-cli-fastpath"),
                &mut warnings,
            );
            self.path_warnings.insert(path.to_owned(), warnings.clone());
            self.warnings.extend(warnings);
            let (commits, _) = match listed {
                Ok(list) => list,
                Err(error) => {
                    let warning = format!("revision_unreadable: path graph {path}: {error}");
                    self.path_warnings
                        .entry(path.to_owned())
                        .or_default()
                        .push(warning.clone());
                    self.warnings.insert(warning);
                    self.slow_paths.insert(path.to_owned());
                    // A broken historical tree cannot invalidate a readable
                    // request. Fall back to visiting actual commits/parents.
                    return Ok(vec![start]);
                }
            };
            self.changed
                .insert(path.to_owned(), commits.into_iter().collect());
            self.graph_roots.insert(path.to_owned(), root);
        }
        let changed = &self.changed[path];
        let mut queue = VecDeque::from([start]);
        let mut visited = HashSet::new();
        let mut next = BTreeSet::new();
        while let Some(commit) = queue.pop_front() {
            if !visited.insert(commit) {
                continue;
            }
            if changed.contains(&commit) {
                next.insert(commit);
                continue;
            }
            match self.repo.parents(commit) {
                Ok(parents) if parents.len() > 1 => {
                    next.insert(commit);
                }
                Ok(parents) => queue.extend(parents),
                // Leave unreadable boundaries to the main loop, where a low
                // confidence event and warning are emitted.
                Err(_) => {
                    next.insert(commit);
                }
            }
        }
        let next: Vec<_> = next.into_iter().collect();
        self.jumps.insert(lookup, next.clone());
        Ok(next)
    }

    pub(super) fn file(
        &mut self,
        commit: ObjectId,
        path: &str,
    ) -> Result<Arc<ParsedFile>, GitError> {
        let Some(entry) = self.repo.file_entry(commit, path)? else {
            return Ok(Arc::new(self.parser.parse(path, b"")));
        };
        let cache_key = (entry.oid, path.to_owned());
        if let Some(file) = self.files.get(&cache_key) {
            for warning in &file.warnings {
                self.warnings.insert(format!("{commit}:{path}: {warning}"));
            }
            return Ok(file.clone());
        }
        let bytes = self.repo.blob(entry.oid)?;
        let mut file = match self.cache {
            Some(cache) => {
                parse_blob(
                    &mut self.parser,
                    cache,
                    &entry.oid.to_string(),
                    path,
                    &bytes,
                )
                .0
            }
            None if self.keep_anchors => self.parser.parse(path, &bytes),
            None => self.parser.parse_for_history(path, &bytes),
        };
        for warning in &file.warnings {
            self.warnings.insert(format!("{commit}:{path}: {warning}"));
        }
        // E4 compares symbols, not statement origins. Keep the full E2 parse
        // in SQLite, but avoid retaining unused anchors in the request memo.
        if !self.keep_anchors {
            for symbol in &mut file.symbols {
                symbol.anchors.clear();
            }
        }
        let file = Arc::new(file);
        self.files.insert(cache_key, file.clone());
        Ok(file)
    }

    pub(super) fn live(&mut self, commit: ObjectId, old: &ParsedSymbol) -> Result<bool, GitError> {
        let lookup = (commit, old.snapshot.path.clone());
        if !self.live_keys.contains_key(&lookup) {
            let keys = self
                .file(commit, &old.snapshot.path)?
                .symbols
                .iter()
                .map(|s| (s.snapshot.key.clone(), s.decl_only))
                .collect();
            self.live_keys.insert(lookup.clone(), keys);
        }
        Ok(self.live_keys[&lookup].contains(&(old.snapshot.key.clone(), old.decl_only)))
    }

    fn cross_find(
        &mut self,
        commit: ObjectId,
        parent: ObjectId,
        current: &ParsedSymbol,
        threshold: f64,
    ) -> Result<(Option<ParsedSymbol>, Option<SymbolKey>), GitError> {
        let lookup = (commit, parent, current.snapshot.lang);
        if let std::collections::hash_map::Entry::Vacant(slot) = self.cross_indexes.entry(lookup) {
            slot.insert(super::edge::Edge::build(
                self.repo,
                self.cache,
                commit,
                parent,
                current.snapshot.lang,
            )?);
        }
        let index = &self.cross_indexes[&lookup];
        self.warnings.extend(index.warnings.iter().cloned());
        if let Some(from) = index.pure.get(&current.snapshot.path) {
            let mut old = current.clone();
            old.snapshot.path = from.clone();
            return Ok((Some(old), None));
        }
        let found = index.removed.find(current, threshold);
        let inner = body_inner(&current.body_text);
        let extracted = index
            .live
            .iter()
            .find(|(kind, decl, body, key)| {
                *kind == current.snapshot.kind
                    && *decl == current.decl_only
                    && *key != current.snapshot.key
                    && body.len() > current.body_text.len()
                    && !inner.is_empty()
                    && body.contains(inner)
            })
            .map(|(_, _, _, key)| key.clone());
        Ok((found, extracted))
    }
}
fn internal(e: impl std::fmt::Display) -> GitError {
    GitError::Internal(e.to_string())
}

pub(super) fn choose<'a>(
    symbols: impl Iterator<Item = &'a ParsedSymbol>,
    current: &ParsedSymbol,
    threshold: f64,
) -> Option<ParsedSymbol> {
    best_match(symbols.map(|s| (s, s)), current, threshold).cloned()
}

pub(super) fn best_match<'a, T: Copy>(
    symbols: impl Iterator<Item = (T, &'a ParsedSymbol)>,
    current: &ParsedSymbol,
    threshold: f64,
) -> Option<T> {
    let current_body = comparison_text(current);
    let mut best: Option<(T, f64)> = None;
    for (id, old) in symbols.filter(|(_, s)| {
        s.snapshot.kind == current.snapshot.kind
            && s.snapshot.lang == current.snapshot.lang
            && s.decl_only == current.decl_only
    }) {
        if old.body_text.is_empty() || current.body_text.is_empty() {
            continue;
        }
        let similarity = strsim::jaro_winkler(&comparison_text(old), &current_body);
        if similarity >= threshold && best.is_none_or(|(_, score)| similarity > score) {
            best = Some((id, similarity));
        }
    }
    best.map(|(id, _)| id)
}

/// Compare canonical tokens without inter-token whitespace.
/// Keep literal contents and the E2 token-delimited hashes intact.
fn comparison_text(symbol: &ParsedSymbol) -> String {
    let src = symbol.body_text.as_bytes();
    crate::parse::canon::tokens(symbol.snapshot.lang, src, 0..src.len())
        .iter()
        .map(|token| token.text(src))
        .collect()
}

fn body_inner(body: &str) -> &str {
    body.trim()
        .trim_start_matches('{')
        .trim_end_matches('}')
        .trim()
}

fn changes(old: &ParsedSymbol, current: &ParsedSymbol) -> (Vec<EventKind>, Vec<SignatureChange>) {
    let mut kinds = Vec::new();
    let subtypes = if old.snapshot.signature_hash != current.snapshot.signature_hash
        || (!old.in_extension && current.in_extension)
    {
        signature_changes(old, current)
    } else {
        Vec::new()
    };
    if old.snapshot.path != current.snapshot.path {
        kinds.push(EventKind::MovedFile {
            from_path: old.snapshot.path.clone(),
        });
    }
    if current.snapshot.lang == Lang::Swift && !old.in_extension && current.in_extension {
        kinds.push(EventKind::MovedToExtension);
    }
    if old.snapshot.key != current.snapshot.key {
        let name = |s: &ParsedSymbol| {
            s.base_key
                .rsplit_once('.')
                .map(|(_, name)| name.split('(').next().unwrap_or(name).to_string())
        };
        if old.snapshot.path != current.snapshot.path || name(old) != name(current) {
            kinds.push(EventKind::Renamed {
                from: old.snapshot.key.clone(),
            });
        } else {
            kinds.push(EventKind::SignatureChanged);
        }
    }
    if old.snapshot.signature_hash != current.snapshot.signature_hash
        && !kinds
            .iter()
            .any(|k| matches!(k, EventKind::Renamed { .. } | EventKind::SignatureChanged))
    {
        kinds.push(EventKind::SignatureChanged);
    }
    if old.snapshot.body_hash != current.snapshot.body_hash {
        kinds.push(EventKind::BodyChanged);
    }
    if kinds.is_empty() && old.declaration != current.declaration {
        kinds.push(EventKind::FormatOnly);
    }
    (kinds, subtypes)
}

/// Build a deterministic history from the requested revision. Cache is optional;
/// `None` also disables the blob parse cache for cold measurements.
pub fn history(
    repo: &Repo,
    start: ObjectId,
    path: &str,
    key: &SymbolKey,
    cache: Option<&Cache>,
    options: Options,
) -> Result<SymbolHistory, GitError> {
    if !(0.0..=1.0).contains(&options.same) || !(0.0..=1.0).contains(&options.other) {
        return Err(internal("thresholds must be between zero and one"));
    }
    let cache_key = format!(
        "{}:{}:{}:{}:{}:{}",
        super::modules::Rules::load(repo).1,
        ALGO_VERSION,
        crate::parse::PARSER_VERSION,
        options.same.to_bits(),
        options.other.to_bits(),
        crate::parse::swiftsyntax::discover().is_some(),
    );
    if let Some(cache) = cache
        && let Ok(Some(h)) =
            cache.get_symbol_history(&start.to_string(), path, key.as_str(), &cache_key)
    {
        return Ok(h);
    }
    let mut tracker = Tracker::new(repo, start, cache);
    let h = tracker.history(path, key, options)?;
    if let Some(cache) = cache {
        let _ = cache.put_symbol_history(&start.to_string(), path, key.as_str(), &cache_key, &h);
    }
    Ok(h)
}

/// Reuses on-demand parse results and graph jumps across the training grid.
/// Each production cold measurement constructs a fresh tracker.
pub struct Tracker<'a> {
    pub(super) ctx: Context<'a>,
}
impl<'a> Tracker<'a> {
    pub fn new(repo: &'a Repo, start: ObjectId, cache: Option<&'a Cache>) -> Self {
        let ctx = Context {
            keep_anchors: false,
            repo,
            start,
            cross_indexes: HashMap::new(),
            rules: super::modules::Rules::load(repo).0,
            live_keys: HashMap::new(),
            changed: HashMap::new(),
            graph_roots: HashMap::new(),
            slow_paths: HashSet::new(),
            path_warnings: HashMap::new(),
            jumps: HashMap::new(),
            cache,
            parser: Parser::from_env(),
            files: HashMap::new(),
            warnings: BTreeSet::new(),
        };
        Self { ctx }
    }
    /// Follow one parent edge using the same matching phases as the BFS.
    pub fn crossing(
        &mut self,
        commit: ObjectId,
        parent: ObjectId,
        path: &str,
        key: &SymbolKey,
    ) -> Result<Option<String>, GitError> {
        let file = self.ctx.file(commit, path)?;
        let current = file
            .symbols
            .iter()
            .find(|s| s.snapshot.key == *key)
            .ok_or_else(|| internal("symbol not found"))?;
        Ok(self
            .ctx
            .predecessor(commit, parent, current, Options::default())?
            .0
            .map(|s| s.snapshot.path))
    }
    pub fn history(
        &mut self,
        path: &str,
        key: &SymbolKey,
        options: Options,
    ) -> Result<SymbolHistory, GitError> {
        let ctx = &mut self.ctx;
        ctx.warnings.clear();
        let start = ctx.start;
        let repo = ctx.repo;
        let file = ctx.file(start, path)?;
        let current = file
            .symbols
            .iter()
            .find(|s| s.snapshot.key == *key)
            .cloned()
            .ok_or_else(|| internal(format!("symbol not found: {path}:{key}")))?;
        let mut queue = VecDeque::new();
        for commit in ctx.advance(start, path)? {
            queue.push_back((commit, current.clone()));
        }
        let mut visited = HashSet::new();
        let mut splits = Vec::new();
        let mut events: BTreeMap<String, SymbolEvent> = BTreeMap::new();
        while let Some((commit, current)) = queue.pop_front() {
            if !visited.insert((
                commit,
                current.snapshot.path.clone(),
                current.snapshot.key.clone(),
                current.snapshot.lines,
            )) {
                continue;
            }
            let info = match repo.commit_info(commit) {
                Ok(info) => info,
                Err(e) => {
                    ctx.warnings
                        .insert(format!("revision_unreadable: {commit}: {e}"));
                    continue;
                }
            };
            let mut event = SymbolEvent {
                classification: Classification {
                    class: ChangeClass::FormatOnly,
                    concurrency: false,
                },
                module: None,
                commit: CommitId(commit.to_string()),
                date: info.date(),
                author: info.author,
                path: current.snapshot.path.clone(),
                key: current.snapshot.key.clone(),
                kinds: Vec::new(),
                signature_changes: Vec::new(),
                extracted_from: None,
                confidence: if current.degraded {
                    Confidence::Low
                } else {
                    Confidence::High
                },
            };
            let mut unchanged_parent = false;
            if info.parents.is_empty() {
                event.classification.class = ChangeClass::Semantic;
                event.kinds.push(EventKind::Introduced);
            }
            for parent in info.parents {
                let edge = ctx.predecessor(commit, parent, &current, options);
                match edge {
                    Ok((mut old, mut kinds, subtypes, extraction)) => {
                        let mut resume = parent;
                        if old.is_none() && extraction.is_none() {
                            match ctx.rewrite(commit, parent, &current) {
                                Ok(Some((root, source, confidence))) => {
                                    kinds = vec![EventKind::CrossLanguage {
                                        from: source.snapshot.key.clone(),
                                        from_path: source.snapshot.path.clone(),
                                    }];
                                    if event.confidence != Confidence::Low {
                                        event.confidence = confidence;
                                    }
                                    resume = root;
                                    old = Some(source);
                                }
                                Err(e) => {
                                    event.confidence = Confidence::Low;
                                    ctx.warnings
                                        .insert(format!("cross_language: {commit}: {e}"));
                                }
                                Ok(None) => {}
                            }
                        }
                        if kinds.is_empty() {
                            unchanged_parent = true;
                        } else if let Some(before) = old
                            .as_ref()
                            .filter(|s| s.snapshot.lang == current.snapshot.lang)
                        {
                            let c = crate::classify::symbols(before, &current);
                            if c.class == ChangeClass::Refactoring
                                && before.in_extension == current.in_extension
                                && before.snapshot.body_hash == current.snapshot.body_hash
                                && before.snapshot.signature_hash == current.snapshot.signature_hash
                            {
                                kinds.retain(|k| *k != EventKind::FormatOnly);
                                kinds.push(EventKind::BodyChanged);
                            }
                            event.classification.class = event.classification.class.max(c.class);
                            event.classification.concurrency |= c.concurrency;
                        } else {
                            event.classification.class = ChangeClass::Semantic;
                        }
                        for mut kind in kinds {
                            if let EventKind::MovedFile { from_path } = &kind {
                                let index =
                                    &ctx.cross_indexes[&(commit, parent, current.snapshot.lang)];
                                let pure = index.pure.contains_key(&current.snapshot.path);
                                let into = if pure {
                                    Vec::new()
                                } else {
                                    let source = ctx.file(parent, from_path)?;
                                    ctx.cross_indexes[&(commit, parent, current.snapshot.lang)]
                                        .destinations(&source.symbols, options.other)
                                };
                                if into.len() > 1 && into.contains(&current.snapshot.path) {
                                    splits.push(FileSplit {
                                        commit: event.commit.clone(),
                                        from_path: from_path.clone(),
                                        into,
                                    });
                                } else if let (Ok(Some(from_module)), Ok(Some(to))) = (
                                    ctx.rules.resolve(repo, parent, from_path),
                                    ctx.rules.resolve(repo, commit, &current.snapshot.path),
                                ) && from_module != to
                                {
                                    event.module = Some(to);
                                    kind = EventKind::MovedModule { from_module };
                                }
                            }
                            if !event.kinds.contains(&kind) {
                                event.kinds.push(kind);
                            }
                        }
                        for subtype in subtypes {
                            if !event.signature_changes.contains(&subtype) {
                                event.signature_changes.push(subtype);
                            }
                        }
                        if extraction.is_some() {
                            event.extracted_from = extraction;
                        }
                        if let Some(old) = old {
                            if old.degraded {
                                event.confidence = Confidence::Low;
                            }
                            for next in ctx.advance(resume, &old.snapshot.path)? {
                                queue.push_back((next, old.clone()));
                            }
                        }
                    }
                    Err(e) => {
                        ctx.warnings
                            .insert(format!("revision_unreadable: {parent}: {e}"));
                        event.confidence = Confidence::Low;
                        if event.kinds.is_empty() {
                            event.kinds.push(EventKind::BodyChanged);
                        }
                    }
                }
            }
            if (!unchanged_parent || event.confidence == Confidence::Low) && !event.kinds.is_empty()
            {
                if event.confidence == Confidence::Low {
                    event.classification.class = ChangeClass::Semantic;
                }
                events
                    .entry(commit.to_string())
                    .and_modify(|previous| {
                        previous.classification.class = previous
                            .classification
                            .class
                            .max(event.classification.class);
                        previous.classification.concurrency |= event.classification.concurrency;
                        for kind in &event.kinds {
                            if !previous.kinds.contains(kind) {
                                previous.kinds.push(kind.clone());
                            }
                        }
                        for subtype in &event.signature_changes {
                            if !previous.signature_changes.contains(subtype) {
                                previous.signature_changes.push(*subtype);
                            }
                        }
                        if event.confidence == Confidence::Low {
                            previous.confidence = Confidence::Low;
                        }
                    })
                    .or_insert(event);
            }
        }
        let mut events: Vec<_> = events.into_values().collect();
        events.sort_by(|a, b| (&a.date, &a.commit).cmp(&(&b.date, &b.commit)));
        let h = SymbolHistory {
            splits,
            events,
            warnings: ctx.warnings.iter().cloned().collect(),
        };
        Ok(h)
    }
}

#[cfg(test)]
mod review_tests {
    use super::*;

    #[test]
    fn similarity_uses_text_without_token_separators_or_comments() {
        let a = crate::parse::parse_source("A.swift", b"func a() { return a + 1 /* note */ }")
            .symbols
            .remove(0);
        let b = crate::parse::parse_source("A.swift", b"func b() { return b + 2 }")
            .symbols
            .remove(0);
        assert_eq!(comparison_text(&a), "{a+1}");
        let literal =
            crate::parse::parse_source("A.swift", br#"func a() { return "a b // c" /* note */ }"#)
                .symbols
                .remove(0);
        assert_eq!(comparison_text(&literal), "{\"a b // c\"}");
        let expected = strsim::jaro_winkler("{a+1}", "{b+2}");
        // Separating spaces increase the score; they must not affect matching.
        assert!(strsim::jaro_winkler(&a.body_text, &b.body_text) > expected);
        assert!(choose(std::iter::once(&a), &b, expected + 0.000001).is_none());
        assert_eq!(choose(std::iter::once(&a), &b, expected), Some(a));
    }
}

#[cfg(test)]
mod graph_review_tests {
    use super::*;

    #[test]
    fn scoped_path_graph_matches_full_start_graph_on_both_merge_branches() {
        let repo = Repo::open(&fixtures::build("fx-rename")).unwrap();
        let start = repo.resolve("HEAD").unwrap();
        let mut scoped = Tracker::new(&repo, start, None);
        let mut full = Tracker::new(&repo, start, None);
        let path = "Cards/CardViewModel.swift";
        let mut warnings = Vec::new();
        let (commits, _) =
            crate::git::walk::path_commits(&repo, start, path, true, &mut warnings).unwrap();
        full.ctx
            .changed
            .insert(path.into(), commits.into_iter().collect());
        // First encounter on the extraction branch, then a different branch.
        for rev in ["HEAD~1^2", "HEAD~1^1", "HEAD~1^2~1"] {
            let at = repo.resolve(rev).unwrap();
            assert_eq!(
                scoped.ctx.advance(at, path).unwrap(),
                full.ctx.advance(at, path).unwrap()
            );
        }
        for key in [
            "swift:CardViewModel.load(for:)",
            "swift:CardViewModel.load(id:completion:)",
        ] {
            let key = SymbolKey(key.into());
            assert_eq!(
                scoped.history(path, &key, Options::default()).unwrap(),
                full.history(path, &key, Options::default()).unwrap()
            );
        }
    }
}
