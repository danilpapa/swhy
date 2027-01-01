//! `swhy`: history of Swift and Objective-C code.
//!
//! Exit codes: 0 — answer; 3 — error (the error answer `swhy/1` is on
//! stdout); 2 — wrong usage (clap).

use std::{path::PathBuf, process::ExitCode};

use clap::{Args, Parser, Subcommand};
use swhy_core::{
    cache::{self, Cache},
    git::repo::Repo,
    query::{self, CacheLocation, Request},
    response::{ErrorCode, ErrorResponse, Response},
};

/// Exit code for errors (docs/TZ.md, "Интерфейсы": «3 — ошибка»).
const EXIT_ERROR: u8 = 3;

#[derive(Debug, Parser)]
#[command(
    name = "swhy",
    version,
    about = "Refactoring-aware history of Swift and Objective-C code",
    arg_required_else_help = true,
    args_conflicts_with_subcommands = true
)]
struct Cli {
    #[command(subcommand)]
    command: Option<Command>,
    #[command(flatten)]
    history: HistoryArgs,
}

#[derive(Debug, Clone, Copy, clap::ValueEnum)]
enum Format {
    Compact,
    Full,
    Text,
}

/// `swhy <file> <start>-<end>`
#[derive(Debug, Args)]
struct HistoryArgs {
    /// Swift or Objective-C file, relative to the current directory
    #[arg(requires = "range")]
    file: Option<String>,
    /// Lines `<start>-<end>`, 1-based, inclusive
    #[arg(requires = "file")]
    range: Option<String>,
    /// Revision to start from
    #[arg(long, default_value = "HEAD")]
    rev: String,
    #[arg(long,value_enum,default_value_t=Format::Compact)]
    format: Format,
}

#[derive(Debug, Subcommand)]
enum Command {
    /// History of a symbol, e.g. 'swift:CardViewModel.reloadCards()'
    Symbol {
        key: String,
        #[arg(long, default_value = "HEAD")]
        rev: String,
        #[arg(long,value_enum,default_value_t=Format::Compact)]
        format: Format,
    },
    /// Check staged changes or an explicit pair of revisions for protected lines
    Guard {
        #[arg(long, conflicts_with = "diff")]
        staged: bool,
        #[arg(long, value_name = "A..B")]
        diff: Option<String>,
        /// Execute related tests in the current working tree (trusted repositories only)
        #[arg(long)]
        run_tests: bool,
        #[arg(long, value_enum, default_value_t=FailOn::Touched)]
        fail_on: FailOn,
        /// Return status only
        #[arg(long)]
        quiet: bool,
        #[arg(long, conflicts_with_all=["diff","staged","run_tests","fail_on","quiet"])]
        install_hook: bool,
    },
    /// List tests related to protected lines
    Tests {
        file: String,
        range: String,
        /// Run selected tests in an isolated worktree (trusted repositories only)
        #[arg(long)]
        verify: bool,
        /// Maximum candidates per line for verification
        #[arg(long, default_value_t = 30)]
        limit: usize,
    },
    /// Show protected ranges and their original fixes
    Protected {
        file: String,
        range: Option<String>,
        #[arg(long, default_value = "HEAD")]
        rev: String,
    },
    /// Print repository-wide formatting commits for .git-blame-ignore-revs
    IgnoreRevs,
    /// Run the MCP server on stdin/stdout
    Mcp,
    /// Manage the cache in <git-common-dir>/swhy/cache.sqlite
    Cache {
        #[command(subcommand)]
        action: CacheAction,
    },
}

#[derive(Debug, Subcommand)]
enum CacheAction {
    /// Print the rows of every cache table
    Stats,
    /// Delete the cache file
    Clear,
    /// Compute ahead: parse the Swift and Objective-C files under <path> and
    /// list the commits of each
    Warm {
        /// File or directory, relative to the current directory
        path: String,
        /// Revision whose files are warmed
        #[arg(long, default_value = "HEAD")]
        rev: String,
    },
}

/// `<start>-<end>`, both 1-based.
fn parse_range(text: &str) -> Option<(u32, u32)> {
    let (a, b) = text.split_once('-')?;
    Some((a.trim().parse().ok()?, b.trim().parse().ok()?))
}

fn print(response: &Response) -> ExitCode {
    println!("{}", response.to_json());
    if response.is_error() {
        ExitCode::from(EXIT_ERROR)
    } else {
        ExitCode::SUCCESS
    }
}

fn error(code: ErrorCode, message: impl Into<String>) -> ExitCode {
    print(&Response::Error(ErrorResponse::new(code, message)))
}

fn cwd() -> PathBuf {
    std::env::current_dir().unwrap_or_else(|_| PathBuf::from("."))
}

fn history(args: HistoryArgs) -> ExitCode {
    let (Some(file), Some(range)) = (args.file, args.range) else {
        return error(ErrorCode::BadRange, "usage: swhy <file> <start>-<end>");
    };
    let Some(lines) = parse_range(&range) else {
        return error(
            ErrorCode::BadRange,
            format!("{range}: expected <start>-<end>, for example 42-58"),
        );
    };
    let mut request = Request::new(cwd(), file, lines);
    request.rev = args.rev;
    request.include_diffs = matches!(args.format, Format::Full);
    display(&query::query(&request), args.format)
}

fn display(response: &Response, format: Format) -> ExitCode {
    if let (Format::Text, Response::History(h)) = (format, response) {
        println!("{}", h.timeline());
        ExitCode::SUCCESS
    } else {
        print(response)
    }
}

fn cache_command(action: CacheAction) -> ExitCode {
    let repo = match Repo::discover(&cwd()) {
        Ok(repo) => repo,
        Err(e) => return error(ErrorCode::NotARepo, e.to_string()),
    };
    let path = cache::cache_path(repo.common_dir());
    let output = match action {
        CacheAction::Stats => {
            let mut tables = serde_json::Map::new();
            let exists = path.is_file();
            if exists {
                match Cache::open(&path) {
                    Ok(cache) => {
                        for table in cache::TABLES {
                            let rows = cache.rows(table).unwrap_or(0);
                            tables.insert(table.to_string(), rows.into());
                        }
                    }
                    Err(e) => return error(ErrorCode::Internal, e.to_string()),
                }
            } else {
                for table in cache::TABLES {
                    tables.insert(table.to_string(), 0.into());
                }
            }
            let bytes = std::fs::metadata(&path).map(|m| m.len()).unwrap_or(0);
            serde_json::json!({
                "cache": path.display().to_string(),
                "bytes": bytes,
                "tables": tables,
            })
        }
        CacheAction::Clear => {
            let mut removed = false;
            for suffix in ["", "-journal", "-wal", "-shm"] {
                let file = PathBuf::from(format!("{}{suffix}", path.display()));
                if file.is_file() {
                    if let Err(e) = std::fs::remove_file(&file) {
                        return error(ErrorCode::Internal, format!("{}: {e}", file.display()));
                    }
                    removed = true;
                }
            }
            serde_json::json!({ "cache": path.display().to_string(), "cleared": removed })
        }
        CacheAction::Warm { path: target, rev } => {
            match query::warm(&cwd(), &target, &rev, &CacheLocation::Repository) {
                Ok(report) => serde_json::to_value(report).expect("the report serialises"),
                Err(e) => return error(e.code, e.message),
            }
        }
    };
    println!("{output}");
    ExitCode::SUCCESS
}

#[derive(Debug, Clone, Copy, clap::ValueEnum)]
enum FailOn {
    Touched,
    Failing,
}

fn main() -> ExitCode {
    let cli = Cli::parse();
    match cli.command {
        Some(Command::Symbol { key, rev, format }) => {
            match query::symbol(&cwd(), &key, &rev, matches!(format, Format::Full)) {
                Ok(answer) => display(&answer, format),
                Err(e) => error(e.code, e.message),
            }
        }
        Some(Command::Guard {
            diff,
            run_tests,
            fail_on,
            quiet,
            install_hook,
            ..
        }) => {
            use swhy_core::guard::{self, Input};
            if install_hook {
                return match guard::install(&cwd()) {
                    Ok(installed) => {
                        println!(
                            "{}",
                            if installed {
                                serde_json::json!({"installed":true})
                            } else {
                                serde_json::json!({"installed":false,"add":"swhy guard"})
                            }
                        );
                        ExitCode::SUCCESS
                    }
                    Err(e) => error(ErrorCode::Internal, e),
                };
            }
            let input = diff.as_deref().map_or(Input::Staged, Input::Range);
            match guard::check(&cwd(), input, run_tests, quiet) {
                Ok(report) => {
                    if !quiet {
                        println!(
                            "{}",
                            serde_json::to_string(&report).expect("serializable report")
                        );
                    }
                    let fail = match fail_on {
                        FailOn::Touched => !report.warnings.is_empty(),
                        FailOn::Failing => report.tests.iter().any(|t| !t.passed),
                    };
                    ExitCode::from(u8::from(fail))
                }
                Err(e) => error(ErrorCode::Internal, e),
            }
        }
        Some(Command::Tests {
            file,
            range,
            verify,
            limit,
        }) => {
            let Some(lines) = parse_range(&range) else {
                return error(ErrorCode::BadRange, "expected <start>-<end>");
            };
            print(&query::related_tests(
                &Request::new(cwd(), file, lines),
                verify,
                limit,
            ))
        }
        Some(Command::Protected { file, range, rev }) => {
            let Some(lines) = range.as_deref().map_or(Some((1, 1)), parse_range) else {
                return error(ErrorCode::BadRange, "expected <start>-<end>");
            };
            let mut request = Request::new(cwd(), file, lines);
            request.rev = rev;
            match query::protected(&request, range.is_none()) {
                Ok(report) => {
                    println!(
                        "{}",
                        serde_json::to_string(&report).expect("serializable report")
                    );
                    ExitCode::SUCCESS
                }
                Err(e) => error(e.code, e.message),
            }
        }
        Some(Command::Mcp) => match swhy_mcp::run_stdio() {
            Ok(()) => ExitCode::SUCCESS,
            Err(error) => {
                eprintln!("swhy mcp: {error}");
                ExitCode::from(EXIT_ERROR)
            }
        },
        Some(Command::IgnoreRevs) => {
            let repo = match Repo::discover(&cwd()) {
                Ok(repo) => repo,
                Err(e) => return error(ErrorCode::NotARepo, e.to_string()),
            };
            match swhy_core::git::ignore::ignore_revs(&repo) {
                Ok(revs) => {
                    for rev in revs {
                        println!("{rev}");
                    }
                    ExitCode::SUCCESS
                }
                Err(e) => error(ErrorCode::Internal, e.to_string()),
            }
        }
        Some(Command::Cache { action }) => cache_command(action),
        None => history(cli.history),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ranges() {
        assert_eq!(parse_range("42-58"), Some((42, 58)));
        assert_eq!(parse_range("1-1"), Some((1, 1)));
        assert_eq!(parse_range("42"), None);
        assert_eq!(parse_range("a-b"), None);
        assert_eq!(parse_range("-3"), None);
    }
}
