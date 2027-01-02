use super::*;

#[test]
fn dropped_chain_uses_the_same_revision_for_source_and_timeline() {
    let path = fixtures::build("fx-chain").join("Sources/UI/Cell.swift");
    let opened = locate(&path).unwrap();
    assert_eq!(opened.file, "Sources/UI/Cell.swift");
    assert_eq!(opened.rev.len(), 40);
    let text = source(&path, &opened.rev).unwrap();
    assert_eq!(
        text.lines().nth(2).unwrap().trim(),
        "let index = items.count - 1"
    );
    let data = timeline(&path, 3, 3, opened.rev).unwrap();
    assert_eq!(data.history.protected_lines[0].line, 3);
    assert_eq!(data.history.protected_lines[0].protects, "IOS-200");
    assert!(
        data.history
            .events
            .iter()
            .any(|e| e.task.as_deref() == Some("IOS-100") && e.caused == ["IOS-200"])
    );
    assert_eq!(
        data.details.experts.into_iter().collect::<Vec<_>>(),
        ["Fixture Author"]
    );
    assert_eq!(data.details.technical.len(), 1);
    assert_eq!(data.details.technical[0].date, "2024-01-03");
    assert_eq!(data.details.technical[0].kind, "moves");
}

fn progress_for(path: PathBuf, id: &str) -> Vec<std::collections::BTreeMap<String, String>> {
    let (tx, rx) = std::sync::mpsc::channel();
    let progress = Channel::new(move |body| {
        tx.send(
            body.deserialize::<std::collections::BTreeMap<String, String>>()
                .unwrap(),
        )
        .unwrap();
        Ok(())
    });
    tauri::async_runtime::block_on(run_tests(path, "HEAD".into(), vec![id.into()], progress))
        .unwrap();
    rx.try_iter().collect()
}

#[cfg(target_os = "macos")]
#[test]
fn selected_swift_test_reports_success() {
    let path = fixtures::build("fx-tests").join("Sources/Cards/Cards.swift");
    let id = "CardsTests/CardTests/testNegative()";
    let messages = progress_for(path, id);
    assert_eq!(messages.len(), 2);
    assert_eq!(messages[0]["status"], "running");
    assert_eq!(messages[1]["status"], "passed", "{messages:?}");
    assert_eq!(messages[1]["id"], id);
}

#[test]
fn invalid_test_ids_do_not_start_a_build() {
    let path = fixtures::build("fx-chain").join("Sources/UI/Cell.swift");
    let messages = progress_for(path, "--help");
    assert_eq!(messages.len(), 2);
    assert_eq!(messages[0]["status"], "running");
    assert_eq!(messages[1]["status"], "failed");
    assert_eq!(messages[1]["id"], "--help");
    assert!(messages[1]["message"].contains("unknown test"));
}

#[test]
fn task_links_reject_local_files_and_credentials() {
    assert!(task_link("https://jira.example.org/browse/IOS-200").is_ok());
    assert!(task_link("file:///example").is_err());
    assert!(task_link("https://example.org@localhost/").is_err());
}

#[test]
fn offline_card_escapes_git_text_and_expires_on_drop() {
    let card = local_card("IOS-200", "<script>bad()</script> & fix").unwrap();
    let path = card.to_path_buf();
    let html = std::fs::read_to_string(&path).unwrap();
    assert!(html.contains("IOS-200"));
    assert!(html.contains("&lt;script&gt;bad()&lt;/script&gt; &amp; fix"));
    assert!(!html.contains("<script>"));
    drop(card);
    assert!(!path.exists());
}
