use serde_json::json;
use swhy_core::{
    cache::Cache,
    git::repo::Repo,
    model::{CommitType::*, Confidence::*},
    tracker::Tracker,
};
use wiremock::{
    Mock, MockServer, ResponseTemplate,
    matchers::{body_string_contains, method, path, query_param},
};

fn repo() -> Repo {
    Repo::open(&fixtures::build("fx-commit-types")).unwrap()
}

#[test]
fn local() {
    let repo = repo();
    let cache = Cache::in_memory().unwrap();
    let tracker = Tracker::default();
    for (i, expected) in [
        (Unknown, Low),
        (Build, High),
        (Test, High),
        (Formatting, High),
        (Bugfix, Medium),
        (Feature, Medium),
    ]
    .into_iter()
    .enumerate()
    {
        let v = tracker.classify(&repo, &cache, repo.resolve(&format!("HEAD~{i}")).unwrap());
        assert_eq!((v.commit_type, v.confidence), expected);
        if i == 4 {
            assert_eq!(v.tasks[0].key.as_str(), "FXIOS-12345");
        }
    }
    assert_eq!(cache.rows("commit_info").unwrap(), 6);
}

#[test]
fn jira() {
    let rt = tokio::runtime::Runtime::new().unwrap();
    let server = rt.block_on(MockServer::start());
    let repo = repo();
    let cache = Cache::in_memory().unwrap();
    let id = repo.resolve("HEAD~3").unwrap();
    for api in [2, 3] {
        let mut mock = Mock::given(path(format!("/rest/api/{api}/issue/FXIOS-12345")));
        if api == 3 {
            mock = mock.and(query_param(
                "fields",
                "summary,issuetype,status,created,description,issuelinks,labels",
            ));
        }
        let desc = if api == 3 {
            json!({"type":"doc","content":[{"type":"paragraph","content":[{"type":"text","text":"First."},{"type":"text","text":" Next."}]}]})
        } else {
            json!("First. Next.")
        };
        let body = json!({"fields":{"summary":"Heading","issuetype":{"name":"Defect"},"description":desc}});
        rt.block_on(
            mock.respond_with(ResponseTemplate::new(200).set_body_json(body))
                .expect(1)
                .mount(&server),
        );
        let tracker = Tracker::from_toml(&format!(
            "[tracker]\nkind='jira'\nbase_url='{}'\napi_version={api}",
            server.uri()
        ))
        .unwrap();
        let v = tracker.classify(&repo, &cache, id);
        assert_eq!(v.commit_type, Formatting);
        assert_eq!(v.tasks[0].summary, "First.");
        assert!(v.warnings.iter().any(|w| w.contains("Defect")));
        assert_eq!(tracker.classify(&repo, &cache, id), v);
    }
}

#[test]
fn github() {
    let rt = tokio::runtime::Runtime::new().unwrap();
    let server = rt.block_on(MockServer::start());
    let repo = repo();
    let cache = Cache::in_memory().unwrap();
    let id = repo.resolve("HEAD").unwrap();
    let pulls = format!("/repos/a/b/commits/{id}/pulls");
    let pulls_body = json!([{
        "number":7, "head":{"ref":"fix/abc"}, "title":"IOS-9", "body":"Fixes #2, PR #3"
    }]);
    let links = json!({"nodes":[{"number":1},{"number":5,"repository":{"nameWithOwner":"x/y"}}]});
    let graph = json!({"data":{"repository":{"pullRequest":{"closingIssuesReferences":links}}}});
    rt.block_on(async {
        Mock::given(path(&pulls))
            .respond_with(ResponseTemplate::new(429).insert_header("Retry-After", "0"))
            .up_to_n_times(1)
            .expect(1)
            .mount(&server)
            .await;
        Mock::given(path(&pulls))
            .respond_with(ResponseTemplate::new(200).set_body_json(pulls_body))
            .expect(1)
            .mount(&server)
            .await;
        Mock::given(method("POST"))
            .and(path("/graphql"))
            .and(body_string_contains("closingIssuesReferences"))
            .respond_with(ResponseTemplate::new(200).set_body_json(graph))
            .expect(1)
            .mount(&server)
            .await;
        for (resource, body) in [
            ("a/b/issues/3", json!({"pull_request":{}})),
            ("x/y/issues/5", json!({"title":"Other","labels":[]})),
            (
                "a/b/issues/1",
                json!({"title":"issue","body":"я".repeat(200),"labels":[{"name":"regression"}]}),
            ),
            (
                "a/b/issues/2",
                json!({"title":"docs","labels":[{"name":"docs"}]}),
            ),
        ] {
            Mock::given(path(format!("/repos/{resource}")))
                .respond_with(ResponseTemplate::new(200).set_body_json(body))
                .expect(1)
                .mount(&server)
                .await;
        }
    });
    let tracker = Tracker::from_toml(&format!(
        "[tracker]\nkind='github'\nrepo='a/b'\nbase_url='{}'",
        server.uri()
    ))
    .unwrap();
    let v = tracker.classify(&repo, &cache, id);
    assert_eq!((v.commit_type, v.confidence), (Bugfix, High));
    assert_eq!(
        v.tasks.iter().map(|t| t.key.as_str()).collect::<Vec<_>>(),
        ["#1", "#2", "IOS-9", "x/y#5"]
    );
    assert_eq!(v.tasks[0].summary.chars().count(), 160);
    assert!(v.warnings.is_empty());
    assert_eq!(v.tasks[3].summary, "Other");
}

#[test]
fn query_projects_task_type_and_confidence() {
    use swhy_core::query::{CacheLocation, Request, query};
    let mut req = Request::new(fixtures::build("fx-commit-types"), "A.swift", (1, 1));
    req.rev = "HEAD~4".into();
    req.cache = CacheLocation::InMemory;
    let body = serde_json::to_value(query(&req)).unwrap();
    let event = body["events"].as_array().unwrap().last().unwrap();
    assert_eq!(event["type"], "bugfix");
    assert_eq!(event["task"], "FXIOS-12345");
    assert_eq!(event["confidence"], "medium");
}

#[test]
fn stale_jira_task_survives_outage() {
    let rt = tokio::runtime::Runtime::new().unwrap();
    let server = rt.block_on(MockServer::start());
    let repo = repo();
    let id = repo.resolve("HEAD~4").unwrap();
    let db = fixtures::root().join(format!("e8-{}.sqlite", std::process::id()));
    let cache = Cache::open(&db).unwrap();
    let path = "/rest/api/3/issue/FXIOS-12345";
    let recorded = json!({"fields":{"summary":"Heading","issuetype":{"name":"Incident"}}});
    rt.block_on(
        Mock::given(wiremock::matchers::path(path))
            .respond_with(ResponseTemplate::new(200).set_body_json(recorded))
            .up_to_n_times(1)
            .expect(1)
            .mount(&server),
    );
    rt.block_on(
        Mock::given(wiremock::matchers::path(path))
            .respond_with(ResponseTemplate::new(503))
            .expect(1)
            .mount(&server),
    );
    let tracker = Tracker::from_toml(&format!(
        "[tracker]\nkind='jira'\nbase_url='{}'",
        server.uri()
    ))
    .unwrap();
    let first = tracker.classify(&repo, &cache, id);
    assert_eq!((first.commit_type, first.confidence), (Bugfix, High));
    assert_eq!(first.tasks[0].summary, "Heading");
    let sql = rusqlite::Connection::open(&db).unwrap();
    for age in [86300, 86500] {
        sql.execute("UPDATE tasks SET fetched=unixepoch()-?", [age])
            .unwrap();
        let v = tracker.classify(&repo, &cache, id);
        assert_eq!(v.tasks, first.tasks);
        if age > 86400 {
            assert_eq!(v.warnings, ["tracker_offline"]);
        } else {
            assert!(v.warnings.is_empty());
        }
    }
    drop(sql);
    drop(cache);
    std::fs::remove_file(db).unwrap();
}

// A separate process keeps the environment isolated from parallel tracker tests.
#[test]
fn jira_trust_boundary() {
    const ENDPOINT: &str = "SWHY_E8_TEST_MOCK";
    if let Ok(base) = std::env::var(ENDPOINT) {
        assert_eq!(
            reqwest::Url::parse(&base).unwrap().host_str(),
            Some("127.0.0.1")
        );
        let repo = Repo::open(&fixtures::root().join("fx-commit-types")).unwrap();
        let tracker = Tracker::from_toml(&format!(
            "[tracker]\nkind='jira'\nbase_url='{base}'\napi_version=2"
        ))
        .unwrap();
        let v = tracker.classify(
            &repo,
            &Cache::in_memory().unwrap(),
            repo.resolve("HEAD~4").unwrap(),
        );
        assert_eq!(v.warnings, ["tracker_offline"]);
        return;
    }
    let rt = tokio::runtime::Runtime::new().unwrap();
    let server = rt.block_on(MockServer::start());
    rt.block_on(
        Mock::given(path("/rest/api/2/issue/FXIOS-12345"))
            .respond_with(ResponseTemplate::new(302).insert_header("location", "/unexpected"))
            .expect(2)
            .mount(&server),
    );
    fixtures::build("fx-commit-types");
    let dummy = std::process::id().to_string();
    for trusted in [false, true] {
        let mut cmd = std::process::Command::new(std::env::current_exe().unwrap());
        cmd.args(["--exact", "jira_trust_boundary"])
            .env(ENDPOINT, server.uri())
            .env("SWHY_TRACKER_TOKEN", &dummy)
            .env_remove("SWHY_TRACKER_ORIGIN");
        if trusted {
            cmd.env("SWHY_TRACKER_ORIGIN", server.uri());
        }
        let output = cmd.output().unwrap();
        assert!(output.status.success(), "{output:?}");
    }
    let calls = rt.block_on(server.received_requests()).unwrap();
    assert_eq!(calls.len(), 2);
    assert!(!calls[0].headers.contains_key("authorization"));
    assert_eq!(calls[1].headers["authorization"], format!("Bearer {dummy}"));
}

fn replay(body: &str) -> ResponseTemplate {
    ResponseTemplate::new(200)
        .set_body_json(serde_json::from_str::<serde_json::Value>(body).unwrap())
}

#[test]
fn recorded_jira_issues() {
    let rt = tokio::runtime::Runtime::new().unwrap();
    let repo = repo();
    let id = repo.resolve("HEAD~4").unwrap();
    for (api, body, title, first) in [
        (
            2,
            include_str!("recordings/jira2.json"),
            "Reused Keys and Values fail with a Combiner",
            "If the map function reuses the key or value",
        ),
        (
            3,
            include_str!("recordings/jira3.json"),
            "Documented product event object is incorrect",
            "The example on https://developer.atlassian.com/platform/forge/product-events-reference/#example-payload is incorrect.",
        ),
    ] {
        let server = rt.block_on(MockServer::start());
        rt.block_on(
            Mock::given(method("GET"))
                .and(path(format!("/rest/api/{api}/issue/FXIOS-12345")))
                .respond_with(replay(body))
                .expect(1)
                .mount(&server),
        );
        let tracker = Tracker::from_toml(&format!(
            "[tracker]\nkind='jira'\nbase_url='{}'\napi_version={api}",
            server.uri()
        ))
        .unwrap();
        let v = tracker.classify(&repo, &Cache::in_memory().unwrap(), id);
        assert_eq!((v.commit_type, v.confidence), (Bugfix, High));
        assert!(v.warnings.is_empty());
        assert_eq!(v.tasks.len(), 1);
        assert_eq!(v.tasks[0].title, title);
        assert_eq!(v.tasks[0].kind, "Bug");
        assert!(v.tasks[0].summary.starts_with(first));
    }
}

#[test]
fn recorded_signal_pulls_and_issue() {
    let rt = tokio::runtime::Runtime::new().unwrap();
    let repo = repo();
    let id = repo.resolve("HEAD").unwrap();
    let server = rt.block_on(MockServer::start());
    let tracker = Tracker::from_toml(&format!(
        "[tracker]\nkind='github'\nrepo='signalapp/Signal-iOS'\nbase_url='{}'",
        server.uri()
    ))
    .unwrap();
    let pulls = format!("/repos/signalapp/Signal-iOS/commits/{id}/pulls");
    rt.block_on(async {
        Mock::given(method("GET"))
            .and(path(&pulls))
            .respond_with(replay(include_str!("recordings/pulls.json")))
            .up_to_n_times(1)
            .expect(1)
            .mount(&server)
            .await;
        Mock::given(method("GET"))
            .and(path(&pulls))
            .respond_with(replay(include_str!("recordings/pulls4055.json")))
            .expect(1)
            .mount(&server)
            .await;
        Mock::given(method("POST"))
            .and(path("/graphql"))
            .and(body_string_contains("4055"))
            .respond_with(ResponseTemplate::new(401))
            .expect(1)
            .mount(&server)
            .await;
        Mock::given(method("GET"))
            .and(path("/repos/signalapp/Signal-iOS/issues/4048"))
            .respond_with(replay(include_str!("recordings/issue4048.json")))
            .expect(1)
            .mount(&server)
            .await;
    });
    let empty = tracker.classify(&repo, &Cache::in_memory().unwrap(), id);
    assert!(empty.tasks.is_empty() && empty.warnings.is_empty());
    let v = tracker.classify(&repo, &Cache::in_memory().unwrap(), id);
    assert_eq!(v.warnings, ["tracker_offline"]);
    assert_eq!(v.tasks.len(), 1);
    let task = &v.tasks[0];
    assert_eq!(task.key.as_str(), "#4048");
    assert_eq!(task.title, "Signal crashes when pictures are opened");
    assert_eq!(
        task.summary,
        "Signal crashes when a picture is being opened."
    );
    assert_eq!(
        task.url,
        "https://github.com/signalapp/Signal-iOS/issues/4048"
    );
}
