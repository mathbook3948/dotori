//! What is kept when the windows stop answering, so that why they did can still be found out
//! later. It holds times and places in the program, and nothing the owner wrote or read.

use std::fs;
use std::fs::OpenOptions;
use std::io;
use std::io::Write;
use std::path::Path;

use dotori_native::Stall;
use jiff::ZonedDateTime;

use crate::home::Home;

/// How long the file may grow before it starts over.
const LIMIT: u64 = 256 * 1024;

/// Keeps a line for every time the windows of this thread stop answering from now on, and where
/// this thread was. It must be called on the thread that runs the windows.
pub(crate) fn install(home: &Home) {
    let kept = home.stalls();
    let watching = dotori_native::watch_for_stalls(move |stall| {
        if let Err(error) = keep(&kept, &ZonedDateTime::now(), &stall) {
            eprintln!("dotori: where the windows stopped is not kept: {error}");
        }
    });
    if let Err(error) = watching {
        eprintln!("dotori: nothing watches whether the windows answer: {error}");
    }
}

fn keep(kept: &Path, now: &ZonedDateTime, stall: &Stall) -> io::Result<()> {
    if let Some(folder) = kept.parent() {
        fs::create_dir_all(folder)?;
    }
    let full = fs::metadata(kept).is_ok_and(|kept| kept.len() > LIMIT);
    let mut file = OpenOptions::new()
        .create(true)
        .write(true)
        .append(!full)
        .truncate(full)
        .open(kept)?;
    file.write_all(written(now, stall).as_bytes())
}

fn written(now: &ZonedDateTime, stall: &Stall) -> String {
    let at = now.strftime("%F %T %:z");
    match stall {
        Stall::Began => format!(
            "{at} dotori {} the windows stopped answering\n",
            env!("CARGO_PKG_VERSION")
        ),
        Stall::Where {
            after,
            worked,
            calls,
        } => {
            let calls: String = calls.iter().map(|call| format!("    {call}\n")).collect();
            format!(
                "{at} after {} s, {} ms of processor time in all, in\n{calls}",
                after.as_secs(),
                worked.as_millis()
            )
        }
        Stall::Over { after } => format!("{at} they answer again after {} s\n", after.as_secs()),
    }
}

#[cfg(test)]
#[path = "stall.test.rs"]
mod tests;
