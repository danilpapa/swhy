use swhy_core::{
    git::repo::Repo,
    model::Confidence,
    query::{self, Request},
    response::Response,
};

#[test]
fn added_guard_survives_format_rename_and_module_move() {
    let dir = fixtures::build("fx-protect");
    let repo = Repo::open(&dir).unwrap();
    let fix = repo.resolve("HEAD~3").unwrap().to_string();
    for (rev, module) in [
        ("HEAD~3", "App"),
        ("HEAD~2", "App"),
        ("HEAD~1", "App"),
        ("HEAD", "UI"),
    ] {
        let mut req = Request::new(&dir, format!("Sources/{module}/Card.swift"), (4, 5));
        req.rev = rev.into();
        let result = query::protected(&req, false).unwrap();
        assert_eq!(result, query::protected(&req, false).unwrap());
        assert_eq!(result.protected_lines.len(), 1, "{rev}: {result:?}");
        let range = &result.protected_lines[0];
        assert_eq!((range.line, range.end), (4, 5));
        assert_eq!(range.introduced_by, fix);
        assert_eq!(range.confidence, Confidence::Medium);
        assert_eq!(range.protects, "IOS-123");
        assert_eq!(range.reason, "fix: IOS-123 prevent missing value crash");
        let Response::History(history) = query::query(&req) else {
            panic!()
        };
        assert_eq!(
            history
                .protected_lines
                .iter()
                .map(|l| l.line)
                .collect::<Vec<_>>(),
            [4, 5]
        );
    }
    let req = Request::new(&dir, "Sources/UI/Card.swift", (1, 1));
    let result = query::protected(&req, true).unwrap();
    assert!(result.protected_lines.iter().any(|r| r.line == 2));
    assert!(result.protected_lines.iter().any(|r| r.line == 11));
    std::fs::write(dir.join(".swhy.toml"), "[protect]\nlogging = ['trace']\n").unwrap();
    let result = query::protected(&req, true).unwrap();
    assert!(result.protected_lines.iter().all(|r| r.end < 7));
}

#[test]
fn older_fix_needs_enough_shared_keys() {
    let dir = fixtures::build("fx-protect-low");
    let fix = Repo::open(&dir)
        .unwrap()
        .resolve("HEAD~1")
        .unwrap()
        .to_string();
    let req = Request::new(&dir, "Limits.swift", (2, 3));
    let result = query::protected(&req, false).unwrap();
    assert_eq!(result.protected_lines.len(), 1, "{result:?}");
    let hit = &result.protected_lines[0];
    assert_eq!((hit.line, hit.end), (2, 2));
    assert_eq!(hit.confidence, Confidence::Low);
    assert_eq!(hit.protects, fix);
    assert_eq!(hit.reason, "fix: retry limit");
}
