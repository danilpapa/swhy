//! MCP server of `swhy` over stdio.
//!
//! E13 exposes check_change. Remaining history tools belong to E14.
//!
//! Nothing in this crate prints: the standard output belongs to the rmcp
//! transport and carries JSON-RPC only.

use rmcp::{
    ErrorData, RoleServer, ServerHandler, ServiceExt,
    model::{
        CallToolRequestParams, CallToolResponse, CallToolResult, Implementation, JsonObject,
        ListToolsResult, PaginatedRequestParams, ServerCapabilities, ServerConfig, Tool,
    },
    service::RequestContext,
    transport::stdio,
};

/// Name the server reports in `serverInfo.name`.
pub const SERVER_NAME: &str = "swhy";

/// Parameters of the E12 query. Dispatch via MCP belongs to E14.
#[derive(rmcp::schemars::JsonSchema)]
#[schemars(crate = "rmcp::schemars")]
pub struct RelatedTestsInput {
    pub file: String,
    #[schemars(range(min = 1))]
    pub line_start: u32,
    #[schemars(range(min = 1))]
    pub line_end: u32,
    #[schemars(default)]
    pub verify: bool,
}

/// Describe the tool without advertising a handler before dispatch is available.
pub fn related_tests_tool() -> Tool {
    Tool::new(
        "related_tests",
        RELATED_TESTS_DESCRIPTION,
        JsonObject::new(),
    )
    .with_input_schema::<RelatedTestsInput>()
}

/// Shared by the tool and initialization instructions.
pub const RELATED_TESTS_DESCRIPTION: &str = "Find tests for protected lines and their run commands. Set verify=true only in trusted repositories. Before editing protected lines, run their guarding and history tests first, then covered tests. \
     Use swhy tests <file> <start>-<end> to find the test commands.";

/// The `swhy` MCP server.
#[derive(Debug, Clone, Default)]
pub struct SwhyServer;

#[derive(rmcp::schemars::JsonSchema, serde::Deserialize)]
#[schemars(crate = "rmcp::schemars")]
#[serde(deny_unknown_fields)]
struct ChangeInput {
    diff: Option<String>,
    #[serde(default)]
    staged: bool,
    #[serde(default)]
    run_tests: bool,
}

fn check_change_tool() -> Tool {
    Tool::new(
        "check_change",
        "Before committing or removing a check, review a unified diff against HEAD or staged changes. \
         Returns affected lines, original fixes, previous regressions and related tests \
         (roughly 70 tokens per warning plus test details). \
         Set run_tests=true only in trusted repositories to run guarding and history tests on the working tree.",
        JsonObject::new(),
    )
    .with_input_schema::<ChangeInput>()
}

impl ServerHandler for SwhyServer {
    async fn list_tools(
        &self,
        _: Option<PaginatedRequestParams>,
        _: RequestContext<RoleServer>,
    ) -> Result<ListToolsResult, ErrorData> {
        Ok(ListToolsResult::with_all_items(vec![check_change_tool()]))
    }
    fn get_tool(&self, name: &str) -> Option<Tool> {
        (name == "check_change").then(check_change_tool)
    }
    async fn call_tool(
        &self,
        request: CallToolRequestParams,
        _: RequestContext<RoleServer>,
    ) -> Result<CallToolResponse, ErrorData> {
        use swhy_core::guard::{self, Input};
        if request.name != "check_change" {
            return Err(ErrorData::invalid_params("unknown tool", None));
        }
        let args: ChangeInput = serde_json::from_value(serde_json::Value::Object(
            request.arguments.unwrap_or_default(),
        ))
        .map_err(|e| ErrorData::invalid_params(e.to_string(), None))?;
        if args.staged == args.diff.is_some() {
            return Err(ErrorData::invalid_params(
                "provide either diff or staged=true",
                None,
            ));
        }
        let result = tokio::task::spawn_blocking(move || {
            let input = args.diff.as_deref().map_or(Input::Staged, Input::Unified);
            guard::check(std::path::Path::new("."), input, args.run_tests, false)
        })
        .await
        .map_err(|e| ErrorData::internal_error(e.to_string(), None))?;
        Ok(match result {
            Ok(report) => CallToolResult::structured(serde_json::json!(report)),
            Err(message) => CallToolResult::structured_error(serde_json::json!({"error":message})),
        }
        .into())
    }

    // Without this override the server would introduce itself as `rmcp`.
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
    let service = SwhyServer.serve(stdio()).await?;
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
}
