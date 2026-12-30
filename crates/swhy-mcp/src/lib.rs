//! Typed MCP tools. Only rmcp writes to stdout.
use rmcp::{
    Json, ServerHandler, ServiceExt,
    handler::server::{router::tool::ToolRouter, wrapper::Parameters},
    model::{Implementation, ServerCapabilities, ServerConfig, Tool},
    schemars, tool, tool_handler, tool_router,
    transport::stdio,
};
use serde::Deserialize;
use swhy_core::{
    guard,
    query::{self, Request},
    response::{ErrorCode, History, ProtectedLineOut, Response},
};

pub const SERVER_NAME: &str = "swhy";
pub const RELATED_TESTS_DESCRIPTION: &str = "Before editing protected lines, run their guarding and history tests first, then covered tests. Returns test strengths and run commands (typically 100–1500 tokens). Set verify=true only in trusted repositories.";
const MAX_MCP_OUTPUT_TOKENS: usize = 25_000;

#[derive(schemars::JsonSchema, Deserialize)]
#[serde(deny_unknown_fields)]
struct HistoryInput {
    file: String,
    #[schemars(range(min = 1))]
    line_start: u32,
    #[schemars(range(min = 1))]
    line_end: u32,
    #[serde(default)]
    include_diffs: bool,
    #[serde(default = "default_events")]
    max_events: usize,
}
fn default_events() -> usize {
    20
}

#[derive(schemars::JsonSchema, Deserialize)]
#[serde(deny_unknown_fields)]
struct ProtectedInput {
    file: String,
    #[schemars(range(min = 1))]
    line_start: Option<u32>,
    #[schemars(range(min = 1))]
    line_end: Option<u32>,
}

#[derive(schemars::JsonSchema, serde::Serialize)]
struct ProtectedOutput {
    protected_lines: Vec<ProtectedLineOut>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    warnings: Vec<String>,
}

#[derive(schemars::JsonSchema, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RelatedTestsInput {
    pub file: String,
    #[schemars(range(min = 1))]
    pub line_start: u32,
    #[schemars(range(min = 1))]
    pub line_end: u32,
    #[serde(default)]
    pub verify: bool,
}

#[derive(schemars::JsonSchema, Deserialize)]
#[serde(deny_unknown_fields)]
struct ChangeInput {
    diff: Option<String>,
    #[serde(default)]
    staged: bool,
    #[serde(default)]
    run_tests: bool,
}

#[derive(Clone)]
pub struct SwhyServer {
    tool_router: ToolRouter<Self>,
}
impl Default for SwhyServer {
    fn default() -> Self {
        Self {
            tool_router: Self::tool_router(),
        }
    }
}

pub fn related_tests_tool() -> Tool {
    SwhyServer::tool_router()
        .get("related_tests")
        .expect("registered tool")
        .clone()
}

fn error(code: ErrorCode) -> String {
    format!(
        "{}: request failed",
        serde_json::to_value(code)
            .expect("error code")
            .as_str()
            .expect("string code")
    )
}

fn history(response: Response) -> Result<History, String> {
    match response {
        Response::History(h) => Ok(h),
        Response::Error(e) => Err(error(e.error.code)),
    }
}

async fn blocking<T: Send + 'static>(
    work: impl FnOnce() -> Result<T, String> + Send + 'static,
) -> Result<Json<T>, String> {
    tokio::task::spawn_blocking(work)
        .await
        .map_err(|_| error(ErrorCode::Internal))?
        .map(Json)
}

#[tool_router]
impl SwhyServer {
    #[tool(
        description = "Refactoring-aware history of lines in a Swift or Objective-C file. Returns only meaningful changes (formatting, moves and renames are skipped), linked Jira/GitHub tasks, protective lines added by bug fixes, and the tests that guard them. Call it BEFORE you edit or delete existing logic, especially checks that look redundant. Typical size: 300-1500 tokens."
    )]
    async fn code_history(
        &self,
        Parameters(args): Parameters<HistoryInput>,
    ) -> Result<Json<History>, String> {
        blocking(move || {
            let mut req = Request::new(".", args.file, (args.line_start, args.line_end));
            req.include_diffs = args.include_diffs;
            req.max_events = args.max_events;
            history(query::query(&req))
        })
        .await
    }

    #[tool(
        description = "Before deleting a check, inspect bug-fix protections in a range or the entire file. Returns protective lines, reasons, earlier regressions and linked tests (typically 100–1500 tokens)."
    )]
    async fn protected_lines(
        &self,
        Parameters(args): Parameters<ProtectedInput>,
    ) -> Result<Json<ProtectedOutput>, String> {
        blocking(move || {
            let mut req = Request::new(
                ".",
                args.file,
                (args.line_start.unwrap_or(1), args.line_end.unwrap_or(1)),
            );
            if args.line_end.is_none() {
                query::through_eof(&mut req).map_err(|e| error(e.code))?;
                if req.lines.1 == 0 && args.line_start.is_none() {
                    return Ok(ProtectedOutput {
                        protected_lines: vec![],
                        warnings: vec![],
                    });
                }
            }
            let h = history(query::query(&req))?;
            let mut warnings = h.warnings;
            if let Some(cut) = h.truncated
                && cut.contains("protected_lines")
            {
                warnings.push("protected_lines truncated; request a smaller range".into());
            }
            Ok(ProtectedOutput {
                protected_lines: h.protected_lines,
                warnings,
            })
        })
        .await
    }

    #[tool(description=RELATED_TESTS_DESCRIPTION)]
    async fn related_tests(
        &self,
        Parameters(args): Parameters<RelatedTestsInput>,
    ) -> Result<Json<History>, String> {
        blocking(move || {
            let req = Request::new(".", args.file, (args.line_start, args.line_end));
            history(query::related_tests(&req, args.verify, 30))
        })
        .await
    }

    #[tool(
        description = "Before committing or removing a check, review a unified diff against HEAD or staged changes. Returns affected lines, original fixes, previous regressions and related tests (roughly 70 tokens per warning plus test details). Set run_tests=true only in trusted repositories to run guarding and history tests on the working tree."
    )]
    async fn check_change(
        &self,
        Parameters(args): Parameters<ChangeInput>,
    ) -> Result<Json<guard::Report>, String> {
        blocking(move || {
            if args.staged == args.diff.is_some() {
                return Err("bad_range: provide either diff or staged=true".into());
            }
            let input = args
                .diff
                .as_deref()
                .map_or(guard::Input::Staged, guard::Input::Unified);
            let mut report = guard::check(std::path::Path::new("."), input, args.run_tests, false)
                .map_err(|_| error(ErrorCode::Internal))?;
            limit_report(&mut report);
            Ok(report)
        })
        .await
    }
}

// History is already bounded to 1,500 tokens by core. Guard reports can
// include the entire patch, so bound them separately at record boundaries.
fn limit_report(report: &mut guard::Report) {
    let size = |report: &guard::Report| serde_json::to_vec(report).expect("guard report").len();
    if size(report) <= 35_000 {
        return;
    }
    report
        .diagnostics
        .insert(0, "MCP output exceeds 10000 estimated tokens".into());
    let limit = MAX_MCP_OUTPUT_TOKENS * 7 / 2;
    if size(report) <= limit {
        return;
    }
    report
        .diagnostics
        .insert(1, "MCP output truncated; request a smaller diff".into());
    let mut excess = size(report) - limit;
    fn trim<T: serde::Serialize>(rows: &mut Vec<T>, keep: usize, excess: &mut usize) {
        while *excess > 0 && rows.len() > keep {
            let removed = serde_json::to_vec(&rows.pop().unwrap())
                .expect("guard row")
                .len();
            *excess = excess.saturating_sub(removed + usize::from(!rows.is_empty()));
        }
    }
    trim(&mut report.diagnostics, 2, &mut excess);
    trim(&mut report.tests, 0, &mut excess);
    trim(&mut report.warnings, 0, &mut excess);
}

#[tool_handler(router=self.tool_router)]
impl ServerHandler for SwhyServer {
    fn get_info(&self) -> ServerConfig {
        ServerConfig::new(ServerCapabilities::builder().enable_tools().build())
            .with_instructions(RELATED_TESTS_DESCRIPTION)
            .with_server_info(Implementation::new(SERVER_NAME, swhy_core::VERSION))
    }
}
/// Error of [`run_stdio`].
pub type Error = Box<dyn std::error::Error + Send + Sync + 'static>;

/// Serves MCP over the stdio transport until the client closes the connection.
pub async fn serve_stdio() -> Result<(), Error> {
    let service = SwhyServer::default().serve(stdio()).await?;
    service.waiting().await?;
    Ok(())
}

/// Starts a tokio runtime and runs [`serve_stdio`] on it. Entry point of
/// `swhy mcp`.
pub fn run_stdio() -> Result<(), Error> {
    let runtime = tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()?;
    runtime.block_on(serve_stdio())
}

#[cfg(test)]
mod tests {
    #[test]
    fn related_tests_describes_priority_and_opt_in_execution() {
        let tool = super::related_tests_tool();
        assert_eq!(tool.name, "related_tests");
        assert!(
            tool.description
                .unwrap()
                .contains("guarding and history tests first, then covered")
        );
        assert_eq!(tool.input_schema["properties"]["verify"]["default"], false);
    }

    #[test]
    fn oversized_reports_warn_then_drop_whole_records() {
        let mut report = super::guard::Report::default();
        report.diagnostics.push("x".repeat(35000));
        super::limit_report(&mut report);
        assert!(report.diagnostics[0].contains("10000"));
        assert_eq!(report.diagnostics.len(), 2);
        report.diagnostics = vec!["я".repeat(1000); 50];
        super::limit_report(&mut report);
        assert!(report.diagnostics[1].contains("truncated"));
        assert!(serde_json::to_vec(&report).unwrap().len() <= 87500);
        assert!(report.diagnostics.len() > 2);
    }
}
