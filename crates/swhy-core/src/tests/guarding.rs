//! E12. Revert one historical fix hunk on HEAD and compare repeated runs.

use super::coverage::{Runner, err};
use crate::{
    git::{
        diff::{LineDiff, hunks},
        repo::Repo,
    },
    model::{ChangeClass, TestFramework},
    parse::parse_source,
    track::lines,
};
use std::{
    fs,
    path::{Path, PathBuf},
    process::Command,
    time::{Instant, SystemTime, UNIX_EPOCH},
};

pub struct Candidate {
    pub id: String,
    pub framework: TestFramework,
    pub history: bool,
}
pub struct Outcome {
    pub id: String,
    pub strength: &'static str,
}

fn classify(head: [bool; 3], mutant: [bool; 3], previous: &'static str) -> &'static str {
    if head != [true; 3] {
        "flaky"
    } else if mutant == [false; 3] {
        "guarding"
    } else {
        previous
    }
}

// E7 supplies the corresponding line inside the historical hunk. Only
// replace the contiguous range if *every* line still matches. Never search
// for a nearby string that might belong to a different identical guard.
fn revert(before: &str, fixed: &str, fix_line: u32, head: &str, line: u32) -> Option<String> {
    let offset = fix_line.checked_sub(1)?;
    let hunk = hunks(before.as_bytes(), fixed.as_bytes(), LineDiff::Histogram)
        .into_iter()
        .find(|h| h.after.contains(&offset))?;
    let start = line
        .checked_sub(1)?
        .checked_sub(offset - hunk.after.start)? as usize;
    let end = start + hunk.after.len();
    let lines = |text: &str| {
        text.split_inclusive('\n')
            .map(String::from)
            .collect::<Vec<_>>()
    };
    let mut current = lines(head);
    let old = lines(before);
    let source = lines(fixed);
    let expected = &source[hunk.after.start as usize..hunk.after.end as usize];
    if !expected
        .iter()
        .zip(current.get(start..end)?)
        .all(|(a, b)| a.trim() == b.trim())
    {
        return None;
    }
    current.splice(
        start..end,
        old[hunk.before.start as usize..hunk.before.end as usize]
            .iter()
            .cloned(),
    );
    Some(current.concat())
}

fn mutant(
    repo: &Repo,
    head: gix::ObjectId,
    file: &str,
    line: u32,
    fix: &str,
) -> Result<Option<String>, String> {
    let text = |id: gix::ObjectId, path: &str| -> Result<Option<String>, String> {
        repo.blob_at(&id.to_string(), path)
            .map_err(err)?
            .map(|blob| String::from_utf8(blob.data).map_err(err))
            .transpose()
    };
    let current = text(head, file)?.ok_or("missing source at HEAD")?;
    let parsed = parse_source(file, current.as_bytes());
    let Some(symbol) = parsed
        .symbols
        .iter()
        .filter(|s| s.snapshot.lines.0 <= line && line <= s.snapshot.lines.1)
        .min_by_key(|s| s.bytes.1 - s.bytes.0)
    else {
        return Ok(None);
    };
    let rows = lines::walk(
        repo,
        head,
        file,
        &symbol.snapshot.key,
        line..=line,
        None,
        Some(&[line].into()),
    )
    .map_err(err)?;
    let Some(version) = rows
        .iter()
        .flat_map(|r| &r.versions)
        .find(|v| v.class == ChangeClass::Semantic)
    else {
        return Ok(None);
    };
    let id = repo.resolve(fix).map_err(err)?;
    if version.commit.0.parse::<gix::ObjectId>().ok() != Some(id) {
        return Ok(None);
    }
    let Some(parent) = repo.parents(id).map_err(err)?.first().copied() else {
        return Ok(None);
    };
    let Some(before) = text(parent, &version.path)? else {
        return Ok(None);
    };
    let fixed = text(id, &version.path)?.ok_or("missing source at fix")?;
    Ok(revert(&before, &fixed, version.line, &current, line))
}

struct Worktree<'a> {
    root: &'a Path,
    scratch: PathBuf,
    path: PathBuf,
}

fn git(root: &Path) -> Command {
    let mut cmd = Command::new("git");
    cmd.current_dir(root);
    for var in [
        "GIT_DIR",
        "GIT_WORK_TREE",
        "GIT_INDEX_FILE",
        "GIT_COMMON_DIR",
    ] {
        cmd.env_remove(var);
    }
    cmd
}

impl<'a> Worktree<'a> {
    fn create(root: &'a Path, head: gix::ObjectId) -> Result<Self, String> {
        let nonce = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_err(err)?
            .as_nanos();
        let scratch = std::env::temp_dir()
            .canonicalize()
            .map_err(err)?
            .join(format!("swhy-{}-{nonce}", std::process::id()));
        let mut builder = fs::DirBuilder::new();
        #[cfg(unix)]
        std::os::unix::fs::DirBuilderExt::mode(&mut builder, 0o700);
        builder.create(&scratch).map_err(err)?;
        let path = scratch.join("checkout");
        let tree = Self {
            root,
            scratch,
            path,
        };
        let result = git(root)
            .args(["worktree", "add", "--detach", "--quiet"])
            .arg(&tree.path)
            .arg(head.to_string())
            .output()
            .map_err(err)?;
        if !result.status.success() {
            return Err(String::from_utf8_lossy(&result.stderr).into_owned());
        }
        Ok(tree)
    }
}
impl Drop for Worktree<'_> {
    fn drop(&mut self) {
        let _ = git(self.root)
            .args(["worktree", "remove", "--force"])
            .arg(&self.path)
            .output();
        let _ = fs::remove_dir_all(&self.scratch);
    }
}

fn repeat(
    runner: &mut Runner,
    candidate: &Candidate,
) -> Result<([bool; 3], std::time::Duration), String> {
    let mut values = [false; 3];
    let start = Instant::now();
    for pass in &mut values {
        *pass = runner.run(candidate, None)?.0;
    }
    Ok((values, start.elapsed()))
}

/// Run a user-selected test once, against precisely the displayed revision.
/// Only IDs found in that tree reach the runner. Never execute a command
/// string received from the UI or stored in the test-link cache.
pub fn run_selected(root: &Path, rev: &str, id: &str) -> Result<bool, String> {
    let repo = Repo::open(root).map_err(err)?;
    let commit = repo.resolve(rev).map_err(err)?;
    let (rules, _) = crate::track::modules::Rules::load(&repo);
    let tests = super::discover::discover(&repo, commit, &rules, &mut Vec::new()).map_err(err)?;
    let test = tests
        .into_iter()
        .find(|test| test.id == id)
        .ok_or_else(|| format!("unknown test: {id}"))?;
    let tree = Worktree::create(root, commit)?;
    let mut runner = Runner::new(root, &tree.path, &tree.scratch)?;
    if !runner.build(false)? {
        return Err("test build failed".into());
    }
    let candidate = Candidate {
        id: test.id,
        framework: test.framework,
        history: false,
    };
    runner.run(&candidate, None).map(|(passed, _)| passed)
}

/// All phases share one isolated checkout and build directory. The caller
/// supplies the bounded union of history, name and module candidates.
pub fn verify(
    root: &Path,
    file: &str,
    line: u32,
    fix: &str,
    candidates: &[Candidate],
) -> Result<Vec<Outcome>, String> {
    if candidates.is_empty() {
        return Ok(vec![]);
    }
    let repo = Repo::open(root).map_err(err)?;
    let head = repo.resolve("HEAD").map_err(err)?;
    let mut results: Vec<_> = candidates
        .iter()
        .map(|c| Outcome {
            id: c.id.clone(),
            strength: if c.history { "history" } else { "none" },
        })
        .collect();
    let Some(changed) = mutant(&repo, head, file, line, fix)? else {
        for (c, r) in candidates.iter().zip(&mut results) {
            if c.history {
                r.strength = "stale";
            }
        }
        return Ok(results);
    };
    let tree = Worktree::create(root, head)?;
    let mut runner = Runner::new(root, &tree.path, &tree.scratch)?;
    let path = tree.path.join(file).canonicalize().map_err(err)?;
    if path != tree.path.join(file) || !path.starts_with(&tree.path) {
        return Err("invalid source path".into());
    }
    if !runner.build(true)? {
        return Err("coverage build failed".into());
    }
    let mut selected = vec![];
    for (i, candidate) in candidates.iter().enumerate() {
        let Ok((_, hit)) = runner.run(candidate, Some((&path, line))) else {
            results[i].strength = "unconfirmed";
            continue;
        };
        if hit {
            results[i].strength = "covered"
        }
        if hit || candidate.history {
            selected.push(i)
        }
    }
    if selected.is_empty() {
        return Ok(results);
    }
    if !runner.build(false)? {
        return Err("HEAD build failed".into());
    }
    let mut baseline = vec![];
    for i in selected {
        let Ok((passes, elapsed)) = repeat(&mut runner, &candidates[i]) else {
            results[i].strength = "unconfirmed";
            continue;
        };
        if passes != [true; 3] {
            results[i].strength = "flaky"
        } else {
            baseline.push((i, passes, elapsed))
        }
    }
    if baseline.is_empty() {
        return Ok(results);
    }
    if path.canonicalize().map_err(err)? != path {
        return Err("source replaced during build".into());
    }
    fs::write(path, changed).map_err(err)?;
    let built = runner.build(false)?;
    for (i, passes, elapsed) in baseline {
        if !built {
            results[i].strength = "revert_uncompilable";
            continue;
        }
        let Ok((after, duration)) = repeat(&mut runner, &candidates[i]) else {
            results[i].strength = "unconfirmed";
            continue;
        };
        results[i].strength = classify(passes, after, results[i].strength);
        if candidates[i].history && std::env::var("SWHY_EVAL_TIMINGS").as_deref() == Ok("1") {
            eprintln!(
                "SWHY_GUARDING_SECONDS {}",
                (elapsed + duration).as_secs_f64()
            );
        }
    }
    Ok(results)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn only_selected_hunk_is_reversed() {
        let before = "let x = 1\nfoo()\nbar()\n";
        let fixed = "let x = 2\nfoo()\nguard x > 0 else { return }\nbar()\n";
        let head = "// moved\nlet x = 2\nfoo()\n  guard x > 0 else { return }\nbar()\n";
        assert_eq!(
            revert(before, fixed, 3, head, 4).as_deref(),
            Some("// moved\nlet x = 2\nfoo()\nbar()\n")
        );
        assert_eq!(
            revert(before, fixed, 3, &head.replace("> 0", "> 1"), 4),
            None
        );
    }
    #[test]
    fn only_consistent_failures_prove_guarding() {
        assert_eq!(classify([true; 3], [false; 3], "covered"), "guarding");
        assert_eq!(
            classify([true, true, false], [false; 3], "covered"),
            "flaky"
        );
        assert_eq!(
            classify([true; 3], [false, false, true], "covered"),
            "covered"
        );
    }
}
