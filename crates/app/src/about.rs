//! What dotori says about itself: its version, its license, where its source is, and the notices
//! of what it is built from that every package carries beside the program.

use std::path::Path;
use std::path::PathBuf;

/// What dotori is called, whatever the owner named the assistant.
pub(crate) const NAME: &str = env!("CARGO_PKG_NAME");

/// This build's version, such as `0.1.1`.
pub(crate) const VERSION: &str = env!("CARGO_PKG_VERSION");

/// The licenses dotori is under, as its manifest names them.
pub(crate) const LICENSE: &str = env!("CARGO_PKG_LICENSE");

/// Where dotori's source is.
pub(crate) const SOURCE: &str = env!("CARGO_PKG_REPOSITORY");

/// Where to tell dotori's makers about a problem.
pub(crate) const ISSUES: &str = concat!(env!("CARGO_PKG_REPOSITORY"), "/issues");

const NOTICES: &str = "THIRD-PARTY-NOTICES.html";

/// The notices file the package that holds `program` carries: beside the program in the Windows
/// install and the Linux archive, in the bundle's resources on macOS, and in the package's doc
/// folder when a Linux package put the program in a `bin` folder. A build that no package
/// carries has none.
pub(crate) fn notices(program: &Path) -> Option<PathBuf> {
    let folder = program.parent()?;
    let up = folder.parent();
    [
        Some(folder.join(NOTICES)),
        up.map(|up| up.join("Resources").join(NOTICES)),
        up.map(|up| up.join("share").join("doc").join("dotori").join(NOTICES)),
    ]
    .into_iter()
    .flatten()
    .find(|path| path.is_file())
}

/// The address of the source, without its scheme, as a row shows it.
pub(crate) fn source_shown() -> &'static str {
    SOURCE.trim_start_matches("https://")
}

#[cfg(test)]
#[path = "about.test.rs"]
mod tests;
