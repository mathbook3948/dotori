use std::env;
use std::fs;
use std::path::PathBuf;
use std::time::Duration;

use dotori_native::Stall;
use jiff::ZonedDateTime;

use super::STARTS_OVER_PAST;
use super::keep;

fn own_folder(name: &str) -> PathBuf {
    let folder = env::temp_dir().join(format!("dotori-stall-{name}-{}", std::process::id()));
    let _ = fs::remove_dir_all(&folder);
    fs::create_dir_all(&folder).expect("a folder");
    folder
}

fn at_noon() -> ZonedDateTime {
    "2026-01-02T12:00:00+09:00[Asia/Seoul]"
        .parse()
        .expect("a time")
}

#[test]
fn a_stall_is_kept_with_its_times_and_calls_in_order() {
    let folder = own_folder("kept");
    let kept = folder.join("reports").join("stalls.txt");
    let stalls = [
        Stall::Began,
        Stall::Where {
            after: Duration::from_secs(2),
            worked: Duration::from_millis(1500),
            calls: vec![
                String::from("ntdll.dll+0x10"),
                String::from("dotori.exe+0x20"),
            ],
        },
        Stall::Over {
            after: Duration::from_secs(4),
        },
    ];
    for stall in &stalls {
        keep(&kept, &at_noon(), stall).expect("kept");
    }

    let version = env!("CARGO_PKG_VERSION");
    assert_eq!(
        fs::read_to_string(&kept).expect("the file"),
        format!(
            "2026-01-02 12:00:00 +09:00 dotori {version} the windows stopped answering\n\
             2026-01-02 12:00:00 +09:00 after 2 s, 1500 ms of processor time in all, in\n    \
             ntdll.dll+0x10\n    dotori.exe+0x20\n\
             2026-01-02 12:00:00 +09:00 they answer again after 4 s\n"
        )
    );
    let _ = fs::remove_dir_all(folder);
}

#[test]
fn a_full_file_starts_over() {
    let folder = own_folder("full");
    let kept = folder.join("stalls.txt");
    let full = usize::try_from(STARTS_OVER_PAST).expect("a length") + 1;
    fs::write(&kept, "x".repeat(full)).expect("written");

    keep(&kept, &at_noon(), &Stall::Began).expect("kept");

    assert_eq!(
        fs::read_to_string(&kept).expect("the file").lines().count(),
        1
    );
    let _ = fs::remove_dir_all(folder);
}
