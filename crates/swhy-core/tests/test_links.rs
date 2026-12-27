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
