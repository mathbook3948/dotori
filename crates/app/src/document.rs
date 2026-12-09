//! `dotori document`: the parser process `read_document` starts for each read. It parses the
//! file the daemon sends on its input and answers on its output, within the memory cap its
//! environment sets.

/// The command that starts the parser process.
pub(crate) const COMMAND: &str = "document";

/// Serves one read, refusing to start without the memory cap.
pub(crate) fn serve() -> Result<(), String> {
    if !dotori_document::memory_capped() {
        return Err(String::from(
            "the document parser runs only as read_document starts it, with its memory cap",
        ));
    }
    dotori_document::serve(std::io::stdin().lock(), std::io::stdout().lock())
        .map_err(|error| error.to_string())
}
