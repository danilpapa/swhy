//! Offline batch adapter for eval/e11.py. One revision per input line.
use std::io::{self, BufRead};
use swhy_core::{cache::Cache, chains, git::repo::Repo, model::CommitType, tracker::Tracker};
fn main() {
    let repo = Repo::open(std::path::Path::new("data/repos/Signal-iOS")).unwrap();
    let cache = Cache::for_git_common_dir(repo.common_dir()).unwrap();
    let tracker = Tracker::default();
    for line in io::stdin().lock().lines() {
        let input = line.unwrap();
        let (mode, sha) = input.split_once(' ').unwrap();
        let id = repo.resolve(sha).unwrap();
        let fix = tracker.classify(&repo, &cache, id).commit_type == CommitType::Bugfix;
        let mut warnings = vec![];
        let origin = if mode == "trace" {
            let rows = chains::candidates(&repo, &cache, id, &mut warnings).unwrap();
            chains::latest(&repo, &rows, None)
        } else {
            None
        };
        let prior_fix = origin
            .is_some_and(|a| tracker.classify(&repo, &cache, a).commit_type == CommitType::Bugfix);
        println!(
            "{}",
            serde_json::json!({"fix":fix,"origin":origin.map(|a|a.to_string()),"prior_fix":prior_fix,"warnings":warnings})
        );
    }
}
