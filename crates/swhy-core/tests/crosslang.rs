use swhy_core::{
    git::repo::Repo,
    model::{Confidence, EventKind, SymbolKey},
    track::symbol,
};
#[test]
fn rewrites_continue_into_objc() {
    let repo = Repo::open(&fixtures::build("fx-objc")).unwrap();
    for class in ["CardColor", "TileColor"] {
        for (name, sel) in [
            ("init(name:age:)", "-initWithName:age:"),
            ("init(red:)", "+colorWithRed:"),
            ("save()", "-saveAndReturnError:"),
            ("cards()", "-getCardsWithCompletion:"),
            ("refresh(_:)", "-reload:"),
        ] {
            let h = symbol::history(
                &repo,
                repo.resolve("HEAD").unwrap(),
                &format!("{class}.swift"),
                &SymbolKey(format!("swift:{class}.{name}")),
                None,
                Default::default(),
            )
            .unwrap();
            let from = SymbolKey(format!("objc:{class}.{sel}"));
            assert_eq!(h.events.len(), 2, "{h:?}");
            assert_eq!(h.events[0].key, from);
            assert_eq!(
                h.events[1].kinds,
                [EventKind::CrossLanguage {
                    from,
                    from_path: format!("{class}.m")
                }]
            );
            assert_eq!(h.events[1].confidence, Confidence::High);
        }
    }
    let h = symbol::history(
        &repo,
        repo.resolve("HEAD").unwrap(),
        "UI/Panel.swift",
        &SymbolKey("swift:Panel.submit()".into()),
        None,
        Default::default(),
    )
    .unwrap();
    assert_eq!(h.events.len(), 2, "{h:?}");
    assert_eq!(h.events[0].key.as_str(), "objc:Old.-push");
    assert_eq!(h.events[1].confidence, Confidence::Low);
}

#[test]
fn old_events_are_method_only() {
    use swhy_core::{
        query::{Request, query},
        response::{EventKindOut, MoveKind, Response},
    };
    let dir = fixtures::build("fx-objc");
    let req = Request::new(&dir, "UI/Panel.swift", (2, 2));
    let Response::History(h) = query(&req) else {
        panic!("history")
    };
    assert_eq!(h.moves.len(), 1, "{h:?}");
    assert_eq!(h.moves[0].kind, MoveKind::CrossLanguage);
    assert_eq!(h.moves[0].from, "Legacy.m");
    assert_eq!(h.events.len(), 2, "{h:?}");
    assert_eq!(h.events[0].date, "2024-01-01");
    assert!(h.events[0].lines.is_empty());
    assert_eq!(h.events[1].kind, EventKindOut::CrossLanguage);
    assert_eq!(h.events[1].lines, [2]);
    let repo = Repo::open(&dir).unwrap();
    let rows = swhy_core::track::lines::history(
        &repo,
        repo.resolve("HEAD").unwrap(),
        "UI/Panel.swift",
        &SymbolKey("swift:Panel.submit()".into()),
        2..=2,
        None,
    )
    .unwrap();
    assert_eq!(
        rows[0].origin.0,
        repo.resolve("HEAD~6").unwrap().to_string()
    );
}

#[test]
fn window_and_ignore_rules() {
    let dir = fixtures::build("fx-objc");
    let repo = Repo::open(&dir).unwrap();
    let count = |class: &str| {
        symbol::history(
            &repo,
            repo.resolve("HEAD").unwrap(),
            &format!("{class}.swift"),
            &SymbolKey(format!("swift:{class}.reset()")),
            None,
            Default::default(),
        )
        .unwrap()
        .events
        .len()
    };
    assert_eq!(count("Manual"), 2);
    assert_eq!(count("Live"), 2);
    for class in ["Late", "Machine", "Future"] {
        assert_eq!(count(class), 1, "{class}");
    }
}
