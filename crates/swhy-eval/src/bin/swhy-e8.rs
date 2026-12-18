//! E8: offline Bugfix and task-key coverage on the frozen ADR-43 sample.
use serde_json::{Value, json};
use std::{env, error::Error, fs};
use swhy_core::{cache::Cache, git::repo::Repo, model::CommitType, tracker::Tracker};
use swhy_eval::{
    measure::{BUGFIX_KEYWORDS, has_keyword},
    repos, workspace_root,
};

type Result<T> = std::result::Result<T, Box<dyn Error>>;

#[derive(Default)]
struct Matrix {
    tp: u32,
    fp: u32,
    tn: u32,
    missed: u32,
}
impl Matrix {
    fn add(&mut self, truth: bool, guess: bool) {
        match (truth, guess) {
            (true, true) => self.tp += 1,
            (false, true) => self.fp += 1,
            (false, false) => self.tn += 1,
            (true, false) => self.missed += 1,
        }
    }

    fn metrics(&self) -> Value {
        let ratio = |n: u32| (n > 0).then(|| f64::from(self.tp) / f64::from(n));
        json!({"tp":self.tp,"fp":self.fp,"tn":self.tn,"fn":self.missed,
            "precision":ratio(self.tp+self.fp),"recall":ratio(self.tp+self.missed)})
    }
}

fn sample<'a>(labels: &str, log: &'a str, size: usize) -> Result<Vec<(&'a str, &'a str, bool)>> {
    let mut fields = log.split_terminator('\0');
    let mut rows = Vec::new();
    for line in labels.lines() {
        let mut parts = line.splitn(3, '\t');
        let sha = fields.next().ok_or("short git log")?;
        let message = fields.next().ok_or("missing commit message")?;
        if parts.next() != Some(sha) {
            return Err(format!("expected label for {sha}").into());
        }
        let bugfix = match parts.next() {
            Some("Bugfix") => true,
            Some("Other") => false,
            _ => return Err(format!("invalid label for {sha}").into()),
        };
        if parts.next().is_none_or(|s| s.trim().is_empty()) {
            return Err(format!("missing rationale for {sha}").into());
        }
        rows.push((sha, message, bugfix));
    }
    if rows.len() != size || fields.next().is_some() {
        return Err("incomplete sample".into());
    }
    Ok(rows)
}

fn main() -> Result<()> {
    let output = env::args_os().nth(1).ok_or("missing output file")?;
    let pin = repos::Repo::find("Signal-iOS")?;
    let git = pin.open()?;
    let repo = Repo::open(git.repo())?;
    let log = git.text(&[
        "log",
        "--no-merges",
        "-200",
        "-z",
        "--format=%H%x00%B",
        &pin.sha,
    ])?;
    let labels = fs::read_to_string(workspace_root().join("eval/e8.tsv"))?;
    let tracker = Tracker::default();
    let cache = Cache::in_memory()?;
    let mut swhy = Matrix::default();
    let mut keywords = Matrix::default();
    let mut linked = 0;
    let mut predictions = Vec::new();
    for (sha, message, truth) in sample(&labels, &log, 200)? {
        let prediction = tracker.classify(&repo, &cache, repo.resolve(sha)?);
        let baseline = BUGFIX_KEYWORDS.iter().any(|kw| has_keyword(message, kw));
        swhy.add(truth, prediction.commit_type == CommitType::Bugfix);
        keywords.add(truth, baseline);
        if !prediction.tasks.is_empty() {
            linked += 1;
        }
        predictions.push(
            json!({"sha":sha,"expected_bugfix":truth,"keyword_bugfix":baseline,"swhy":prediction}),
        );
    }
    let metrics = json!({"swhy":swhy.metrics(),"keywords":keywords.metrics(),"commits":predictions.len(),
        "linked_commits":linked,"linked_share":f64::from(linked)/predictions.len() as f64});
    let report = json!({"head_sha":env::var("SWHY_EVAL_HEAD")?,"command":"eval/e8.sh",
        "params":{"repo":pin.name,"sha":pin.sha,"labels":"eval/e8.tsv","annotator":"agent",
        "selection":"git log --no-merges -200","network":false,"keywords":BUGFIX_KEYWORDS},
        "metrics":metrics,"predictions":predictions});
    fs::write(
        output,
        format!("{}\n", serde_json::to_string_pretty(&report)?),
    )?;
    println!("{metrics}");
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn metrics_include_missed_bugfixes() {
        let mut matrix = Matrix::default();
        for (truth, guess) in [
            (true, true),
            (false, true),
            (false, false),
            (true, false),
            (true, false),
        ] {
            matrix.add(truth, guess);
        }
        assert_eq!(
            matrix.metrics(),
            json!({"tp":1,"fp":1,"tn":1,"fn":2,"precision":0.5,"recall":1.0/3.0})
        );
    }
    #[test]
    fn require_ordered_complete_labels() {
        let log = "a\0fix\0b\0add\0";
        let valid = "a\tBugfix\tdefect\nb\tOther\tfeature";
        assert_eq!(
            sample(valid, log, 2).unwrap(),
            [("a", "fix", true), ("b", "add", false)]
        );
        assert!(sample(valid, log, 3).is_err());
        assert!(sample(&valid.replace("b\t", "a\t"), log, 2).is_err());
        assert!(sample(&valid.replace("Other", "?"), log, 2).is_err());
    }
}
