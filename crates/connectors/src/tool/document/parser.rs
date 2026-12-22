use std::io::BufReader;
use std::io::BufWriter;
use std::process::Child;
use std::process::ChildStdin;
use std::process::ChildStdout;
use std::sync::Arc;
use std::sync::Mutex;
use std::sync::atomic::AtomicBool;
use std::sync::atomic::Ordering;
use std::sync::mpsc;
use std::time::Duration;
use std::time::Instant;

use dotori_document::Answer;
use dotori_document::Format;

use super::Confined;
use super::Parser;
use crate::process;
use crate::process::Tree;

const EOF_GRACE: Duration = Duration::from_secs(1);
const EOF_POLL: Duration = Duration::from_millis(10);

/// One parser process reading one file, which is ended when this is dropped or when its time
/// runs out.
pub(crate) struct Session {
    child: Arc<Mutex<Option<Child>>>,
    input: Option<BufWriter<ChildStdin>>,
    output: BufReader<ChildStdout>,
    pages: u32,
    timed_out: Arc<AtomicBool>,
    limit: Duration,
    started: Instant,
    stop: Option<mpsc::Sender<()>>,
}

impl Session {
    /// Starts the parser, hands it `bytes`, and waits for it to open them.
    pub(crate) fn start(
        parser: &Parser,
        confined: Option<&Confined>,
        format: Format,
        bytes: &[u8],
    ) -> Result<Self, String> {
        let program = match confined {
            Some(confined) => confined
                .sandbox
                .parser(&confined.confinement, &parser.program),
            None => dotori_native::command(&parser.program),
        };
        let mut child = dotori_native::spawn(&mut process::capped(
            program,
            &parser.args,
            parser.memory,
            &[],
        ))
        .map_err(|error| format!("could not start the document parser: {error}"))?;
        let (Some(input), Some(output)) = (child.stdin.take(), child.stdout.take()) else {
            let _ = child.kill();
            let _ = child.wait();
            return Err(String::from("the document parser has no input or output"));
        };
        let started = Instant::now();
        let child = Arc::new(Mutex::new(Some(child)));
        let timed_out = Arc::new(AtomicBool::new(false));
        let (stop, stopped) = mpsc::channel::<()>();
        {
            let (child, timed_out, limit) =
                (Arc::clone(&child), Arc::clone(&timed_out), parser.limit);
            std::thread::spawn(move || {
                if stopped.recv_timeout(limit) == Err(mpsc::RecvTimeoutError::Timeout)
                    && let Some(running) = lock(&child).as_ref()
                {
                    timed_out.store(true, Ordering::SeqCst);
                    drop(Tree(Some(running.id())));
                }
            });
        }
        let mut session = Self {
            child,
            input: Some(BufWriter::new(input)),
            output: BufReader::new(output),
            pages: 0,
            timed_out,
            limit: parser.limit,
            started,
            stop: Some(stop),
        };
        let sent = session
            .input
            .as_mut()
            .map(|input| dotori_document::send_file(input, format, bytes));
        if let Some(Err(error)) = sent {
            return Err(session.stopped(&error));
        }
        session.pages = match session.answer()? {
            Answer::Opened(pages) => pages,
            Answer::Failed(why) => return Err(why),
            Answer::Page(_) => {
                return Err(String::from("the document parser answered out of turn"));
            }
        };
        Ok(session)
    }

    /// How many pages the document has.
    pub(crate) fn pages(&self) -> u32 {
        self.pages
    }

    /// Whether half the time limit is gone, past which a read starts no other page, so a page
    /// that takes up to the other half is never cut off for the pages before it.
    pub(crate) fn spent(&self) -> bool {
        self.started.elapsed() >= self.limit / 2
    }

    /// The Markdown of page `number`, counted from 1.
    pub(crate) fn page(&mut self, number: u32) -> Result<String, String> {
        let asked = self
            .input
            .as_mut()
            .map(|input| dotori_document::ask_page(input, number));
        if let Some(Err(error)) = asked {
            return Err(self.stopped(&error));
        }
        match self.answer()? {
            Answer::Page(text) => Ok(text),
            Answer::Failed(why) => Err(why),
            Answer::Opened(_) => Err(String::from("the document parser answered out of turn")),
        }
    }

    fn answer(&mut self) -> Result<Answer, String> {
        dotori_document::read_answer(&mut self.output).map_err(|error| self.stopped(&error))
    }

    fn stopped(&self, error: &std::io::Error) -> String {
        let grace = if matches!(
            error.kind(),
            std::io::ErrorKind::UnexpectedEof | std::io::ErrorKind::BrokenPipe
        ) {
            EOF_GRACE
        } else {
            Duration::ZERO
        };
        let ended = self.end(grace);
        if self.timed_out.load(Ordering::SeqCst) {
            return format!(
                "reading it took longer than {:?}, so it was stopped",
                self.limit
            );
        }
        match ended {
            Some(status) if !status.success() => format!(
                "the document parser ended before it finished ({status}), as it does when a file \
                 needs more memory than reading a document may take"
            ),
            Some(_) => format!("the document parser stopped answering: {error}"),
            None => format!(
                "the document parser sent what could not be read, so it was stopped: {error}"
            ),
        }
    }

    fn end(&self, grace: Duration) -> Option<std::process::ExitStatus> {
        let mut child = lock(&self.child).take()?;
        let until = Instant::now() + grace;
        let mut ended = child.try_wait().ok().flatten();
        while ended.is_none() && Instant::now() < until {
            std::thread::sleep(EOF_POLL);
            ended = child.try_wait().ok().flatten();
        }
        if ended.is_none() {
            drop(Tree(Some(child.id())));
        }
        let _ = child.wait();
        ended
    }
}

impl Drop for Session {
    fn drop(&mut self) {
        self.input = None;
        self.stop = None;
        self.end(Duration::ZERO);
    }
}

fn lock(child: &Mutex<Option<Child>>) -> std::sync::MutexGuard<'_, Option<Child>> {
    child
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
}
