use super::Tracker;
use crate::{git::repo::Repo, model::CommitType};
use reqwest::{Url, blocking::Client};
use serde_json::{Value, json};
use std::{
    io::Write,
    process::{Command, Stdio},
    sync::{Mutex, OnceLock},
    time::{Duration, SystemTime},
};

static CLIENT: OnceLock<Option<Client>> = OnceLock::new();
// A synchronous queue shared across concurrent queries. The limit in E8 is five.
static REQUEST: Mutex<()> = Mutex::new(());

impl Tracker {
    pub(super) fn request(&self, path: &str, payload: Option<Value>) -> Option<Value> {
        let url = Url::parse(&format!("{}{path}", self.settings.base_url)).ok()?;
        let local = matches!(url.host_str(), Some("127.0.0.1" | "[::1]"));
        if url.scheme() != "https" && !(url.scheme() == "http" && local) {
            return None;
        }
        let _permit = REQUEST.lock().ok()?;
        let client = CLIENT
            .get_or_init(|| {
                Client::builder()
                    .user_agent("swhy")
                    .redirect(reqwest::redirect::Policy::none())
                    .timeout(Duration::from_secs(12))
                    .build()
                    .ok()
            })
            .as_ref()?;
        for attempt in 0..2 {
            let mut req = if let Some(body) = &payload {
                client.post(url.clone()).json(body)
            } else {
                client.get(url.clone())
            };
            // Never let an untrusted checkout redirect environment credentials to another host.
            let origin = url.origin().ascii_serialization();
            if std::env::var("SWHY_TRACKER_ORIGIN")
                .unwrap_or_else(|_| "https://api.github.com".into())
                == origin
                && let Ok(token) = std::env::var("SWHY_TRACKER_TOKEN")
            {
                req = if self.settings.kind == "jira"
                    && self.settings.api_version != Some(2)
                    && let Some(email) = &self.settings.email
                {
                    req.basic_auth(email, Some(token))
                } else {
                    req.bearer_auth(token)
                };
            }
            let resp = req.send().ok()?;
            if resp.status().as_u16() != 429 || attempt == 1 {
                return resp.error_for_status().ok()?.json().ok();
            }
            let header = resp.headers().get("retry-after")?.to_str().ok()?;
            let delay = if let Ok(s) = header.parse() {
                Duration::from_secs(s)
            } else {
                httpdate::parse_http_date(header)
                    .ok()?
                    .duration_since(SystemTime::now())
                    .unwrap_or_default()
            };
            std::thread::sleep(delay);
        }
        None
    }

    // User-controlled executable, never selected by a checked-out configuration.
    pub(super) fn local_model(&self, repo: &Repo, sha: &str, message: &str) -> Option<CommitType> {
        let binary = std::env::var_os("SWHY_LOCAL_LLM")?;
        if !std::path::Path::new(&binary).is_absolute() {
            return None;
        }
        let output = Command::new("git")
            .current_dir(repo.workdir()?)
            .args(["show", "--no-ext-diff", "--no-textconv", "--format=", sha])
            .output()
            .ok()?;
        if !output.status.success() {
            return None;
        }
        let diff = String::from_utf8_lossy(&output.stdout)
            .lines()
            .take(200)
            .collect::<Vec<_>>()
            .join("\n");
        let mut child = Command::new(binary)
            .env_remove("SWHY_TRACKER_TOKEN")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .ok()?;
        let payload = json!({"message":message,"diff":diff,"classes":["bugfix","feature","refactoring","formatting","test","build","merge","unknown"]});
        let sent = child
            .stdin
            .take()?
            .write_all(payload.to_string().as_bytes());
        let answer = child.wait_with_output().ok()?;
        if !answer.status.success() || sent.is_err() {
            return None;
        }
        serde_json::from_slice(&answer.stdout).ok()
    }
}
