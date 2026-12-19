use serde_json::{Value, json};
use std::process::Command;

#[test]
fn protected_outputs_ranges_at_requested_revision() {
    let dir = fixtures::build("fx-protect");
    let sha = swhy_core::git::repo::Repo::open(&dir)
        .unwrap()
        .resolve("HEAD~3")
        .unwrap()
        .to_string();
    let run = || {
        Command::new(env!("CARGO_BIN_EXE_swhy"))
            .current_dir(&dir)
            .args([
                "protected",
                "Sources/App/Card.swift",
                "4-5",
                "--rev",
                "HEAD~1",
            ])
            .output()
            .unwrap()
    };
    let output = run();
    assert!(output.status.success());
    assert_eq!(output.stdout, run().stdout);
    assert_eq!(
        serde_json::from_slice::<Value>(&output.stdout).unwrap(),
        json!({
        "protected_lines":[{"line":4,"end":5,"introduced_by":sha,"protects":"IOS-123","reason":"fix: IOS-123 prevent missing value crash","confidence":"medium"}],"warnings":[]
        })
    );
}
