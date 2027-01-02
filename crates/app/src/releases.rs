//! Whether a newer dotori is out, and fetching its installer for this PC. dotori asks only
//! GitHub, where its releases are published, over `https` alone, and only when the owner opens
//! the About page, in the settings window or on a phone. An installer is opened only when it came from the release's own download
//! address, the release's `SHA256SUMS` carries a signature by the release key built in here, and
//! the installer's hash matches the one those signed checksums give.

use std::future::Future;
use std::io::Write;
use std::path::Path;
use std::path::PathBuf;
use std::sync::Mutex;
use std::time::Duration;
use std::time::Instant;

use dotori_core::lock::locked;
use dotori_mcp::fetch::HttpsStream;
use ed25519_dalek::Signature;
use ed25519_dalek::VerifyingKey;
use serde_json::Value;
use sha2::Digest;
use sha2::Sha256;

use crate::about;

const STALL: Duration = Duration::from_secs(30);
const ANSWER_LONGEST: usize = 1024 * 1024;
const SUMS_LONGEST: usize = 64 * 1024;
pub(crate) const INSTALLER_LONGEST: usize = 512 * 1024 * 1024;
const SIGNATURE_LONGEST: usize = 1024;
const SUMS: &str = "SHA256SUMS";
const SIGNATURE: &str = "SHA256SUMS.sig";

/// The public half of the key the release workflow signs `SHA256SUMS` with, as the raw 32 bytes
/// of the Ed25519 key in `.github/assets/release-key.pem`.
pub(crate) const RELEASE_KEY: [u8; 32] = [
    0xce, 0xbb, 0x3b, 0xac, 0x3d, 0x3c, 0x18, 0x85, 0x05, 0x74, 0xea, 0xcf, 0xc0, 0xa5, 0xf1, 0x24,
    0x36, 0x68, 0xfb, 0xce, 0xa1, 0x97, 0x54, 0x93, 0x82, 0x39, 0xbc, 0x1b, 0x4c, 0x41, 0xa2, 0x4e,
];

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
/// the addresses of the checksums that vouch for it and of their signature.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Installer {
    pub(crate) kind: Kind,
    pub(crate) name: String,
    pub(crate) url: String,
    pub(crate) sums: String,
    pub(crate) signature: String,
    /// Its size in bytes, as the release gives it, or 0 when it does not.
    pub(crate) size: u64,
}

/// An installer fetched whole, with the hash the signed checksums give for it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Fetched {
    pub(crate) path: PathBuf,
    /// Lowercase hex.
    pub(crate) sha256: String,
}

/// Why an installer was not fetched.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Unfetched {
    /// The file could not be read or kept.
    Failed(String),
    /// The release key did not sign the release's checksums, or they do not vouch for the file.
    Unverified,
}

/// Which installer a PC takes, by the end of its file name.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Kind {
    WindowsSetup,
    MacDisk,
    LinuxPackage,
    LinuxArchive,
    /// The package of the build without windows.
    ServerPackage,
    /// The archive of the build without windows.
    ServerArchive,
}

impl Kind {
    fn ending(self) -> &'static str {
        match self {
            Self::WindowsSetup => "-windows-x64-setup.exe",
            Self::MacDisk => "-macos-arm64.dmg",
            Self::LinuxPackage => "-linux-amd64.deb",
            Self::LinuxArchive => "-linux-x86_64.tar.gz",
            Self::ServerPackage => "-linux-server-amd64.deb",
            Self::ServerArchive => "-linux-server-x86_64.tar.gz",
        }
    }

    /// The installer the build at `program` came from: on Linux the package when a package put
    /// the program in a `bin` folder under `/usr`, and the archive otherwise, each with windows
    /// only when this build has them. A PC no release is built for takes none.
    pub(crate) fn of(program: &Path) -> Option<Self> {
        if cfg!(all(target_os = "windows", target_arch = "x86_64")) {
            Some(Self::WindowsSetup)
        } else if cfg!(all(target_os = "macos", target_arch = "aarch64")) {
            Some(Self::MacDisk)
        } else if cfg!(all(target_os = "linux", target_arch = "x86_64")) {
            Some(Self::linux(program, cfg!(feature = "window")))
        } else {
            None
        }
    }

    fn linux(program: &Path, windows: bool) -> Self {
        let packaged = program.starts_with("/usr") && !program.starts_with("/usr/local");
        match (packaged, windows) {
            (true, true) => Self::LinuxPackage,
            (false, true) => Self::LinuxArchive,
            (true, false) => Self::ServerPackage,
            (false, false) => Self::ServerArchive,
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

fn page_address(source: &str, tag: &str) -> Option<String> {
    let (owner, repo) = repository(source)?;
    Some(format!(
        "https://github.com/{owner}/{repo}/releases/tag/{tag}"
    ))
}

/// The numbers of a version, such as `v0.1.2`, in order.
pub(crate) fn numbers(version: &str) -> Option<Vec<u64>> {
    let version = version.strip_prefix('v').unwrap_or(version);
    let core = version.split(['-', '+']).next()?;
    core.split('.').map(|part| part.parse().ok()).collect()
}

/// The release GitHub's `answer` names when it is newer than `current`, with the installer a PC
/// of `kind` takes. An asset counts only at the download address of `source`'s own release of
/// that tag, and an installer only when its name carries that tag and the release also carries
/// its checksums and their signature.
pub(crate) fn newer(
    answer: &str,
    source: &str,
    current: &str,
    kind: Option<Kind>,
) -> Option<Release> {
    let release: Value = serde_json::from_str(answer).ok()?;
    let tag = release.get("tag_name")?.as_str()?;
    if !plain(tag) || numbers(tag)? <= numbers(current)? {
        return None;
    }
    let page = page_address(source, tag)?;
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
    let url_of = |wanted: &str| {
        assets
            .iter()
            .find(|(name, _, _)| *name == wanted)
            .map(|(_, url, size)| ((*url).to_owned(), *size))
    };
    let installer = kind.and_then(|kind| {
        let name = format!("dotori-{tag}{}", kind.ending());
        let (url, size) = url_of(&name)?;
        Some(Installer {
            kind,
            name,
            url,
            sums: url_of(SUMS)?.0,
            signature: url_of(SIGNATURE)?.0,
            size,
        })
    });
    Some(Release {
        version: tag.strip_prefix('v').unwrap_or(tag).to_owned(),
        page,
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

/// Asks GitHub for the latest release and gives it when it is newer than this build. Fails when
/// GitHub cannot be reached. Blocks while it asks.
pub(crate) fn check(program: &Path) -> Result<Option<Release>, String> {
    let web = HttpsStream::new(STALL)?;
    block_on(asked(
        &web,
        about::SOURCE,
        about::VERSION,
        Kind::of(program),
    ))
    .ok_or_else(|| String::from("no runtime"))?
}

/// Asks whether a release newer than the build at a program is out.
pub(crate) type Ask = fn(&Path) -> Result<Option<Release>, String>;

/// How dotori asks. Tests never reach GitHub.
pub(crate) const ASK: Ask = if cfg!(test) { |_| Ok(None) } else { check };

const FRESH: Duration = Duration::from_secs(10 * 60);

/// The newer release found last, for a page drawn again and again: it reads what is known at
/// once and asks GitHub again only when that is ten minutes old. An ask that failed changes
/// nothing, and the next one asks again.
#[derive(Debug)]
pub(crate) struct Newest {
    ask: Ask,
    found: Mutex<Found>,
}

#[derive(Debug, Default)]
struct Found {
    release: Option<Release>,
    asked: Option<Instant>,
}

impl Newest {
    pub(crate) fn new(ask: Ask) -> Self {
        Self {
            ask,
            found: Mutex::default(),
        }
    }

    /// The newer release known now.
    pub(crate) fn known(&self) -> Option<Release> {
        self.found().release.clone()
    }

    /// Asks again when what is known is old, and says whether the answer changed it. Blocks while
    /// it asks, without holding up [`Newest::known`].
    pub(crate) fn settle(&self) -> bool {
        {
            let mut found = self.found();
            if found.asked.is_some_and(|asked| asked.elapsed() < FRESH) {
                return false;
            }
            found.asked = Some(Instant::now());
        }
        let answer = dotori_native::own_program()
            .map_err(|error| error.to_string())
            .and_then(|program| (self.ask)(&program));
        let mut found = self.found();
        let release = match answer {
            Ok(release) => release,
            Err(error) => {
                eprintln!("dotori: whether a newer version is out is not known: {error}");
                found.asked = None;
                return false;
            }
        };
        let changed = found.release != release;
        found.release = release;
        changed
    }

    fn found(&self) -> std::sync::MutexGuard<'_, Found> {
        locked(&self.found)
    }
}

pub(crate) async fn asked(
    web: &impl Web,
    source: &str,
    current: &str,
    kind: Option<Kind>,
) -> Result<Option<Release>, String> {
    let address =
        latest_address(source).ok_or_else(|| format!("{source} is not a GitHub repository"))?;
    let answer = whole(web, &address, ANSWER_LONGEST).await?;
    Ok(newer(
        &String::from_utf8_lossy(&answer),
        source,
        current,
        kind,
    ))
}

/// Fetches `installer` into `folder` and says where it is and what its hash must be, telling `got` how many bytes came so
/// far. Blocks while it fetches.
pub(crate) fn fetch(
    folder: &Path,
    installer: &Installer,
    got: &dyn Fn(u64),
) -> Result<Fetched, Unfetched> {
    let web = HttpsStream::new(STALL).map_err(Unfetched::Failed)?;
    let key = VerifyingKey::from_bytes(&RELEASE_KEY)
        .map_err(|error| Unfetched::Failed(error.to_string()))?;
    block_on(fetched(&web, folder, installer, &key, got))
        .ok_or_else(|| Unfetched::Failed(String::from("no runtime")))?
}

async fn signed_sums(
    web: &impl Web,
    installer: &Installer,
    key: &VerifyingKey,
) -> Result<String, Unfetched> {
    let sums = whole(web, &installer.sums, SUMS_LONGEST)
        .await
        .map_err(Unfetched::Failed)?;
    let signature = whole(web, &installer.signature, SIGNATURE_LONGEST)
        .await
        .map_err(Unfetched::Failed)?;
    let signature = Signature::from_slice(&signature).map_err(|_| Unfetched::Unverified)?;
    key.verify_strict(&sums, &signature)
        .map_err(|_| Unfetched::Unverified)?;
    String::from_utf8(sums).map_err(|_| Unfetched::Unverified)
}

/// Reads the release's checksums and their signature first and trusts the checksums only when
/// `key` signed exactly them. Then streams the installer into a `.part` file while hashing it,
/// and gives it its own name only when the hash is the one the checksums give. The folder keeps
/// only the installer fetched last, so older ones never pile up.
pub(crate) async fn fetched(
    web: &impl Web,
    folder: &Path,
    installer: &Installer,
    key: &VerifyingKey,
    got: &dyn Fn(u64),
) -> Result<Fetched, Unfetched> {
    let failed = |error: std::io::Error| Unfetched::Failed(error.to_string());
    if !plain(&installer.name) {
        return Err(Unfetched::Failed(format!(
            "{} is not a file name",
            installer.name
        )));
    }
    let sums = signed_sums(web, installer, key).await?;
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
    Ok(Fetched {
        path,
        sha256: expected,
    })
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
