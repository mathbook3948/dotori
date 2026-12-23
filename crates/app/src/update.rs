//! Putting a newer dotori in place of the one that runs. The settings window fetches the
//! installer and readies what it can while dotori still runs, so a failure leaves dotori as it was
//! and the window can say so. Then it starts a helper and asks dotori to quit. The helper waits
//! until dotori and its windows are gone, puts the new version in place, and starts it again.

use std::fs;
use std::fs::File;
use std::io;
use std::io::Read;
use std::io::Write;
use std::path::Path;
use std::path::PathBuf;
use std::process::Child;
use std::process::Stdio;
use std::thread;
use std::time::Duration;
use std::time::Instant;

use dotori_connectors::sandbox::root_owned;
use sha2::Digest;
use sha2::Sha256;

use crate::door::Opener;
use crate::home::Home;
use crate::link;
use crate::lock::Exclusive;
use crate::releases;
use crate::releases::Fetched;
use crate::releases::Installer;
use crate::releases::Kind;
use crate::releases::Unfetched;

/// The command the helper runs as.
pub(crate) const COMMAND: &str = "update";
/// The command the installed dotori runs as root, through `pkexec`, to install a package.
pub(crate) const PACKAGE_COMMAND: &str = "install-package";
const PKEXEC: &str = "/usr/bin/pkexec";
#[cfg(target_os = "linux")]
const SUDO: &str = "/usr/bin/sudo";
const APT: &str = "/usr/bin/apt-get";
const STAGED: &str = ".dotori-update";
const OLD: &str = ".dotori-old";
const QUIT_WAIT: Duration = Duration::from_secs(120);
const WINDOWS_WAIT: Duration = Duration::from_secs(30);
const START_WAIT: Duration = Duration::from_secs(30);
const LOOK_EVERY: Duration = Duration::from_millis(100);
const LOG: &str = "update.log";

/// How the new version takes the place of the program, once dotori has quit.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Swap {
    /// A whole macOS app bundle, copied beside `bundle` already, trades places with it.
    Bundle { staged: PathBuf, bundle: PathBuf },
    /// The files of the Linux archive, unpacked beside the program already, move into `folder`.
    Files { staged: PathBuf, folder: PathBuf },
    /// The system installs the Debian package, after asking for the administrator's password,
    /// only when its bytes still hash to `sha256`, the hash the signed checksums gave.
    Package { package: PathBuf, sha256: String },
    /// The Windows installer runs without asking anything.
    Setup { setup: PathBuf },
}

impl Swap {
    fn arguments(&self) -> Vec<String> {
        let text = |path: &Path| path.to_string_lossy().into_owned();
        match self {
            Self::Bundle { staged, bundle } => {
                vec![String::from("bundle"), text(staged), text(bundle)]
            }
            Self::Files { staged, folder } => {
                vec![String::from("files"), text(staged), text(folder)]
            }
            Self::Package { package, sha256 } => {
                vec![String::from("package"), text(package), sha256.clone()]
            }
            Self::Setup { setup } => vec![String::from("setup"), text(setup)],
        }
    }

    fn parse(arguments: &[String]) -> Option<Self> {
        let path = |index: usize| arguments.get(index).map(PathBuf::from);
        let swap = match arguments.first()?.as_str() {
            "bundle" => Self::Bundle {
                staged: path(1)?,
                bundle: path(2)?,
            },
            "files" => Self::Files {
                staged: path(1)?,
                folder: path(2)?,
            },
            "package" => Self::Package {
                package: path(1)?,
                sha256: arguments.get(2).filter(|hash| is_sha256(hash))?.clone(),
            },
            "setup" => Self::Setup { setup: path(1)? },
            _ => return None,
        };
        let expected = match swap {
            Self::Bundle { .. } | Self::Files { .. } | Self::Package { .. } => 3,
            Self::Setup { .. } => 2,
        };
        (arguments.len() == expected).then_some(swap)
    }

    fn discard(&self) {
        if let Self::Bundle { staged, .. } | Self::Files { staged, .. } = self {
            let _ = fs::remove_dir_all(staged);
        }
    }

    fn apply(&self, as_root: &str) -> Result<(), String> {
        match self {
            Self::Bundle { staged, bundle } => trade(staged, bundle),
            Self::Files { staged, folder } => move_in(staged, folder),
            Self::Package { package, sha256 } => {
                let program = dotori_native::own_program().map_err(|error| error.to_string())?;
                if !root_owned(&program) {
                    return Err(format!(
                        "{} is not a program only root can change",
                        program.display()
                    ));
                }
                run(dotori_native::command(as_root)
                    .arg(program)
                    .arg(PACKAGE_COMMAND)
                    .arg(package)
                    .arg(sha256))
            }
            Self::Setup { setup } => run(dotori_native::command(setup).args([
                "/VERYSILENT",
                "/SUPPRESSMSGBOXES",
                "/NORESTART",
                "/SP-",
            ])),
        }
    }
}

/// What came of an update.
#[derive(Debug, PartialEq, Eq)]
pub(crate) enum Updated {
    /// The helper waits for dotori, which quits now.
    Restarting,
    /// dotori does not run from a place it can replace, such as the disk image itself, so the
    /// installer at this path is for the owner to open.
    ByHand(PathBuf),
}

/// Fetches `installer`, telling `got` how many bytes came so far, readies it beside the program
/// at `program`, starts the helper and asks dotori to quit. Blocks while it works.
pub(crate) fn install(
    home: &Home,
    program: &Path,
    installer: &Installer,
    got: &dyn Fn(u64),
) -> Result<Updated, Unfetched> {
    let fetched = releases::fetch(&home.updates(), installer, got)?;
    let swap = match prepare(installer.kind, &fetched, program, &home.updates()) {
        Ok(Some(swap)) => swap,
        Ok(None) => return Ok(Updated::ByHand(fetched.path)),
        Err(error) => return Err(Unfetched::Failed(error)),
    };
    let handed = hand_over(home, program, &swap).and_then(|mut helper| {
        let asked = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .map_err(|error| error.to_string())
            .and_then(|runtime| runtime.block_on(link::ask_to_quit(home)));
        if asked.is_err() {
            let _ = helper.kill();
            let _ = helper.wait();
        }
        asked
    });
    handed.map(|()| Updated::Restarting).map_err(|error| {
        swap.discard();
        Unfetched::Failed(error)
    })
}

/// Fetches `installer` and puts it in place of the program at `program` while dotori runs on, for
/// a server, where whoever types the command starts dotori again. A package asks for the
/// administrator's password in the terminal. Blocks while it works.
#[cfg(target_os = "linux")]
pub(crate) fn install_from_terminal(
    home: &Home,
    program: &Path,
    installer: &Installer,
) -> Result<(), Unfetched> {
    let fetched = releases::fetch(&home.updates(), installer, &|_| {})?;
    let swap = prepare(installer.kind, &fetched, program, &home.updates())
        .map_err(Unfetched::Failed)?
        .ok_or_else(|| Unfetched::Failed(format!("{} has no folder", program.display())))?;
    swap.apply(SUDO).map_err(|error| {
        swap.discard();
        Unfetched::Failed(error)
    })
}

/// Readies the installer `fetched` while dotori still runs: unpacks what has to be unpacked
/// beside the program, on the same disk, so putting it in place later only moves it. `None` when
/// the program does not run from a place an update can replace.
pub(crate) fn prepare(
    kind: Kind,
    fetched: &Fetched,
    program: &Path,
    folder: &Path,
) -> Result<Option<Swap>, String> {
    match kind {
        Kind::WindowsSetup => Ok(Some(Swap::Setup {
            setup: fetched.path.clone(),
        })),
        Kind::LinuxPackage | Kind::ServerPackage => Ok(Some(Swap::Package {
            package: fetched.path.clone(),
            sha256: fetched.sha256.clone(),
        })),
        Kind::LinuxArchive | Kind::ServerArchive => {
            let Some(place) = program.parent() else {
                return Ok(None);
            };
            let staged = place.join(STAGED);
            unpack(&fetched.path, &staged)?;
            Ok(Some(Swap::Files {
                staged,
                folder: place.to_owned(),
            }))
        }
        Kind::MacDisk => {
            let Some(bundle) = bundle_of(program) else {
                return Ok(None);
            };
            let staged = bundle.with_file_name(format!("{STAGED}.app"));
            copy_from_disk(&fetched.path, &folder.join("mounted"), &staged)?;
            Ok(Some(Swap::Bundle { staged, bundle }))
        }
    }
}

/// The app bundle the program at `program` runs from, when an update can replace it: not a
/// disk image, and not the copy macOS runs a downloaded app from until it is moved.
pub(crate) fn bundle_of(program: &Path) -> Option<PathBuf> {
    let bundle = program
        .ancestors()
        .find(|path| path.extension().is_some_and(|extension| extension == "app"))?;
    let text = bundle.to_string_lossy();
    (!text.contains("/AppTranslocation/") && !bundle.starts_with("/Volumes"))
        .then(|| bundle.to_owned())
}

fn unpack(archive: &Path, staged: &Path) -> Result<(), String> {
    let _ = fs::remove_dir_all(staged);
    fs::create_dir_all(staged).map_err(|error| format!("{}: {error}", staged.display()))?;
    let unpacked = run(dotori_native::command("tar")
        .arg("-xzf")
        .arg(archive)
        .arg("-C")
        .arg(staged)
        .arg("--strip-components=1"))
    .and_then(|()| {
        staged
            .join("dotori")
            .is_file()
            .then_some(())
            .ok_or_else(|| String::from("the archive holds no dotori"))
    });
    if unpacked.is_err() {
        let _ = fs::remove_dir_all(staged);
    }
    unpacked
}

fn copy_from_disk(disk: &Path, mounted: &Path, staged: &Path) -> Result<(), String> {
    let _ = fs::remove_dir_all(staged);
    fs::create_dir_all(mounted).map_err(|error| format!("{}: {error}", mounted.display()))?;
    let _ = run(dotori_native::command("hdiutil")
        .args(["detach", "-force"])
        .arg(mounted));
    run(dotori_native::command("hdiutil")
        .args([
            "attach",
            "-nobrowse",
            "-readonly",
            "-noautoopen",
            "-mountpoint",
        ])
        .arg(mounted)
        .arg(disk))?;
    let copied = run(dotori_native::command("ditto")
        .arg(mounted.join("dotori.app"))
        .arg(staged));
    let detached = run(dotori_native::command("hdiutil")
        .args(["detach", "-force"])
        .arg(mounted));
    if let Err(error) = detached {
        eprintln!("dotori: the disk image stays attached: {error}");
    }
    if copied.is_err() {
        let _ = fs::remove_dir_all(staged);
    }
    copied
}

fn trade(staged: &Path, bundle: &Path) -> Result<(), String> {
    let old = bundle.with_file_name(format!("{OLD}.app"));
    let _ = fs::remove_dir_all(&old);
    fs::rename(bundle, &old).map_err(|error| format!("{}: {error}", bundle.display()))?;
    if let Err(error) = fs::rename(staged, bundle) {
        let _ = fs::rename(&old, bundle);
        return Err(format!("{}: {error}", staged.display()));
    }
    let _ = fs::remove_dir_all(&old);
    Ok(())
}

fn move_in(staged: &Path, folder: &Path) -> Result<(), String> {
    let entries = fs::read_dir(staged).map_err(|error| format!("{}: {error}", staged.display()))?;
    for entry in entries {
        let entry = entry.map_err(|error| error.to_string())?;
        let target = folder.join(entry.file_name());
        fs::rename(entry.path(), &target)
            .map_err(|error| format!("{}: {error}", target.display()))?;
    }
    fs::remove_dir(staged).map_err(|error| format!("{}: {error}", staged.display()))
}

fn is_sha256(text: &str) -> bool {
    text.len() == 64
        && text
            .bytes()
            .all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte))
}

/// `dotori install-package <package> <sha256>`, run as root: copies the package into a folder
/// only root can change, and has apt install that copy only when it hashes to `sha256`. What the
/// owner's account can still change after the check never reaches apt.
pub(crate) fn install_package(arguments: &[String]) -> Result<(), String> {
    let [package, sha256] = arguments else {
        return Err(format!(
            "usage: dotori {PACKAGE_COMMAND} <package> <sha256>"
        ));
    };
    let folder = private_folder()?;
    let installed = copy_verified(Path::new(package), sha256, &folder).and_then(|copy| {
        run(dotori_native::command(APT)
            .args(["install", "--yes"])
            .arg(copy))
    });
    let _ = fs::remove_dir_all(&folder);
    installed
}

fn private_folder() -> Result<PathBuf, String> {
    let tag = getrandom::u64().map_err(|error| format!("no random source: {error}"))?;
    let folder = std::env::temp_dir().join(format!("dotori-package-{tag:016x}"));
    owner_only()
        .create(&folder)
        .map_err(|error| format!("{}: {error}", folder.display()))?;
    Ok(folder)
}

#[cfg(unix)]
fn owner_only() -> fs::DirBuilder {
    use std::os::unix::fs::DirBuilderExt;
    let mut builder = fs::DirBuilder::new();
    builder.mode(0o700);
    builder
}

#[cfg(not(unix))]
fn owner_only() -> fs::DirBuilder {
    fs::DirBuilder::new()
}

fn copy_verified(package: &Path, sha256: &str, folder: &Path) -> Result<PathBuf, String> {
    let failed = |path: &Path, error: io::Error| format!("{}: {error}", path.display());
    let mut from = File::open(package).map_err(|error| failed(package, error))?;
    if !from
        .metadata()
        .map_err(|error| failed(package, error))?
        .is_file()
    {
        return Err(format!("{} is not a file", package.display()));
    }
    let copy = folder.join("dotori.deb");
    let mut to = File::create_new(&copy).map_err(|error| failed(&copy, error))?;
    let mut hasher = Sha256::new();
    let mut chunk = vec![0; 64 * 1024];
    let mut copied = 0;
    loop {
        let read = from
            .read(&mut chunk)
            .map_err(|error| failed(package, error))?;
        if read == 0 {
            break;
        }
        copied += read;
        if copied > releases::INSTALLER_LONGEST {
            drop(to);
            let _ = fs::remove_file(&copy);
            return Err(format!("{} is too large", package.display()));
        }
        hasher.update(&chunk[..read]);
        to.write_all(&chunk[..read])
            .map_err(|error| failed(&copy, error))?;
    }
    drop(to);
    let got: String = hasher
        .finalize()
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect();
    if got != sha256 {
        let _ = fs::remove_file(&copy);
        return Err(format!(
            "{} is not the package that was verified",
            package.display()
        ));
    }
    Ok(copy)
}

fn run(command: &mut std::process::Command) -> Result<(), String> {
    let output =
        dotori_native::output(command.stdin(Stdio::null())).map_err(|error| error.to_string())?;
    if output.status.success() {
        return Ok(());
    }
    Err(format!(
        "{} ({})",
        String::from_utf8_lossy(&output.stderr).trim(),
        output.status
    ))
}

fn hand_over(home: &Home, program: &Path, swap: &Swap) -> Result<Child, String> {
    let folder = home.updates();
    let helper = if cfg!(target_os = "windows") {
        let copy = folder.join("helper").join(
            program
                .file_name()
                .ok_or_else(|| String::from("the program has no file name"))?,
        );
        fs::create_dir_all(folder.join("helper")).map_err(|error| error.to_string())?;
        fs::copy(program, &copy).map_err(|error| format!("{}: {error}", copy.display()))?;
        copy
    } else {
        program.to_owned()
    };
    let log = File::create(folder.join(LOG)).map_err(|error| error.to_string())?;
    let mut command = dotori_native::command(helper);
    command
        .arg(COMMAND)
        .arg(program)
        .args(swap.arguments())
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(log);
    dotori_native::spawn(apart(&mut command))
        .map_err(|error| format!("the update helper did not start: {error}"))
}

fn apart(command: &mut std::process::Command) -> &mut std::process::Command {
    #[cfg(unix)]
    {
        use std::os::unix::process::CommandExt;
        command.process_group(0);
    }
    command
}

/// The helper: `dotori update <program> <swap...>`. It waits for dotori and its windows to end,
/// puts the new version in place, and starts dotori with its chat window. When dotori does not
/// quit in time it takes back what was readied and starts nothing.
pub(crate) fn serve(home: &Home, arguments: &[String]) -> Result<(), String> {
    let (program, swap) = arguments
        .split_first()
        .and_then(|(program, rest)| Some((PathBuf::from(program), Swap::parse(rest)?)))
        .ok_or_else(|| format!("usage: dotori {COMMAND} <program> <how> <paths>"))?;
    settle(home, &swap, QUIT_WAIT, || start(home, &program))
}

fn settle(
    home: &Home,
    swap: &Swap,
    quit_wait: Duration,
    start: impl FnOnce() -> Result<(), String>,
) -> Result<(), String> {
    let Some(daemon) = Opener::Daemon.take_within(home, quit_wait)? else {
        swap.discard();
        return Err(String::from("dotori did not quit, so nothing was updated"));
    };
    let windows = Opener::Windows.take_within(home, quit_wait.min(WINDOWS_WAIT))?;
    if windows.is_none() {
        eprintln!("dotori: a window is still open; updating anyway");
    }
    let applied = swap.apply(PKEXEC);
    if let Err(error) = &applied {
        eprintln!("dotori: the new version did not go in: {error}");
        swap.discard();
    }
    drop(windows);
    drop(daemon);
    start().and(applied)
}

fn start(home: &Home, program: &Path) -> Result<(), String> {
    dotori_native::spawn(
        dotori_native::command(program)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null()),
    )
    .map_err(|error| format!("dotori did not start again: {error}"))?;
    let until = Instant::now() + START_WAIT;
    while !Exclusive::held(&home.lock())? {
        if Instant::now() >= until {
            return Err(String::from("dotori did not start again in time"));
        }
        thread::sleep(LOOK_EVERY);
    }
    Ok(())
}

#[cfg(test)]
#[path = "update.test.rs"]
mod tests;
