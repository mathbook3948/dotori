//! Whether a newer dotori is out, and fetching its installer for this PC. dotori asks only
//! GitHub, where its releases are published, over `https` alone, and only when the owner opens
//! the About page. An installer is opened only when it came from the release's own download
//! address and its hash matches the release's `SHA256SUMS`.

use std::future::Future;
use std::io::Write;
use std::path::Path;
use std::path::PathBuf;
use std::time::Duration;

use dotori_mcp::fetch::HttpsStream;
use serde_json::Value;
use sha2::Digest;
use sha2::Sha256;

use crate::about;

const STALL: Duration = Duration::from_secs(30);
const ANSWER_LONGEST: usize = 1024 * 1024;
const SUMS_LONGEST: usize = 64 * 1024;
const INSTALLER_LONGEST: usize = 512 * 1024 * 1024;
const SUMS: &str = "SHA256SUMS";

/// Reads from the web chunk by chunk. The windows read through [`HttpsStream`], tests through a
/// stand-in.
pub(crate) trait Web {
    fn each_chunk(
        &self,
        url: &str,
        longest: usize,
        take: &mut dyn FnMut(&[u8]) -> Result<(), String>,
    ) -> impl Future<Output = Result<(), String>>;
}

impl Web for HttpsStream {
    fn each_chunk(
        &self,
        url: &str,
        longest: usize,
        take: &mut dyn FnMut(&[u8]) -> Result<(), String>,
    ) -> impl Future<Output = Result<(), String>> {
        HttpsStream::each_chunk(self, url, longest, take)
    }
}

async fn whole(web: &impl Web, url: &str, longest: usize) -> Result<Vec<u8>, String> {
    let mut body = Vec::new();
    web.each_chunk(url, longest, &mut |chunk| {
        body.extend_from_slice(chunk);
        Ok(())
    })
    .await?;
    Ok(body)
}

/// A published release newer than this build.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Release {
    /// Its version, such as `0.1.2`.
    pub(crate) version: String,
    /// The page that says what changed in it.
    pub(crate) page: String,
    /// The installer this PC takes, when the release carries one and its checksums.
    pub(crate) installer: Option<Installer>,
}

/// One file of a release that installs dotori, at the release's own download address, with
/// the address of the checksums that vouch for it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Installer {
    pub(crate) kind: Kind,
    pub(crate) name: String,
    pub(crate) url: String,
    pub(crate) sums: String,
    /// Its size in bytes, as the release gives it, or 0 when it does not.
    pub(crate) size: u64,
}

/// Why an installer was not fetched.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Unfetched {
    /// The file could not be read or kept.
    Failed(String),
    /// The release's checksums do not vouch for the file.
    Unverified,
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

fn repository(source: &str) -> Option<(&str, &str)> {
    let path = source
        .strip_prefix("https://github.com/")?
        .trim_end_matches('/');
    let mut parts = path.split('/');
    let (owner, repo) = (parts.next()?, parts.next()?);
    (parts.next().is_none() && !owner.is_empty() && !repo.is_empty()).then_some((owner, repo))
}

fn latest_address(source: &str) -> Option<String> {
    let (owner, repo) = repository(source)?;
    Some(format!(
        "https://api.github.com/repos/{owner}/{repo}/releases/latest"
    ))
}

fn download_address(source: &str, tag: &str, name: &str) -> Option<String> {
    let (owner, repo) = repository(source)?;
    Some(format!(
        "https://github.com/{owner}/{repo}/releases/download/{tag}/{name}"
    ))
}

fn numbers(version: &str) -> Option<Vec<u64>> {
    let version = version.strip_prefix('v').unwrap_or(version);
    let core = version.split(['-', '+']).next()?;
    core.split('.').map(|part| part.parse().ok()).collect()
}

/// The release GitHub's `answer` names when it is newer than `current`, with the installer a PC
/// of `kind` takes. An asset counts only at the download address of `source`'s own release of
/// that tag, and an installer only when the release also carries its checksums.
pub(crate) fn newer(
    answer: &str,
    source: &str,
    current: &str,
    kind: Option<Kind>,
) -> Option<Release> {
    let release: Value = serde_json::from_str(answer).ok()?;
    let tag = release.get("tag_name")?.as_str()?;
    let page = release.get("html_url")?.as_str()?;
    if !plain(tag) || numbers(tag)? <= numbers(current)? {
        return None;
    }
    let assets: Vec<(&str, &str, u64)> = release
        .get("assets")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(|asset| {
            let name = asset.get("name")?.as_str()?;
            let url = asset.get("browser_download_url")?.as_str()?;
            let size = asset.get("size").and_then(Value::as_u64).unwrap_or(0);
            (plain(name) && download_address(source, tag, name).as_deref() == Some(url))
                .then_some((name, url, size))
        })
        .collect();
    let sums = assets.iter().find(|(name, _, _)| *name == SUMS);
    let installer = kind.zip(sums).and_then(|(kind, (_, sums, _))| {
        assets
            .iter()
            .find(|(name, _, _)| name.ends_with(kind.ending()))
            .map(|(name, url, size)| Installer {
                kind,
                name: (*name).to_owned(),
                url: (*url).to_owned(),
                sums: (*sums).to_owned(),
                size: *size,
            })
    });
    Some(Release {
        version: tag.strip_prefix('v').unwrap_or(tag).to_owned(),
        page: page.to_owned(),
        installer,
    })
}

fn plain(name: &str) -> bool {
    !name.is_empty() && !name.starts_with('.') && !name.contains(['/', '\\', ':', '?', '#', '%'])
}

fn sum_of<'a>(sums: &'a str, name: &str) -> Option<&'a str> {
    sums.lines().find_map(|line| {
        let (hash, file) = line.split_once(char::is_whitespace)?;
        let file = file.trim_start();
        let file = file.strip_prefix('*').unwrap_or(file);
        (file == name && hash.len() == 64 && hash.bytes().all(|byte| byte.is_ascii_hexdigit()))
            .then_some(hash)
    })
}

/// Asks GitHub for the latest release and says whether it is newer than this build. Says
/// nothing when GitHub cannot be reached. Blocks while it asks.
pub(crate) fn check(program: &Path) -> Option<Release> {
    let web = HttpsStream::new(STALL).ok()?;
    block_on(asked(
        &web,
        about::SOURCE,
        about::VERSION,
        Kind::of(program),
    ))?
}

pub(crate) async fn asked(
    web: &impl Web,
    source: &str,
    current: &str,
    kind: Option<Kind>,
) -> Option<Release> {
    let address = latest_address(source)?;
    let answer = whole(web, &address, ANSWER_LONGEST).await.ok()?;
    newer(&String::from_utf8_lossy(&answer), source, current, kind)
}

/// Fetches `installer` into `folder` and says where it is, telling `got` how many bytes came so
/// far. Blocks while it fetches.
pub(crate) fn fetch(
    folder: &Path,
    installer: &Installer,
    got: &dyn Fn(u64),
) -> Result<PathBuf, Unfetched> {
    let web = HttpsStream::new(STALL).map_err(Unfetched::Failed)?;
    block_on(fetched(&web, folder, installer, got))
        .ok_or_else(|| Unfetched::Failed(String::from("no runtime")))?
}

/// Reads the release's checksums first, then streams the installer into a `.part` file while
/// hashing it, and gives it its own name only when the hash is the one the checksums give.
/// The folder keeps only the installer fetched last, so older ones never pile up.
pub(crate) async fn fetched(
    web: &impl Web,
    folder: &Path,
    installer: &Installer,
    got: &dyn Fn(u64),
) -> Result<PathBuf, Unfetched> {
    let failed = |error: std::io::Error| Unfetched::Failed(error.to_string());
    if !plain(&installer.name) {
        return Err(Unfetched::Failed(format!(
            "{} is not a file name",
            installer.name
        )));
    }
    let sums = whole(web, &installer.sums, SUMS_LONGEST)
        .await
        .map_err(Unfetched::Failed)?;
    let sums = String::from_utf8_lossy(&sums);
    let expected = sum_of(&sums, &installer.name)
        .ok_or(Unfetched::Unverified)?
        .to_ascii_lowercase();
    let _ = std::fs::remove_dir_all(folder);
    std::fs::create_dir_all(folder).map_err(failed)?;
    let part = folder.join(format!("{}.part", installer.name));
    let mut file = std::fs::File::create(&part).map_err(failed)?;
    let mut hash = Sha256::new();
    let mut so_far = 0u64;
    let streamed = web
        .each_chunk(&installer.url, INSTALLER_LONGEST, &mut |chunk| {
            hash.update(chunk);
            so_far += chunk.len() as u64;
            got(so_far);
            file.write_all(chunk).map_err(|error| error.to_string())
        })
        .await
        .and_then(|()| file.flush().map_err(|error| error.to_string()));
    drop(file);
    if let Err(error) = streamed {
        let _ = std::fs::remove_file(&part);
        return Err(Unfetched::Failed(error));
    }
    let got: String = hash
        .finalize()
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect();
    if got != expected {
        let _ = std::fs::remove_file(&part);
        return Err(Unfetched::Unverified);
    }
    let path = folder.join(&installer.name);
    std::fs::rename(&part, &path).map_err(failed)?;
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
