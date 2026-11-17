//! SQLite cache in `<git-common-dir>/swhy/cache.sqlite` (docs/TZ.md, «Кеш»).
//!
//! E2 fills the table `parse`: the parse result of a blob, keyed by the blob
//! OID and [`PARSER_VERSION`], stored with bincode. Commits and blobs are
//! immutable, so entries never go stale; a new parser version simply stops
//! reading the old rows. Nothing is computed in the background: an entry is
//! written when a blob is parsed on request.

use std::{
    fmt,
    path::{Path, PathBuf},
};

use rusqlite::{Connection, OptionalExtension, params};

use crate::{
    model::Lang,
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
CREATE TABLE IF NOT EXISTS parse (
    oid            TEXT    NOT NULL,
    lang           TEXT    NOT NULL,
    parser_version INTEGER NOT NULL,
    fallback       INTEGER NOT NULL,
    data           BLOB    NOT NULL,
    PRIMARY KEY (oid, lang, parser_version, fallback)
) WITHOUT ROWID;
";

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
        let n: i64 = self
            .conn
            .query_row("SELECT COUNT(*) FROM parse", [], |row| row.get(0))?;
        Ok(u64::try_from(n).unwrap_or(0))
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
