//! `read_document` as the MCP server serves it to every session, and `dotori document`: the
//! parser process it starts for each read. The parser parses the file the MCP server sends on
//! its input and answers on its output, within the memory cap its environment sets.

use std::time::Duration;

use dotori_connectors::tool::basic::Files;
use dotori_connectors::tool::basic::Private;
use dotori_connectors::tool::document::Documents;
use dotori_connectors::tool::document::Parser;
use dotori_connectors::tool::document::READ_DOCUMENT;
use dotori_connectors::tool::document::ReadDocument;
use dotori_core::tool::ToolName;
use dotori_mcp::Tool;
use dotori_mcp::ToolFuture;
use serde_json::Value;

use crate::home::Home;

/// The command that starts the parser process.
pub(crate) const COMMAND: &str = "document";
const LIMIT: Duration = Duration::from_secs(60);

/// `read_document` for the MCP server: files where the basic tools may read them, with the
/// parser this binary serves.
#[derive(Debug)]
pub(crate) struct DocumentTool {
    tool: ReadDocument,
    description: String,
}

impl DocumentTool {
    pub(crate) fn new(home: &Home) -> Result<Self, String> {
        let program = std::env::current_exe().map_err(|error| error.to_string())?;
        Ok(Self {
            tool: ReadDocument {
                files: Files {
                    folder: home.work(),
                    private: Some(Private {
                        folder: home.root.clone(),
                        open: home.work(),
                    }),
                },
                documents: Documents {
                    cache: home.documents(),
                    parser: Parser {
                        program,
                        args: vec![String::from(COMMAND)],
                        limit: LIMIT,
                        memory: dotori_document::MEMORY,
                    },
                },
            },
            description: ReadDocument::description(&home.work().display().to_string()),
        })
    }
}

impl Tool for DocumentTool {
    fn name(&self) -> ToolName {
        ToolName::own(READ_DOCUMENT)
    }

    fn description(&self) -> &str {
        &self.description
    }

    fn input_schema(&self) -> Value {
        ReadDocument::input_schema()
    }

    fn call(&self, arguments: Value) -> ToolFuture<'_> {
        Box::pin(self.tool.call(arguments))
    }
}

/// Serves one read, refusing to start without the memory cap.
pub(crate) fn serve() -> Result<(), String> {
    if !dotori_native::memory_capped() {
        return Err(String::from(
            "the document parser runs only as read_document starts it, with its memory cap",
        ));
    }
    dotori_document::serve(std::io::stdin().lock(), std::io::stdout().lock())
        .map_err(|error| error.to_string())
}
