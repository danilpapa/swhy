//! SQLite cache in `<git-common-dir>/swhy/cache.sqlite` (docs/TZ.md, «Кеш»).
//!
//! - `parse` (E2): the parse result of a blob, keyed by the blob OID and
//!   [`PARSER_VERSION`], stored with bincode;
//! - `file_commits` (E3): the history graph of a path — the list of commits
//!   that changed it and their parents — keyed by the start commit, the path
//!   and [`WALK_VERSION`] («список коммитов файла по SHA старта»);
//! - `line_history` (E3): the result of a history request — keyed by the
//!   start commit, the path, the lines, the line diff and [`WALK_VERSION`]
//!   («Всё считается по запросу, результат кешируется»).
//!
//! Commits and blobs are immutable, so entries never go stale; a new version
//! of an algorithm simply stops reading the old rows. Nothing is computed in
//! the background: an entry is written when something is computed on
//! request (or by `swhy cache warm`).

use std::{
    fmt,
    path::{Path, PathBuf},
};

use rusqlite::{Connection, OptionalExtension, params};

use crate::{
    git::walk::{FileGraph, StoredHistory, WALK_VERSION},
    model::{Lang, SymbolHistory},
    parse::{PARSER_VERSION, ParsedFile, Parser},
};

/// Directory of the cache inside the git common dir.
pub const CACHE_DIR: &str = "swhy";
/// File name of the cache.
pub const CACHE_FILE: &str = "cache.sqlite";

/// A cache failure. Callers treat it as a miss: the cache only speeds up.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CacheError(pub String);

impl fmt::Display for CacheError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "cache: {}", self.0)
    }
}

impl std::error::Error for CacheError {}

impl From<rusqlite::Error> for CacheError {
    fn from(e: rusqlite::Error) -> Self {
        CacheError(e.to_string())
    }
}

const SCHEMA: &str = "
CREATE TABLE IF NOT EXISTS test_links (
    anchor TEXT NOT NULL, test_id TEXT NOT NULL, data TEXT NOT NULL, xcode TEXT NOT NULL,
    PRIMARY KEY (anchor, test_id)
) WITHOUT ROWID;
CREATE TABLE IF NOT EXISTS test_discovery (
    scope TEXT PRIMARY KEY, data TEXT NOT NULL
) WITHOUT ROWID;
CREATE TABLE IF NOT EXISTS regressions (sha TEXT PRIMARY KEY, version TEXT NOT NULL, data BLOB NOT NULL) WITHOUT ROWID;
CREATE TABLE IF NOT EXISTS szz (sha TEXT PRIMARY KEY, version TEXT NOT NULL, data BLOB NOT NULL) WITHOUT ROWID;
CREATE TABLE IF NOT EXISTS commit_info (
 sha TEXT NOT NULL, classifier_version INTEGER NOT NULL, scope TEXT NOT NULL,
 data TEXT NOT NULL, fetched INTEGER NOT NULL, PRIMARY KEY (sha,classifier_version,scope)
) WITHOUT ROWID;
CREATE TABLE IF NOT EXISTS tasks (
 scope TEXT NOT NULL, key TEXT NOT NULL, data TEXT NOT NULL, fetched INTEGER NOT NULL,
 PRIMARY KEY (scope,key)
) WITHOUT ROWID;
CREATE TABLE IF NOT EXISTS line_origin (
 start TEXT NOT NULL, path TEXT NOT NULL, anchor BLOB NOT NULL,
 data BLOB NOT NULL, PRIMARY KEY (start, path, anchor)
) WITHOUT ROWID;
CREATE TABLE IF NOT EXISTS symbol_history (
 start TEXT NOT NULL, path TEXT NOT NULL, symbol_key TEXT NOT NULL, algo_version TEXT NOT NULL,
 data BLOB NOT NULL, PRIMARY KEY (start, path, symbol_key, algo_version)
) WITHOUT ROWID;
CREATE TABLE IF NOT EXISTS parse (
    oid            TEXT    NOT NULL,
    lang           TEXT    NOT NULL,
    parser_version INTEGER NOT NULL,
    fallback       INTEGER NOT NULL,
    data           BLOB    NOT NULL,
    PRIMARY KEY (oid, lang, parser_version, fallback)
) WITHOUT ROWID;
CREATE TABLE IF NOT EXISTS file_commits (
    start        TEXT    NOT NULL,
    path         TEXT    NOT NULL,
    walk_version INTEGER NOT NULL,
    data         BLOB    NOT NULL,
    PRIMARY KEY (start, path, walk_version)
) WITHOUT ROWID;
CREATE TABLE IF NOT EXISTS line_history (
    start        TEXT    NOT NULL,
    path         TEXT    NOT NULL,
    first_line   INTEGER NOT NULL,
    last_line    INTEGER NOT NULL,
    line_diff    TEXT    NOT NULL,
    walk_version INTEGER NOT NULL,
    data         BLOB    NOT NULL,
    PRIMARY KEY (start, path, first_line, last_line, line_diff, walk_version)
) WITHOUT ROWID;
";

/// Tables of the cache, for `swhy cache stats`.
pub const TABLES: [&str; 11] = [
    "test_links",
    "test_discovery",
    "regressions",
    "szz",
    "tasks",
    "commit_info",
    "line_origin",
    "parse",
    "file_commits",
    "line_history",
    "symbol_history",
];

/// Path of the cache for a repository: `<git-common-dir>/swhy/cache.sqlite`.
pub fn cache_path(git_common_dir: &Path) -> PathBuf {
    git_common_dir.join(CACHE_DIR).join(CACHE_FILE)
}

/// Open cache database.
pub struct Cache {
    conn: Connection,
}

fn bincode_config() -> bincode::config::Configuration {
    bincode::config::standard()
}

impl Cache {
    pub(crate) fn origins(
        &self,
        start: &str,
        path: &str,
        hash: &[u8],
    ) -> Option<Vec<crate::model::LineHistory>> {
        let bytes: Vec<u8> = self
            .conn
            .query_row(
                "SELECT data FROM line_origin WHERE start=?1 AND path=?2 AND anchor=?3",
                params![start, path, hash],
                |r| r.get(0),
            )
            .ok()?;
        bincode::serde::decode_from_slice(&bytes, bincode_config())
            .ok()
            .map(|(h, _)| h)
    }

    pub(crate) fn save_origins(
        &self,
        start: &str,
        path: &str,
        hash: &[u8],
        rows: &[crate::model::LineHistory],
    ) {
        if let Ok(bytes) = bincode::serde::encode_to_vec(rows, bincode_config()) {
            let _ = self.conn.execute(
                "INSERT OR REPLACE INTO line_origin VALUES (?1,?2,?3,?4)",
                params![start, path, hash, bytes],
            );
        }
    }

    pub fn get_symbol_history(
        &self,
        start: &str,
        path: &str,
        key: &str,
        version: &str,
    ) -> Result<Option<SymbolHistory>, CacheError> {
        let bytes: Option<Vec<u8>> = self.conn.query_row("SELECT data FROM symbol_history WHERE start=?1 AND path=?2 AND symbol_key=?3 AND algo_version=?4", params![start, path, key, version], |r| r.get(0)).optional()?;
        Ok(bytes.and_then(|b| {
            bincode::serde::decode_from_slice(&b, bincode_config())
                .ok()
                .map(|(h, _)| h)
        }))
    }
    pub fn put_symbol_history(
        &self,
        start: &str,
        path: &str,
        key: &str,
        version: &str,
        history: &SymbolHistory,
    ) -> Result<(), CacheError> {
        let bytes = bincode::serde::encode_to_vec(history, bincode_config())
            .map_err(|e| CacheError(e.to_string()))?;
        self.conn.execute(
            "INSERT OR REPLACE INTO symbol_history VALUES (?1,?2,?3,?4,?5)",
            params![start, path, key, version, bytes],
        )?;
        Ok(())
    }

    /// Opens (and creates) the cache file at `path`.
    pub fn open(path: &Path) -> Result<Self, CacheError> {
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir)
                .map_err(|e| CacheError(format!("{}: {e}", dir.display())))?;
        }
        let conn = Connection::open(path)?;
        conn.busy_timeout(std::time::Duration::from_secs(5))?;
        Self::init(conn)
    }

    /// Opens the cache of the repository whose git common dir is given.
    pub fn for_git_common_dir(git_common_dir: &Path) -> Result<Self, CacheError> {
        Self::open(&cache_path(git_common_dir))
    }

    /// A cache that lives only in memory (tests, one-off runs).
    pub fn in_memory() -> Result<Self, CacheError> {
        Self::init(Connection::open_in_memory()?)
    }

    fn init(conn: Connection) -> Result<Self, CacheError> {
        conn.execute_batch(SCHEMA)?;
        Ok(Self { conn })
    }

    /// The cached parse of blob `oid` in `lang`, made by a parser with
    /// (`fallback = true`) or without the SwiftSyntax helper. The path of the
    /// returned file is the path of the first parse; see
    /// [`ParsedFile::set_path`]. An undecodable row is a miss.
    pub fn get_parse(
        &self,
        oid: &str,
        lang: Lang,
        fallback: bool,
    ) -> Result<Option<ParsedFile>, CacheError> {
        let data: Option<Vec<u8>> = self
            .conn
            .query_row(
                "SELECT data FROM parse
                 WHERE oid = ?1 AND lang = ?2 AND parser_version = ?3 AND fallback = ?4",
                params![oid, lang.prefix(), PARSER_VERSION, fallback],
                |row| row.get(0),
            )
            .optional()?;
        Ok(data.and_then(|bytes| {
            bincode::serde::decode_from_slice::<ParsedFile, _>(&bytes, bincode_config())
                .ok()
                .map(|(file, _)| file)
        }))
    }

    /// Stores the parse of blob `oid`.
    pub fn put_parse(
        &self,
        oid: &str,
        fallback: bool,
        file: &ParsedFile,
    ) -> Result<(), CacheError> {
        let bytes = bincode::serde::encode_to_vec(file, bincode_config())
            .map_err(|e| CacheError(e.to_string()))?;
        self.conn.execute(
            "INSERT OR REPLACE INTO parse (oid, lang, parser_version, fallback, data)
             VALUES (?1, ?2, ?3, ?4, ?5)",
            params![oid, file.lang.prefix(), PARSER_VERSION, fallback, bytes],
        )?;
        Ok(())
    }

    /// Number of rows of the `parse` table (all parser versions).
    pub fn parse_rows(&self) -> Result<u64, CacheError> {
        self.rows("parse")
    }

    /// Number of rows of one of [`TABLES`] (all versions).
    pub fn rows(&self, table: &str) -> Result<u64, CacheError> {
        if !TABLES.contains(&table) {
            return Err(CacheError(format!("no table {table}")));
        }
        let n: i64 = self
            .conn
            .query_row(&format!("SELECT COUNT(*) FROM {table}"), [], |row| {
                row.get(0)
            })?;
        Ok(u64::try_from(n).unwrap_or(0))
    }

    /// The cached history graph of `path` from commit `start` (hex). An
    /// undecodable row is a miss.
    pub fn get_file_graph(&self, start: &str, path: &str) -> Result<Option<FileGraph>, CacheError> {
        let data: Option<Vec<u8>> = self
            .conn
            .query_row(
                "SELECT data FROM file_commits
                 WHERE start = ?1 AND path = ?2 AND walk_version = ?3",
                params![start, path, WALK_VERSION],
                |row| row.get(0),
            )
            .optional()?;
        Ok(data.and_then(|bytes| {
            bincode::serde::decode_from_slice::<FileGraph, _>(&bytes, bincode_config())
                .ok()
                .map(|(graph, _)| graph)
        }))
    }

    /// The cached history of lines `first..=last` of `path` from commit
    /// `start` (hex), computed with the line diff `line_diff`.
    pub fn get_line_history(
        &self,
        start: &str,
        path: &str,
        first: u32,
        last: u32,
        line_diff: &str,
    ) -> Result<Option<StoredHistory>, CacheError> {
        let data: Option<Vec<u8>> = self
            .conn
            .query_row(
                "SELECT data FROM line_history
                 WHERE start = ?1 AND path = ?2 AND first_line = ?3 AND last_line = ?4
                   AND line_diff = ?5 AND walk_version = ?6",
                params![start, path, first, last, line_diff, WALK_VERSION],
                |row| row.get(0),
            )
            .optional()?;
        Ok(data.and_then(|bytes| {
            bincode::serde::decode_from_slice::<StoredHistory, _>(&bytes, bincode_config())
                .ok()
                .map(|(history, _)| history)
        }))
    }

    /// Stores the history of lines `first..=last` of `path` from `start`.
    pub fn put_line_history(
        &self,
        start: &str,
        path: &str,
        first: u32,
        last: u32,
        line_diff: &str,
        history: &StoredHistory,
    ) -> Result<(), CacheError> {
        let bytes = bincode::serde::encode_to_vec(history, bincode_config())
            .map_err(|e| CacheError(e.to_string()))?;
        self.conn.execute(
            "INSERT OR REPLACE INTO line_history
                 (start, path, first_line, last_line, line_diff, walk_version, data)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
            params![start, path, first, last, line_diff, WALK_VERSION, bytes],
        )?;
        Ok(())
    }

    /// Stores the history graph of `graph.path` from `graph.start`.
    pub fn put_file_graph(&self, graph: &FileGraph) -> Result<(), CacheError> {
        let bytes = bincode::serde::encode_to_vec(graph, bincode_config())
            .map_err(|e| CacheError(e.to_string()))?;
        self.conn.execute(
            "INSERT OR REPLACE INTO file_commits (start, path, walk_version, data)
             VALUES (?1, ?2, ?3, ?4)",
            params![graph.start, graph.path, WALK_VERSION, bytes],
        )?;
        Ok(())
    }
}

/// Whether [`parse_blob`] answered from the cache.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Lookup {
    Hit,
    Miss,
}

/// Parses blob `oid` with content `src` at `path`, through the `parse`
/// table. A cache failure does not fail the parse: it is reported in the
/// file's warnings and the blob is parsed directly.
pub fn parse_blob(
    parser: &mut Parser,
    cache: &Cache,
    oid: &str,
    path: &str,
    src: &[u8],
) -> (ParsedFile, Lookup) {
    let lang = crate::parse::lang_for_path(path).unwrap_or(Lang::Swift);
    let fallback = parser.fallback().is_some();
    let mut problems = Vec::new();
    match cache.get_parse(oid, lang, fallback) {
        Ok(Some(mut file)) => {
            file.set_path(path);
            return (file, Lookup::Hit);
        }
        Ok(None) => {}
        Err(e) => problems.push(format!("cache_unavailable: {e}")),
    }
    let mut file = parser.parse(path, src);
    if let Err(e) = cache.put_parse(oid, fallback, &file) {
        problems.push(format!("cache_unavailable: {e}"));
    }
    file.warnings.extend(problems);
    (file, Lookup::Miss)
}

impl Cache {
    pub(crate) fn classification(
        &self,
        sha: &str,
        scope: &str,
    ) -> Option<(crate::model::CommitClassification, bool)> {
        let (data,fresh):(String,bool)=self.conn.query_row("SELECT data, fetched > unixepoch()-86400 FROM commit_info WHERE sha=? AND classifier_version=? AND scope=?",params![sha,crate::classify::CLASSIFIER_VERSION,scope],|row|Ok((row.get(0)?,row.get(1)?))).ok()?;
        Some((serde_json::from_str(&data).ok()?, fresh))
    }
    pub(crate) fn save_classification(
        &self,
        sha: &str,
        scope: &str,
        v: &crate::model::CommitClassification,
    ) {
        if let Ok(data) = serde_json::to_string(v) {
            let _ = self.conn.execute(
                "INSERT OR REPLACE INTO commit_info VALUES (?,?,?,?,unixepoch())",
                params![sha, crate::classify::CLASSIFIER_VERSION, scope, data],
            );
        }
    }
    pub(crate) fn task(
        &self,
        scope: &str,
        key: &str,
    ) -> Option<(crate::model::Task, bool, crate::tracker::Evidence)> {
        let (data, fresh): (String, bool) = self
            .conn
            .query_row(
                "SELECT data, fetched > unixepoch()-86400 FROM tasks WHERE scope=? AND key=?",
                params![scope, key],
                |row| Ok((row.get(0)?, row.get(1)?)),
            )
            .ok()?;
        let (task, evidence) = serde_json::from_str(&data).ok()?;
        Some((task, fresh, evidence))
    }
    pub(crate) fn save_task(
        &self,
        scope: &str,
        task: &crate::model::Task,
        evidence: &crate::tracker::Evidence,
    ) {
        if let Ok(data) = serde_json::to_string(&(task, evidence)) {
            let _ = self.conn.execute(
                "INSERT OR REPLACE INTO tasks VALUES (?,?,?,unixepoch())",
                params![scope, task.key.as_str(), data],
            );
        }
    }
}

impl Cache {
    pub(crate) fn candidates(
        &self,
        sha: &str,
        version: &str,
    ) -> Option<Vec<crate::chains::Candidate>> {
        let data: Vec<u8> = self
            .conn
            .query_row(
                "SELECT data FROM szz WHERE sha=? AND version=?",
                params![sha, version],
                |row| row.get(0),
            )
            .ok()?;
        serde_json::from_slice(&data).ok()
    }
    pub(crate) fn save_candidates(
        &self,
        sha: &str,
        version: &str,
        rows: &[crate::chains::Candidate],
    ) {
        if let Ok(data) = serde_json::to_vec(rows) {
            let _ = self.conn.execute(
                "INSERT OR REPLACE INTO szz VALUES (?,?,?)",
                params![sha, version, data],
            );
        }
    }
}

impl Cache {
    pub(crate) fn regressions(
        &self,
        sha: &str,
        version: &str,
    ) -> Option<Vec<crate::model::RegressionLink>> {
        let data: Vec<u8> = self
            .conn
            .query_row(
                "SELECT data FROM regressions WHERE sha=? AND version=?",
                params![sha, version],
                |row| row.get(0),
            )
            .ok()?;
        serde_json::from_slice(&data).ok()
    }

    pub(crate) fn save_regressions(
        &self,
        sha: &str,
        version: &str,
        links: &[crate::model::RegressionLink],
    ) {
        if let Ok(data) = serde_json::to_vec(links) {
            let _ = self.conn.execute(
                "INSERT OR REPLACE INTO regressions VALUES (?,?,?)",
                params![sha, version, data],
            );
        }
    }
}

impl Cache {
    pub(crate) fn discovered(
        &self,
        scope: &str,
    ) -> Option<(Vec<crate::tests::discover::Test>, Vec<String>)> {
        let text: String = self
            .conn
            .query_row(
                "SELECT data FROM test_discovery WHERE scope=?1",
                [scope],
                |r| r.get(0),
            )
            .ok()?;
        serde_json::from_str(&text).ok()
    }
    pub(crate) fn save_discovered(
        &self,
        scope: &str,
        tests: &[crate::tests::discover::Test],
        warnings: &[String],
    ) {
        if !tests.is_empty()
            && let Ok(data) = serde_json::to_string(&(tests, warnings))
        {
            let _ = self.conn.execute(
                "INSERT OR REPLACE INTO test_discovery VALUES (?1,?2)",
                params![scope, data],
            );
        }
    }
    pub(crate) fn test_links(
        &self,
        anchor: &str,
    ) -> Result<Vec<crate::model::TestLink>, CacheError> {
        let mut stmt = self
            .conn
            .prepare("SELECT data FROM test_links WHERE anchor=?1 ORDER BY test_id")?;
        let rows = stmt.query_map([anchor], |r| r.get::<_, String>(0))?;
        let mut links = Vec::new();
        for row in rows {
            if let Ok(link) = serde_json::from_str(&row?) {
                links.push(link);
            }
        }
        Ok(links)
    }
    pub(crate) fn save_test_link(
        &self,
        anchor: &str,
        link: &crate::model::TestLink,
        xcode: &str,
    ) -> Result<(), CacheError> {
        let data = serde_json::to_string(link).map_err(|e| CacheError(e.to_string()))?;
        self.conn.execute(
            "INSERT OR REPLACE INTO test_links VALUES (?1,?2,?3,?4)",
            params![anchor, link.test_id, data, xcode],
        )?;
        Ok(())
    }
    pub(crate) fn remove_test_link(&self, anchor: &str, id: &str) -> Result<(), CacheError> {
        self.conn.execute(
            "DELETE FROM test_links WHERE anchor=?1 AND test_id=?2",
            params![anchor, id],
        )?;
        Ok(())
    }
}
