use swhy_core::{
    cache::Cache,
    git::repo::Repo,
    model::{ChangeClass, SymbolKey},
    track::lines,
};

#[test]
fn every_head_line_survives_shift_reorder_format_guard_and_fix() {
    let dir = fixtures::build("fx-lines");
    let repo = Repo::open(&dir).unwrap();
    let cache = Cache::in_memory().unwrap();
    let head = repo.resolve("HEAD").unwrap();
    let add = repo.resolve("HEAD~5").unwrap().to_string();
    let read = || {
        lines::history(
            &repo,
            head,
            "A.swift",
            &SymbolKey("swift:<global>.show(_:)".into()),
            2..=6,
            Some(&cache),
        )
        .unwrap()
    };
    let result = read();
    assert_eq!(result, read());
    assert_eq!(result.len(), 5);
    for (item, first) in result.iter().zip([2, 3, 4, 5, 7]) {
        assert_eq!(
            item.origin.0,
            if item.line == 5 {
                head.to_string()
            } else {
                add.clone()
            },
            "{item:?}"
        );
        let start = item.versions.last().unwrap();
        assert_eq!((&start.commit.0, start.line), (&add, first));
    }
    assert!(
        result[1]
            .versions
            .iter()
            .any(|v| v.class == ChangeClass::Refactoring)
    );
    assert_eq!(
        result[2]
            .versions
            .iter()
            .map(|v| v.line)
            .collect::<Vec<_>>(),
        [4, 4, 4, 4, 5, 4]
    );
    assert!(cache.rows("line_origin").unwrap() > 0);
}

#[test]
fn objc_versions_use_the_path_of_each_revision() {
    let dir = fixtures::build("fx-symbol-objc");
    let repo = Repo::open(&dir).unwrap();
    let rows = lines::history(
        &repo,
        repo.resolve("HEAD").unwrap(),
        "B.m",
        &SymbolKey("objc:Cards.-fetch:".into()),
        2..=2,
        None,
    )
    .unwrap();
    let versions = &rows[0].versions;
    assert_eq!(
        versions.iter().map(|v| v.path.as_str()).collect::<Vec<_>>(),
        ["B.m", "A.m", "A.m"]
    );
    assert_eq!(versions[0].class, ChangeClass::FormatOnly);
    assert_eq!(versions.last().unwrap().class, ChangeClass::Semantic);
}
