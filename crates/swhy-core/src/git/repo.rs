//! Repository access (docs/TZ.md, E3 step 1): opening through
//! `gix::ThreadSafeRepository`, commits, tree entries and `blob_at(rev, path)`.
//!
//! [`Repo`] keeps the shareable `ThreadSafeRepository` and one thread-local
//! `gix::Repository` made from it with `to_thread_local()` («`Repository` —
//! `Send`, но не `Sync`»). Code that runs on another thread (the MCP server)
//! takes [`Repo::shared`] and builds its own [`Repo::from_shared`].

use std::{
    fmt,
    path::{Path, PathBuf},
};

use gix::ObjectId;

/// Bytes kept in gix's object cache of one [`Repo`]: trees and blobs are
/// read many times along a history.
const OBJECT_CACHE_BYTES: usize = 64 * 1024 * 1024;

/// Shortest abbreviation of a commit in answers, as in the examples of
/// docs/TZ.md («`"commit": "4f2e1aa"`»); longer when ambiguous.
pub const SHORT_ID_LEN: usize = 7;

/// A failure of the git layer.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum GitError {
    /// No repository at or above the directory.
    NotARepo(String),
    /// The revision does not name a commit.
    BadRevision(String),
    /// Reading the object database failed.
    Internal(String),
}

impl fmt::Display for GitError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            GitError::NotARepo(m) => write!(f, "not a git repository: {m}"),
            GitError::BadRevision(m) => write!(f, "bad revision: {m}"),
            GitError::Internal(m) => write!(f, "git: {m}"),
        }
    }
}

impl std::error::Error for GitError {}

fn internal(e: impl fmt::Display) -> GitError {
    GitError::Internal(e.to_string())
}

/// A tree entry at a path.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Entry {
    pub oid: ObjectId,
    pub mode: gix::object::tree::EntryMode,
}

impl Entry {
    /// A file (regular or executable), not a directory, link or submodule.
    pub fn is_file(&self) -> bool {
        self.mode.is_blob()
    }
}

/// A blob read at a path.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Blob {
    pub oid: ObjectId,
    pub data: Vec<u8>,
}

/// What the history needs to know about a commit.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CommitInfo {
    pub id: ObjectId,
    pub parents: Vec<ObjectId>,
    pub author: String,
    /// Seconds since the epoch.
    pub author_time: i64,
    /// Offset of the author's time zone in seconds.
    pub author_offset: i32,
    pub committer_time: i64,
}

impl CommitInfo {
    /// Author date in the author's time zone, `YYYY-MM-DD` (what
    /// `git log --date=short` shows).
    pub fn date(&self) -> String {
        short_date(self.author_time, self.author_offset)
    }
}

/// `YYYY-MM-DD` of a git timestamp in its own time zone.
pub fn short_date(seconds: i64, offset: i32) -> String {
    let local = seconds + i64::from(offset);
    let days = local.div_euclid(86_400);
    let (y, m, d) = civil_from_days(days);
    format!("{y:04}-{m:02}-{d:02}")
}

/// Proleptic Gregorian date of a day number since 1970-01-01 (Howard
/// Hinnant's `civil_from_days`).
fn civil_from_days(z: i64) -> (i64, u32, u32) {
    let z = z + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = u32::try_from(doy - (153 * mp + 2) / 5 + 1).unwrap_or(1);
    let m = u32::try_from(if mp < 10 { mp + 3 } else { mp - 9 }).unwrap_or(1);
    (if m <= 2 { y + 1 } else { y }, m, d)
}

/// An open repository.
pub struct Repo {
    shared: gix::ThreadSafeRepository,
    local: gix::Repository,
}

impl fmt::Debug for Repo {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Repo")
            .field("git_dir", &self.git_dir())
            .finish()
    }
}

impl Repo {
    /// Opens the repository that contains `dir` (searching upwards).
    pub fn discover(dir: &Path) -> Result<Self, GitError> {
        let shared = gix::ThreadSafeRepository::discover(dir)
            .map_err(|e| GitError::NotARepo(format!("{}: {e}", dir.display())))?;
        Ok(Self::from_shared(shared))
    }

    /// Opens the repository at `dir` exactly (a work tree or a git dir).
    pub fn open(dir: &Path) -> Result<Self, GitError> {
        let shared = gix::ThreadSafeRepository::open(dir)
            .map_err(|e| GitError::NotARepo(format!("{}: {e}", dir.display())))?;
        Ok(Self::from_shared(shared))
    }

    /// A repository for this thread from a shared one.
    pub fn from_shared(shared: gix::ThreadSafeRepository) -> Self {
        let mut local = shared.to_thread_local();
        local.object_cache_size_if_unset(OBJECT_CACHE_BYTES);
        Self { shared, local }
    }

    /// The shareable handle, for other threads.
    pub fn shared(&self) -> &gix::ThreadSafeRepository {
        &self.shared
    }

    /// The thread-local gix repository.
    pub fn gix(&self) -> &gix::Repository {
        &self.local
    }

    /// The work tree, `None` for a bare repository.
    pub fn workdir(&self) -> Option<&Path> {
        self.local.workdir()
    }

    /// The git dir of this work tree.
    pub fn git_dir(&self) -> &Path {
        self.local.git_dir()
    }

    /// The git dir shared by all work trees (where the cache lives).
    pub fn common_dir(&self) -> &Path {
        self.local.common_dir()
    }

    /// The commit `rev` names (tags are peeled).
    pub fn resolve(&self, rev: &str) -> Result<ObjectId, GitError> {
        let bad = |e: &dyn fmt::Display| GitError::BadRevision(format!("{rev}: {e}"));
        let id = self.local.rev_parse_single(rev).map_err(|e| bad(&e))?;
        let commit = id
            .object()
            .map_err(|e| bad(&e))?
            .peel_to_commit()
            .map_err(|e| bad(&e))?;
        Ok(commit.id)
    }

    /// Parents of a commit, in order.
    pub fn parents(&self, id: ObjectId) -> Result<Vec<ObjectId>, GitError> {
        let commit = self.local.find_commit(id).map_err(internal)?;
        Ok(commit.parent_ids().map(gix::Id::detach).collect())
    }

    /// Parents, author and times of a commit.
    pub fn commit_info(&self, id: ObjectId) -> Result<CommitInfo, GitError> {
        let commit = self.local.find_commit(id).map_err(internal)?;
        let parents = commit.parent_ids().map(gix::Id::detach).collect();
        let author = commit.author().map_err(internal)?;
        let author_time = author.time().map_err(internal)?;
        let committer_time = commit.time().map_err(internal)?;
        Ok(CommitInfo {
            id,
            parents,
            author: author.name.to_string(),
            author_time: author_time.seconds,
            author_offset: author_time.offset,
            committer_time: committer_time.seconds,
        })
    }

    /// The tree entry at `path` in commit `id`: `tree.lookup_entry_by_path`
    /// (docs/TZ.md, «Подводные камни API»).
    pub fn entry(&self, id: ObjectId, path: &str) -> Result<Option<Entry>, GitError> {
        let tree = self
            .local
            .find_commit(id)
            .map_err(internal)?
            .tree()
            .map_err(internal)?;
        let entry = tree.lookup_entry_by_path(path).map_err(internal)?;
        Ok(entry.map(|e| Entry {
            oid: e.object_id(),
            mode: e.mode(),
        }))
    }

    /// The file at `path` in commit `id`: `None` when there is no file there.
    pub fn file_entry(&self, id: ObjectId, path: &str) -> Result<Option<Entry>, GitError> {
        Ok(self.entry(id, path)?.filter(Entry::is_file))
    }

    /// Content of a blob.
    pub fn blob(&self, oid: ObjectId) -> Result<Vec<u8>, GitError> {
        let mut blob = self.local.find_blob(oid).map_err(internal)?;
        Ok(blob.take_data())
    }

    /// The file `path` at revision `rev`: `commit.tree()?.lookup_entry_by_path(p)?`
    /// → `entry.object()?.data` (docs/TZ.md, «Подводные камни API»).
    /// `Ok(None)` when the revision has no file at that path.
    pub fn blob_at(&self, rev: &str, path: &str) -> Result<Option<Blob>, GitError> {
        let id = self.resolve(rev)?;
        let tree = self
            .local
            .find_commit(id)
            .map_err(internal)?
            .tree()
            .map_err(internal)?;
        let Some(entry) = tree.lookup_entry_by_path(path).map_err(internal)? else {
            return Ok(None);
        };
        if !entry.mode().is_blob() {
            return Ok(None);
        }
        let object = entry.object().map_err(internal)?;
        Ok(Some(Blob {
            oid: object.id,
            data: object.detach().data,
        }))
    }

    /// Files of commit `id` at `prefix` — the file itself or every file under
    /// the directory — as `(path, blob)`, sorted by path. An empty prefix
    /// means the whole tree.
    pub fn files(&self, id: ObjectId, prefix: &str) -> Result<Vec<(String, ObjectId)>, GitError> {
        let tree = self
            .local
            .find_commit(id)
            .map_err(internal)?
            .tree()
            .map_err(internal)?;
        let mut recorder = gix::traverse::tree::Recorder::default();
        tree.traverse()
            .breadthfirst(&mut recorder)
            .map_err(internal)?;
        let prefix = prefix.trim_end_matches('/');
        let mut out: Vec<(String, ObjectId)> = recorder
            .records
            .into_iter()
            .filter(|e| e.mode.is_blob())
            .map(|e| (e.filepath.to_string(), e.oid))
            .filter(|(path, _)| {
                prefix.is_empty()
                    || path == prefix
                    || path
                        .strip_prefix(prefix)
                        .is_some_and(|rest| rest.starts_with('/'))
            })
            .collect();
        out.sort();
        Ok(out)
    }

    /// Shortest unambiguous abbreviation of `id`, at least
    /// [`SHORT_ID_LEN`] hex digits.
    pub fn short_id(&self, id: ObjectId) -> String {
        let fallback = || id.to_hex_with_len(SHORT_ID_LEN).to_string();
        let Ok(candidate) = gix::odb::store::prefix::disambiguate::Candidate::new(id, SHORT_ID_LEN)
        else {
            return fallback();
        };
        match self.local.objects.disambiguate_prefix(candidate) {
            Ok(Some(prefix)) => prefix.to_string(),
            _ => fallback(),
        }
    }
}

/// `path` relative to the work tree, with `/` separators, from a path given
/// on the command line: relative to `cwd` or absolute. `None` when it lies
/// outside the work tree.
pub fn repo_relative(workdir: &Path, cwd: &Path, path: &str) -> Option<String> {
    let canonical = |p: &Path| std::fs::canonicalize(p).unwrap_or_else(|_| p.to_path_buf());
    let workdir = canonical(workdir);
    let joined = canonical(cwd).join(path);
    let mut parts: Vec<std::ffi::OsString> = Vec::new();
    for component in joined.components() {
        match component {
            std::path::Component::ParentDir => {
                parts.pop()?;
            }
            std::path::Component::CurDir => {}
            other => parts.push(other.as_os_str().to_os_string()),
        }
    }
    let normal: PathBuf = parts.iter().collect();
    // The file may be gone from the work tree but present in the revision:
    // canonicalize only its directory.
    let normal = match (normal.parent(), normal.file_name()) {
        (Some(dir), Some(name)) => canonical(dir).join(name),
        _ => normal,
    };
    let rel = normal.strip_prefix(&workdir).ok()?;
    let parts: Vec<&str> = rel
        .components()
        .map(|c| c.as_os_str().to_str())
        .collect::<Option<_>>()?;
    (!parts.is_empty()).then(|| parts.join("/"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dates_in_the_authors_time_zone() {
        assert_eq!(short_date(0, 0), "1970-01-01");
        // 2024-01-10T10:00:00+00:00
        assert_eq!(short_date(1_704_880_800, 0), "2024-01-10");
        // 2024-01-10T23:30:00-08:00 is 2024-01-11 in UTC.
        assert_eq!(short_date(1_704_958_200, -8 * 3600), "2024-01-10");
        assert_eq!(short_date(951_782_400, 0), "2000-02-29");
        assert_eq!(short_date(-86_400, 0), "1969-12-31");
    }

    #[test]
    fn paths_relative_to_the_work_tree() {
        let dir = std::env::temp_dir().join(format!("swhy-relpath-{}", std::process::id()));
        std::fs::create_dir_all(dir.join("A/B")).unwrap();
        assert_eq!(
            repo_relative(&dir, &dir, "A/B/C.swift").as_deref(),
            Some("A/B/C.swift")
        );
        assert_eq!(
            repo_relative(&dir, &dir.join("A/B"), "../C.swift").as_deref(),
            Some("A/C.swift")
        );
        assert_eq!(
            repo_relative(&dir, &dir.join("A"), "./B/./D.m").as_deref(),
            Some("A/B/D.m")
        );
        let abs = dir.join("A/X.swift");
        assert_eq!(
            repo_relative(&dir, Path::new("/"), abs.to_str().unwrap()).as_deref(),
            Some("A/X.swift")
        );
        assert_eq!(repo_relative(&dir.join("A"), &dir, "B.swift"), None);
        assert_eq!(repo_relative(&dir, &dir, "."), None);
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
