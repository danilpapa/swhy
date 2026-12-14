//! E4 measurement; no network, no modification of the oracle.
use std::{collections::BTreeSet, path::PathBuf, time::Instant};

use clap::Parser;
use serde::Serialize;
use swhy_core::{
    cache::Cache,
    git::repo::Repo,
    model::SymbolKey,
    track::symbol::{self, Options, Tracker},
};
use swhy_eval::{
    gitx::Git,
    oracle::{self, OracleMethod},
};

#[derive(Parser)]
struct Args {
    #[arg(long, default_value = "evaluate")]
    mode: String,
    #[arg(long)]
    out: PathBuf,
    #[arg(long)]
    training: Option<PathBuf>,
    #[arg(long)]
    expected_head: Option<String>,
    #[arg(long, default_value = "eval/e4.sh")]
    command: String,
}
#[derive(Default, Debug, Clone, Serialize)]
struct Score {
    tp: usize,
    fp: usize,
    fn_: usize,
    precision: f64,
    recall: f64,
    f1: f64,
}
impl Score {
    fn add(&mut self, expected: &BTreeSet<String>, actual: &BTreeSet<String>) {
        self.tp += expected.intersection(actual).count();
        self.fp += actual.difference(expected).count();
        self.fn_ += expected.difference(actual).count();
        self.precision = ratio(self.tp, self.tp + self.fp);
        self.recall = ratio(self.tp, self.tp + self.fn_);
        self.f1 = ratio(2 * self.tp, 2 * self.tp + self.fp + self.fn_);
    }
}
fn ratio(a: usize, b: usize) -> f64 {
    if b == 0 { 0.0 } else { a as f64 / b as f64 }
}
fn expected(method: &OracleMethod) -> BTreeSet<String> {
    method.history.iter().map(|e| e.commit.clone()).collect()
}
fn predicted(h: &swhy_core::model::SymbolHistory) -> BTreeSet<String> {
    h.events.iter().map(|e| e.commit.0.clone()).collect()
}
fn baseline(git: &Git, method: &OracleMethod, func: bool) -> (BTreeSet<String>, Option<String>) {
    let name = method
        .method
        .key
        .rsplit('.')
        .next()
        .unwrap_or(&method.method.key)
        .split('(')
        .next()
        .unwrap_or("");
    let range = if func {
        format!(":{name}:{}", method.method.path)
    } else {
        format!(
            "{},{}:{}",
            method.lines.0, method.lines.1, method.method.path
        )
    };
    match git.text(&[
        "log",
        "--format=%H",
        "--no-patch",
        "-L",
        &range,
        &method.rev,
    ]) {
        Ok(text) => (
            text.lines()
                .filter(|s| s.len() == 40 && s.bytes().all(|b| b.is_ascii_hexdigit()))
                .map(str::to_owned)
                .collect(),
            None,
        ),
        Err(e) => (BTreeSet::new(), Some(e.to_string())),
    }
}
fn cold_ok(milliseconds: f64) -> bool {
    milliseconds < 4000.0
}

fn median(mut times: Vec<f64>) -> f64 {
    times.sort_by(f64::total_cmp);
    if times.len().is_multiple_of(2) {
        (times[times.len() / 2 - 1] + times[times.len() / 2]) / 2.0
    } else {
        times[times.len() / 2]
    }
}
fn result_for_workspace<P: Serialize, M: Serialize>(
    command: &str,
    params: P,
    metrics: M,
) -> swhy_eval::EvalResult<P, M> {
    let mut result = swhy_eval::result_for_workspace(command, params, metrics);
    result.worktree_dirty = !fixtures::git(
        &swhy_eval::workspace_root(),
        &[
            "status",
            "--porcelain",
            "--untracked-files=all",
            "--",
            ".",
            ":(exclude)eval/results",
            ":(exclude).codex/agents/*.toml",
            ":(exclude)docs/work/E4-status.md",
        ],
    )
    .is_empty();
    result
}

fn check_provenance(expected: Option<&str>) -> Result<(), String> {
    if let Some(expected) = expected {
        if option_env!("SWHY_EVAL_HEAD") != Some(expected) {
            return Err("executable was not built for the requested HEAD".into());
        }
        let actual = result_for_workspace("provenance", (), ());
        if actual.head_sha != expected || actual.worktree_dirty {
            return Err("HEAD or source tree changed during the measurement".into());
        }
    }
    Ok(())
}

fn main() -> Result<(), String> {
    let args = Args::parse();
    check_provenance(args.expected_head.as_deref())?;
    let dataset = swhy_eval::repos::Repo::find("Signal-iOS")?;
    let git = dataset.open()?;
    let methods = oracle::load_dir(&swhy_eval::workspace_root().join("eval/oracle/methods"))?;
    let repo = Repo::open(&dataset.clone_path()).map_err(|e| e.to_string())?;
    let start = repo.resolve(&dataset.sha).map_err(|e| e.to_string())?;
    if args.mode == "probe" {
        let method = methods
            .iter()
            .find(|m| m.split == "train")
            .ok_or("no train")?;
        let now = Instant::now();
        let h = symbol::history(
            &repo,
            start,
            &method.method.path,
            &SymbolKey(method.method.key.clone()),
            None,
            Options::default(),
        )
        .map_err(|e| e.to_string())?;
        let mut score = Score::default();
        score.add(&expected(method), &predicted(&h));
        check_provenance(args.expected_head.as_deref())?;
        let result = result_for_workspace(
            &args.command,
            serde_json::json!({"id":method.id,"same":symbol::T_SAME,"other":symbol::T_OTHER}),
            serde_json::json!({"score":score,"cold_ms":now.elapsed().as_secs_f64()*1000.0,"history":h}),
        );
        return swhy_eval::write_result(&args.out, &result).map_err(|e| e.to_string());
    }
    if args.mode == "tune" {
        let train: Vec<_> = methods.iter().filter(|m| m.split == "train").collect();
        let mut totals: Vec<_> = (10..=19)
            .flat_map(|same| {
                (10..=19).map(move |other| {
                    (
                        Options {
                            same: same as f64 / 20.0,
                            other: other as f64 / 20.0,
                        },
                        Score::default(),
                        Vec::<String>::new(),
                    )
                })
            })
            .collect();
        let training_started = Instant::now();
        for (method_index, method) in train.iter().enumerate() {
            let method_started = Instant::now();
            eprintln!("E4 train {}: 100 grid points", method.id);
            let mut tracker = Tracker::new(&repo, start, None);
            for (point, (options, score, errors)) in totals.iter_mut().enumerate() {
                if point.is_multiple_of(10) {
                    eprintln!(
                        "E4 train {} grid point {}/100; elapsed {:.1}s",
                        method.id,
                        point + 1,
                        method_started.elapsed().as_secs_f64()
                    );
                }
                let actual = match tracker.history(
                    &method.method.path,
                    &SymbolKey(method.method.key.clone()),
                    *options,
                ) {
                    Ok(h) => predicted(&h),
                    Err(e) => {
                        errors.push(format!("{}: {e}", method.id));
                        BTreeSet::new()
                    }
                };
                score.add(&expected(method), &actual);
            }
            check_provenance(args.expected_head.as_deref())?;
            let progress = result_for_workspace(
                &args.command,
                serde_json::json!({"split":"train","complete":false,"source_exclusions":["eval/results/",".codex/agents/*.toml","docs/work/E4-status.md"],"compiled_head":option_env!("SWHY_EVAL_HEAD")}),
                serde_json::json!({"completed_methods":method_index+1,"total_methods":train.len(),"completed_evaluations":(method_index+1)*100,"total_evaluations":train.len()*100,"completed_grid_pairs":if method_index+1==train.len(){100}else{0},"elapsed_seconds":training_started.elapsed().as_secs_f64(),"last_method":method.id,"last_method_seconds":method_started.elapsed().as_secs_f64()}),
            );
            swhy_eval::write_result(&args.out.with_extension("progress.json"), &progress)
                .map_err(|e| e.to_string())?;
        }
        let mut grid = Vec::new();
        let mut best = (0.0, 0.0, -1.0);
        for (options, score, errors) in totals {
            eprintln!(
                "E4 train same={} other={} F1={:.6}",
                options.same, options.other, score.f1
            );
            // Fixed tie break: first (lowest same, then lowest other).
            if score.f1 > best.2 {
                best = (options.same, options.other, score.f1);
            }
            grid.push(serde_json::json!({"same":options.same,"other":options.other,"score":score,"errors":errors}));
        }
        check_provenance(args.expected_head.as_deref())?;
        let result = result_for_workspace(
            &args.command,
            serde_json::json!({"split":"train","source_exclusions":["eval/results/",".codex/agents/*.toml","docs/work/E4-status.md"],"compiled_head":option_env!("SWHY_EVAL_HEAD"),"algo_version":symbol::ALGO_VERSION,"ids":train.iter().map(|m|&m.id).collect::<Vec<_>>(),"grid_min":0.5,"grid_max":0.95,"grid_step":0.05,"tie_break":"lowest same, then lowest other"}),
            serde_json::json!({"grid":grid,"selected":{"same":best.0,"other":best.1,"f1":best.2}}),
        );
        return swhy_eval::write_result(&args.out, &result).map_err(|e| e.to_string());
    }
    if args.mode != "evaluate" {
        return Err("mode must be probe, tune or evaluate".into());
    }
    let training = args
        .training
        .as_ref()
        .ok_or("evaluate requires --training from the frozen train grid")?;
    let calibration: serde_json::Value =
        serde_json::from_slice(&std::fs::read(training).map_err(|e| e.to_string())?)
            .map_err(|e| e.to_string())?;
    let expected_head = args
        .expected_head
        .as_deref()
        .ok_or("evaluate requires --expected-head")?;
    if calibration["head_sha"] != expected_head
        || calibration["params"]["compiled_head"] != calibration["head_sha"]
        || calibration["worktree_dirty"] != false
        || calibration["params"]["split"] != "train"
        || calibration["params"]["algo_version"] != symbol::ALGO_VERSION
        || calibration["metrics"]["grid"].as_array().map(Vec::len) != Some(100)
        || calibration["metrics"]["selected"]["same"] != symbol::T_SAME
        || calibration["metrics"]["selected"]["other"] != symbol::T_OTHER
    {
        return Err("frozen constants do not match the complete training grid".into());
    }
    let mut score = Score::default();
    let mut objc_score = Score::default();
    let mut swift_score = Score::default();
    let mut range_score = Score::default();
    let mut func_score = Score::default();
    let mut cold = Vec::new();
    let mut warm = Vec::new();
    let mut rows = Vec::new();
    let mut identical = true;
    for method in methods.iter().filter(|m| m.split == "test") {
        eprintln!("E4 test {}", method.id);
        let cache_path = std::env::temp_dir().join(format!(
            "swhy-e4-{}-{}.sqlite",
            std::process::id(),
            method.id
        ));
        let cache = Cache::open(&cache_path).map_err(|e| e.to_string())?;
        let key = SymbolKey(method.method.key.clone());
        let cold_repo = Repo::open(&dataset.clone_path()).map_err(|e| e.to_string())?;
        let now = Instant::now();
        let answer = symbol::history(
            &cold_repo,
            start,
            &method.method.path,
            &key,
            None,
            Options::default(),
        );
        let cold_ms = now.elapsed().as_secs_f64() * 1000.0;
        cold.push(cold_ms);
        let mut error = None;
        let mut warnings = Vec::new();
        let actual = match answer {
            Ok(h) => {
                let set = predicted(&h);
                warnings = h.warnings.clone();
                // Populate the response cache, then measure its lookup.
                let first = symbol::history(
                    &repo,
                    start,
                    &method.method.path,
                    &key,
                    Some(&cache),
                    Options::default(),
                )
                .map_err(|e| e.to_string())?;
                let now = Instant::now();
                let second = symbol::history(
                    &repo,
                    start,
                    &method.method.path,
                    &key,
                    Some(&cache),
                    Options::default(),
                )
                .map_err(|e| e.to_string())?;
                warm.push(now.elapsed().as_secs_f64() * 1000.0);
                identical &= h == first && first == second;
                set
            }
            Err(e) => {
                error = Some(e.to_string());
                BTreeSet::new()
            }
        };
        drop(cache);
        std::fs::remove_file(&cache_path).map_err(|e| e.to_string())?;
        let expected = expected(method);
        let (range, range_error) = baseline(&git, method, false);
        let (func, func_error) = baseline(&git, method, true);
        score.add(&expected, &actual);
        if method.objc_origin {
            objc_score.add(&expected, &actual);
        } else {
            swift_score.add(&expected, &actual);
        }
        range_score.add(&expected, &range);
        func_score.add(&expected, &func);
        let mut local = Score::default();
        local.add(&expected, &actual);
        rows.push(serde_json::json!({"id":method.id,"objc_origin":method.objc_origin,"expected":expected,"actual":actual,"missing":expected.difference(&actual).collect::<Vec<_>>(),"extra":actual.difference(&expected).collect::<Vec<_>>(),"score":local,"cold_ms":cold_ms,"range_baseline":range,"func_baseline":func,"error":error,"warnings":warnings,"range_error":range_error,"func_error":func_error}));
    }
    if cold.is_empty() || warm.is_empty() {
        return Err("test measurements empty".into());
    }
    let cold_median = median(cold);
    let warm_median = median(warm);
    let metrics = serde_json::json!({"test":score,"with_objc_origin":objc_score,"without_objc_origin":swift_score,"baseline_range":range_score,"baseline_func":func_score,"cold_median_ms":cold_median,"warm_median_ms":warm_median,"cached_answers_identical":identical,"criteria":{"f1_ok":score.f1>=0.90,"cold_ok":cold_ok(cold_median),"warm_ok":warm_median<=200.0},"results":rows});
    check_provenance(args.expected_head.as_deref())?;
    let result = result_for_workspace(
        &args.command,
        serde_json::json!({"repo":dataset.name,"sha":dataset.sha,"split":"test","same":symbol::T_SAME,"other":symbol::T_OTHER,"source_exclusions":["eval/results/",".codex/agents/*.toml","docs/work/E4-status.md"],"compiled_head":option_env!("SWHY_EVAL_HEAD"),"algo_version":symbol::ALGO_VERSION,"cold":"fresh tracker, no SQLite parse or result cache; filesystem cache not flushed","warm":"SQLite symbol_history lookup in an on-disk database","baseline_func_driver":swhy_eval::gitx::SWIFT_XFUNCNAME,"no_oracle_filtering":true,"training":training,"training_head_sha":calibration["head_sha"]}),
        metrics,
    );
    swhy_eval::write_result(&args.out, &result).map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cold_limit_is_strictly_below_four_seconds() {
        assert!(cold_ok(3999.999));
        assert!(!cold_ok(4000.0));
        assert!(!cold_ok(4000.001));
    }

    #[test]
    fn commit_f1_counts_false_positives_and_missing_commits() {
        let set = |values: &[&str]| values.iter().map(|s| s.to_string()).collect();
        let mut score = Score::default();
        score.add(&set(&["a", "b", "c"]), &set(&["b", "c", "d"]));
        assert_eq!((score.tp, score.fp, score.fn_), (2, 1, 1));
        assert_eq!(score.f1, 2.0 / 3.0);
        score.add(&set(&["e"]), &BTreeSet::new());
        assert_eq!((score.tp, score.fp, score.fn_), (2, 1, 2));
        assert_eq!(score.f1, 4.0 / 7.0);
    }
}
