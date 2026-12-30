//! E12. Execute one selected test at a time in a disposable checkout.

use super::guarding::Candidate;
use crate::model::TestFramework;
use serde_json::Value;
use std::{
    fs,
    path::{Path, PathBuf},
    process::{Command, Stdio},
    time::{Duration, Instant},
};

#[derive(serde::Deserialize)]
struct Config {
    tests: Option<Xcode>,
}
#[derive(serde::Deserialize, Default)]
#[serde(default)]
struct Xcode {
    workspace: String,
    scheme: String,
    destination: String,
}

fn config(root: &Path) -> Result<Option<Xcode>, String> {
    let file = root.join(".swhy.toml");
    if !file.exists() {
        return Ok(None);
    }
    let cfg: Config = toml::from_str(&fs::read_to_string(file).map_err(err)?).map_err(err)?;
    let Some(x) = cfg.tests else { return Ok(None) };
    let fields = [&x.workspace, &x.scheme, &x.destination];
    if fields.iter().all(|s| s.is_empty()) {
        return Ok(None);
    }
    if fields.iter().any(|s| s.is_empty()) {
        return Err("incomplete [tests] configuration".into());
    }
    Ok(Some(x))
}

fn filter(id: &str, framework: TestFramework) -> String {
    let (suite, function) = id.rsplit_once('/').unwrap_or(("", id));
    let name = format!(
        "{}/{}",
        suite.replace('/', "."),
        selector(function, framework)
    );
    format!("^{}(/|$)", regex::escape(&name))
}
fn selector(id: &str, framework: TestFramework) -> &str {
    match framework {
        TestFramework::XCTest => id.strip_suffix("()").unwrap_or(id),
        TestFramework::SwiftTesting => id,
    }
}
fn quote(s: &str) -> String {
    format!("'{}'", s.replace('\'', "'\"'\"'"))
}

pub fn run_command(root: &Path, id: &str, framework: TestFramework) -> String {
    let mut cmd = String::from("xcodebuild test");
    if let Ok(Some(x)) = config(root) {
        cmd.push_str(&format!(
            " -workspace {} -scheme {} -destination {}",
            quote(&x.workspace),
            quote(&x.scheme),
            quote(&x.destination)
        ));
    } else if root.join("Package.swift").is_file() {
        return format!("swift test --filter {}", quote(&filter(id, framework)));
    }
    format!("{cmd} -only-testing:{}", quote(selector(id, framework)))
}
pub(super) fn err(e: impl std::fmt::Display) -> String {
    e.to_string()
}

fn same_path(a: &Path, b: &Path) -> bool {
    a == b || a.canonicalize().is_ok_and(|p| p == b)
}

fn xccov_hit(data: &Value, file: &Path, line: u32) -> bool {
    data.as_object().is_some_and(|obj| {
        obj.iter().any(|(path, values)| {
            same_path(Path::new(path), file)
                && values.as_array().is_some_and(|rows| {
                    rows.iter().any(|row| {
                        row["line"] == line
                            && row["isExecutable"] == true
                            && row["executionCount"].as_u64().unwrap_or(0) > 0
                    })
                })
        })
    })
}

// LLVM regions may start on a preceding line. A zero-count else body does
// not cancel the nonzero count of the condition that precedes it.
fn llvm_hit(data: &Value, file: &Path, line: u32) -> bool {
    data["data"]
        .as_array()
        .into_iter()
        .flatten()
        .flat_map(|d| d["files"].as_array().into_iter().flatten())
        .any(|f| {
            let Some(name) = f["filename"].as_str() else {
                return false;
            };
            if !same_path(Path::new(name), file) {
                return false;
            }
            let Some(segments) = f["segments"].as_array() else {
                return false;
            };
            segments.iter().enumerate().any(|(i, s)| {
                let Some(start) = s[0].as_u64() else {
                    return false;
                };
                let n = u64::from(line);
                start <= n
                    && s[3] == true
                    && s[5] != true
                    && s[2].as_u64().unwrap_or(0) > 0
                    && segments.get(i + 1).is_none_or(|next| {
                        let end = next[0].as_u64().unwrap_or(0);
                        n < end || (n == end && next[1].as_u64().unwrap_or(0) > 1)
                    })
            })
        })
}

fn case_result(nodes: &Value, id: &str) -> Option<bool> {
    fn walk(nodes: &Value, target: &str, name: &str, in_bundle: bool) -> Option<bool> {
        for n in nodes.as_array()? {
            let in_bundle = if n["nodeType"] == "Unit test bundle" {
                n["name"] == target
            } else {
                in_bundle
            };
            if in_bundle && n["nodeType"] == "Test Case" && n["nodeIdentifier"] == name {
                return match n["result"].as_str()? {
                    "Passed" => Some(true),
                    "Failed" => Some(false),
                    _ => None,
                };
            }
            if let Some(result) = walk(&n["children"], target, name, in_bundle) {
                return Some(result);
            }
        }
        None
    }
    let (target, name) = id.split_once('/')?;
    walk(nodes, target, name, false)
}

pub(crate) struct Runner {
    root: PathBuf,
    scratch: PathBuf,
    xcode: Option<Xcode>,
    spec: Option<PathBuf>,
    iteration: u64,
}

impl Runner {
    pub fn new(source: &Path, root: &Path, scratch: &Path) -> Result<Self, String> {
        let xcode = config(source)?;
        if xcode.is_none() && !root.join("Package.swift").is_file() {
            return Err(
                "verification needs [tests] workspace, scheme and destination or Package.swift"
                    .into(),
            );
        }
        Ok(Self {
            root: root.into(),
            scratch: scratch.into(),
            xcode,
            spec: None,
            iteration: 0,
        })
    }

    // Redirect both streams to a private file: even a verbose test cannot
    // fill a pipe while the parent polls its deadline.
    fn execute(&self, cmd: &mut Command, seconds: u64) -> Result<(bool, String), String> {
        let path = self.scratch.join("run.log");
        let log = fs::File::create(&path).map_err(err)?;
        cmd.current_dir(&self.root)
            .stdin(Stdio::null())
            .stderr(log.try_clone().map_err(err)?)
            .stdout(log);
        #[cfg(unix)]
        std::os::unix::process::CommandExt::process_group(cmd, 0);
        let mut child = cmd.spawn().map_err(err)?;
        let start = Instant::now();
        loop {
            if let Some(status) = child.try_wait().map_err(err)? {
                return Ok((
                    status.success(),
                    String::from_utf8_lossy(&fs::read(path).map_err(err)?).into_owned(),
                ));
            }
            if start.elapsed() >= Duration::from_secs(seconds) {
                #[cfg(unix)]
                let _ = Command::new("kill")
                    .args(["-KILL", "--", &format!("-{}", child.id())])
                    .status();
                let _ = child.kill();
                let _ = child.wait();
                return Err("verification timed out".into());
            }
            std::thread::sleep(Duration::from_millis(40));
        }
    }

    pub fn build(&mut self, coverage: bool) -> Result<bool, String> {
        let Some(x) = &self.xcode else {
            let mut cmd = Command::new("swift");
            cmd.args(["build", "--build-tests"]);
            if coverage {
                cmd.arg("--enable-code-coverage");
            }
            return self.execute(&mut cmd, 1200).map(|r| r.0);
        };
        let dd = self.scratch.join("dd");
        let mut cmd = Command::new("xcodebuild");
        cmd.args([
            "build-for-testing",
            "-workspace",
            &x.workspace,
            "-scheme",
            &x.scheme,
            "-destination",
            &x.destination,
            "-derivedDataPath",
        ])
        .arg(&dd)
        .args(["-enableCodeCoverage", if coverage { "YES" } else { "NO" }]);
        if !self.execute(&mut cmd, 1200)?.0 {
            return Ok(false);
        }
        let specs: Vec<_> = fs::read_dir(dd.join("Build/Products"))
            .map_err(err)?
            .filter_map(Result::ok)
            .map(|entry| entry.path())
            .filter(|p| p.extension().is_some_and(|e| e == "xctestrun"))
            .collect();
        let [spec] = specs.as_slice() else {
            return Err("expected one xctestrun specification".into());
        };
        self.spec = Some(spec.clone());
        Ok(true)
    }

    /// Only a confirmed test failure is red. Missing results, filter misses,
    /// bad bundles and process timeouts must never count as a caught mutant.
    pub fn run(
        &mut self,
        c: &Candidate,
        coverage: Option<(&Path, u32)>,
    ) -> Result<(bool, bool), String> {
        let Some(x) = &self.xcode else {
            return self.swift(c, coverage);
        };
        self.iteration += 1;
        let bundle = self.scratch.join(format!("{}.xcresult", self.iteration));
        let mut cmd = Command::new("xcodebuild");
        cmd.args(["test-without-building", "-xctestrun"])
            .arg(self.spec.as_ref().ok_or("missing xctestrun")?)
            .args([
                "-destination",
                &x.destination,
                "-parallel-testing-enabled",
                "NO",
                "-test-timeouts-enabled",
                "YES",
                "-enableCodeCoverage",
                if coverage.is_some() { "YES" } else { "NO" },
                "-resultBundlePath",
            ])
            .arg(&bundle)
            .arg(format!("-only-testing:{}", selector(&c.id, c.framework)));
        let (ok, _) = self.execute(&mut cmd, 180)?;
        let results = self.json(
            Command::new("xcrun")
                .args([
                    "xcresulttool",
                    "get",
                    "test-results",
                    "tests",
                    "--compact",
                    "--path",
                ])
                .arg(&bundle),
        )?;
        let passed = case_result(&results["testNodes"], &c.id)
            .ok_or_else(|| format!("unconfirmed test ID {}", c.id))?;
        if passed != ok {
            return Err(format!("inconsistent xcodebuild result for {}", c.id));
        }
        let hit = if let Some((file, line)) = coverage {
            let report = self.json(
                Command::new("xcrun")
                    .args(["xccov", "view", "--archive", "--json", "--file"])
                    .arg(file)
                    .arg(bundle),
            )?;
            xccov_hit(&report, file, line)
        } else {
            false
        };
        Ok((passed, hit))
    }

    fn json(&self, cmd: &mut Command) -> Result<Value, String> {
        let out = cmd.current_dir(&self.root).output().map_err(err)?;
        if !out.status.success() {
            return Err(format!("{} failed", cmd.get_program().to_string_lossy()));
        }
        serde_json::from_slice(&out.stdout).map_err(err)
    }
    fn swift(&self, c: &Candidate, coverage: Option<(&Path, u32)>) -> Result<(bool, bool), String> {
        let mut cmd = Command::new("swift");
        cmd.args([
            "test",
            "--skip-build",
            "--filter",
            &filter(&c.id, c.framework),
        ]);
        let report = if coverage.is_some() {
            cmd.arg("--enable-code-coverage");
            // SwiftPM runs llvm-profdata merge and llvm-cov export itself.
            let (ok, path) = self.execute(
                Command::new("swift").args(["test", "--show-codecov-path"]),
                60,
            )?;
            if !ok {
                return Err("cannot locate SwiftPM coverage".into());
            }
            Some(PathBuf::from(path.trim()))
        } else {
            None
        };
        let (passed, log) = self.execute(&mut cmd, 180)?;
        let result = match c.framework {
            TestFramework::XCTest => {
                if passed {
                    "Executed 1 test, with 0 failures"
                } else {
                    "Test Case '"
                }
            }
            TestFramework::SwiftTesting => {
                if passed {
                    "Test run with 1 test "
                } else {
                    "failed after"
                }
            }
        };
        if !log.contains(result)
            || (!passed && !log.contains(" failed"))
            || log.contains("1 test skipped")
        {
            return Err(format!("unconfirmed SwiftPM test result for {}", c.id));
        }
        let hit = if let (Some((file, line)), Some(report)) = (coverage, report) {
            let data = serde_json::from_slice(&fs::read(report).map_err(err)?).map_err(err)?;
            llvm_hit(&data, file, line)
        } else {
            false
        };
        Ok((passed, hit))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn coverage_counts_the_region_entering_the_guard() {
        let data = json!({"data":[{"files":[{"filename":"/repo/C.swift","segments":[
            [1,41,1,true,true,false],[2,27,0,true,true,false],
            [2,39,1,true,true,false],[4,2,0,false,false,false]
        ]}]}]});
        assert!(llvm_hit(&data, Path::new("/repo/C.swift"), 2));
        assert!(!llvm_hit(&data, Path::new("/repo/B.swift"), 2));
        assert!(!llvm_hit(&data, Path::new("/repo/C.swift"), 5));
    }
    #[test]
    fn xcode_requires_matching_case_and_executable_line() {
        let data = json!({"testNodes":[{"name":"Tests","nodeType":"Unit test bundle","children":[
            {"nodeType":"Test Case","nodeIdentifier":"Suite/x()","result":"Passed"}
        ]}]});
        assert_eq!(
            case_result(&data["testNodes"], "Tests/Suite/x()"),
            Some(true)
        );
        assert_eq!(case_result(&data["testNodes"], "Other/Suite/x()"), None);
        let counts = json!({"/repo/C.swift":[{"line":2,"isExecutable":false,"executionCount":1},{"line":3,"isExecutable":true,"executionCount":2}]});
        assert!(!xccov_hit(&counts, Path::new("/repo/C.swift"), 2));
        assert!(xccov_hit(&counts, Path::new("/repo/C.swift"), 3));
    }
    #[test]
    fn spm_filters_do_not_match_namesakes() {
        let pattern = filter(
            "CardsTests/ReloadTests/positive()",
            TestFramework::SwiftTesting,
        );
        let regex = regex::Regex::new(&pattern).unwrap();
        assert!(regex.is_match("CardsTests.ReloadTests/positive()/Case.swift:1"));
        assert!(!regex.is_match("OtherTests.ReloadTests/positive()"));
        let pattern = filter("CardsTests/CardTests/testNegative()", TestFramework::XCTest);
        assert!(
            regex::Regex::new(&pattern)
                .unwrap()
                .is_match("CardsTests.CardTests/testNegative")
        );
    }
}
