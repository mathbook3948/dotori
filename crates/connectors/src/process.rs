//! Processes dotori starts and must be able to end together with everything they started.

use std::path::Path;
use std::process::Command;
use std::process::Stdio;

/// The process with this id and every process it started, ended when dropped unless the id was
/// taken out because the process finished on its own.
pub(crate) struct Tree(pub(crate) Option<u32>);

impl Drop for Tree {
    fn drop(&mut self) {
        let Some(id) = self.0 else {
            return;
        };
        let mut kill = if cfg!(windows) {
            let mut kill = std::process::Command::new("taskkill");
            kill.args(["/T", "/F", "/PID", &id.to_string()]);
            kill
        } else {
            let mut kill = std::process::Command::new("kill");
            kill.args(["-KILL", "--", &format!("-{id}")]);
            kill
        };
        let _ = kill
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status();
    }
}

/// The command that starts a helper process: `program` with `args`, an environment with nothing
/// but the memory cap of `memory` bytes and what `kept` names, piped input and output, a process
/// group of its own so [`Tree`] ends what it starts, and no console window.
pub(crate) fn capped(program: &Path, args: &[String], memory: u64, kept: &[&str]) -> Command {
    let mut command = Command::new(program);
    command
        .args(args)
        .env_clear()
        .envs(dotori_native::memory_cap(memory))
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null());
    for name in std::iter::once("SYSTEMROOT").chain(kept.iter().copied()) {
        if let Some(value) = std::env::var_os(name) {
            command.env(name, value);
        }
    }
    #[cfg(unix)]
    {
        use std::os::unix::process::CommandExt;
        command.process_group(0);
    }
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        command.creation_flags(0x0800_0000);
    }
    command
}
