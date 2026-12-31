//! Where the page a browser opens is. A package carries it in the folder `web`: beside the program
//! in the Windows install and the Linux archive, in the bundle's resources on macOS, and in
//! `share/dotori` when a Linux package put the program in a `bin` folder. A debug build carries
//! none, so it takes the one in the repository it was built from, and makes it there when the owner
//! lets browsers in.

use std::path::Path;
use std::path::PathBuf;
use std::thread::JoinHandle;

const FOLDER: &str = "web";

/// Whether this build has a page to give a browser.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Page {
    /// It has the one in this folder.
    Ready(PathBuf),
    /// It has none yet, but makes one once browsers may open it.
    Makes,
    /// It has none and never will.
    Never,
}

impl Page {
    pub(crate) fn of_this_build() -> Self {
        match carried().or_else(repository::made) {
            Some(folder) => Self::Ready(folder),
            None if repository::makes() => Self::Makes,
            None => Self::Never,
        }
    }

    pub(crate) fn folder(self) -> Option<PathBuf> {
        match self {
            Self::Ready(folder) => Some(folder),
            Self::Makes | Self::Never => None,
        }
    }
}

fn carried() -> Option<PathBuf> {
    beside(&dotori_native::own_program().ok()?)
}

fn beside(program: &Path) -> Option<PathBuf> {
    let folder = program.parent()?;
    let up = folder.parent();
    [
        Some(folder.join(FOLDER)),
        up.map(|up| up.join("Resources").join(FOLDER)),
        up.map(|up| up.join("share").join("dotori").join(FOLDER)),
    ]
    .into_iter()
    .flatten()
    .find(|page| is_page(page))
}

fn is_page(folder: &Path) -> bool {
    folder.join("index.html").is_file()
}

/// Makes the page of a debug build each time the owner lets browsers in, and once when dotori
/// starts with them let in, so the page is the one of the sources as they are.
#[derive(Default)]
pub(crate) struct Maker {
    asked: bool,
    making: Option<JoinHandle<Result<(), String>>>,
}

impl Maker {
    /// Starts making the page when browsers are newly `let_in`. Gives why one could not be made.
    pub(crate) fn look(&mut self, let_in: bool) -> Option<String> {
        self.look_with(let_in, || {
            (carried().is_none() && repository::makes())
                .then(|| std::thread::spawn(repository::make))
        })
    }

    fn look_with(
        &mut self,
        let_in: bool,
        start: impl FnOnce() -> Option<JoinHandle<Result<(), String>>>,
    ) -> Option<String> {
        if self.making.as_ref().is_some_and(JoinHandle::is_finished) {
            return self.making.take()?.join().ok()?.err();
        }
        if let_in && !self.asked && self.making.is_none() {
            self.making = start();
        }
        self.asked = let_in;
        None
    }
}

#[cfg(all(debug_assertions, not(test)))]
mod repository {
    use std::path::Path;
    use std::path::PathBuf;
    use std::process::Stdio;

    use super::is_page;

    const ROOT: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../..");

    pub(super) fn made() -> Option<PathBuf> {
        Some(Path::new(ROOT).join("mobile/dist-page")).filter(|page| is_page(page))
    }

    pub(super) fn makes() -> bool {
        Path::new(ROOT).join("mobile/tools/page.ts").is_file()
    }

    pub(super) fn make() -> Result<(), String> {
        eprintln!("dotori: making the page for browsers with `mise run mobile-page`");
        let mut making = dotori_native::command("mise");
        making
            .args(["run", "mobile-page"])
            .current_dir(ROOT)
            .stdin(Stdio::null());
        let ran = dotori_native::status(&mut making)
            .map_err(|error| format!("cannot run mise: {error}"))?;
        if !ran.success() {
            return Err(format!("`mise run mobile-page` failed: {ran}"));
        }
        eprintln!("dotori: the page for browsers is ready");
        Ok(())
    }
}

#[cfg(any(not(debug_assertions), test))]
mod repository {
    use std::path::PathBuf;

    pub(super) fn made() -> Option<PathBuf> {
        None
    }

    pub(super) fn makes() -> bool {
        false
    }

    pub(super) fn make() -> Result<(), String> {
        Err(String::from("only a debug build makes the page"))
    }
}

#[cfg(test)]
#[path = "page.test.rs"]
mod tests;
