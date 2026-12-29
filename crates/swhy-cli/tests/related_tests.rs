//! E12 end to end, including real XCTest and Swift Testing without a simulator.
use std::{fs, path::Path, process::Command};

use serde_json::Value;

const SOURCE: &str = "Sources/Cards/Cards.swift";
const NEGATIVE: &str = "CardsTests/CardTests/testNegative()";
const POSITIVE: &str = "CardsTests/ReloadTests/positive()";

fn query(repo: &Path, verify: bool) -> Value {
    let output = Command::new(env!("CARGO_BIN_EXE_swhy"))
        .current_dir(repo)
        .args(["tests", SOURCE, "2-2"])
        .args(verify.then_some("--verify"))
        .env_remove("SWHY_SWIFTSYNTAX")
        .output()
        .unwrap();
    assert!(output.status.success(), "{output:?}");
    let body: Value = serde_json::from_slice(&output.stdout).unwrap();
    swhy_core::schema::validate_response(&body).unwrap();
    assert_eq!(body["protected_lines"][0]["line"], 2, "{body}");
    body
}

fn assert_links(body: &Value, expected: &[(&str, &str)]) {
    let links = body["protected_lines"][0]["tests"].as_array().unwrap();
    assert_eq!(links.len(), expected.len(), "{body}");
    for &(id, strength) in expected {
        let link = links
            .iter()
            .find(|t| t["id"] == id)
            .unwrap_or_else(|| panic!("{id} missing: {body}"));
        assert_eq!(link["strength"], strength, "{body}");
        assert!(link["run"].as_str().unwrap().contains("--filter"), "{body}");
    }
}

#[test]
fn negative_is_guarding_positive_is_only_covered() {
    let repo = fixtures::root().join(format!("fx-tests-cli-{}", std::process::id()));
    fixtures::build_fresh("fx-tests", &repo);
    let worktrees = || fixtures::git(&repo, &["worktree", "list", "--porcelain"]);
    let original = worktrees();
    assert_links(&query(&repo, false), &[(NEGATIVE, "history")]);
    assert!(!repo.join(".build").exists());

    let expected = [(NEGATIVE, "guarding"), (POSITIVE, "covered")];
    assert_links(&query(&repo, true), &expected);
    assert_eq!(worktrees(), original);
    assert!(fixtures::git(&repo, &["status", "--porcelain"]).is_empty());
    assert_links(&query(&repo, false), &expected);

    // Touch just the XCTest file. The other test's coverage remains valid.
    let path = repo.join("Tests/CardsTests/CardTests.swift");
    let code = fs::read_to_string(&path)
        .unwrap()
        .replace("reload(-1)", "reload(-2)");
    fs::write(path, code).unwrap();
    fixtures::git(&repo, &["commit", "-am", "Try a different negative count"]);
    assert_links(
        &query(&repo, false),
        &[(NEGATIVE, "stale"), (POSITIVE, "covered")],
    );
    // A change elsewhere in the source file invalidates both verified links.
    let path = repo.join(SOURCE);
    let code = fs::read_to_string(&path).unwrap();
    fs::write(path, format!("{code}\n// New source revision.\n")).unwrap();
    fixtures::git(&repo, &["commit", "-am", "Document source"]);
    assert_links(
        &query(&repo, false),
        &[(NEGATIVE, "stale"), (POSITIVE, "stale")],
    );
    fs::remove_dir_all(repo).unwrap();
}
