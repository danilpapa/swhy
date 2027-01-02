//! Entry point `query(Request) -> Response` shared by the CLI, the MCP server
//! and the app (docs/TZ.md, «Интерфейсы»).
//!
//! E3: the history of a range of lines at text level (v0). The request is
//! checked (repository, path, language, revision, range), the symbols that
//! overlap the lines are read through the `parse` cache table, and the
//! history comes from [`crate::git::walk::line_history`] with the
//! `file_commits` cache table. Nothing is computed before the request.

mod diff;
use std::path::PathBuf;

use crate::{
    cache::{self, Cache},
    git::{
        diff::line_count,
        repo::{GitError, Repo, repo_relative},
        walk::{LineHistory, TextChange, WalkOptions, line_history},
    },
    model::{CommitType, Confidence, EventKind, SymbolKey},
    parse::{self, ParsedFile, Parser},
    response::{
        ErrorCode, ErrorResponse, EventKindOut, EventOut, History, MoveKind, MoveOut, Response,
        SCHEMA, Skipped,
    },
};

/// Where the cache lives.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub enum CacheLocation {
    /// `<git-common-dir>/swhy/cache.sqlite` (docs/TZ.md, «Кеш»).
    #[default]
    Repository,
    /// Only in memory, for this request.
    InMemory,
}

/// A request for the history of lines.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Request {
    /// Directory the request is made from: the repository is found from
    /// here, and a relative `file` is relative to it.
    pub cwd: PathBuf,
    /// The file: relative to `cwd` or absolute; relative to the repository
    /// root in a bare repository.
    pub file: String,
    /// 1-based, inclusive.
    pub lines: (u32, u32),
    /// Start revision, `HEAD` by default.
    pub rev: String,
    pub cache: CacheLocation,
    pub include_diffs: bool,
    pub max_events: usize,
}

impl Request {
    pub fn new(cwd: impl Into<PathBuf>, file: impl Into<String>, lines: (u32, u32)) -> Self {
        Self {
            cwd: cwd.into(),
            file: file.into(),
            lines,
            rev: "HEAD".to_string(),
            cache: CacheLocation::Repository,
            include_diffs: false,
            max_events: usize::MAX,
        }
    }
}

/// A failed request, before it becomes an [`ErrorResponse`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct QueryError {
    pub code: ErrorCode,
    pub message: String,
}

impl QueryError {
    fn new(code: ErrorCode, message: impl Into<String>) -> Self {
        Self {
            code,
            message: message.into(),
        }
    }
}

impl From<GitError> for QueryError {
    fn from(e: GitError) -> Self {
        let code = match e {
            GitError::NotARepo(_) => ErrorCode::NotARepo,
            GitError::BadRevision(_) => ErrorCode::NotTracked,
            GitError::Internal(_) => ErrorCode::Internal,
        };
        Self::new(code, e.to_string())
    }
}

/// Everything a history request found, with full commit ids.
#[derive(Debug, Clone)]
pub struct HistoryOutput {
    /// Path relative to the repository root.
    pub file: String,
    pub history: LineHistory,
    pub symbols: Vec<String>,
    /// Problems that did not stop the request, sorted.
    pub warnings: Vec<String>,
    /// Abbreviations of the start commit and of every commit in the answer.
    pub short: std::collections::BTreeMap<gix::ObjectId, String>,
}

/// Opens the cache of `repo` as `location` says. A cache that cannot be
/// opened is replaced by one in memory, with the reason in `warnings`.
pub fn open_cache(repo: &Repo, location: &CacheLocation, warnings: &mut Vec<String>) -> Cache {
    let opened = match location {
        CacheLocation::Repository => Cache::for_git_common_dir(repo.common_dir()),
        CacheLocation::InMemory => Cache::in_memory(),
    };
    match opened {
        Ok(cache) => cache,
        Err(e) => {
            warnings.push(format!("cache_unavailable: {e}"));
            Cache::in_memory().expect("an in-memory SQLite database opens")
        }
    }
}

/// Keys of the innermost symbols of `file` that overlap lines `a..=b`, in
/// source order.
fn symbols_in(file: &ParsedFile, a: u32, b: u32) -> Vec<String> {
    let overlapping: Vec<&parse::ParsedSymbol> = file
        .symbols
        .iter()
        .filter(|s| s.snapshot.lines.0 <= b && a <= s.snapshot.lines.1)
        .collect();
    let contains = |outer: &parse::ParsedSymbol, inner: &parse::ParsedSymbol| {
        !std::ptr::eq(outer, inner)
            && outer.bytes.0 <= inner.bytes.0
            && inner.bytes.1 <= outer.bytes.1
            && outer.bytes != inner.bytes
    };
    let mut keys: Vec<((u32, u32), String)> = overlapping
        .iter()
        .filter(|s| !overlapping.iter().any(|other| contains(s, other)))
        .map(|s| (s.bytes, s.snapshot.key.0.clone()))
        .collect();
    keys.sort();
    let mut out: Vec<String> = Vec::new();
    for (_, key) in keys {
        if !out.contains(&key) {
            out.push(key);
        }
    }
    out
}

fn load(
    req: &Request,
) -> Result<(Repo, String, gix::ObjectId, crate::git::repo::Blob), QueryError> {
    let repo = Repo::discover(&req.cwd)?;
    let file = match repo.workdir() {
        Some(workdir) => repo_relative(workdir, &req.cwd, &req.file).ok_or_else(|| {
            QueryError::new(ErrorCode::NotTracked, "file is outside the repository")
        })?,
        None => req.file.trim_start_matches("./").to_string(),
    };
    if parse::lang_for_path(&file).is_none() {
        return Err(QueryError::new(
            ErrorCode::UnsupportedLanguage,
            format!("{file}: only Swift (.swift) and Objective-C (.m, .h, .mm) files"),
        ));
    }
    let start = repo.resolve(&req.rev)?;
    let blob = repo.blob_at(&start.to_string(), &file)?.ok_or_else(|| {
        QueryError::new(
            ErrorCode::NotTracked,
            format!("{file} is not in {}", req.rev),
        )
    })?;
    Ok((repo, file, start, blob))
}

fn validate(lines: (u32, u32), n: u32) -> Result<(), QueryError> {
    let (a, b) = lines;
    if a == 0 || b < a || b > n {
        return Err(QueryError::new(
            ErrorCode::BadRange,
            format!("lines {a}-{b}: the file has lines 1-{n}"),
        ));
    }
    Ok(())
}

/// Complete an open-ended range using the committed blob (not the working tree).
pub fn through_eof(req: &mut Request) -> Result<(), QueryError> {
    let (_, _, start, blob) = load(req)?;
    req.rev = start.to_string();
    req.lines.1 = line_count(&blob.data);
    Ok(())
}

/// Grouped E10 output. When the CLI omits the range, use the whole revision.
pub fn protected(req: &Request, whole_file: bool) -> Result<crate::model::Protection, QueryError> {
    let (repo, file, start, blob) = load(req)?;
    let n = line_count(&blob.data);
    if whole_file && n == 0 {
        return Ok(Default::default());
    }
    let lines = if whole_file { (1, n) } else { req.lines };
    validate(lines, n)?;
    let mut warnings = Vec::new();
    let cache = open_cache(&repo, &req.cache, &mut warnings);
    let tracker = crate::tracker::Tracker::for_repo(&repo).unwrap_or_else(|w| {
        warnings.push(w.into());
        Default::default()
    });
    let (parsed, _) = cache::parse_blob(
        &mut Parser::from_env(),
        &cache,
        &blob.oid.to_string(),
        &file,
        &blob.data,
    );
    let mut report =
        crate::protect::analyze(&repo, &cache, &tracker, start, &parsed, &blob.data, lines);
    report.warnings.extend(warnings);
    report.warnings.extend(parsed.warnings);
    report.warnings.sort();
    report.warnings.dedup();
    Ok(report)
}

/// Runs a history request with the given walk options. [`query`] uses the
/// defaults; `eval/` also runs other line diffs.
pub fn run_history(req: &Request, opts: WalkOptions) -> Result<HistoryOutput, QueryError> {
    let (repo, file, start, blob) = load(req)?;
    validate(req.lines, line_count(&blob.data))?;
    let (a, b) = req.lines;
    let mut warnings = Vec::new();
    let cache = open_cache(&repo, &req.cache, &mut warnings);
    let mut parser = Parser::from_env();
    let (parsed, _) = cache::parse_blob(
        &mut parser,
        &cache,
        &blob.oid.to_string(),
        &file,
        &blob.data,
    );
    warnings.extend(parsed.warnings.iter().cloned());
    let symbols = symbols_in(&parsed, a, b);
    let history = line_history(&repo, Some(&cache), start, &file, a, b, opts)?;
    warnings.extend(history.warnings.iter().cloned());
    warnings.sort();
    warnings.dedup();
    let mut short = std::collections::BTreeMap::new();
    for id in std::iter::once(start).chain(history.events.iter().map(|e| e.info.id)) {
        short.entry(id).or_insert_with(|| repo.short_id(id));
    }
    Ok(HistoryOutput {
        file,
        history,
        symbols,
        warnings,
        short,
    })
}

/// `confidence` of an event in the answer: absent when certain.
fn confidence_out(c: Confidence) -> Option<Confidence> {
    match c {
        Confidence::High => None,
        other => Some(other),
    }
}

/// Builds the `compact` answer from a history.
pub fn history_response(out: &HistoryOutput) -> History {
    let short = |id: &gix::ObjectId| out.short[id].clone();
    History {
        schema: SCHEMA.to_string(),
        file: out.file.clone(),
        lines: [out.history.lines.0, out.history.lines.1],
        rev: short(&out.history.start),
        symbols: out.symbols.clone(),
        events: out
            .history
            .events
            .iter()
            .map(|e| EventOut {
                date: e.info.date(),
                commit: short(&e.info.id),
                commit_type: CommitType::Unknown,
                kind: match e.change {
                    TextChange::Introduced => EventKindOut::Introduced,
                    TextChange::Changed => EventKindOut::BodyChanged,
                },
                task: None,
                title: None,
                summary: None,
                lines: e.head_lines.clone(),
                caused: Vec::new(),
                diff: None,
                confidence: confidence_out(e.confidence),
            })
            .collect(),
        moves: out
            .history
            .moves
            .iter()
            .map(|m| MoveOut {
                date: m.info.date(),
                kind: MoveKind::MovedFile,
                from: m.from.clone(),
                to: Some(m.to.clone()),
                confidence: None,
            })
            .collect(),
        protected_lines: Vec::new(),
        skipped: Skipped::default(),
        truncated: None,
        warnings: out.warnings.clone(),
    }
}

/// Extra desktop presentation data kept outside the swhy/1 wire format.
#[derive(Default, serde::Serialize)]
pub struct Details {
    pub followups: Vec<Followup>,
    pub experts: std::collections::BTreeSet<String>,
    pub urls: std::collections::BTreeMap<String, String>,
    pub technical: Vec<TechnicalCommit>,
}

#[derive(serde::Serialize)]
pub struct TechnicalCommit {
    pub commit: String,
    pub date: String,
    pub kind: &'static str,
}

/// A test-backed SZZ candidate is weaker than a tracker-confirmed regression.
#[derive(serde::Serialize)]
pub struct Followup {
    pub from: String,
    pub to: String,
    pub title: String,
    pub test: String,
}

fn followup(
    repo: &Repo,
    cache: &Cache,
    id: gix::ObjectId,
    protected: &[crate::response::ProtectedLineOut],
    fixes: &[String],
) -> Option<Followup> {
    let info = repo.commit_info(id).ok()?;
    if info.parents.len() != 1 || fixes.contains(&id.to_string()) {
        return None;
    }
    let changes = crate::tests::history::changed_tests(repo, id).ok()?;
    if changes.is_empty() {
        return None;
    }
    let mut warnings = vec![];
    let rows = crate::chains::candidates(repo, cache, id, &mut warnings).ok()?;
    if !warnings.is_empty() {
        return None;
    }
    let prior = crate::chains::latest(repo, &rows, None)?;
    let prior_sha = prior.to_string();
    let test = protected
        .iter()
        .zip(fixes)
        .filter(|(_, fix)| **fix == prior_sha)
        .flat_map(|(line, _)| &line.tests)
        .find(|t| {
            changes.iter().any(|(_, _, key)| {
                let Some((_, name)) = t.id.split_once('/') else {
                    return false;
                };
                key.strip_prefix("swift:")
                    .is_some_and(|k| k == name.replace('/', "."))
            })
        })?;
    let title = repo
        .gix()
        .find_commit(id)
        .ok()?
        .message_raw()
        .ok()?
        .to_string()
        .lines()
        .next()?
        .to_owned();
    Some(Followup {
        from: repo.short_id(prior),
        to: repo.short_id(id),
        title,
        test: test.id.clone(),
    })
}

/// Collect the additional fields during the same walk as the compact answer.
pub fn query_with_details(req: &Request) -> (Response, Details) {
    let mut details = Details::default();
    let response = respond(req, None, None, Some(&mut details));
    (response, details)
}

/// History of a range of lines: the one function behind every entry point.
pub fn query(req: &Request) -> Response {
    respond(req, None, None, None)
}

/// Focused view of the same swhy/1 response. Only explicit verification may run code.
pub fn related_tests(req: &Request, verify: bool, limit: usize) -> Response {
    respond(req, Some((verify, limit)), None, None)
}

/// Resolve an unqualified repository-wide key using E2 path/position order.
/// A definition wins over a declaration (e.g. Objective-C header).
pub fn symbol(
    cwd: &std::path::Path,
    key: &str,
    rev: &str,
    include_diffs: bool,
) -> Result<Response, QueryError> {
    let repo = Repo::discover(cwd)?;
    let start = repo.resolve(rev)?;
    let mut warnings = Vec::new();
    let cache = open_cache(&repo, &CacheLocation::Repository, &mut warnings);
    let mut parser = Parser::from_env();
    let (base, n) = key
        .rsplit_once('#')
        .and_then(|(base, n)| Some((base, n.parse::<usize>().ok()?)))
        .unwrap_or((key, 1));
    let mut counts = [0usize; 2];
    let mut found = None;
    'files: for (path, oid) in repo.files(start, "")? {
        if parse::lang_for_path(&path).is_none() {
            continue;
        }
        let data = repo.blob(oid)?;
        let (file, _) = cache::parse_blob(&mut parser, &cache, &oid.to_string(), &path, &data);
        for s in file.symbols.into_iter().filter(|s| s.base_key == base) {
            let count = &mut counts[usize::from(s.decl_only)];
            *count += 1;
            if *count == n {
                found = Some((path.clone(), s.snapshot));
                if !s.decl_only {
                    break 'files;
                }
            }
        }
    }
    let (file, snapshot) = found
        .ok_or_else(|| QueryError::new(ErrorCode::NotTracked, "symbol not found in revision"))?;
    let mut req = Request::new(repo.workdir().unwrap_or(cwd), file, snapshot.lines);
    req.rev = start.to_string();
    req.include_diffs = include_diffs;
    Ok(respond(&req, None, Some((&snapshot.key.0, key)), None))
}

fn respond(
    req: &Request,
    tests: Option<(bool, usize)>,
    symbol: Option<(&str, &str)>,
    details: Option<&mut Details>,
) -> Response {
    match run_history(req, WalkOptions::default()) {
        Ok(mut out) => {
            if let Some((local, _)) = symbol {
                out.symbols = vec![local.into()];
            }
            match symbol_response(req, &out, tests, details) {
                Ok(mut answer) => {
                    if let Some((_, key)) = symbol {
                        answer.symbols = vec![key.into()];
                    }
                    if tests.is_some() {
                        answer.events.clear();
                        answer.moves.clear();
                    }
                    answer.finish(req.max_events);
                    Response::History(answer)
                }
                Err(e) => Response::Error(ErrorResponse::new(e.code, e.message)),
            }
        }
        Err(e) => Response::Error(ErrorResponse::new(e.code, e.message)),
    }
}

/// E4 exposes the history of the innermost symbols selected by the range.
/// The E3 text walk stays available through `run_history` for its baseline.
fn symbol_response(
    req: &Request,
    out: &HistoryOutput,
    tests: Option<(bool, usize)>,
    mut details: Option<&mut Details>,
) -> Result<History, QueryError> {
    let mut answer = history_response(out);
    let repo = Repo::discover(&req.cwd)?;
    let cache = open_cache(&repo, &req.cache, &mut answer.warnings);
    let tracker = crate::tracker::Tracker::for_repo(&repo).unwrap_or_else(|warning| {
        answer.warnings.push(warning.into());
        crate::tracker::Tracker::default()
    });
    let enrich =
        |event: &mut EventOut, id, warnings: &mut Vec<String>, details: Option<&mut Details>| {
            let v = tracker.classify(&repo, &cache, id);
            event.commit_type = v.commit_type;
            if let Some(details) = details {
                if v.commit_type == CommitType::Bugfix
                    && let Ok(info) = repo.commit_info(id)
                {
                    details.experts.insert(info.author);
                }
                for task in &v.tasks {
                    if let Some(url) = tracker.browser_url(task) {
                        details.urls.insert(task.key.0.clone(), url);
                    }
                }
            }
            // An unknown type makes no claim about the certainty of the line walk.
            if v.commit_type != CommitType::Unknown {
                event.confidence = confidence_out(
                    v.confidence
                        .max(event.confidence.unwrap_or(Confidence::High)),
                );
            }
            if let Some(task) = v.tasks.into_iter().next() {
                event.task = Some(task.key.0);
                event.title = (!task.title.is_empty()).then_some(task.title);
                event.summary = (!task.summary.is_empty()).then_some(task.summary);
            }
            warnings.extend(v.warnings);
        };
    if out.symbols.is_empty() || !out.history.warnings.is_empty() {
        for (event, source) in answer.events.iter_mut().zip(&out.history.events) {
            enrich(
                event,
                source.info.id,
                &mut answer.warnings,
                details.as_deref_mut(),
            );
            if out.warnings.iter().any(|w| w.starts_with("parse_error")) {
                event.confidence = Some(Confidence::Low);
            }
            if req.include_diffs {
                let mut selected = diff::Selection::default();
                for &line in &event.lines {
                    selected.add(&source.path, line);
                }
                attach_diff(
                    &repo,
                    source.info.id,
                    &selected,
                    event,
                    &mut answer.warnings,
                );
            }
        }
        answer.warnings.sort();
        answer.warnings.dedup();
        return Ok(answer);
    }
    let start = out.history.start;
    let blob = repo
        .blob_at(&start.to_string(), &out.file)?
        .ok_or_else(|| QueryError::new(ErrorCode::NotTracked, "start file disappeared"))?;
    let (parsed, _) = cache::parse_blob(
        &mut Parser::from_env(),
        &cache,
        &blob.oid.to_string(),
        &out.file,
        &blob.data,
    );
    let report = crate::protect::analyze(
        &repo, &cache, &tracker, start, &parsed, &blob.data, req.lines,
    );
    answer.warnings.extend(report.warnings);
    // swhy/1 has one entry per line. The dedicated command retains ranges.
    let mut protected_fixes = Vec::new();
    for hit in report.protected_lines {
        for line in hit.line..=hit.end {
            protected_fixes.push(hit.introduced_by.clone());
            answer
                .protected_lines
                .push(crate::response::ProtectedLineOut {
                    line,
                    protects: hit.protects.clone(),
                    reason: hit.reason.clone(),
                    broke_before: vec![],
                    tests: vec![],
                });
        }
    }
    if !protected_fixes.is_empty() {
        let context = crate::tests::Context {
            repo: &repo,
            cache: &cache,
            tracker: &tracker,
            start,
            parsed: &parsed,
        };
        if let Err(e) = context.populate(
            &mut answer.protected_lines,
            &mut answer.warnings,
            &protected_fixes,
            tests.and_then(|(verify, limit)| verify.then_some(limit)),
        ) {
            answer.warnings.push(e.to_string());
        }
    }
    if tests.is_some() {
        answer.events.clear();
        answer.moves.clear();
        answer.warnings.sort();
        answer.warnings.dedup();
        return Ok(answer);
    }
    let rank = |kind: EventKindOut| match kind {
        EventKindOut::BodyChanged => 4,
        EventKindOut::SignatureChanged => 3,
        EventKindOut::Renamed => 2,
        EventKindOut::MovedFile | EventKindOut::MovedModule => 1,
        _ => 0,
    };
    let mut selections = std::collections::BTreeMap::<String, diff::Selection>::new();
    let mut events = std::collections::BTreeMap::new();
    let mut moves = Vec::new();
    let mut skipped = std::collections::BTreeMap::new();
    for key in &out.symbols {
        let selected = parsed
            .symbols
            .iter()
            .find(|s| s.snapshot.key.as_str() == key)
            .expect("the selected symbol comes from this parse");
        let selected_lines: Vec<_> = (req.lines.0.max(selected.snapshot.lines.0)
            ..=req.lines.1.min(selected.snapshot.lines.1))
            .collect();
        let history = crate::track::symbol::history(
            &repo,
            start,
            &out.file,
            &SymbolKey(key.clone()),
            Some(&cache),
            crate::track::symbol::Options::default(),
        )?;
        answer.warnings.extend(history.warnings);
        let attribution = crate::track::lines::history(
            &repo,
            start,
            &out.file,
            &selected.snapshot.key,
            req.lines.0..=req.lines.1,
            Some(&cache),
        )
        .map_err(|error| answer.warnings.push(format!("line_attribution: {error}")))
        .ok();
        let mut affected = std::collections::BTreeMap::new();
        for row in attribution.iter().flatten() {
            for version in &row.versions {
                if !version.class.technical() {
                    if req.include_diffs {
                        selections
                            .entry(version.commit.0.clone())
                            .or_default()
                            .add(&version.path, version.line);
                    }
                    affected
                        .entry(version.commit.as_str())
                        .or_insert_with(Vec::new)
                        .push(row.line);
                }
            }
        }
        for event in history.events {
            let id = gix::ObjectId::from_hex(event.commit.0.as_bytes())
                .map_err(|e| QueryError::new(ErrorCode::Internal, e.to_string()))?;
            let confidence = confidence_out(if attribution.is_none() {
                Confidence::Low
            } else {
                event.confidence
            });
            let mut kind = EventKindOut::Introduced;
            for change in &event.kinds {
                match change {
                    EventKind::MovedModule { from_module } => {
                        moves.push(MoveOut {
                            date: event.date.clone(),
                            kind: MoveKind::MovedModule,
                            from: from_module.clone(),
                            to: event.module.clone(),
                            confidence,
                        });
                        kind = EventKindOut::MovedModule;
                    }
                    EventKind::CrossLanguage { from_path, .. } => {
                        moves.push(MoveOut {
                            date: event.date.clone(),
                            kind: MoveKind::CrossLanguage,
                            from: from_path.clone(),
                            to: Some(event.path.clone()),
                            confidence,
                        });
                        kind = EventKindOut::CrossLanguage;
                    }
                    EventKind::MovedFile { from_path } => {
                        moves.push(MoveOut {
                            date: event.date.clone(),
                            kind: MoveKind::MovedFile,
                            from: from_path.clone(),
                            to: Some(event.path.clone()),
                            confidence,
                        });
                        kind = EventKindOut::MovedFile;
                    }
                    EventKind::Renamed { .. } => kind = EventKindOut::Renamed,
                    EventKind::SignatureChanged => kind = EventKindOut::SignatureChanged,
                    EventKind::BodyChanged => kind = EventKindOut::BodyChanged,
                    EventKind::MovedToExtension if event.kinds.len() == 1 => {
                        kind = EventKindOut::SignatureChanged;
                    }
                    _ => {}
                }
            }
            let moving = event.kinds.iter().any(|k| {
                matches!(
                    k,
                    EventKind::MovedFile { .. } | EventKind::MovedModule { .. }
                )
            });
            let technical = event.classification.class.technical()
                || (moving
                    && event.kinds.iter().all(|k| {
                        matches!(
                            k,
                            EventKind::MovedFile { .. }
                                | EventKind::MovedModule { .. }
                                | EventKind::MovedToExtension
                        )
                    }));
            let state = skipped
                .entry(event.commit.0.clone())
                .or_insert((true, false));
            state.1 |= moving;
            if technical && !event.classification.concurrency && event.confidence != Confidence::Low
            {
                continue;
            }
            state.0 = false;
            let lines = if key.starts_with("swift:") && event.key.as_str().starts_with("objc:") {
                Vec::new()
            } else if attribution.is_none()
                || event.confidence == Confidence::Low
                || event.classification.concurrency
            {
                selected_lines.clone()
            } else if let Some(lines) = affected.get(event.commit.as_str()) {
                lines.clone()
            } else if req.lines.0 <= selected.snapshot.lines.0
                && req.lines.1 >= selected.snapshot.lines.1
                && let Some(text) = out.history.events.iter().find(|e| e.info.id == id)
            {
                // A whole-symbol request also includes deletions and
                // the earlier edits to those no-longer-live lines (E3).
                text.head_lines
                    .iter()
                    .copied()
                    .filter(|line| selected_lines.contains(line))
                    .collect()
            } else {
                continue;
            };
            let entry = events
                .entry((event.date.clone(), event.commit.0))
                .or_insert_with(|| EventOut {
                    date: event.date,
                    commit: repo.short_id(id),
                    commit_type: CommitType::Unknown,
                    kind,
                    task: None,
                    title: None,
                    summary: None,
                    lines: Vec::new(),
                    caused: Vec::new(),
                    diff: None,
                    confidence,
                });
            if rank(kind) > rank(entry.kind) {
                entry.kind = kind;
            }
            entry.lines.extend(lines);
            entry.lines.sort_unstable();
            entry.lines.dedup();
            if confidence.is_some() {
                entry.confidence = confidence;
            }
        }
    }
    moves.sort_by(|a, b| (&a.date, &a.from, &a.to).cmp(&(&b.date, &b.from, &b.to)));
    moves.dedup();
    let ids = skipped
        .iter()
        .filter(|(_, (technical, _))| !*technical)
        .filter_map(|(sha, _)| gix::ObjectId::from_hex(sha.as_bytes()).ok());
    let mut degraded_fixes = std::collections::BTreeSet::new();
    let links = crate::chains::links_with_status(
        &repo,
        &cache,
        &tracker,
        ids,
        &mut answer.warnings,
        &mut degraded_fixes,
    );
    if let Some(extra) = details.as_deref_mut()
        && answer
            .protected_lines
            .iter()
            .any(|line| !line.tests.is_empty())
    {
        for (sha, (technical, _)) in &skipped {
            if !technical
                && let Ok(id) = gix::ObjectId::from_hex(sha.as_bytes())
                && !links.iter().any(|link| link.fix_c.as_str() == sha)
                && let Some(candidate) =
                    followup(&repo, &cache, id, &answer.protected_lines, &protected_fixes)
            {
                extra.followups.push(candidate);
            }
        }
    }
    for (line, sha) in answer.protected_lines.iter_mut().zip(protected_fixes) {
        line.broke_before = crate::chains::related(&links, &sha, false);
    }
    for (sha, (technical, moving)) in skipped {
        if technical {
            if let Some(details) = details.as_deref_mut() {
                let id = gix::ObjectId::from_hex(sha.as_bytes())
                    .map_err(|e| QueryError::new(ErrorCode::Internal, e.to_string()))?;
                details.technical.push(TechnicalCommit {
                    commit: repo.short_id(id),
                    date: repo.commit_info(id)?.date(),
                    kind: if moving { "moves" } else { "formatting" },
                });
            }
            // swhy/1 has just two counters. A rename without a path move
            // counts with other technical edits to the source spelling.
            if moving {
                answer.skipped.moves += 1;
            } else {
                answer.skipped.formatting += 1;
            }
        }
    }
    answer.events.clear();
    for ((_, sha), mut event) in events {
        let id = gix::ObjectId::from_hex(sha.as_bytes())
            .map_err(|e| QueryError::new(ErrorCode::Internal, e.to_string()))?;
        enrich(&mut event, id, &mut answer.warnings, details.as_deref_mut());
        if req.include_diffs {
            let selection = selections.remove(&sha).unwrap_or_default();
            attach_diff(&repo, id, &selection, &mut event, &mut answer.warnings);
        }
        if degraded_fixes.contains(&id) {
            event.confidence = Some(Confidence::Low);
        }
        event.caused = crate::chains::related(&links, &sha, true);
        answer.events.push(event);
    }
    if let Some(details) = details {
        details
            .technical
            .sort_by(|a, b| (&a.date, &a.commit).cmp(&(&b.date, &b.commit)));
    }
    answer.moves = moves;
    answer.warnings.sort();
    answer.warnings.dedup();
    Ok(answer)
}

/// What `swhy cache warm` computed.
#[derive(Debug, Clone, Default, PartialEq, Eq, serde::Serialize)]
pub struct WarmReport {
    /// Swift and Objective-C files under the path.
    pub files: usize,
    /// Files parsed now (the others were in the `parse` table).
    pub parsed: usize,
    /// File graphs built now (the others were in the `file_commits` table).
    pub graphs: usize,
    pub warnings: Vec<String>,
}

/// `swhy cache warm <path>`: parses every Swift and Objective-C file under
/// `path` at `rev` and lists the commits of each, through the cache. The
/// only way to compute anything before a request (docs/TZ.md, «Постоянные
/// правила»).
pub fn warm(
    cwd: &std::path::Path,
    path: &str,
    rev: &str,
    location: &CacheLocation,
) -> Result<WarmReport, QueryError> {
    let repo = Repo::discover(cwd)?;
    let prefix = match repo.workdir() {
        Some(workdir) => {
            let canonical =
                |p: &std::path::Path| std::fs::canonicalize(p).unwrap_or_else(|_| p.to_path_buf());
            if canonical(&cwd.join(path)) == canonical(workdir) {
                String::new()
            } else {
                repo_relative(workdir, cwd, path).ok_or_else(|| {
                    QueryError::new(
                        ErrorCode::NotTracked,
                        format!("{path} is outside the repository"),
                    )
                })?
            }
        }
        None => path.trim_start_matches("./").trim_matches('/').to_string(),
    };
    let start = repo.resolve(rev)?;
    let mut report = WarmReport::default();
    let cache = open_cache(&repo, location, &mut report.warnings);
    let mut parser = Parser::from_env();
    let opts = WalkOptions::default();
    for (file, oid) in repo.files(start, &prefix)? {
        if parse::lang_for_path(&file).is_none() {
            continue;
        }
        report.files += 1;
        let data = repo.blob(oid)?;
        let (_, lookup) = cache::parse_blob(&mut parser, &cache, &oid.to_string(), &file, &data);
        if lookup == cache::Lookup::Miss {
            report.parsed += 1;
        }
        let cached = cache
            .get_file_graph(&start.to_string(), &file)
            .unwrap_or(None);
        if cached.is_none() {
            let graph = crate::git::walk::build_graph(
                &repo,
                start,
                &file,
                opts.fastpath,
                &mut report.warnings,
            )?;
            report.warnings.extend(graph.all_warnings());
            if let Err(e) = cache.put_file_graph(&graph) {
                report.warnings.push(format!("cache_unavailable: {e}"));
            }
            report.graphs += 1;
        }
    }
    report.warnings.sort();
    report.warnings.dedup();
    Ok(report)
}

fn attach_diff(
    repo: &Repo,
    id: gix::ObjectId,
    selected: &diff::Selection,
    event: &mut EventOut,
    warnings: &mut Vec<String>,
) {
    match selected.render(repo, id) {
        Ok(diff) => event.diff = Some(diff),
        Err(_) => {
            event.confidence = Some(Confidence::Low);
            warnings.push(format!("diff_unavailable: {}", event.commit));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SRC: &str = "\
final class CardList {
    private var cards: [Card] = []

    func reload() {
        cards = []
    }

    func filter() -> [Card] {
        cards
    }
}
";

    #[test]
    fn symbols_are_the_innermost_ones_that_overlap_the_lines() {
        let file = parse::parse_source("Cards/CardList.swift", SRC.as_bytes());
        // Inside one method.
        assert_eq!(symbols_in(&file, 5, 5), vec!["swift:CardList.reload()"]);
        // Across two methods: both, in source order.
        assert_eq!(
            symbols_in(&file, 5, 9),
            vec!["swift:CardList.reload()", "swift:CardList.filter()"]
        );
        // A blank line between members belongs only to the class.
        assert_eq!(symbols_in(&file, 3, 3), vec!["swift:CardList"]);
        // The property and the method.
        assert_eq!(
            symbols_in(&file, 2, 4),
            vec!["swift:CardList.cards", "swift:CardList.reload()"]
        );
    }
}
