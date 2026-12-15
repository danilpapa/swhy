use swhy_core::{
    cache::Cache,
    git::repo::Repo,
    model::{EventKind, SignatureChange, SymbolKey},
    parse::parse_source,
    track::symbol::{self, Options},
};

fn history(path: &str, key: &str) -> swhy_core::model::SymbolHistory {
    let repo = Repo::open(&fixtures::build("fx-rename")).unwrap();
    symbol::history(
        &repo,
        repo.resolve("HEAD").unwrap(),
        path,
        &SymbolKey(key.into()),
        None,
        Options::default(),
    )
    .unwrap()
}

#[test]
fn rename_move_extension_and_merge_have_exact_events() {
    let h = history(
        "Cards/CardViewModel+Reload.swift",
        "swift:CardViewModel.reloadCards()",
    );
    assert!(h.warnings.is_empty(), "{:?}", h.warnings);
    assert_eq!(
        h.events.iter().map(|e| e.date.as_str()).collect::<Vec<_>>(),
        ["2024-01-10", "2024-01-17", "2024-02-01", "2024-02-15"]
    );
    assert_eq!(h.events[0].kinds, [EventKind::Introduced]);
    assert_eq!(
        h.events[1].kinds,
        [EventKind::Renamed {
            from: SymbolKey("swift:CardViewModel.refresh()".into())
        }]
    );
    assert_eq!(
        h.events[2].kinds,
        [
            EventKind::MovedFile {
                from_path: "Cards/CardViewModel.swift".into()
            },
            EventKind::MovedToExtension
        ]
    );
    assert_eq!(h.events[3].kinds, [EventKind::BodyChanged]);
    assert_eq!(
        serde_json::to_vec(&h).unwrap(),
        serde_json::to_vec(&history(
            "Cards/CardViewModel+Reload.swift",
            "swift:CardViewModel.reloadCards()"
        ))
        .unwrap()
    );
}

#[test]
fn labels_and_overloads_are_separate_histories() {
    let h = history(
        "Cards/CardViewModel.swift",
        "swift:CardViewModel.load(for:)",
    );
    assert_eq!(
        h.events.iter().map(|e| e.date.as_str()).collect::<Vec<_>>(),
        ["2024-01-10", "2024-01-24"]
    );
    assert_eq!(h.events[1].kinds, [EventKind::SignatureChanged]);
    assert_eq!(h.events[1].signature_changes, [SignatureChange::Labels]);
    let h = history(
        "Cards/CardViewModel.swift",
        "swift:CardViewModel.load(id:completion:)",
    );
    assert_eq!(
        h.events.iter().map(|e| e.date.as_str()).collect::<Vec<_>>(),
        ["2024-01-10", "2024-02-05"]
    );
    assert_eq!(h.events[1].kinds, [EventKind::BodyChanged]);
}

#[test]
fn swift_signature_subtypes_use_lexical_tokens() {
    let cases = [
        (
            "func load(id: Int) {}",
            "func load(for id: Int) {}",
            SignatureChange::Labels,
        ),
        (
            "func load() {}",
            "func load() async throws(Failure) {}",
            SignatureChange::Effects,
        ),
        (
            "func load() {}",
            "@available(iOS 18, *) @MainActor func load() {}",
            SignatureChange::Attributes,
        ),
        (
            "internal func load() {}",
            "private func load() {}",
            SignatureChange::Access,
        ),
        (
            "func load() {}",
            "nonisolated func load() {}",
            SignatureChange::Isolation,
        ),
        (
            "func load(_ f: () -> Void) {}",
            "func load(_ f: @Sendable () -> Void) {}",
            SignatureChange::Isolation,
        ),
    ];
    for (before, after, expected) in cases {
        let a = parse_source("A.swift", before.as_bytes());
        let b = parse_source("A.swift", after.as_bytes());
        assert!(
            symbol::signature_changes(&a.symbols[0], &b.symbols[0]).contains(&expected),
            "{before} -> {after}"
        );
    }
}

#[test]
fn cache_is_identical_and_keyed_by_start_path_key_and_options() {
    let repo = Repo::open(&fixtures::build("fx-rename")).unwrap();
    let cache = Cache::in_memory().unwrap();
    let start = repo.resolve("HEAD").unwrap();
    let key = SymbolKey("swift:CardViewModel.load(for:)".into());
    let run = |start, options| {
        symbol::history(
            &repo,
            start,
            "Cards/CardViewModel.swift",
            &key,
            Some(&cache),
            options,
        )
        .unwrap()
    };
    let h = run(start, Options::default());
    assert_eq!(h, run(start, Options::default()));
    assert_eq!(cache.rows("symbol_history").unwrap(), 1);
    let blob = repo
        .file_entry(start, "Cards/CardViewModel.swift")
        .unwrap()
        .unwrap();
    let parsed = cache
        .get_parse(
            &blob.oid.to_string(),
            swhy_core::model::Lang::Swift,
            swhy_core::parse::Parser::from_env().fallback().is_some(),
        )
        .unwrap()
        .unwrap();
    assert!(
        !parsed
            .symbols
            .iter()
            .find(|s| s.snapshot.key == key)
            .unwrap()
            .anchors
            .is_empty(),
        "the E4 memo must not strip anchors from the shared E2 parse cache"
    );
    run(
        start,
        Options {
            same: 0.95,
            other: 0.95,
        },
    );
    run(repo.resolve("HEAD~1").unwrap(), Options::default());
    assert_eq!(cache.rows("symbol_history").unwrap(), 3);
}

#[test]
fn extraction_is_an_introduction_and_namesakes_follow_source_order() {
    let repo = Repo::open(&fixtures::build("fx-symbol-edges")).unwrap();
    let start = repo.resolve("HEAD").unwrap();
    let h = symbol::history(
        &repo,
        start,
        "A.swift",
        &SymbolKey("swift:<global>.helper()".into()),
        None,
        Options::default(),
    )
    .unwrap();
    assert_eq!(h.events.len(), 1);
    assert_eq!(h.events[0].kinds, [EventKind::Introduced]);
    assert_eq!(
        h.events[0].extracted_from,
        Some(SymbolKey("swift:<global>.larger()".into()))
    );
    let h = symbol::history(
        &repo,
        start,
        "A.swift",
        &SymbolKey("swift:<global>.same()#2".into()),
        None,
        Options::default(),
    )
    .unwrap();
    assert_eq!(h.events.len(), 2);
    assert_eq!(h.events[1].kinds, [EventKind::BodyChanged]);
}

#[test]
fn both_merge_parents_are_traced_and_move_can_also_rename() {
    let repo = Repo::open(&fixtures::build("fx-symbol-merge")).unwrap();
    let h = symbol::history(
        &repo,
        repo.resolve("HEAD").unwrap(),
        "B.swift",
        &SymbolKey("swift:<global>.renamedWork()".into()),
        None,
        Options::default(),
    )
    .unwrap();
    assert!(h.warnings.is_empty(), "{:?}", h.warnings);
    assert_eq!(
        h.events.iter().map(|e| e.date.as_str()).collect::<Vec<_>>(),
        [
            "2024-01-01",
            "2024-01-02",
            "2024-01-03",
            "2024-01-04",
            "2024-01-05"
        ]
    );
    assert_eq!(h.events[3].kinds, [EventKind::BodyChanged]);
    assert_eq!(
        h.events[4].kinds,
        [
            EventKind::MovedFile {
                from_path: "A.swift".into()
            },
            EventKind::Renamed {
                from: SymbolKey("swift:<global>.work()".into())
            }
        ]
    );
}

#[test]
fn unreadable_parent_is_low_confidence_with_a_warning() {
    let source = fixtures::build("fx-symbol-merge");
    let dest = fixtures::root().join(format!("e4-shallow-{}", std::process::id()));
    let output = std::process::Command::new("git")
        .args(["clone", "--quiet", "--depth", "1"])
        .arg(format!("file://{}", source.display()))
        .arg(&dest)
        .output()
        .unwrap();
    assert!(output.status.success(), "{:?}", output);
    let repo = Repo::open(&dest).unwrap();
    let h = symbol::history(
        &repo,
        repo.resolve("HEAD").unwrap(),
        "B.swift",
        &SymbolKey("swift:<global>.renamedWork()".into()),
        None,
        Options::default(),
    )
    .unwrap();
    assert!(!h.warnings.is_empty());
    assert_eq!(h.events.len(), 1);
    assert_eq!(h.events[0].confidence, swhy_core::model::Confidence::Low);
}

#[test]
fn a_surviving_method_is_not_a_rename_predecessor() {
    let repo = Repo::open(&fixtures::build("fx-symbol-edges")).unwrap();
    let h = symbol::history(
        &repo,
        repo.resolve("HEAD").unwrap(),
        "A.swift",
        &SymbolKey("swift:<global>.copied()".into()),
        None,
        Options::default(),
    )
    .unwrap();
    assert_eq!(h.events.len(), 1);
    assert_eq!(h.events[0].date, "2024-01-03");
    assert_eq!(h.events[0].kinds, [EventKind::Introduced]);
}

#[test]
fn an_unreadable_historical_tree_does_not_fail_the_symbol_query() {
    let dest = fixtures::root().join(format!("e4-missing-tree-{}", std::process::id()));
    fixtures::build_fresh("fx-symbol-merge", &dest);
    let tree = fixtures::git(&dest, &["rev-parse", "HEAD~3^{tree}"]);
    let tree = tree.trim();
    std::fs::remove_file(dest.join(".git/objects").join(&tree[..2]).join(&tree[2..])).unwrap();
    let repo = Repo::open(&dest).unwrap();
    let h = symbol::history(
        &repo,
        repo.resolve("HEAD").unwrap(),
        "B.swift",
        &SymbolKey("swift:<global>.renamedWork()".into()),
        None,
        Options::default(),
    )
    .unwrap();
    assert!(h.warnings.iter().any(|w| w.contains("revision_unreadable")));
    assert!(
        h.events
            .iter()
            .any(|e| e.confidence == swhy_core::model::Confidence::Low)
    );
    let mut tracker = symbol::Tracker::new(&repo, repo.resolve("HEAD").unwrap(), None);
    let key = SymbolKey("swift:<global>.renamedWork()".into());
    let first = tracker
        .history("B.swift", &key, Options::default())
        .unwrap();
    let second = tracker
        .history("B.swift", &key, Options::default())
        .unwrap();
    assert_eq!(h, first);
    assert_eq!(first, second);
}

#[test]
fn objc_selectors_and_categories_keep_an_objc_history() {
    let repo = Repo::open(&fixtures::build("fx-symbol-objc")).unwrap();
    let h = symbol::history(
        &repo,
        repo.resolve("HEAD").unwrap(),
        "B.m",
        &SymbolKey("objc:Cards.-fetch:".into()),
        None,
        Options::default(),
    )
    .unwrap();
    assert!(h.warnings.is_empty(), "{:?}", h.warnings);
    assert_eq!(h.events.len(), 3);
    assert_eq!(h.events[0].kinds, [EventKind::Introduced]);
    assert_eq!(
        h.events[1].kinds,
        [EventKind::Renamed {
            from: SymbolKey("objc:Cards.-load:".into())
        }]
    );
    assert_eq!(
        h.events[2].kinds,
        [EventKind::MovedFile {
            from_path: "A.m".into()
        }]
    );
    assert!(
        h.events.iter().all(|e| e.signature_changes.is_empty()),
        "Swift-specific subtypes must not be assigned to ObjC categories"
    );
}

#[test]
fn cross_file_different_keys_always_include_renamed() {
    let repo = Repo::open(&fixtures::build("fx-e4-review")).unwrap();
    for (new, old) in [("same()", "same()"), ("load(for:)", "load(id:)")] {
        let h = symbol::history(
            &repo,
            repo.resolve("HEAD").unwrap(),
            "New.swift",
            &SymbolKey(format!("swift:New.{new}")),
            None,
            Options::default(),
        )
        .unwrap();
        assert_eq!(
            h.events.iter().map(|e| e.date.as_str()).collect::<Vec<_>>(),
            ["2024-03-01", "2024-03-02"]
        );
        assert_eq!(
            h.events[1].kinds,
            [
                EventKind::MovedFile {
                    from_path: "Old.swift".into()
                },
                EventKind::Renamed {
                    from: SymbolKey(format!("swift:Old.{old}"))
                },
            ]
        );
    }
}

#[test]
fn short_changed_method_moves_across_containers_without_shared_token_trigrams() {
    let repo = Repo::open(&fixtures::build("fx-symbol-short-move")).unwrap();
    let h = symbol::history(
        &repo,
        repo.resolve("HEAD").unwrap(),
        "New.swift",
        &SymbolKey("swift:New.share(_:)".into()),
        None,
        Options {
            same: 0.75,
            other: 0.50,
        },
    )
    .unwrap();
    assert!(h.warnings.is_empty());
    assert_eq!(
        h.events.iter().map(|e| e.date.as_str()).collect::<Vec<_>>(),
        ["2024-04-01", "2024-04-02"]
    );
    assert_eq!(h.events[0].kinds, [EventKind::Introduced]);
    assert_eq!(
        h.events[1].kinds,
        [
            EventKind::MovedFile {
                from_path: "Old.swift".into()
            },
            EventKind::Renamed {
                from: SymbolKey("swift:Old.share(_:)".into())
            },
            EventKind::BodyChanged
        ]
    );
}

#[test]
fn identical_hashes_on_return_from_extension_do_not_invent_a_signature_change() {
    let repo = Repo::open(&fixtures::build("fx-symbol-extension-return")).unwrap();
    let run = |name| {
        symbol::history(
            &repo,
            repo.resolve("HEAD").unwrap(),
            "A.swift",
            &SymbolKey(format!("swift:Worker.{name}()")),
            None,
            Options::default(),
        )
        .unwrap()
    };
    let unchanged = run("unchanged");
    assert!(unchanged.warnings.is_empty());
    assert_eq!(
        unchanged
            .events
            .iter()
            .map(|e| e.date.as_str())
            .collect::<Vec<_>>(),
        ["2024-05-01", "2024-05-02"]
    );
    assert_eq!(unchanged.events[0].kinds, [EventKind::Introduced]);
    assert_eq!(unchanged.events[1].kinds, [EventKind::MovedToExtension]);
    assert_eq!(
        unchanged.events[1].signature_changes,
        [SignatureChange::Container]
    );
    let changed = run("changed");
    assert_eq!(changed.events.len(), 3);
    assert_eq!(changed.events[2].date, "2024-05-03");
    assert_eq!(changed.events[2].kinds, [EventKind::BodyChanged]);
    assert!(changed.events[2].signature_changes.is_empty());
    let signature = run("signature");
    assert_eq!(signature.events.len(), 3);
    assert_eq!(signature.events[2].date, "2024-05-03");
    assert_eq!(signature.events[2].kinds, [EventKind::SignatureChanged]);
    assert_eq!(
        signature.events[2].signature_changes,
        [SignatureChange::Access]
    );
}
