use serde_json::Value;
use std::{fs, path::Path, process::Command};

fn guard(dir: &Path, args: &[&str], code: i32) -> Value {
    let output = Command::new(env!("CARGO_BIN_EXE_swhy"))
        .current_dir(dir)
        .arg("guard")
        .args(args)
        .output()
        .unwrap();
    assert_eq!(output.status.code(), Some(code), "{output:?}");
    serde_json::from_slice(&output.stdout).unwrap()
}

fn stage(dir: &Path, path: &str, text: &str) {
    fs::write(dir.join(path), text).unwrap();
    assert!(
        Command::new("git")
            .current_dir(dir)
            .args(["add", path])
            .status()
            .unwrap()
            .success()
    );
}
#[test]
fn diff_of_a_warns_about_the_earlier_fix_only() {
    let dir = fixtures::root().join(format!("e13-guard-{}", std::process::id()));
    fixtures::build_fresh("fx-chain", &dir);
    let result = guard(&dir, &["--diff", "HEAD~3..HEAD~2"], 1);
    let warning = &result["warnings"][0];
    assert_eq!(warning["file"], "Sources/App/Row.swift");
    assert_eq!(warning["line"], 3);
    assert_eq!(warning["reason"], "fix: prevent negative array index");
    assert_eq!(warning["broke_before"], serde_json::json!([]));
    assert_eq!(
        guard(&dir, &["--diff", "HEAD~2..HEAD~1"], 0)["warnings"],
        serde_json::json!([])
    );
    std::fs::remove_dir_all(dir).unwrap();
}
#[test]
fn staged_and_technical_changes() {
    let dir = fixtures::root().join(format!(
        "guard-staged_and_technical_changes-{}",
        std::process::id()
    ));
    fixtures::build_fresh("fx-chain", &dir);
    let path = "Sources/UI/Cell.swift";
    let old = fs::read_to_string(dir.join(path)).unwrap();
    for new in [
        old.replace("index", "position"),
        old.replace("func last", "func latest")
            .replace("index", "position"),
        old.replace(" - ", "-"),
    ] {
        stage(&dir, path, &new);
        guard(&dir, &["--staged"], 0);
    }
    stage(&dir, path, &old.replace(" - 1", ""));
    fs::write(dir.join(path), &old).unwrap();
    let result = guard(&dir, &[], 1);
    assert_eq!(result["warnings"][0]["protects"], "IOS-200");
    assert_eq!(
        result["warnings"][0]["broke_before"],
        serde_json::json!(["IOS-100"])
    );
    guard(&dir, &["--fail-on", "failing"], 0);
    stage(&dir, path, &old.replace("items.count - 1", "("));
    let broken = guard(&dir, &[], 1);
    let warning = &broken["warnings"][0];
    assert_eq!(warning["confidence"], "low");
    assert!(
        warning["parse_warnings"]
            .to_string()
            .contains("parse_error")
    );
    assert_eq!(warning["protects"], "IOS-200");
    stage(&dir, path, "");
    guard(&dir, &[], 1);
    guard(&dir, &["--diff", "bad"], 3);
    fs::remove_dir_all(dir).unwrap();
}
#[test]
fn existing_hook_is_preserved() {
    let dir = fixtures::root().join(format!(
        "guard-existing_hook_is_preserved-{}",
        std::process::id()
    ));
    fixtures::build_fresh("fx-chain", &dir);
    guard(&dir, &["--install-hook"], 0);
    let path = dir.join(".git/hooks/pre-commit");
    assert!(fs::read_to_string(&path).unwrap().contains("swhy guard"));
    fs::write(&path, "custom").unwrap();
    let result = guard(&dir, &["--install-hook"], 0);
    assert_eq!(result["add"], "swhy guard");
    assert_eq!(fs::read_to_string(path).unwrap(), "custom");
    fs::remove_dir_all(dir).unwrap();
}
#[cfg(target_os = "macos")]
#[test]
fn failing_runs_the_working_tree_test() {
    let dir = fixtures::root().join(format!(
        "guard-failing_runs_the_working_tree_test-{}",
        std::process::id()
    ));
    fixtures::build_fresh("fx-tests", &dir);
    let path = "Sources/Cards/Cards.swift";
    let old = fs::read_to_string(dir.join(path)).unwrap();
    stage(&dir, path, &old.replace("return 0", "return 1"));
    let args = ["--run-tests", "--fail-on", "failing"];
    let result = guard(&dir, &args, 1);
    assert_eq!(result["tests"][0]["passed"], false);
    fs::write(dir.join(path), old).unwrap();
    assert_eq!(guard(&dir, &args, 0)["tests"][0]["passed"], true);
    fs::remove_dir_all(dir).unwrap();
}
