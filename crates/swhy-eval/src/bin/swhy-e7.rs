//! E7: compare last semantic commits, counting missing predictions as misses.
use serde::Deserialize;
use serde_json::json;
use std::{collections::BTreeMap, error::Error, fs, path::Path};
use swhy_core::{cache::Cache, git::repo::Repo, model::SymbolKey, track::lines};
use swhy_eval::{
    gitx::Git,
    oracle::{self, OracleMethod},
    repos, workspace_root,
};
type Result<T> = std::result::Result<T, Box<dyn Error>>;

#[derive(Deserialize)]
struct Label {
    line: u32,
    text: String,
    commit: String,
}
#[derive(Deserialize)]
struct Labels {
    id: String,
    rev: String,
    lines: Vec<Label>,
}

fn body(source: &str, (start, end): (u32, u32)) -> Vec<(u32, &str)> {
    source
        .lines()
        .enumerate()
        .map(|(i, s)| (i as u32 + 1, s))
        .filter(|(i, _)| (start..end).contains(i))
        .skip_while(|(_, s)| !s.contains('{'))
        .skip(1)
        .filter(|(_, s)| {
            s.chars()
                .any(|c| !c.is_whitespace() && !"{}()[]".contains(c))
        })
        .collect()
}

fn validate(m: &OracleMethod, source: &str, labels: &Labels) -> Result<()> {
    if labels.id != m.id
        || labels.rev != m.rev
        || labels.lines.is_empty()
        || !body(source, m.lines)
            .into_iter()
            .eq(labels.lines.iter().map(|l| (l.line, l.text.as_str())))
        || labels.lines.iter().any(|l| {
            !m.history.iter().any(|h| {
                h.commit == l.commit && matches!(h.class.as_str(), "Semantic" | "Introduced")
            })
        })
    {
        return Err(format!("invalid or incomplete labels for {}", m.id).into());
    }
    Ok(())
}

fn blame(git: &Git, m: &OracleMethod) -> Result<BTreeMap<u32, String>> {
    let (a, b) = m.lines;
    let raw = git.text(&[
        "blame",
        "-w",
        "-M",
        "-C",
        "--line-porcelain",
        "-L",
        &format!("{a},{b}"),
        &m.rev,
        "--",
        &m.method.path,
    ])?;
    let commits: BTreeMap<_, _> = raw
        .lines()
        .filter_map(|line| {
            let mut fields = line.split_whitespace();
            let sha = fields.next()?;
            if sha.len() != 40 || !sha.bytes().all(|c| c.is_ascii_hexdigit()) {
                return None;
            }
            Some((fields.nth(1)?.parse::<u32>().ok()?, sha.to_owned()))
        })
        .collect();
    if !(a..=b).all(|n| commits.contains_key(&n)) {
        return Err("incomplete git blame output".into());
    }
    Ok(commits)
}

fn misses(labels: &[Label], predicted: &BTreeMap<u32, String>) -> Vec<u32> {
    labels
        .iter()
        .filter(|l| predicted.get(&l.line) != Some(&l.commit))
        .map(|l| l.line)
        .collect()
}

fn check_head(head: &str) -> Result<()> {
    let root = workspace_root();
    if fixtures::head_sha(&root) != head
        || !fixtures::git(
            &root,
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
    {
        return Err("HEAD changed or source tree dirty".into());
    }
    Ok(())
}

fn main() -> Result<()> {
    let output = std::env::args().nth(1).ok_or("missing output file")?;
    let head = option_env!("SWHY_EVAL_HEAD").ok_or("run eval/e7.sh")?;
    check_head(head)?;
    let dataset = repos::Repo::find("Signal-iOS")?;
    let git = dataset.open()?;
    let repo = Repo::open(&dataset.clone_path())?;
    let start = repo.resolve(&dataset.sha)?;
    let dir = workspace_root().join("eval/oracle");
    let mut methods = Vec::new();
    for m in oracle::load_dir(&dir.join("methods"))?
        .into_iter()
        .filter(|m| m.split == "test")
    {
        if m.rev != dataset.sha || m.repo != dataset.name {
            return Err("wrong E1 revision or project".into());
        }
        let source = git.text(&["show", &format!("{}:{}", m.rev, m.method.path)])?;
        methods.push((body(&source, m.lines).len(), m, source));
    }
    methods.sort_by_key(|(n, m, _)| (std::cmp::Reverse(*n), m.id.clone()));
    let eligible: usize = methods.iter().map(|(n, _, _)| n).sum();
    let mut rows = Vec::new();
    let (mut total, mut correct, mut baseline) = (0, 0, 0);
    for (count, m, source) in methods.iter().take(20) {
        let labels: Labels =
            serde_json::from_slice(&fs::read(dir.join("lines").join(format!("{}.json", m.id)))?)?;
        validate(m, source, &labels)?;
        let git_errors = misses(&labels.lines, &blame(&git, m)?);
        let cache = Cache::in_memory()?;
        let predicted = lines::history(
            &repo,
            start,
            &m.method.path,
            &SymbolKey(m.method.key.clone()),
            m.lines.0..=m.lines.1,
            Some(&cache),
        )?
        .into_iter()
        .map(|x| (x.line, x.origin.0))
        .collect();
        let errors = misses(&labels.lines, &predicted);
        total += count;
        correct += count - errors.len();
        baseline += count - git_errors.len();
        rows.push(json!({"id":m.id,"lines":count,"swhy_misses":errors,"blame_misses":git_errors}));
        eprintln!("{}: {count} lines", m.id);
    }
    if rows.len() != 20 || total == 0 {
        return Err("incomplete cohort".into());
    }
    let accuracy = correct as f64 / total as f64;
    let mut result = swhy_eval::result_for_workspace(
        "eval/e7.sh",
        json!({"revision":dataset.sha,"split":"test","selection":"20 longest bodies, ties by E1 id","baseline":"git blame -w -M -C","threshold":0.85,"annotator":"agent:codex"}),
        json!({"eligible_lines":eligible,"lines":total,"swhy_correct":correct,"swhy_accuracy":accuracy,"blame_correct":baseline,"blame_accuracy":baseline as f64/total as f64,"methods":rows,"pass":accuracy>=0.85}),
    );
    check_head(head)?;
    result.worktree_dirty = false;
    swhy_eval::write_result(Path::new(&output), &result)?;
    if accuracy < 0.85 {
        return Err(format!("accuracy {accuracy} below 0.85").into());
    }
    Ok(())
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn only_body_lines_including_comments() {
        assert_eq!(
            body(
                "func f(\n x:Int\n){\n // note\n\n if x>0 {\n }\n}\nother",
                (1, 8)
            ),
            [(4, " // note"), (6, " if x>0 {")]
        );
    }
    #[test]
    fn missing_and_wrong_predictions_are_misses() {
        let labels = [1, 2, 3].map(|line| Label {
            line,
            text: String::new(),
            commit: "a".into(),
        });
        assert_eq!(
            misses(&labels, &BTreeMap::from([(1, "a".into()), (2, "b".into())])),
            [2, 3]
        );
    }
}
