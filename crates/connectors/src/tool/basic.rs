//! The basic tools dotori's own loop has besides the shared MCP tools: reading and editing files,
//! reading documents, and running a shell command. Coding agents bring their own, and read
//! documents with the shared tool.

use std::collections::HashMap;
use std::fs::File;
use std::io::Read;
use std::io::Write;
use std::path::Path;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::Mutex;
use std::sync::atomic::AtomicU64;
use std::sync::atomic::Ordering;
use std::time::Duration;

use dotori_core::BoxFuture;
use dotori_core::lock::locked;
use dotori_core::tool::Told;
use dotori_core::tool::ToolCall;
use dotori_core::tool::ToolError;
use dotori_core::tool::ToolName;
use dotori_core::tool::ToolOutput;
use dotori_core::tool::ToolSpec;
use dotori_core::tool::Toolbox;
use dotori_document::Kind;
use dotori_secret::Secret;
use serde::Deserialize;
use serde_json::Value;
use serde_json::json;
use sha2::Digest;
use sha2::Sha256;

use crate::sandbox::Sandbox;
use crate::tool::document::Documents;
use crate::tool::document::READ_DOCUMENT;
use crate::tool::document::ReadDocument;

/// The name of the tool that reads a text file.
pub use commands::Commands;
pub use paths::Files;
pub use shell::asked_of_vault;
pub use shell::outputs;

use dotori_reach::Reach;

pub const READ_FILE: &str = "read_file";
/// The name of the tool that writes a whole file.
pub const WRITE_FILE: &str = "write_file";
/// The name of the tool that replaces text in a file.
pub const EDIT_FILE: &str = "edit_file";
/// The name of the tool that runs a shell command.
pub const RUN_SHELL: &str = "run_shell";
/// The name of the tool that shows how a command run_shell left running goes.
pub const READ_COMMAND: &str = "read_command";
/// The name of the tool that ends a command run_shell left running.
pub const STOP_COMMAND: &str = "stop_command";
/// The field of a shell call that says, for the owner, what the command does.
pub const PURPOSE: &str = "purpose";
/// The field of a file change that names the contents it was made against.
pub const VERSION: &str = "version";
const PC: &str = "The name of the PC that has what the owner is talking about. Leave it out only while \
                  the owner has one PC.";
const LINES: usize = 2000;
const READ_BYTES: u64 = 10 * 1024 * 1024;
const SHOWN: usize = 256 * 1024;
const OUTPUT: usize = 30 * 1024;
const LINE: usize = 4000;
const MOST_EARLIER: usize = 64;
const MOST_EDITED: usize = 256;

static STAGED: AtomicU64 = AtomicU64::new(0);

/// Files and a shell on this PC, as the owner's own user. Relative paths start in `folder`.
#[derive(Clone, Debug)]
pub struct BasicTools {
    pub folder: PathBuf,
    /// How long a command may run for a caller that cannot hear how it ends later.
    pub limit: Duration,
    /// How long a call waits for a command before it leaves the command running.
    pub patience: Duration,
    /// The commands this PC started.
    pub commands: Commands,
    /// Environment variables a command must not see, such as tokens only the main session's
    /// guarded tools use.
    pub hidden_env: Vec<String>,
    /// Where the file tools may reach: not dotori's own folder, apart from its work folder, nor
    /// the places that hold the owner's credentials.
    pub reach: Reach,
    /// The sandbox commands run in when it works on this PC, which hides the private folder.
    pub sandbox: Option<Arc<Sandbox>>,
    /// How the documents of this PC are read.
    pub documents: Documents,
    /// Where a command gets what the owner gave for commands.
    pub vault: Option<Arc<dyn Lends>>,
    /// What these tools made of the files they changed.
    pub edits: Edits,
}

/// The versions edit_file took each file through, so that edits made side by side against the
/// version a file had before the first of them all count.
#[derive(Clone, Debug, Default)]
pub struct Edits(Arc<Mutex<HashMap<PathBuf, Edited>>>);

#[derive(Debug, Default)]
struct Edited {
    earlier: Vec<String>,
    now: String,
}

impl Edited {
    fn leads_from(&self, version: &str, now: &str) -> bool {
        self.now == now && self.earlier.iter().any(|earlier| earlier == version)
    }

    fn went(&mut self, before: String, after: String) {
        if self.now != before {
            self.earlier.clear();
        }
        self.earlier.push(before);
        if self.earlier.len() > MOST_EARLIER {
            self.earlier.remove(0);
        }
        self.now = after;
    }
}

/// What the owner gave under a name for commands to use.
#[derive(Clone, Debug)]
pub struct Lent {
    pub id: Option<String>,
    pub value: Secret<String>,
    pub hosts: Vec<String>,
}

/// Opens what the owner gave for commands.
pub trait Lends: std::fmt::Debug + Send + Sync {
    /// What is kept under `name`, or why no command gets it.
    fn lend(&self, name: &str) -> Result<Lent, Told>;
}

/// The basic tools in front of `rest`, which gets every other call.
#[derive(Clone)]
pub struct WithBasic {
    pub basic: BasicTools,
    pub rest: Arc<dyn Toolbox>,
}

#[derive(Deserialize)]
struct ReadInput {
    path: String,
    #[serde(default)]
    offset: Option<usize>,
    #[serde(default)]
    limit: Option<usize>,
}

#[derive(Deserialize)]
struct WriteInput {
    path: String,
    content: String,
    #[serde(default)]
    version: Option<String>,
}

#[derive(Deserialize)]
struct EditInput {
    path: String,
    #[serde(default)]
    version: Option<String>,
    old: String,
    new: String,
    #[serde(default)]
    all: bool,
}

#[derive(Deserialize)]
struct CommandInput {
    #[serde(default)]
    id: Option<String>,
}

/// Whether `name` is a basic tool, which works on the PC its call names in `pc`.
#[must_use]
pub fn works_on_a_pc(name: &str) -> bool {
    matches!(
        name,
        READ_FILE
            | READ_DOCUMENT
            | WRITE_FILE
            | EDIT_FILE
            | RUN_SHELL
            | READ_COMMAND
            | STOP_COMMAND
    )
}

impl BasicTools {
    /// What the model is told about each basic tool.
    pub fn specs(&self) -> Vec<ToolSpec> {
        let folder = if self
            .reach
            .private()
            .is_some_and(|private| private.open == self.folder)
        {
            String::from("dotori's work folder")
        } else {
            self.folder.display().to_string()
        };
        let spec = |name: &'static str, description: &str, schema: Value| ToolSpec {
            name: ToolName::own(name),
            description: description.to_owned(),
            input_schema: schema.to_string(),
        };
        let mut specs = vec![spec(
            READ_FILE,
            &format!(
                "Read a text file on one of the owner's PCs, named in `pc`. The first line gives \
                     the file's version, which edit_file and write_file need to change it; then \
                     lines come numbered from 1. A relative path starts in {folder}."
            ),
            json!({
                "type": "object",
                "properties": {
                    "pc": { "type": "string", "description": PC },
                    "path": { "type": "string" },
                    "offset": { "type": "integer", "minimum": 1, "description": "The first line to read." },
                    "limit": { "type": "integer", "minimum": 1, "description": "How many lines to read." }
                },
                "required": ["path"],
                "additionalProperties": false
            }),
        )];
        let mut document = ReadDocument::input_schema();
        document["properties"]["pc"] = json!({ "type": "string", "description": PC });
        specs.extend([
            spec(
                READ_DOCUMENT,
                &ReadDocument::description(&folder, " on one of the owner's PCs, named in `pc`,"),
                document,
            ),
            spec(
                WRITE_FILE,
                &format!(
                    "Write a whole file on one of the owner's PCs, named in `pc`, making its \
                     folders. Without `version` it only makes a new file. To replace an existing file, give the version \
                     read_file or your last change of it gave; if the file changed since, it is \
                     left alone. A relative path starts in {folder}."
                ),
                json!({
                    "type": "object",
                    "properties": {
                        "pc": { "type": "string", "description": PC },
                        "path": { "type": "string" },
                        "content": { "type": "string" },
                        "version": { "type": "string", "description": "The version of the file being replaced." }
                    },
                    "required": ["path", "content"],
                    "additionalProperties": false
                }),
            ),
            spec(
                EDIT_FILE,
                &format!(
                    "Replace text in a file on one of the owner's PCs, named in `pc`. Give the \
                     version read_file or your last change of the file gave; if anything but edit_file changed the file since, it is left alone. \
                     `old` must appear exactly once unless `all` is set. A relative path starts \
                     in {folder}."
                ),
                json!({
                    "type": "object",
                    "properties": {
                        "pc": { "type": "string", "description": PC },
                        "path": { "type": "string" },
                        "version": { "type": "string", "description": "The version of the file the edit was made against." },
                        "old": { "type": "string" },
                        "new": { "type": "string" },
                        "all": { "type": "boolean", "description": "Replace every place `old` appears." }
                    },
                    "required": ["path", "version", "old", "new"],
                    "additionalProperties": false
                }),
            ),
            spec(
                RUN_SHELL,
                &format!(
                    "Run a shell command on one of the owner's PCs, named in `pc`, as the \
                     owner and get its exit code and output. It runs in {folder} unless `folder` says otherwise and gets no input. \
                     A command still running after {} seconds goes on by itself for as long as it \
                     takes, and how it ends comes to you on its own, so never sleep or poll to \
                     wait for one. Give one that never ends, such as a server, `seconds`, or end \
                     it with stop_command once it is not needed. Hand work of many steps to a sub-session instead. A command that needs a password, key or token \
                     from the owner's vault names it in `vault` and never holds the value itself.",
                    self.patience.as_secs()
                ),
                json!({
                    "type": "object",
                    "properties": {
                        "pc": { "type": "string", "description": PC },
                        "command": { "type": "string" },
                        "purpose": {
                            "type": "string",
                            "description": "What the command does, in one short sentence in the owner's language. The owner reads it when the command waits for their OK."
                        },
                        "folder": { "type": "string" },
                        "vault": {
                            "type": "object",
                            "additionalProperties": { "type": "string" },
                            "description": "Environment variables to set, each to the name of a secret list_vault marks `for commands`, such as {\"DB_PASSWORD\": \"shop db\"}; use them only to sign in where the secret belongs. When it holds one, ssh and git also get it on asking for the password of a host it is for, and `sudo -A` one without hosts. The output shows [secret] in place of a value."
                        },
                        "seconds": { "type": "integer", "minimum": 1, "description": "Stop it once it has run this long. Leave it out to let it run to its end." }
                    },
                    "required": ["command", "purpose"],
                    "additionalProperties": false
                }),
            ),
            spec(
                READ_COMMAND,
                "Read what a command run_shell left running has written so far, or without `id` \
                 see which ones run on a PC. Only for when the owner asks or you need the output \
                 before the end, which comes by itself.",
                json!({
                    "type": "object",
                    "properties": {
                        "pc": { "type": "string", "description": PC },
                        "id": { "type": "string" }
                    },
                    "additionalProperties": false
                }),
            ),
            spec(
                STOP_COMMAND,
                "Stop a command run_shell left running, with everything it started.",
                json!({
                    "type": "object",
                    "properties": {
                        "pc": { "type": "string", "description": PC },
                        "id": { "type": "string" }
                    },
                    "required": ["id"],
                    "additionalProperties": false
                }),
            ),
        ]);
        specs
    }

    /// Runs `call` as [`BasicTools::run`] does, but leaves a command that takes long running and
    /// says so in the output. Only for a caller that then waits for its end with
    /// [`Commands::end_of`].
    pub async fn run_going_on(&self, call: &ToolCall) -> Result<ToolOutput, ToolError> {
        if call.name != RUN_SHELL {
            return self.run(call).await;
        }
        let input = parse(&call.input).map_err(|error| ToolError::from(Told::from(error)))?;
        self.shell_going_on(input).await.map_err(ToolError::from)
    }

    /// Runs `call` to one of these tools on this PC, whatever PC it names.
    pub async fn run(&self, call: &ToolCall) -> Result<ToolOutput, ToolError> {
        self.call(call)
            .await
            .map(ToolOutput::from)
            .map_err(ToolError::from)
    }

    fn handles(&self, name: &str) -> bool {
        works_on_a_pc(name)
    }

    async fn call(&self, call: &ToolCall) -> Result<String, Told> {
        match call.name.as_str() {
            READ_FILE | WRITE_FILE | EDIT_FILE => {
                let (tools, call) = (self.clone(), call.clone());
                tokio::task::spawn_blocking(move || tools.file_call(&call))
                    .await
                    .map_err(|error| error.to_string())?
            }
            RUN_SHELL => self.shell(parse(&call.input)?).await,
            READ_COMMAND => {
                let input: CommandInput = parse(&call.input)?;
                self.commands.read(input.id.as_deref())
            }
            STOP_COMMAND => {
                let input: CommandInput = parse(&call.input)?;
                let id = input.id.ok_or("`id` is missing")?;
                self.commands.stop(&id).await
            }
            READ_DOCUMENT => self.document(parse(&call.input)?).await,
            other => Err(Told::from(format!("{other} is not a basic tool"))),
        }
    }

    async fn document(&self, mut arguments: Value) -> Result<String, Told> {
        if let Some(input) = arguments.as_object_mut() {
            input.remove("pc");
        }
        ReadDocument {
            files: self.files(),
            documents: self.documents.clone(),
        }
        .call(arguments)
        .await
        .map_err(|error| Told::read(&error))
    }

    fn files(&self) -> Files {
        Files {
            folder: self.folder.clone(),
            reach: self.reach.clone(),
        }
    }

    fn resolve(&self, path: &str) -> Result<PathBuf, String> {
        self.files().resolve(path)
    }

    fn file(&self, path: &str) -> Result<(PathBuf, PathBuf), String> {
        self.files().file(path)
    }

    fn held(&self, opened: &File, real: &Path, shown: &Path) -> Result<(), String> {
        self.reach.held(opened, real, shown)
    }

    fn file_call(&self, call: &ToolCall) -> Result<String, Told> {
        match call.name.as_str() {
            READ_FILE => self.read(parse(&call.input)?),
            WRITE_FILE => self.write(parse(&call.input)?),
            _ => self.edit(parse(&call.input)?),
        }
    }

    fn contents(path: &Path, file: File) -> Result<Vec<u8>, Told> {
        let shown = path.display();
        let mut bytes = Vec::new();
        file.take(READ_BYTES + 1)
            .read_to_end(&mut bytes)
            .map_err(|error| format!("{shown}: {error}"))?;
        if bytes.len() as u64 > READ_BYTES {
            return Err(
                Told::happened(format!("{shown} is too large to read or change this way"))
                    .next("Read or change it with run_shell."),
            );
        }
        Ok(bytes)
    }

    fn unchanged(path: &Path, bytes: &[u8], version: &str) -> Result<(), Told> {
        if version_of(bytes) == version.trim() {
            return Ok(());
        }
        Err(Told::from(format!(
            "{} changed since that version, so it is left alone; read it again",
            path.display()
        )))
    }

    fn read(&self, input: ReadInput) -> Result<String, Told> {
        let path = self.resolve(&input.path)?;
        let shown = path.display();
        let mut file = self.reach.open(&path)?;
        let mut known = None;
        match dotori_document::sniff(&mut file).map_err(|error| format!("{shown}: {error}"))? {
            Kind::Document(format) => {
                return Err(Told::happened(format!(
                    "{shown} is a {} document, not a text file",
                    format.name()
                ))
                .next(format!("Read it with {READ_DOCUMENT}.")));
            }
            Kind::Other(what) => known = Some(what),
            Kind::Unknown => {}
        }
        let bytes = Self::contents(&path, file)?;
        if bytes.contains(&0) {
            return Err(Told::from(match known {
                Some(what) => format!("{shown} is {what}, not a text file"),
                None => format!("{shown} is not a text file"),
            }));
        }
        let text = String::from_utf8_lossy(&bytes);
        let start = input.offset.unwrap_or(1).max(1);
        let count = input.limit.unwrap_or(LINES).clamp(1, LINES);
        let total = text.lines().count();
        let mut out = format!("version {}\n", version_of(&bytes));
        let head = out.len();
        let mut last = start - 1;
        for (n, line) in text.lines().enumerate().skip(start - 1).take(count) {
            let mut kept: String = line.chars().take(LINE).collect();
            if kept.len() < line.len() {
                kept.push_str(" …(line cut short)");
            }
            let row = format!("{}\t{kept}\n", n + 1);
            if out.len() > head && out.len() + row.len() > SHOWN {
                break;
            }
            out.push_str(&row);
            last = n + 1;
        }
        if out.len() == head {
            out.push_str(&format!(
                "{shown} has {total} lines; none from line {start}\n"
            ));
            return Ok(out);
        }
        if last < total {
            out.push_str(&format!(
                "({total} lines in all; read on from line {})\n",
                last + 1
            ));
        }
        Ok(out)
    }

    fn write(&self, input: WriteInput) -> Result<String, Told> {
        let (path, real) = self.file(&input.path)?;
        let mut edits = locked(&self.edits.0);
        let there = match std::fs::metadata(&real) {
            Ok(_) => true,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => false,
            Err(error) => return Err(Told::from(format!("{}: {error}", path.display()))),
        };
        match (there, &input.version) {
            (true, Some(version)) => {
                let bytes = Self::contents(&path, self.reach.open(&path)?)?;
                Self::unchanged(&path, &bytes, version)?;
            }
            (true, None) => {
                return Err(Told::from(format!(
                    "{} already exists; read it and give its version to replace it",
                    path.display()
                )));
            }
            (false, Some(_)) => {
                return Err(Told::from(format!(
                    "{} is gone since that version, so nothing is written; leave out `version` \
                     to make it anew",
                    path.display()
                )));
            }
            (false, None) => {}
        }
        self.replace(&path, &real, input.content.as_bytes())?;
        edits.remove(&real);
        Ok(format!(
            "Wrote {} bytes to {}. Its version is now {}.",
            input.content.len(),
            path.display(),
            version_of(input.content.as_bytes())
        ))
    }

    fn edit(&self, input: EditInput) -> Result<String, Told> {
        let (path, real) = self.file(&input.path)?;
        if input.old.is_empty() {
            return Err(Told::happened("the text to replace is empty")
                .next("Use write_file for a new file."));
        }
        let Some(version) = &input.version else {
            return Err(Told::from(format!(
                "`version` is missing; read {} first and give the version it shows",
                path.display()
            )));
        };
        let mut edits = locked(&self.edits.0);
        let bytes = Self::contents(&path, self.reach.open(&path)?)?;
        let before = version_of(&bytes);
        if !edits
            .get(&real)
            .is_some_and(|edited| edited.leads_from(version.trim(), &before))
        {
            Self::unchanged(&path, &bytes, version)?;
        }
        let text = String::from_utf8(bytes).map_err(|_| {
            Told::happened(format!(
                "{} is not UTF-8 text, so it is not edited",
                path.display()
            ))
            .next("Change it with run_shell.")
        })?;
        let crlf = |text: &str| text.replace("\r\n", "\n").replace('\n', "\r\n");
        let (old, new) = if text.contains("\r\n") && !input.old.contains('\r') {
            (crlf(&input.old), crlf(&input.new))
        } else {
            (input.old.clone(), input.new.clone())
        };
        let found = text.matches(&old).count();
        if found == 0 {
            return Err(Told::from(format!(
                "`old` is not in {}; read it again and copy the text exactly",
                path.display()
            )));
        }
        if found > 1 && !input.all {
            return Err(Told::from(format!(
                "`old` appears {found} times in {}; give more of the text around it, or set `all`",
                path.display()
            )));
        }
        let changed = if input.all {
            text.replace(&old, &new)
        } else {
            text.replacen(&old, &new, 1)
        };
        self.replace(&path, &real, changed.as_bytes())?;
        let after = version_of(changed.as_bytes());
        if edits.len() >= MOST_EDITED && !edits.contains_key(&real) {
            edits.clear();
        }
        edits.entry(real).or_default().went(before, after.clone());
        Ok(format!(
            "Replaced {} place(s) in {}. Its version is now {after}.",
            if input.all { found } else { 1 },
            path.display(),
        ))
    }

    #[cfg(unix)]
    fn replace(&self, shown: &Path, real: &Path, bytes: &[u8]) -> Result<(), String> {
        use std::os::unix::fs::PermissionsExt;

        use rustix::fs::AtFlags;
        use rustix::fs::Mode;
        use rustix::fs::OFlags;
        use rustix::fs::RawMode;

        let fail = |error: std::io::Error| format!("{}: {error}", shown.display());
        let failed = |error: rustix::io::Errno| fail(error.into());
        let (Some(parent), Some(name)) = (real.parent(), real.file_name()) else {
            return Err(format!("{} is not a file", shown.display()));
        };
        std::fs::create_dir_all(parent).map_err(fail)?;
        let folder = File::open(parent).map_err(fail)?;
        self.held(&folder, parent, shown)?;
        let kept = std::fs::symlink_metadata(real)
            .ok()
            .filter(std::fs::Metadata::is_file)
            .map(|was| was.permissions().mode() & 0o7777);
        let staged = format!(
            ".{}.dotori-{}-{}",
            name.to_string_lossy(),
            std::process::id(),
            STAGED.fetch_add(1, Ordering::Relaxed)
        );
        let wrote = dotori_native::writing(|| -> Result<std::io::Result<()>, String> {
            let fd = rustix::fs::openat(
                &folder,
                staged.as_str(),
                OFlags::CREATE | OFlags::EXCL | OFlags::WRONLY | OFlags::NOFOLLOW | OFlags::CLOEXEC,
                Mode::from_bits_truncate(kept.unwrap_or(0o666) as RawMode),
            )
            .map_err(failed)?;
            if let Some(kept) = kept
                && let Err(error) =
                    rustix::fs::fchmod(&fd, Mode::from_bits_truncate(kept as RawMode))
            {
                return Ok(Err(error.into()));
            }
            Ok(File::from(fd).write_all(bytes))
        })?;
        let written = wrote.and_then(|()| {
            let reading = rustix::fs::openat(
                &folder,
                staged.as_str(),
                OFlags::RDONLY | OFlags::NOFOLLOW | OFlags::CLOEXEC,
                Mode::empty(),
            )?;
            File::from(reading).sync_all()?;
            rustix::fs::renameat(&folder, staged.as_str(), &folder, name)?;
            Ok(())
        });
        written.map_err(|error| {
            let _ = rustix::fs::unlinkat(&folder, staged.as_str(), AtFlags::empty());
            fail(error)
        })
    }

    #[cfg(not(unix))]
    fn replace(&self, shown: &Path, real: &Path, bytes: &[u8]) -> Result<(), String> {
        let fail = |error: std::io::Error| format!("{}: {error}", shown.display());
        let (Some(parent), Some(name)) = (real.parent(), real.file_name()) else {
            return Err(format!("{} is not a file", shown.display()));
        };
        std::fs::create_dir_all(parent).map_err(fail)?;
        let staged = parent.join(format!(
            ".{}.dotori-{}-{}",
            name.to_string_lossy(),
            std::process::id(),
            STAGED.fetch_add(1, Ordering::Relaxed)
        ));
        let written = (|| {
            let mut file = std::fs::OpenOptions::new()
                .write(true)
                .create_new(true)
                .open(&staged)?;
            self.held(&file, &staged, shown)
                .map_err(std::io::Error::other)?;
            file.write_all(bytes)?;
            file.sync_all()?;
            drop(file);
            if let Ok(was) = std::fs::metadata(real) {
                std::fs::set_permissions(&staged, was.permissions())?;
            }
            std::fs::rename(&staged, real)
        })();
        written.map_err(|error| {
            let _ = std::fs::remove_file(&staged);
            fail(error)
        })
    }
}

fn version_of(bytes: &[u8]) -> String {
    Sha256::digest(bytes)[..8]
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect()
}

impl std::fmt::Debug for WithBasic {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("WithBasic")
            .field("basic", &self.basic)
            .finish_non_exhaustive()
    }
}

impl Toolbox for WithBasic {
    fn specs(&self) -> Vec<ToolSpec> {
        let mut specs = self.basic.specs();
        specs.extend(
            self.rest
                .specs()
                .into_iter()
                .filter(|spec| !self.basic.handles(spec.name.as_str())),
        );
        specs
    }

    fn only_reads(&self, call: &ToolCall) -> bool {
        !self.basic.handles(&call.name) && self.rest.only_reads(call)
    }

    fn run(&self, call: ToolCall) -> BoxFuture<'_, Result<ToolOutput, ToolError>> {
        if !self.basic.handles(&call.name) {
            return self.rest.run(call);
        }
        Box::pin(async move { self.basic.run(&call).await })
    }
}

fn parse<T: for<'de> Deserialize<'de>>(input: &str) -> Result<T, String> {
    serde_json::from_str(input).map_err(|error| format!("the input does not fit: {error}"))
}

mod commands;
mod paths;
mod shell;

#[cfg(test)]
#[path = "basic.test.rs"]
mod tests;
