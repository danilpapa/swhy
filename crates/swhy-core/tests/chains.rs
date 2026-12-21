use swhy_core::{
    query::{Request, query},
    response::Response,
};

#[test]
fn regression_survives_move() {
    let dir = fixtures::build("fx-chain");
    let req = Request::new(&dir, "Sources/UI/Cell.swift", (3, 3));
    let Response::History(h) = query(&req) else {
        panic!()
    };
    assert_eq!(
        h.events
            .iter()
            .find(|e| e.task.as_deref() == Some("IOS-100"))
            .unwrap()
            .caused,
        ["IOS-200"],
        "{h:?}"
    );
    assert_eq!(h.protected_lines[0].broke_before, ["IOS-100"]);
    assert_eq!(Response::History(h), query(&req));
}

use swhy_core::{cache::Cache, chains, git::repo::Repo, model::Confidence, tracker::Tracker};

#[test]
fn additions_hints_and_transitive_links() {
    let dir = fixtures::build("fx-chain-more");
    let repo = Repo::open(&dir).unwrap();
    let cache = Cache::in_memory().unwrap();
    let ids = ["HEAD~4", "HEAD~2", "HEAD~1", "HEAD"].map(|rev| repo.resolve(rev).unwrap());
    let mut warnings = vec![];
    let links = chains::links(&repo, &cache, &Tracker::default(), ids, &mut warnings);
    assert!(warnings.is_empty(), "{warnings:?}");
    assert_eq!(cache.rows("szz").unwrap(), 4);
    assert_eq!(cache.rows("regressions").unwrap(), 3);
    assert_eq!(
        links,
        chains::links(&repo, &cache, &Tracker::default(), ids, &mut warnings)
    );
    let current = Tracker::default().classify(&repo, &cache, ids[3]);
    assert_eq!(current.tasks[0].key.as_str(), "IOS-400");
    let link = |a: &str, b: &str| {
        links
            .iter()
            .find(|l| {
                l.task_a.as_ref().unwrap().as_str() == a && l.bug_b.as_ref().unwrap().as_str() == b
            })
            .unwrap_or_else(|| panic!("{links:?}"))
    };
    assert!(!link("IOS-100", "IOS-200").shared_anchors.is_empty());
    assert_eq!(link("IOS-200", "IOS-300").confidence, Confidence::Low);
    assert_eq!(link("IOS-300", "IOS-400").confidence, Confidence::High);
    assert_eq!(link("IOS-100", "IOS-400").confidence, Confidence::Medium);
    assert_eq!(
        chains::related(&links, &ids[0].to_string(), true),
        ["IOS-200", "IOS-300", "IOS-400"]
    );
    assert_eq!(
        chains::related(&links, &ids[3].to_string(), false),
        ["IOS-100", "IOS-200", "IOS-300"]
    );
}

#[test]
fn jira_date_and_direction() {
    use serde_json::json;
    use wiremock::{Mock, MockServer, ResponseTemplate, matchers::path};
    let dir = fixtures::build("fx-chain");
    let repo = Repo::open(&dir).unwrap();
    let ids = ["HEAD~2", "HEAD"].map(|rev| repo.resolve(rev).unwrap());
    let rt = tokio::runtime::Runtime::new().unwrap();
    for (date, linked, confidence) in [
        ("2024-01-01T22:00:00.000+0000", false, None),
        (
            "2024-01-01T22:00:00.000+0000",
            true,
            Some(Confidence::Medium),
        ),
        ("2024-01-03T00:00:00Z", true, Some(Confidence::High)),
    ] {
        let server = rt.block_on(MockServer::start());
        for key in ["IOS-100", "IOS-200"] {
            let mut fields = json!({"summary":"crash","issuetype":{"name":"Bug"}});
            if key == "IOS-200" {
                fields["created"] = json!(date);
                if linked {
                    fields["issuelinks"] =
                        json!([{"type":{"inward":"is caused by"},"inwardIssue":{"key":"IOS-100"}}]);
                }
            }
            rt.block_on(
                Mock::given(path(format!("/rest/api/3/issue/{key}")))
                    .respond_with(
                        ResponseTemplate::new(200).set_body_json(json!({"fields":fields})),
                    )
                    .expect(1)
                    .mount(&server),
            );
        }
        let tracker = Tracker::from_toml(&format!(
            "[tracker]\nkind='jira'\nbase_url='{}'",
            server.uri()
        ))
        .unwrap();
        let cache = Cache::in_memory().unwrap();
        let links = chains::links(&repo, &cache, &tracker, ids, &mut vec![]);
        assert_eq!(links.first().map(|l| l.confidence), confidence);
    }
}

#[test]
fn syntax_errors_in_other_files_survive_the_query() {
    let dir = fixtures::build("fx-chain-parse");
    let repo = Repo::open(&dir).unwrap();
    let cache = Cache::in_memory().unwrap();
    let ids = ["HEAD~2", "HEAD"].map(|rev| repo.resolve(rev).unwrap());
    let current = ids[1].to_string();
    for _ in 0..2 {
        let mut warnings = vec![];
        let links = chains::links(&repo, &cache, &Tracker::default(), ids, &mut warnings);
        for rev in ["HEAD~1", "HEAD"] {
            let sha = repo.resolve(rev).unwrap();
            assert!(
                warnings
                    .iter()
                    .any(|w| w.contains(&format!("{sha} Broken.swift: parse_error"))),
                "{warnings:?}"
            );
        }
        let link = links.iter().find(|l| l.fix_c.as_str() == current).unwrap();
        assert_eq!(link.confidence, Confidence::Low);
        let Response::History(h) = query(&Request::new(&dir, "Sources/UI/Cell.swift", (3, 3)))
        else {
            panic!()
        };
        let event = h
            .events
            .iter()
            .find(|e| e.task.as_deref() == Some("IOS-300"))
            .unwrap();
        assert_eq!(event.confidence, Some(Confidence::Low));
        assert!(
            h.warnings
                .iter()
                .any(|w| w.contains("Broken.swift: parse_error"))
        );
    }
}
