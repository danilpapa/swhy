//! Tauri IPC for the read-only history viewer. All repository work stays
//! off the UI thread, including opening files and executing selected tests.
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use swhy_core::{
    git::repo::Repo,
    parse::lang_for_path,
    query::{Details, Request, query_with_details},
    response::{History, Response},
    tests::guarding::run_selected,
};
use tauri::{async_runtime::spawn_blocking, ipc::Channel};

#[cfg(test)]
mod tests;

#[derive(Serialize)]
struct Opened {
    root: PathBuf,
    file: String,
    rev: String,
}

#[derive(Deserialize)]
struct Options {
    rev: String,
}

#[derive(Serialize)]
struct Timeline {
    history: History,
    #[serde(flatten)]
    details: Details,
}

#[derive(Serialize)]
struct Progress {
    id: String,
    status: &'static str,
    message: String,
}

fn error(e: impl std::fmt::Display) -> String {
    e.to_string()
}

fn repository(path: &Path) -> Result<(Repo, String), String> {
    let path = path.canonicalize().map_err(error)?;
    let dir = path.parent().ok_or("Укажите файл")?;
    let repo = Repo::discover(dir).map_err(error)?;
    let root = repo.workdir().ok_or("Нет рабочей копии")?;
    let file = path
        .strip_prefix(root)
        .map_err(error)?
        .to_str()
        .ok_or("Путь не в UTF-8")?;
    if lang_for_path(file).is_none() {
        return Err("Поддерживаются только файлы Swift и Objective-C".into());
    }
    Ok((repo, file.to_owned()))
}

fn locate(path: &Path) -> Result<Opened, String> {
    let (repo, file) = repository(path)?;
    let root = repo.workdir().ok_or("Нет рабочей копии")?.to_owned();
    let rev = repo.resolve("HEAD").map_err(error)?.to_string();
    Ok(Opened { root, file, rev })
}

fn source(path: &Path, rev: &str) -> Result<String, String> {
    let (repo, file) = repository(path)?;
    let blob = repo
        .blob_at(rev, &file)
        .map_err(error)?
        .ok_or("Файл отсутствует в выбранной ревизии")?;
    String::from_utf8(blob.data).map_err(error)
}

fn timeline(path: &Path, start: u32, end: u32, rev: String) -> Result<Timeline, String> {
    let (repo, file) = repository(path)?;
    let mut request = Request::new(
        repo.workdir().ok_or("Нет рабочей копии")?,
        file,
        (start, end),
    );
    request.rev = rev;
    let (answer, mut details) = query_with_details(&request);
    details.urls.retain(|_, url| task_link(url).is_ok());
    match answer {
        Response::History(history) => Ok(Timeline { history, details }),
        Response::Error(e) => Err(e.error.message),
    }
}

#[tauri::command]
async fn open_repo(path: PathBuf) -> Result<Opened, String> {
    spawn_blocking(move || locate(&path)).await.map_err(error)?
}

#[tauri::command]
async fn file_at(rev: String, path: PathBuf, on_data: Channel<String>) -> Result<(), String> {
    spawn_blocking(move || on_data.send(source(&path, &rev)?).map_err(error))
        .await
        .map_err(error)?
}

#[tauri::command]
async fn query(
    path: PathBuf,
    start: u32,
    end: u32,
    opts: Options,
    on_data: Channel<Timeline>,
) -> Result<(), String> {
    spawn_blocking(move || {
        on_data
            .send(timeline(&path, start, end, opts.rev)?)
            .map_err(error)
    })
    .await
    .map_err(error)?
}

#[tauri::command]
async fn run_tests(
    path: PathBuf,
    rev: String,
    ids: Vec<String>,
    on_progress: Channel<Progress>,
) -> Result<(), String> {
    spawn_blocking(move || {
        let (repo, _) = repository(&path)?;
        let root = repo.workdir().ok_or("Нет рабочей копии")?;
        for id in ids {
            on_progress
                .send(Progress {
                    id: id.clone(),
                    status: "running",
                    message: String::new(),
                })
                .map_err(error)?;
            let (status, message) = match run_selected(root, &rev, &id) {
                Ok(true) => ("passed", String::new()),
                Ok(false) => ("failed", "Тест не пройден".to_owned()),
                Err(e) => ("failed", e),
            };
            on_progress
                .send(Progress {
                    id,
                    status,
                    message,
                })
                .map_err(error)?;
        }
        Ok(())
    })
    .await
    .map_err(error)?
}

fn task_link(url: &str) -> Result<tauri::Url, String> {
    let link = tauri::Url::parse(url).map_err(error)?;
    if !matches!(link.scheme(), "https" | "http")
        || link.host_str().is_none()
        || !link.username().is_empty()
        || link.password().is_some()
    {
        return Err("Некорректная ссылка на задачу".into());
    }
    Ok(link)
}

// Keep the private files alive until the browser has opened them. Dropping
// Tauri's managed state removes them when the application exits.
type Cards = std::sync::Arc<std::sync::Mutex<Vec<tempfile::TempPath>>>;

fn local_card(key: &str, body: &str) -> Result<tempfile::TempPath, String> {
    use std::io::Write;
    let escape = |s: &str| {
        s.replace('&', "&amp;")
            .replace('<', "&lt;")
            .replace('>', "&gt;")
    };
    let mut file = tempfile::Builder::new()
        .prefix("swhy-")
        .suffix(".html")
        .tempfile()
        .map_err(error)?;
    let key = escape(key);
    let body = escape(body);
    write!(file, r#"<!doctype html><html lang="ru"><meta charset="utf-8">
<meta http-equiv="Content-Security-Policy" content="default-src 'none'; style-src 'unsafe-inline'">
<title>swhy · {key}</title>
<style>body{{margin:10vh auto;max-width:45rem;padding:2rem;color:#192f42;font:16px/1.6 system-ui}}b{{color:#067968}}pre{{white-space:pre-wrap;overflow-wrap:anywhere}}</style>
<b>swhy · Локальная история Git</b><h1>{key}</h1><pre>{body}</pre></html>"#).map_err(error)?;
    Ok(file.into_temp_path())
}

#[tauri::command]
async fn open_task(
    url: Option<String>,
    key: String,
    body: String,
    cards: tauri::State<'_, Cards>,
) -> Result<(), String> {
    let cards = cards.inner().clone();
    spawn_blocking(move || {
        let link = if let Some(url) = url {
            task_link(&url)?
        } else {
            let card = local_card(&key, &body)?;
            let link = tauri::Url::from_file_path(&card).map_err(|_| "Некорректный путь")?;
            cards.lock().map_err(error)?.push(card);
            link
        };
        #[cfg(target_os = "macos")]
        let browser = "/usr/bin/open";
        #[cfg(not(target_os = "macos"))]
        let browser = "xdg-open";
        if std::process::Command::new(browser)
            .arg(link.as_str())
            .status()
            .map_err(error)?
            .success()
        {
            Ok(())
        } else {
            Err("Не удалось открыть задачу".into())
        }
    })
    .await
    .map_err(error)?
}

pub fn run() {
    tauri::Builder::default()
        .manage(Cards::default())
        .invoke_handler(tauri::generate_handler![
            open_repo, file_at, query, run_tests, open_task
        ])
        .run(tauri::generate_context!())
        .expect("failed to start swhy");
}

/// Replay the read-only commands for a browser smoke test without a native window.
pub fn snapshot(path: &Path, line: u32) -> Result<impl Serialize, String> {
    #[derive(Serialize)]
    struct Snapshot {
        #[serde(flatten)]
        opened: Opened,
        code: String,
        result: Timeline,
    }
    let opened = locate(path)?;
    let code = source(path, &opened.rev)?;
    let result = timeline(path, line, line, opened.rev.clone())?;
    Ok(Snapshot {
        opened,
        code,
        result,
    })
}
