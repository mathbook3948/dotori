//! Whether a newer dotori is out, and fetching its installer for this PC. dotori asks only
//! GitHub, where its releases are published, and only when the owner opens the About page.

use std::future::Future;
use std::path::Path;
use std::path::PathBuf;
use std::time::Duration;

use dotori_mcp::fetch::Got;
use dotori_mcp::fetch::PublicGet;
use serde_json::Value;

use crate::about;

const ASK_LONGEST: Duration = Duration::from_secs(15);
const FETCH_LONGEST: Duration = Duration::from_secs(15 * 60);
const ANSWER_LONGEST: usize = 1024 * 1024;
const INSTALLER_LONGEST: usize = 512 * 1024 * 1024;

/// Reads one file from the web. The windows read through [`PublicGet`], tests through a stand-in.
pub(crate) trait Read {
    fn read(&self, url: &str, longest: usize) -> impl Future<Output = Result<Got, String>>;
}

impl Read for PublicGet {
    fn read(&self, url: &str, longest: usize) -> impl Future<Output = Result<Got, String>> {
        self.get(url, longest)
    }
}

/// A published release newer than this build.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Release {
    /// Its version, such as `0.1.2`.
    pub(crate) version: String,
    /// The page that says what changed in it.
    pub(crate) page: String,
    /// The installer this PC takes, when the release carries one.
    pub(crate) installer: Option<Installer>,
}

/// One file of a release that installs dotori.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Installer {
    pub(crate) name: String,
    pub(crate) url: String,
}

/// Which installer a PC takes, by the end of its file name.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Kind {
    WindowsSetup,
    MacDisk,
    LinuxPackage,
    LinuxArchive,
}

impl Kind {
    fn ending(self) -> &'static str {
        match self {
            Self::WindowsSetup => "-windows-x64-setup.exe",
            Self::MacDisk => "-macos-arm64.dmg",
            Self::LinuxPackage => "-linux-amd64.deb",
            Self::LinuxArchive => "-linux-x86_64.tar.gz",
        }
    }

    /// The installer the build at `program` came from: on Linux the package when a package put
    /// the program in a `bin` folder under `/usr`, and the archive otherwise. A PC no release
    /// is built for takes none.
    pub(crate) fn of(program: &Path) -> Option<Self> {
        if cfg!(all(target_os = "windows", target_arch = "x86_64")) {
            Some(Self::WindowsSetup)
        } else if cfg!(all(target_os = "macos", target_arch = "aarch64")) {
            Some(Self::MacDisk)
        } else if cfg!(all(target_os = "linux", target_arch = "x86_64")) {
            Some(Self::linux(program))
        } else {
            None
        }
    }

    fn linux(program: &Path) -> Self {
        if program.starts_with("/usr") {
            Self::LinuxPackage
        } else {
            Self::LinuxArchive
        }
    }
}

fn latest_address(source: &str) -> Option<String> {
    let path = source
        .strip_prefix("https://github.com/")?
        .trim_end_matches('/');
    let mut parts = path.split('/');
    let (owner, repo) = (parts.next()?, parts.next()?);
    (parts.next().is_none() && !owner.is_empty() && !repo.is_empty())
        .then(|| format!("https://api.github.com/repos/{owner}/{repo}/releases/latest"))
}

fn numbers(version: &str) -> Option<Vec<u64>> {
    let version = version.strip_prefix('v').unwrap_or(version);
    let core = version.split(['-', '+']).next()?;
    core.split('.').map(|part| part.parse().ok()).collect()
}

/// The release GitHub's `answer` names when it is newer than `current`, with the installer a PC
/// of `kind` takes.
pub(crate) fn newer(answer: &str, current: &str, kind: Option<Kind>) -> Option<Release> {
    let release: Value = serde_json::from_str(answer).ok()?;
    let tag = release.get("tag_name")?.as_str()?;
    let page = release.get("html_url")?.as_str()?;
    if numbers(tag)? <= numbers(current)? {
        return None;
    }
    let installer = kind.and_then(|kind| {
        release.get("assets")?.as_array()?.iter().find_map(|asset| {
            let name = asset.get("name")?.as_str()?;
            let url = asset.get("browser_download_url")?.as_str()?;
            (name.ends_with(kind.ending()) && plain(name)).then(|| Installer {
                name: name.to_owned(),
                url: url.to_owned(),
            })
        })
    });
    Some(Release {
        version: tag.strip_prefix('v').unwrap_or(tag).to_owned(),
        page: page.to_owned(),
        installer,
    })
}

fn plain(name: &str) -> bool {
    !name.is_empty() && !name.starts_with('.') && !name.contains(['/', '\\', ':'])
}

/// Asks GitHub for the latest release and says whether it is newer than this build. Says
/// nothing when GitHub cannot be reached. Blocks while it asks.
pub(crate) fn check(program: &Path) -> Option<Release> {
    let reader = PublicGet::new(ASK_LONGEST).ok()?;
    block_on(asked(
        &reader,
        about::SOURCE,
        about::VERSION,
        Kind::of(program),
    ))?
}

pub(crate) async fn asked(
    reader: &impl Read,
    source: &str,
    current: &str,
    kind: Option<Kind>,
) -> Option<Release> {
    let address = latest_address(source)?;
    let got = reader.read(&address, ANSWER_LONGEST).await.ok()?;
    newer(&String::from_utf8_lossy(&got.body), current, kind)
}

/// Fetches `installer` into `folder` and says where it is. The folder keeps only the installer
/// fetched last, so older ones never pile up, and a file left there by an earlier fetch is
/// fetched again, so a cut download is never opened. Blocks while it fetches.
pub(crate) fn fetch(folder: &Path, installer: &Installer) -> Result<PathBuf, String> {
    let reader = PublicGet::new(FETCH_LONGEST)?;
    block_on(fetched(&reader, folder, installer)).ok_or("no runtime")?
}

pub(crate) async fn fetched(
    reader: &impl Read,
    folder: &Path,
    installer: &Installer,
) -> Result<PathBuf, String> {
    if !plain(&installer.name) {
        return Err(format!("{} is not a file name", installer.name));
    }
    let got = reader.read(&installer.url, INSTALLER_LONGEST).await?;
    let _ = std::fs::remove_dir_all(folder);
    std::fs::create_dir_all(folder).map_err(|error| error.to_string())?;
    let path = folder.join(&installer.name);
    let part = folder.join(format!("{}.part", installer.name));
    std::fs::write(&part, &got.body).map_err(|error| error.to_string())?;
    std::fs::rename(&part, &path).map_err(|error| error.to_string())?;
    Ok(path)
}

fn block_on<T>(work: impl Future<Output = T>) -> Option<T> {
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .ok()?;
    Some(runtime.block_on(work))
}

#[cfg(test)]
#[path = "releases.test.rs"]
mod tests;
