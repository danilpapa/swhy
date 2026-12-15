use swhy_core::{
    git::repo::Repo,
    model::{EventKind, SymbolKey},
    track::symbol::Tracker,
};

#[test]
fn modularize() {
    let repo = Repo::open(&fixtures::build("fx-modularize")).unwrap();
    let start = repo.resolve("HEAD").unwrap();
    let mut tracker = Tracker::new(&repo, start, None);
    for i in (0..20).chain([2999]) {
        let now = std::time::Instant::now();
        let h = tracker
            .history(
                &format!("Sources/M{}/F{i}.swift", i % 12),
                &SymbolKey(format!("swift:<global>.value{i}()")),
                Default::default(),
            )
            .unwrap();
        assert!(now.elapsed() <= std::time::Duration::from_secs(10));
        assert_eq!(h.events.len(), 2);
        assert_eq!(h.events[0].path, format!("Sources/Legacy/F{i}.swift"));
        let mut expected = vec![EventKind::MovedModule {
            from_module: "Legacy".into(),
        }];
        if i < 20 {
            expected.push(EventKind::BodyChanged);
        }
        assert_eq!(h.events[1].kinds, expected);
    }
}

#[test]
fn split() {
    let repo = Repo::open(&fixtures::build("fx-split")).unwrap();
    let mut tracker = Tracker::new(&repo, repo.resolve("HEAD").unwrap(), None);
    for (path, name) in [("One.swift", "one"), ("Two.swift", "two")] {
        let h = tracker
            .history(
                path,
                &SymbolKey(format!("swift:<global>.{name}()")),
                Default::default(),
            )
            .unwrap();
        assert_eq!(
            h.events[1].kinds,
            [EventKind::MovedFile {
                from_path: "All.swift".into()
            }]
        );
        assert_eq!(h.splits.len(), 1);
        assert_eq!(h.splits[0].into, ["One.swift", "Two.swift"]);
    }
}
