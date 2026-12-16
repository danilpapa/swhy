use serde_json::{Value, json};
use std::process::Command;

#[test]
fn fx_rename_cli_returns_symbol_history_for_ranges() {
    let dir = fixtures::root().join(format!(".e4-cli-{}", std::process::id()));
    if dir.exists() {
        std::fs::remove_dir_all(&dir).unwrap();
    }
    fixtures::build_fresh("fx-rename", &dir);
    let run = |path: &str, lines: &str| {
        let output = Command::new(env!("CARGO_BIN_EXE_swhy"))
            .current_dir(&dir)
            .args([path, lines])
            .env_remove("SWHY_SWIFTSYNTAX")
            .output()
            .unwrap();
        assert!(output.status.success(), "{:?}", output);
        let body: Value = serde_json::from_slice(&output.stdout).unwrap();
        swhy_core::schema::validate_response(&body).unwrap();
        (body, output.stdout)
    };
    let (reload, bytes) = run("Cards/CardViewModel+Reload.swift", "4-8");
    let events = |body: &Value| {
        body["events"]
            .as_array()
            .unwrap()
            .iter()
            .map(|e| json!([e["date"], e["kind"]]))
            .collect::<Vec<_>>()
    };
    assert_eq!(
        events(&reload),
        vec![
            json!(["2024-01-10", "introduced"]),
            json!(["2024-02-15", "body_changed"]),
        ]
    );
    assert_eq!(
        reload["moves"],
        json!([{"date":"2024-02-01", "kind":"moved_file", "from":"Cards/CardViewModel.swift", "to":"Cards/CardViewModel+Reload.swift"}])
    );
    assert_eq!(reload["skipped"], json!({"formatting":1,"moves":1}));
    assert_eq!(bytes, run("Cards/CardViewModel+Reload.swift", "4-8").1);
    let (labels, _) = run("Cards/CardViewModel.swift", "11-14");
    assert_eq!(
        events(&labels),
        vec![
            json!(["2024-01-10", "introduced"]),
            json!(["2024-01-24", "signature_changed"])
        ]
    );
    let (overload, _) = run("Cards/CardViewModel.swift", "16-25");
    assert_eq!(
        events(&overload),
        vec![
            json!(["2024-01-10", "introduced"]),
            json!(["2024-02-05", "body_changed"])
        ]
    );
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn single_line_omits_edits_to_its_neighbour() {
    let dir = fixtures::root().join(format!(".e7-cli-{}", std::process::id()));
    fixtures::build_fresh("fx-lines", &dir);
    for range in ["4-4", "5-5"] {
        let out = Command::new(env!("CARGO_BIN_EXE_swhy"))
            .current_dir(&dir)
            .args(["A.swift", range])
            .output()
            .unwrap();
        let body: Value = serde_json::from_slice(&out.stdout).unwrap();
        swhy_core::schema::validate_response(&body).unwrap();
        let events = body["events"].as_array().unwrap();
        assert_eq!(
            events.iter().any(|e| e["date"] == "2024-01-06"),
            range == "5-5",
            "{body}"
        );
        assert!(events.iter().any(|e| e["date"] == "2024-01-01"), "{body}");
    }
    std::fs::remove_dir_all(dir).unwrap();
}
