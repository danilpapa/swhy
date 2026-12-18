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
        rt.block_on(mock.respond_with(ResponseTemplate::new(200).set_body_json(json!({"fields":{"summary":"Heading","issuetype":{"name":"Defect"},"description":desc}}))).expect(1).mount(&server));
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
    rt.block_on(async{
 Mock::given(path(&pulls)).respond_with(ResponseTemplate::new(429).insert_header("Retry-After","0")).up_to_n_times(1).expect(1).mount(&server).await;
 Mock::given(path(&pulls)).respond_with(ResponseTemplate::new(200).set_body_json(json!([{"number":7,"head":{"ref":"fix/abc"},"title":"IOS-9","body":"Fixes #2"}]))).expect(1).mount(&server).await;
 Mock::given(method("POST")).and(path("/graphql")).and(body_string_contains("closingIssuesReferences")).respond_with(ResponseTemplate::new(200).set_body_json(json!({"data":{"repository":{"pullRequest":{"closingIssuesReferences":{"nodes":[{"number":1}]}}}}}))).expect(1).mount(&server).await;
 for (n,label) in [(1,"regression"),(2,"docs")]{
 Mock::given(path(format!("/repos/a/b/issues/{n}"))).respond_with(ResponseTemplate::new(200).set_body_json(json!({"title":"issue","body":"я".repeat(200),"labels":[{"name":label}]}))).expect(1).mount(&server).await;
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
        ["#1", "#2", "IOS-9"]
    );
    assert_eq!(v.tasks[0].summary.chars().count(), 160);
    assert!(v.warnings.is_empty());
}
