use std::sync::atomic::AtomicBool;
use std::sync::atomic::Ordering;

use super::*;

fn scratch(name: &str) -> PathBuf {
    let folder = std::env::temp_dir().join(format!("dotori-update-{name}-{}", std::process::id()));
    let _ = fs::remove_dir_all(&folder);
    fs::create_dir_all(&folder).expect("made");
    folder
}

fn write(path: &Path, text: &str) {
    fs::create_dir_all(path.parent().expect("a folder")).expect("made");
    fs::write(path, text).expect("written");
}

fn read(path: &Path) -> String {
    fs::read_to_string(path).expect("read")
}

fn sha(bytes: &[u8]) -> String {
    Sha256::digest(bytes)
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect()
}

fn fetched(path: &Path) -> Fetched {
    Fetched {
        path: path.to_owned(),
        sha256: sha(b""),
    }
}

#[test]
fn every_swap_reaches_the_helper_as_it_was_meant() {
    let swaps = [
        Swap::Bundle {
            staged: PathBuf::from("/Applications/.dotori-update.app"),
            bundle: PathBuf::from("/Applications/dotori.app"),
        },
        Swap::Files {
            staged: PathBuf::from("/opt/dotori/.dotori-update"),
            folder: PathBuf::from("/opt/dotori"),
        },
        Swap::Package {
            package: PathBuf::from("/tmp/dotori.deb"),
            sha256: "0a".repeat(32),
        },
        Swap::Setup {
            setup: PathBuf::from(r"C:\Users\me\dotori setup.exe"),
        },
    ];

    for swap in swaps {
        assert_eq!(Swap::parse(&swap.arguments()), Some(swap));
    }
}

#[test]
fn a_swap_with_missing_or_extra_paths_is_refused() {
    let words = |words: &[&str]| {
        words
            .iter()
            .map(|word| (*word).to_owned())
            .collect::<Vec<_>>()
    };

    assert_eq!(Swap::parse(&words(&["bundle", "/a.app"])), None);
    assert_eq!(Swap::parse(&words(&["setup", "a.exe", "b.exe"])), None);
    assert_eq!(Swap::parse(&words(&["copy", "a", "b"])), None);
    assert_eq!(Swap::parse(&words(&["package", "/tmp/dotori.deb"])), None);
    assert_eq!(Swap::parse(&[]), None);
}

#[test]
fn only_an_installed_bundle_is_replaced() {
    assert_eq!(
        bundle_of(Path::new("/Applications/dotori.app/Contents/MacOS/dotori")),
        Some(PathBuf::from("/Applications/dotori.app"))
    );
    assert_eq!(
        bundle_of(Path::new(
            "/Volumes/dotori/dotori.app/Contents/MacOS/dotori"
        )),
        None
    );
    assert_eq!(
        bundle_of(Path::new(
            "/private/var/folders/x/AppTranslocation/1F/d/dotori.app/Contents/MacOS/dotori"
        )),
        None
    );
    assert_eq!(
        bundle_of(Path::new("/Users/me/dotori/target/debug/dotori")),
        None
    );
}

#[test]
fn a_program_outside_a_bundle_leaves_the_disk_image_to_the_owner() {
    let folder = scratch("by-hand");

    let swap = prepare(
        Kind::MacDisk,
        &fetched(&folder.join("dotori.dmg")),
        Path::new("/Users/me/dotori/target/debug/dotori"),
        &folder,
    );

    assert_eq!(swap, Ok(None));
    let _ = fs::remove_dir_all(&folder);
}

#[test]
fn a_new_bundle_trades_places_with_the_old_one_and_the_old_one_goes() {
    let folder = scratch("bundle");
    let bundle = folder.join("dotori.app");
    let staged = folder.join(".dotori-update.app");
    write(&bundle.join("Contents/MacOS/dotori"), "old");
    write(&bundle.join("Contents/Resources/gone.txt"), "old");
    write(&staged.join("Contents/MacOS/dotori"), "new");

    Swap::Bundle {
        staged: staged.clone(),
        bundle: bundle.clone(),
    }
    .apply(PKEXEC)
    .expect("applied");

    assert_eq!(read(&bundle.join("Contents/MacOS/dotori")), "new");
    assert!(!bundle.join("Contents/Resources/gone.txt").exists());
    assert!(!staged.exists());
    assert!(!folder.join(".dotori-old.app").exists());
    let _ = fs::remove_dir_all(&folder);
}

#[test]
fn a_bundle_that_cannot_go_in_puts_the_old_one_back() {
    let folder = scratch("bundle-back");
    let bundle = folder.join("dotori.app");
    write(&bundle.join("Contents/MacOS/dotori"), "old");

    let applied = Swap::Bundle {
        staged: folder.join(".dotori-update.app"),
        bundle: bundle.clone(),
    }
    .apply(PKEXEC);

    assert!(applied.is_err());
    assert_eq!(read(&bundle.join("Contents/MacOS/dotori")), "old");
    let _ = fs::remove_dir_all(&folder);
}

#[test]
fn unpacked_files_move_over_the_ones_beside_the_program() {
    let folder = scratch("files");
    let staged = folder.join(".dotori-update");
    write(&folder.join("dotori"), "old");
    write(&folder.join("kept.txt"), "mine");
    write(&staged.join("dotori"), "new");
    write(&staged.join("README.md"), "new");

    Swap::Files {
        staged: staged.clone(),
        folder: folder.clone(),
    }
    .apply(PKEXEC)
    .expect("applied");

    assert_eq!(read(&folder.join("dotori")), "new");
    assert_eq!(read(&folder.join("README.md")), "new");
    assert_eq!(read(&folder.join("kept.txt")), "mine");
    assert!(!staged.exists());
    let _ = fs::remove_dir_all(&folder);
}

#[cfg(unix)]
#[test]
fn an_archive_is_unpacked_beside_the_program_while_dotori_still_runs() {
    let folder = scratch("archive");
    let made = folder.join("made");
    write(&made.join("dotori-v9.0.0-linux-x86_64/dotori"), "new");
    write(&made.join("dotori-v9.0.0-linux-x86_64/README.md"), "new");
    let archive = folder.join("dotori.tar.gz");
    run(dotori_native::command("tar")
        .arg("-czf")
        .arg(&archive)
        .arg("-C")
        .arg(&made)
        .arg("dotori-v9.0.0-linux-x86_64"))
    .expect("packed");
    let place = folder.join("opt");
    write(&place.join("dotori"), "old");

    let swap = prepare(
        Kind::LinuxArchive,
        &fetched(&archive),
        &place.join("dotori"),
        &folder,
    )
    .expect("prepared")
    .expect("replaceable");

    assert_eq!(
        swap,
        Swap::Files {
            staged: place.join(".dotori-update"),
            folder: place.clone(),
        }
    );
    assert_eq!(read(&place.join("dotori")), "old");
    assert_eq!(read(&place.join(".dotori-update/dotori")), "new");
    let _ = fs::remove_dir_all(&folder);
}

#[cfg(unix)]
#[test]
fn an_archive_without_dotori_leaves_nothing_beside_the_program() {
    let folder = scratch("archive-empty");
    write(&folder.join("made/other/README.md"), "new");
    let archive = folder.join("dotori.tar.gz");
    run(dotori_native::command("tar")
        .arg("-czf")
        .arg(&archive)
        .arg("-C")
        .arg(folder.join("made"))
        .arg("other"))
    .expect("packed");
    let place = folder.join("opt");

    let prepared = prepare(
        Kind::LinuxArchive,
        &fetched(&archive),
        &place.join("dotori"),
        &folder,
    );

    assert!(prepared.is_err());
    assert!(!place.join(".dotori-update").exists());
    let _ = fs::remove_dir_all(&folder);
}

#[test]
fn the_helper_waits_for_dotori_to_quit_before_it_swaps_and_starts() {
    let root = scratch("settle");
    let home = Home { root: root.clone() };
    let staged = root.join("opt/.dotori-update");
    write(&root.join("opt/dotori"), "old");
    write(&staged.join("dotori"), "new");
    let running = Opener::Daemon.take(&home).expect("taken");
    let quitting = thread::spawn(move || {
        thread::sleep(Duration::from_millis(100));
        drop(running);
    });
    let started = AtomicBool::new(false);
    let program = root.join("opt/dotori");

    settle(
        &home,
        &Swap::Files {
            staged,
            folder: root.join("opt"),
        },
        Duration::from_secs(10),
        || {
            assert_eq!(read(&program), "new");
            started.store(true, Ordering::SeqCst);
            Ok(())
        },
    )
    .expect("settled");

    quitting.join().expect("quit");
    assert!(started.load(Ordering::SeqCst));
    assert!(!Exclusive::held(&home.lock()).expect("checked"));
    let _ = fs::remove_dir_all(&root);
}

#[test]
fn a_dotori_that_does_not_quit_is_left_as_it_was() {
    let root = scratch("stays");
    let home = Home { root: root.clone() };
    let staged = root.join("opt/.dotori-update");
    write(&root.join("opt/dotori"), "old");
    write(&staged.join("dotori"), "new");
    let _running = Opener::Daemon.take(&home).expect("taken");

    let settled = settle(
        &home,
        &Swap::Files {
            staged: staged.clone(),
            folder: root.join("opt"),
        },
        Duration::from_millis(50),
        || panic!("nothing starts"),
    );

    assert!(settled.is_err());
    assert_eq!(read(&root.join("opt/dotori")), "old");
    assert!(!staged.exists());
    let _ = fs::remove_dir_all(&root);
}

#[test]
fn dotori_starts_again_even_when_the_new_version_did_not_go_in() {
    let root = scratch("fails");
    let home = Home { root: root.clone() };
    let started = AtomicBool::new(false);

    let settled = settle(
        &home,
        &Swap::Files {
            staged: root.join("missing"),
            folder: root.join("opt"),
        },
        Duration::from_secs(1),
        || {
            started.store(true, Ordering::SeqCst);
            Ok(())
        },
    );

    assert!(settled.is_err());
    assert!(started.load(Ordering::SeqCst));
    let _ = fs::remove_dir_all(&root);
}

#[cfg(unix)]
#[test]
fn the_helper_leaves_the_process_group_of_the_dotori_it_outlives() {
    let group_of = |pid: u32| {
        let output = dotori_native::command("ps")
            .args(["-o", "pgid=", "-p"])
            .arg(pid.to_string())
            .output()
            .expect("ps runs");
        String::from_utf8_lossy(&output.stdout).trim().to_owned()
    };
    let mut sleeper = apart(&mut dotori_native::command("sleep"))
        .arg("5")
        .spawn()
        .expect("started");

    let group = group_of(sleeper.id());

    let _ = sleeper.kill();
    let _ = sleeper.wait();
    assert_eq!(group, sleeper.id().to_string());
    assert_ne!(group, group_of(std::process::id()));
}

#[test]
fn a_package_reaches_the_helper_with_the_hash_the_signed_checksums_gave() {
    let folder = scratch("package");
    let package = folder.join("dotori-v9.0.0-linux-amd64.deb");
    let verified = Fetched {
        path: package.clone(),
        sha256: sha(b"package"),
    };

    let swap = prepare(
        Kind::LinuxPackage,
        &verified,
        Path::new("/usr/bin/dotori"),
        &folder,
    );

    assert_eq!(
        swap,
        Ok(Some(Swap::Package {
            package,
            sha256: sha(b"package"),
        }))
    );
    let _ = fs::remove_dir_all(&folder);
}

#[test]
fn a_package_hash_that_is_not_lowercase_sha256_is_refused() {
    for hash in [
        "0A".repeat(32),
        "0a".repeat(31),
        "zz".repeat(32),
        String::new(),
    ] {
        let arguments = vec![
            String::from("package"),
            String::from("/tmp/dotori.deb"),
            hash,
        ];
        assert_eq!(Swap::parse(&arguments), None, "{arguments:?}");
    }
}

#[test]
fn the_root_step_installs_its_own_copy_which_later_changes_do_not_reach() {
    let folder = scratch("copy");
    let private = folder.join("private");
    fs::create_dir(&private).expect("made");
    let package = folder.join("dotori.deb");
    fs::write(&package, "verified package").expect("written");

    let copy = copy_verified(&package, &sha(b"verified package"), &private).expect("copied");
    fs::write(&package, "swapped package").expect("swapped");

    assert!(copy.starts_with(&private));
    assert_eq!(read(&copy), "verified package");
    let _ = fs::remove_dir_all(&folder);
}

#[test]
fn a_package_swapped_before_the_root_step_is_not_installed() {
    let folder = scratch("swapped");
    let package = folder.join("dotori.deb");
    fs::write(&package, "swapped package").expect("written");

    let installed = install_package(&[
        package.to_string_lossy().into_owned(),
        sha(b"verified package"),
    ]);

    assert!(
        installed
            .as_ref()
            .is_err_and(|error| error.contains("not the package that was verified")),
        "{installed:?}"
    );
    let _ = fs::remove_dir_all(&folder);
}

#[test]
fn a_swapped_package_leaves_no_copy_behind() {
    let folder = scratch("no-copy");
    let private = folder.join("private");
    fs::create_dir(&private).expect("made");
    let package = folder.join("dotori.deb");
    fs::write(&package, "swapped package").expect("written");

    assert!(copy_verified(&package, &sha(b"verified package"), &private).is_err());
    assert_eq!(fs::read_dir(&private).expect("listed").count(), 0);
    let _ = fs::remove_dir_all(&folder);
}

#[cfg(unix)]
#[test]
fn the_root_step_copies_into_a_folder_only_its_owner_can_enter() {
    use std::os::unix::fs::PermissionsExt;
    let folder = private_folder().expect("made");

    let mode = fs::metadata(&folder).expect("found").permissions().mode();

    assert_eq!(mode & 0o777, 0o700);
    let _ = fs::remove_dir_all(&folder);
}
