use std::process::Command;
use swhy_core::{
    model::TestStrength,
    query::{self, Request},
    response::Response,
};

#[test]
fn history_follows_moved_renamed_tests_and_ignores_name_only_matches() {
    let dir = fixtures::root().join(format!("test-links-{}", std::process::id()));
    fixtures::build_fresh("fx-tests", &dir);
    let request = Request::new(&dir, "Sources/Cards/Cards.swift", (2, 2));
    let ids = || {
        let Response::History(out) = query::query(&request) else {
            panic!()
        };
        out.protected_lines[0]
            .tests
            .iter()
            .map(|t| {
                assert_eq!(t.strength, TestStrength::History);
                t.id.clone()
            })
            .collect::<Vec<_>>()
    };
    assert_eq!(ids(), ["CardsTests/CardTests/testNegative()"]);
    let old = dir.join("Tests/CardsTests/CardTests.swift");
    let new = dir.join("Tests/UpdatedTests/CardTests.swift");
    std::fs::create_dir_all(new.parent().unwrap()).unwrap();
    std::fs::write(
        &new,
        std::fs::read_to_string(&old)
            .unwrap()
            .replace("testNegative", "testRegressed"),
    )
    .unwrap();
    std::fs::remove_file(old).unwrap();
    for args in [
        vec!["add", "-A"],
        vec![
            "-c",
            "user.name=Tester",
            "-c",
            "user.email=test@example.com",
            "commit",
            "-m",
            "Move tests",
        ],
    ] {
        assert!(
            Command::new("git")
                .current_dir(&dir)
                .args(args)
                .status()
                .unwrap()
                .success()
        );
    }
    assert_eq!(ids(), ["UpdatedTests/CardTests/testRegressed()"]);
}

#[test]
fn same_issue_extends_history_for_exactly_fourteen_days() {
    let dir = fixtures::root().join(format!("test-window-{}", std::process::id()));
    fixtures::build_fresh("fx-tests", &dir);
    let path = dir.join("Tests/CardsTests/Window.swift");
    let mut source = String::from("import Testing\n");
    for (date, name, issue) in [
        ("2024-01-25T10:00:00+00:00", "atBoundary", "IOS-120"),
        ("2024-01-25T10:00:01+00:00", "tooLate", "IOS-120"),
        ("2024-01-12T10:00:00+00:00", "wrongKey", "IOS-1200"),
    ] {
        source.push_str(&format!("@Test func {name}() {{}}\n"));
        std::fs::write(&path, &source).unwrap();
        fixtures::git(&dir, &["add", "."]);
        assert!(
            Command::new("git")
                .current_dir(&dir)
                .args([
                    "-c",
                    "user.name=Tester",
                    "-c",
                    "user.email=test@example.com",
                    "commit",
                    "-m",
                    issue
                ])
                .env("GIT_AUTHOR_DATE", date)
                .env("GIT_COMMITTER_DATE", date)
                .status()
                .unwrap()
                .success()
        );
    }
    let req = Request::new(&dir, "Sources/Cards/Cards.swift", (2, 2));
    let Response::History(out) = query::related_tests(&req, false, 30) else {
        panic!()
    };
    assert_eq!(
        out.protected_lines[0]
            .tests
            .iter()
            .map(|t| t.id.as_str())
            .collect::<Vec<_>>(),
        [
            "CardsTests/CardTests/testNegative()",
            "CardsTests/atBoundary()"
        ]
    );
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn github_sibling_commit_links_a_test_without_an_issue_key() {
    use serde_json::json;
    use wiremock::{Mock, MockServer, ResponseTemplate, matchers::path};
    let dir = fixtures::root().join(format!("test-pr-{}", std::process::id()));
    fixtures::build_fresh("fx-tests", &dir);
    let fix = fixtures::git(&dir, &["rev-parse", "HEAD"]);
    let sibling = fixtures::git(&dir, &["rev-parse", "HEAD^"]);
    let rt = tokio::runtime::Runtime::new().unwrap();
    let server = rt.block_on(MockServer::start());
    for (endpoint, response) in [
        (
            format!("commits/{}/pulls", fix.trim()),
            json!([{"number":42}]),
        ),
        (
            "pulls/42/commits".to_owned(),
            json!([{"sha":sibling.trim()}, {"sha":fix.trim()}]),
        ),
    ] {
        rt.block_on(
            Mock::given(path(format!("/repos/team/cards/{endpoint}")))
                .respond_with(ResponseTemplate::new(200).set_body_json(response))
                .mount(&server),
        );
    }
    std::fs::write(
        dir.join(".swhy.toml"),
        format!(
            "[tracker]\nkind='github'\nrepo='team/cards'\nbase_url='{}'\n",
            server.uri()
        ),
    )
    .unwrap();
    let req = Request::new(&dir, "Sources/Cards/Cards.swift", (2, 2));
    let Response::History(out) = query::related_tests(&req, false, 30) else {
        panic!()
    };
    assert!(
        out.protected_lines[0]
            .tests
            .iter()
            .any(|link| link.id == "CardsTests/ReloadTests/positive()"
                && link.strength == TestStrength::History),
        "{out:?}"
    );
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn desktop_links_a_followup_only_when_the_same_test_changes() {
    let dir = fixtures::root().join(format!("test-followup-{}", std::process::id()));
    fixtures::build_fresh("fx-tests", &dir);
    let source = "Sources/Cards/Cards.swift";
    let test = "Tests/CardsTests/CardTests.swift";
    let commit = |message: &str| {
        assert!(
            Command::new("git")
                .current_dir(&dir)
                .args([
                    "-c",
                    "user.name=Tester",
                    "-c",
                    "user.email=test@example.com",
                    "commit",
                    "-qam",
                    message
                ])
                .status()
                .unwrap()
                .success()
        );
    };
    let edit = |path: &str, before: &str, after: &str| {
        let path = dir.join(path);
        let text = std::fs::read_to_string(&path).unwrap();
        std::fs::write(path, text.replace(before, after)).unwrap();
    };
    edit(
        source,
        "return count",
        "let capped = min(count, 100)\n    return capped",
    );
    edit(test, "reload(-1)", "reload(-2)");
    commit("fix: cap card counts");
    let request = Request::new(&dir, source, (4, 4));
    assert!(query::query_with_details(&request).1.followups.is_empty());
    edit(source, "min(count, 100)", "min(count, 99)");
    edit(test, "reload(-2)", "reload(-3)");
    commit("Adjust limit");
    let (_, details) = query::query_with_details(&request);
    assert_eq!(details.followups.len(), 1);
    assert_eq!(details.followups[0].title, "Adjust limit");
    assert_eq!(
        details.followups[0].test,
        "CardsTests/CardTests/testNegative()"
    );
}
