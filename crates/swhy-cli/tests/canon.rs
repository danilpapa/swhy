use serde_json::{Value, json};
use std::process::Command;
#[test]
fn only_repository_wide_formatting_is_ignored_and_skips_count_commits() {
    let dir = fixtures::build("fx-canon");
    let run = |args: &[&str]| {
        let out = Command::new(env!("CARGO_BIN_EXE_swhy"))
            .args(args)
            .current_dir(&dir)
            .output()
            .unwrap();
        assert!(out.status.success(), "{out:?}");
        String::from_utf8(out.stdout).unwrap()
    };
    let sha = Command::new("git")
        .args(["rev-parse", "HEAD~4"])
        .current_dir(&dir)
        .output()
        .unwrap()
        .stdout;
    assert_eq!(run(&["ignore-revs"]).as_bytes(), sha);
    let data = run(&["B.swift", "1-2"]);
    let body: Value = serde_json::from_str(&data).unwrap();
    assert_eq!(body["skipped"], json!({"formatting":3,"moves":1}));
    let events = body["events"].as_array().unwrap();
    assert_eq!(events.len(), 2, "{data}");
    assert_eq!(events[1]["date"], "2024-01-04");
    assert_eq!(events[1]["kind"], "signature_changed");
    assert_eq!(data, run(&["B.swift", "1-2"]));
}
