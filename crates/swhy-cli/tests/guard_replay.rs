//! The retrospective uses the same decision as the full pre-commit report.
use std::process::Command;

#[test]
fn quiet_matches_the_report_for_every_step_in_the_chain() {
    let dir = fixtures::root().join(format!("e13-guard_replay-{}", std::process::id()));
    fixtures::build_fresh("fx-chain", &dir);
    for (range, code) in [
        ("HEAD~4..HEAD~3", 0),
        ("HEAD~3..HEAD~2", 1),
        ("HEAD~2..HEAD~1", 0),
        ("HEAD~1..HEAD", 1),
        ("HEAD..HEAD", 0),
        ("missing..HEAD", 3),
    ] {
        for quiet in [true, false] {
            let mut cmd = Command::new(env!("CARGO_BIN_EXE_swhy"));
            cmd.current_dir(&dir).args(["guard", "--diff", range]);
            if quiet {
                cmd.arg("--quiet");
            }
            let result = cmd.output().unwrap();
            assert_eq!(result.status.code(), Some(code), "{range}: {result:?}");
            if quiet && code != 3 {
                assert!(result.stdout.is_empty());
            }
        }
    }
    std::fs::remove_dir_all(dir).unwrap();
}
