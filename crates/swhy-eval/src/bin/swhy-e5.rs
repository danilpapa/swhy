//! E5: cold fixture queries and first-parent continuity on the pinned E1 corpus.
use serde_json::{Value, json};
use std::{error::Error, path::Path, time::Instant};
use swhy_core::{
    git::repo::Repo,
    model::{EventKind, SymbolKey},
    parse::{Parser, lang_for_path},
    track::symbol::Tracker,
};
use swhy_eval::{gitx::Git, repos, workspace_root};
type Result<T> = std::result::Result<T, Box<dyn Error>>;

fn giants(log: &str) -> Vec<(&str, usize)> {
    log.split('\x01')
        .filter_map(|block| {
            let mut lines = block.lines();
            let sha = lines.next()?;
            let n = lines.filter(|p| !p.is_empty()).count();
            (n > 1000).then_some((sha, n))
        })
        .collect()
}

fn rate(found: usize, total: usize) -> Option<f64> {
    (total > 0).then(|| found as f64 / total as f64)
}

fn fixture() -> Result<Value> {
    let dir = fixtures::build("fx-modularize");
    let mut times = Vec::new();
    let mut correct = 0;
    for i in 0..20 {
        let path = format!("Sources/M{}/F{i}.swift", i % 12);
        let key = SymbolKey(format!("swift:<global>.value{i}()"));
        let start = Instant::now();
        let repo = Repo::open(&dir)?;
        let head = repo.resolve("HEAD")?;
        let history = Tracker::new(&repo, head, None).history(&path, &key, Default::default())?;
        times.push(start.elapsed().as_secs_f64() * 1000.);
        let sha = head.to_string();
        if let [old, new] = history.events.as_slice()
            && old.path == format!("Sources/Legacy/F{i}.swift")
            && new.path == path
            && new.key == key
            && new.commit.0 == sha
            && new.kinds
                == [
                    EventKind::MovedModule {
                        from_module: "Legacy".into(),
                    },
                    EventKind::BodyChanged,
                ]
        {
            correct += 1;
        }
    }
    let max = times.iter().copied().fold(0., f64::max);
    Ok(
        json!({"head":fixtures::head_sha(&dir),"correct":correct,"cold_ms":times,"max_ms":max,"pass":correct==20 && max<=10000.}),
    )
}

fn continuity(dataset: &repos::Repo) -> Result<Value> {
    let git = Git::open(&dataset.clone_path());
    let repo = Repo::open(git.repo())?;
    // Git quotes control characters in path names in non -z mode.
    let log = git.text(&[
        "log",
        "--first-parent",
        "--diff-merges=first-parent",
        "--no-renames",
        "--name-only",
        "--format=%x01%H",
        &dataset.sha,
    ])?;
    let mut rows = Vec::new();
    let (mut n, mut hits) = (0, 0);
    let mut parser = Parser::from_env();
    for (sha, count) in giants(&log) {
        let commit = repo.resolve(sha)?;
        let Some(&parent) = repo.commit_info(commit)?.parents.first() else {
            continue;
        };
        eprintln!("{} {sha} ({count} paths)", dataset.name);
        let paths = git.text(&[
            "diff",
            "--no-renames",
            "--name-only",
            "-z",
            &parent.to_string(),
            sha,
        ])?;
        let mut tracker = Tracker::new(&repo, commit, None);
        let (mut total, mut found, mut errors) = (0, 0, 0);
        for path in paths
            .split_terminator('\0')
            .filter(|p| lang_for_path(p).is_some())
        {
            let Some(entry) = repo.file_entry(commit, path)? else {
                continue;
            };
            let file = parser.parse(path, &repo.blob(entry.oid)?);
            errors += usize::from(file.has_error);
            for symbol in file.symbols.into_iter().filter(|s| !s.decl_only) {
                total += 1;
                found += usize::from(
                    tracker
                        .crossing(commit, parent, path, &symbol.snapshot.key)?
                        .is_some(),
                );
            }
        }
        n += total;
        hits += found;
        rows.push(json!({"commit":sha,"parent":parent.to_string(),"changed_paths":count,"files_with_parse_errors":errors,"symbols":total,"continued":found,"rate":rate(found,total)}));
    }
    Ok(
        json!({"name":dataset.name,"head":dataset.sha,"commits":rows,"symbols":n,"continued":hits,"rate":rate(hits,n)}),
    )
}

fn clean() -> bool {
    fixtures::git(
        &workspace_root(),
        &[
            "status",
            "--porcelain",
            "--untracked-files=all",
            "--",
            ".",
            ":(exclude)eval/results",
            ":(exclude).codex/agents/*.toml",
        ],
    )
    .is_empty()
}

fn main() -> Result<()> {
    let output = std::env::args().nth(1).ok_or("missing output file")?;
    let head = option_env!("SWHY_EVAL_HEAD").ok_or("run eval/e5.sh")?;
    if !clean() || fixtures::head_sha(&workspace_root()) != head {
        return Err("dirty tree or changed HEAD".into());
    }
    let fx = fixture()?;
    eprintln!("{fx}");
    let real = repos::load()?
        .iter()
        .map(continuity)
        .collect::<Result<Vec<_>>>()?;
    let mut result = swhy_eval::result_for_workspace(
        "eval/e5.sh",
        json!({
            "fixture":"fx-modularize","files":3000,"modules":12,"edited":20,"cache":false,
            "population":"all definitions in changed post-image files, including new symbols; first-parent edges with >1000 paths, no rename detection",
            "success":"tracker found a predecessor on this edge; no identity oracle"
        }),
        json!({"fixture":fx,"repositories":real}),
    );
    result.worktree_dirty = !clean();
    if result.head_sha != head || result.worktree_dirty {
        return Err("source changed during measurement".into());
    }
    swhy_eval::write_result(Path::new(&output), &result)?;
    if fx["pass"] != true {
        return Err("fixture criteria failed".into());
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn threshold_is_strict_and_empty_cohorts_have_no_rate() {
        let log = format!(
            "\x01a\n{}\x01b\n{}\x01c\n",
            "a\n".repeat(1000),
            "b\n".repeat(1001)
        );
        assert_eq!(giants(&log), vec![("b", 1001)]);
        assert_eq!(rate(0, 0), None);
        assert_eq!(rate(3, 4), Some(0.75));
    }
}
