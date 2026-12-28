use dotori_core::BoxFuture;
use dotori_core::tool::ToolCall;
use dotori_core::tool::ToolError;
use dotori_core::tool::ToolOutput;
use dotori_core::tool::ToolSpec;
use dotori_core::tool::Toolbox;

use crate::browser_route::InTab;

/// The toolbox until the MCP server and the basic tools exist. Every call fails.
#[derive(Debug)]
pub(crate) struct NoTools;

impl InTab for NoTools {
    fn run_in(&self, _tab: String, call: ToolCall) -> BoxFuture<'_, Result<ToolOutput, ToolError>> {
        self.run(call)
    }
}

impl Toolbox for NoTools {
    fn specs(&self) -> Vec<ToolSpec> {
        Vec::new()
    }

    fn run(&self, call: ToolCall) -> BoxFuture<'_, Result<ToolOutput, ToolError>> {
        Box::pin(async move {
            Err(ToolError::new(format!(
                "there is no tool named `{}`",
                call.name
            )))
        })
    }
}
