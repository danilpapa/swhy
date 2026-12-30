//! E14 — exercise the public executable against every fixture repository.
use serde_json::Value;
use std::{path::Path, process::Command};

fn run(repo: &Path, args: &[&str]) -> String {
    let output = Command::new(env!("CARGO_BIN_EXE_swhy"))
        .current_dir(repo)
        .env_remove("SWHY_SWIFTSYNTAX")
        .args(args)
        .output()
        .unwrap();
    let text = String::from_utf8(output.stdout).unwrap();
    assert!(
        output.status.success(),
        "{repo:?} {args:?}: {text} {:?}",
        output.stderr
    );
    text.strip_suffix('\n').unwrap().to_string()
}

#[test]
fn compact_is_stable_and_bounded() {
    for name in fixtures::names() {
        let repo = fixtures::build(&name);
        let files = fixtures::git(&repo, &["ls-files"]);
        let file = files
            .lines()
            .find(|f| {
                *f != "Package.swift"
                    && swhy_core::parse::lang_for_path(f).is_some()
                    && std::fs::metadata(repo.join(f)).unwrap().len() > 0
            })
            .unwrap();
        let range = format!(
            "1-{}",
            swhy_core::git::diff::line_count(&std::fs::read(repo.join(file)).unwrap())
        );
        let body = run(&repo, &[file, &range]);
        assert_eq!(
            body,
            run(&repo, &[file, &range, "--format", "compact"]),
            "{name}"
        );
        assert!(body.len() <= 5250, "{name}: {}", body.len());
        assert!(!body.contains(repo.to_str().unwrap()));
        let parsed: Value = serde_json::from_str(&body).unwrap();
        swhy_core::schema::validate_response(&parsed).unwrap();
        insta::assert_snapshot!(name, body);
    }
}

#[test]
fn selected_diff_and_symbol_timeline() {
    let repo = fixtures::build("fx-chain");
    let file = "Sources/UI/Cell.swift";
    let full = run(&repo, &[file, "3-3", "--format", "full"]);
    let parsed: Value = serde_json::from_str(&full).unwrap();
    swhy_core::schema::validate_response(&parsed).unwrap();
    let diff = parsed["events"].as_array().unwrap().last().unwrap()["diff"]
        .as_str()
        .unwrap();
    assert!(
        diff.contains("-        let index = items.count\n+        let index = items.count - 1")
    );
    assert!(!full.contains("return items[index]"));
    insta::assert_snapshot!("full", full);
    assert_eq!(
        run(&repo, &["symbol", "swift:Row.last(_:)"]),
        run(&repo, &[file, "2-5"])
    );
    insta::assert_snapshot!("timeline", run(&repo, &[file, "3-3", "--format", "text"]));
}
