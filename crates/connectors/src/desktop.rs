//! The helper process that reads the windows on this PC: started for each request with nothing
//! of dotori's environment but where the accessibility bus is, held to a memory cap and a time
//! limit, and ended together with what it started when it runs out of time or answers with
//! what cannot be read.

use std::path::PathBuf;
use std::process::Child;
use std::sync::Arc;
use std::sync::atomic::AtomicBool;
use std::sync::atomic::Ordering;
use std::sync::mpsc;
use std::time::Duration;
use std::time::Instant;

use dotori_desktop::Answer;
use dotori_desktop::Failure;
use dotori_desktop::Request;

use crate::process;
use crate::process::Tree;

const EXIT_GRACE: Duration = Duration::from_secs(1);
const EXIT_POLL: Duration = Duration::from_millis(10);

/// A program that serves [`dotori_desktop::serve`], how long one request may run it, and the
/// most memory it may take, in bytes.
#[derive(Clone, Debug)]
pub struct Helper {
    pub program: PathBuf,
    pub args: Vec<String>,
    pub limit: Duration,
    pub memory: u64,
}

impl Helper {
    /// Starts the helper, asks it `request`, and gives its answer, or why it gave none. It
    /// blocks until then, at most for the helper's time limit.
    #[must_use]
    pub fn ask(&self, request: &Request) -> Answer {
        self.run(request)
            .unwrap_or_else(|why| Answer::Failed(Failure::Other(why)))
    }

    fn run(&self, request: &Request) -> Result<Answer, String> {
        let mut child = dotori_native::spawn(&mut process::capped(
            dotori_native::command(&self.program),
            &self.args,
            self.memory,
            dotori_desktop::KEPT_ENVIRONMENT,
        ))
        .map_err(|error| format!("could not start the window reader: {error}"))?;
        let id = child.id();
        let (Some(mut input), Some(mut output)) = (child.stdin.take(), child.stdout.take()) else {
            end(&mut child);
            return Err(String::from("the window reader has no input or output"));
        };
        let timed_out = Arc::new(AtomicBool::new(false));
        let (done, finished) = mpsc::channel::<()>();
        let watchdog = {
            let (timed_out, limit) = (Arc::clone(&timed_out), self.limit);
            std::thread::spawn(move || {
                if finished.recv_timeout(limit) == Err(mpsc::RecvTimeoutError::Timeout) {
                    timed_out.store(true, Ordering::SeqCst);
                    drop(Tree(Some(id)));
                }
            })
        };
        let sent = dotori_desktop::write_message(&mut input, request);
        drop(input);
        let answer = sent.and_then(|()| dotori_desktop::read_message::<Answer>(&mut output));
        drop(done);
        let _ = watchdog.join();
        match answer {
            Ok(answer) => {
                let until = Instant::now() + EXIT_GRACE;
                while child.try_wait().ok().flatten().is_none() && Instant::now() < until {
                    std::thread::sleep(EXIT_POLL);
                }
                end(&mut child);
                Ok(answer)
            }
            Err(_) if timed_out.load(Ordering::SeqCst) => {
                end(&mut child);
                Err(format!(
                    "reading the windows took longer than {:?}, so it was stopped",
                    self.limit
                ))
            }
            Err(error) => {
                end(&mut child);
                Err(format!(
                    "the window reader sent what could not be read, so it was stopped: {error}"
                ))
            }
        }
    }
}

fn end(child: &mut Child) {
    if child.try_wait().ok().flatten().is_none() {
        drop(Tree(Some(child.id())));
    }
    let _ = child.wait();
}

#[cfg(all(test, unix))]
#[path = "desktop.test.rs"]
mod tests;
