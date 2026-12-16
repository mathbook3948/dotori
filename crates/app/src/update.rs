//! Putting a newer dotori in place of the one that runs. The settings window fetches the
//! installer and readies what it can while dotori still runs, so a failure leaves dotori as it was
//! and the window can say so. Then it starts a helper and asks dotori to quit. The helper waits
//! until dotori and its windows are gone, puts the new version in place, and starts it again.

use std::fs;
use std::fs::File;
use std::path::Path;
use std::path::PathBuf;
use std::process::Child;
use std::process::Stdio;
use std::thread;
use std::time::Duration;
use std::time::Instant;

use crate::home::Home;
use crate::link;
use crate::lock::Exclusive;
use crate::releases;
use crate::releases::Installer;
use crate::releases::Kind;
use crate::releases::Unfetched;

/// The command the helper runs as.
pub(crate) const COMMAND: &str = "update";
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
    /// The system installs the Debian package, after asking for the administrator's password.
    Package { package: PathBuf },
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
            Self::Package { package } => vec![String::from("package"), text(package)],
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
            "package" => Self::Package { package: path(1)? },
            "setup" => Self::Setup { setup: path(1)? },
            _ => return None,
        };
        let expected = match swap {
            Self::Bundle { .. } | Self::Files { .. } => 3,
            Self::Package { .. } | Self::Setup { .. } => 2,
        };
        (arguments.len() == expected).then_some(swap)
    }

    fn discard(&self) {
        if let Self::Bundle { staged, .. } | Self::Files { staged, .. } = self {
            let _ = fs::remove_dir_all(staged);
        }
    }

    fn apply(&self) -> Result<(), String> {
        match self {
            Self::Bundle { staged, bundle } => trade(staged, bundle),
            Self::Files { staged, folder } => move_in(staged, folder),
            Self::Package { package } => run(dotori_native::command("pkexec")
                .args(["apt-get", "install", "--yes"])
                .arg(package)),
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
        Ok(None) => return Ok(Updated::ByHand(fetched)),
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

/// Readies the installer at `fetched` while dotori still runs: unpacks what has to be unpacked
/// beside the program, on the same disk, so putting it in place later only moves it. `None` when
/// the program does not run from a place an update can replace.
pub(crate) fn prepare(
    kind: Kind,
    fetched: &Path,
    program: &Path,
    folder: &Path,
) -> Result<Option<Swap>, String> {
    match kind {
        Kind::WindowsSetup => Ok(Some(Swap::Setup {
            setup: fetched.to_owned(),
        })),
        Kind::LinuxPackage => Ok(Some(Swap::Package {
            package: fetched.to_owned(),
        })),
        Kind::LinuxArchive => {
            let Some(place) = program.parent() else {
                return Ok(None);
            };
            let staged = place.join(STAGED);
            unpack(fetched, &staged)?;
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
            copy_from_disk(fetched, &folder.join("mounted"), &staged)?;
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

fn run(command: &mut std::process::Command) -> Result<(), String> {
    let output = command
        .stdin(Stdio::null())
        .output()
        .map_err(|error| error.to_string())?;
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
    apart(&mut command)
        .spawn()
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
    let Some(daemon) = Exclusive::try_take_within(&home.lock(), quit_wait)? else {
        swap.discard();
        return Err(String::from("dotori did not quit, so nothing was updated"));
    };
    let windows = Exclusive::try_take_within(&home.windows_lock(), quit_wait.min(WINDOWS_WAIT))?;
    if windows.is_none() {
        eprintln!("dotori: a window is still open; updating anyway");
    }
    let applied = swap.apply();
    if let Err(error) = &applied {
        eprintln!("dotori: the new version did not go in: {error}");
        swap.discard();
    }
    drop(windows);
    drop(daemon);
    start().and(applied)
}

fn start(home: &Home, program: &Path) -> Result<(), String> {
    dotori_native::command(program)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|error| format!("dotori did not start again: {error}"))?;
    let until = Instant::now() + START_WAIT;
    while !Exclusive::held(&home.lock())? {
        if Instant::now() >= until {
            return Err(String::from("dotori did not start again in time"));
        }
        thread::sleep(LOOK_EVERY);
    }
    dotori_native::command(program)
        .arg("window")
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .map(drop)
        .map_err(|error| format!("the chat window did not open: {error}"))
}

#[cfg(test)]
#[path = "update.test.rs"]
mod tests;
