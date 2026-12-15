//! Git layer on top of gix (docs/TZ.md, E3).
//!
//! - [`repo`]: opening a repository through `gix::ThreadSafeRepository`,
//!   commits, tree entries, `blob_at(rev, path)`;
//! - [`walk`]: the commits that changed a path (gix walk or the
//!   `git log --full-history` fast path), the new name of a file that
//!   disappeared, and the line-range history v0;
//! - [`diff`]: line mapping through imara-diff hunks;
//! - [`blame`]: blame baselines, filled in at E7.

pub mod blame;
pub mod diff;
pub mod ignore;
pub mod repo;
pub mod walk;
