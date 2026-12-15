use swhy_core::{
    git::repo::Repo,
    model::{EventKind, SymbolKey},
    track::symbol::Tracker,
};

// Measurement and tests may run concurrently. A shared fixture is rebuilt
// between cargo runs and must never be edited by a test.
struct Fixture(std::path::PathBuf);
impl Fixture {
    fn new(name: &str) -> Self {
        let path = fixtures::root().join(format!("e5-{name}-{}", std::process::id()));
        fixtures::build_fresh(name, &path);
        Self(path)
    }
}
impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

#[test]
fn modularize() {
    let fixture = Fixture::new("fx-modularize");
    let repo = Repo::open(&fixture.0).unwrap();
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

#[test]
fn markers_and_config_override_invalidate_cached_history() {
    use serde_json::json;
    use swhy_core::query::{Request, query};
    let fixture = Fixture::new("fx-module-rules");
    let dir = &fixture.0;
    let request = Request::new(dir, "Root/Next/F.swift", (1, 1));
    let moves = || serde_json::to_value(query(&request)).unwrap()["moves"].clone();
    assert_eq!(
        moves(),
        json!([
        {"date":"2024-02-01","kind":"moved_module","from":"Old","to":"App"},
        {"date":"2024-03-01","kind":"moved_module","from":"App","to":"Next"}
        ])
    );
    std::fs::write(
        dir.join(".swhy.toml"),
        "[modules]\n'Root/Old/**'='Source'\n'Root/App'='Target'\n'Root/Next'='Target'\n",
    )
    .unwrap();
    assert_eq!(
        moves(),
        json!([
        {"date":"2024-02-01","kind":"moved_module","from":"Source","to":"Target"},
        {"date":"2024-03-01","kind":"moved_file","from":"Root/App/F.swift","to":"Root/Next/F.swift"}
        ])
    );
}
