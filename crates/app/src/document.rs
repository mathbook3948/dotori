//! How this PC reads documents, `read_document` as the MCP server serves it to sub-sessions, and
//! `dotori document`: the parser process each read starts. The parser parses the file it is sent
//! on its input and answers on its output, within the memory cap its environment sets.

use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use dotori_connectors::sandbox::Sandbox;
use dotori_connectors::tool::basic::Files;
use dotori_connectors::tool::document::Documents;
use dotori_connectors::tool::document::Parser;
use dotori_connectors::tool::document::READ_DOCUMENT;
use dotori_connectors::tool::document::ReadDocument;
use dotori_core::tool::ToolName;
use dotori_mcp::Given;
use dotori_mcp::Tool;
use dotori_mcp::ToolFuture;
use dotori_reach::Reach;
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

/// How the documents of this PC are read: by the parser this binary serves, with what it parsed
/// kept in `home`.
pub(crate) fn documents(home: &Home) -> Documents {
    let program = dotori_native::own_program().unwrap_or_else(|error| {
        eprintln!("dotori: documents cannot be read, since this program is not found: {error}");
        PathBuf::new()
    });
    let reach = Reach::here(Some(home.private()));
    Documents {
        cache: home.documents(),
        parser: Parser {
            program,
            args: vec![String::from(COMMAND)],
            limit: LIMIT,
            memory: dotori_document::MEMORY,
            sandbox: Some(Arc::new(
                Sandbox::new(&home.private()).hiding_secrets(reach),
            )),
        },
    }
}

impl DocumentTool {
    pub(crate) fn new(home: &Home) -> Self {
        Self {
            tool: ReadDocument {
                files: Files {
                    folder: home.work(),
                    reach: Reach::here(Some(home.private())),
                },
                documents: documents(home),
            },
            description: ReadDocument::description(&home.work().display().to_string(), ""),
        }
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

    fn marks_next(&self) -> bool {
        true
    }

    fn only_in_runs(&self) -> bool {
        true
    }

    fn call(&self, arguments: Value) -> ToolFuture<'_> {
        Box::pin(async move { self.tool.call(arguments).await.map(Given::from) })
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
