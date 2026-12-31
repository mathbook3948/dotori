//! Who on this PC opened a connection that came from this PC.

#[cfg(any(target_os = "macos", test))]
use std::collections::HashMap;
use std::net::SocketAddr;
#[cfg(any(target_os = "macos", target_os = "windows"))]
use std::time::Duration;

#[cfg(any(target_os = "macos", target_os = "windows"))]
const ANSWERS_WITHIN: Duration = Duration::from_secs(5);

/// Whether the connection from `from` to this process at `to` was opened on this PC by a program
/// of the user this process runs as. On Linux and macOS a program this process started, or one started by
/// such a program, does not count. False too when the system does not say who opened it.
#[must_use]
pub fn opened_by_this_user(from: SocketAddr, to: SocketAddr) -> bool {
    owner::opened(plain(from), plain(to))
}

fn plain(address: SocketAddr) -> SocketAddr {
    SocketAddr::new(address.ip().to_canonical(), address.port())
}

#[cfg(target_os = "linux")]
mod owner {
    use std::net::IpAddr;
    use std::net::Ipv4Addr;
    use std::net::Ipv6Addr;
    use std::net::SocketAddr;
    use std::os::unix::fs::MetadataExt;

    const TABLES: [&str; 2] = ["/proc/net/tcp", "/proc/net/tcp6"];

    pub(super) fn opened(from: SocketAddr, to: SocketAddr) -> bool {
        let Ok(own) = std::fs::metadata("/proc/self").map(|own| own.uid()) else {
            return false;
        };
        let found = TABLES
            .iter()
            .filter_map(|table| std::fs::read_to_string(table).ok())
            .find_map(|table| table.lines().find_map(|line| socket(line, from, to)));
        found.is_some_and(|(uid, inode)| {
            let holders = holders(own, &inode);
            uid == own
                && !holders.is_empty()
                && !holders
                    .into_iter()
                    .any(|pid| super::started_here(pid, parent))
        })
    }

    pub(super) fn socket(line: &str, from: SocketAddr, to: SocketAddr) -> Option<(u32, String)> {
        let mut said = line.split_whitespace().skip(1);
        let opened = address(said.next()?)? == from && address(said.next()?)? == to;
        let uid = said.nth(4)?.parse().ok()?;
        let inode = said.nth(1)?;
        (opened && inode != "0").then(|| (uid, inode.to_owned()))
    }

    fn address(written: &str) -> Option<SocketAddr> {
        let (ip, port) = written.split_once(':')?;
        let port = u16::from_str_radix(port, 16).ok()?;
        let words: Vec<[u8; 4]> = (0..ip.len())
            .step_by(8)
            .map(|at| {
                let word = u32::from_str_radix(ip.get(at..at + 8)?, 16).ok()?;
                Some(word.to_ne_bytes())
            })
            .collect::<Option<_>>()?;
        let ip = match words.as_slice() {
            [word] => IpAddr::V4(Ipv4Addr::from(*word)),
            words => IpAddr::V6(Ipv6Addr::from(<[u8; 16]>::try_from(words.concat()).ok()?)),
        };
        Some(SocketAddr::new(ip.to_canonical(), port))
    }

    fn holders(own: u32, inode: &str) -> Vec<u32> {
        let held = format!("socket:[{inode}]");
        let holds = |pid: u32| {
            std::fs::read_dir(format!("/proc/{pid}/fd")).is_ok_and(|open| {
                open.filter_map(Result::ok).any(|file| {
                    std::fs::read_link(file.path()).is_ok_and(|to| to.as_os_str() == held.as_str())
                })
            })
        };
        std::fs::read_dir("/proc")
            .into_iter()
            .flatten()
            .filter_map(Result::ok)
            .filter(|process| process.metadata().is_ok_and(|process| process.uid() == own))
            .filter_map(|process| process.file_name().to_str()?.parse().ok())
            .filter(|pid| holds(*pid))
            .collect()
    }

    fn parent(pid: u32) -> Option<u32> {
        let said = std::fs::read_to_string(format!("/proc/{pid}/stat")).ok()?;
        let (_, after) = said.rsplit_once(')')?;
        after.split_whitespace().nth(1)?.parse().ok()
    }
}

#[cfg(target_os = "macos")]
mod owner {
    use std::net::SocketAddr;

    pub(super) fn opened(from: SocketAddr, to: SocketAddr) -> bool {
        // ast-grep-ignore
        // SAFETY: getuid takes nothing and always succeeds.
        let own = unsafe { libc::getuid() };
        let mut asking = crate::command("/usr/sbin/lsof");
        asking.args(["-nP", "-a", "-u", &own.to_string()]).args([
            &format!("-iTCP:{}", from.port()),
            "-sTCP:ESTABLISHED",
            "-Fpn",
        ]);
        let holders = super::said(&mut asking).map(|said| super::holders(&said, from, to));
        let mut asking = crate::command("/bin/ps");
        asking.args(["-axo", "pid=,ppid="]);
        let (Some(holders), Some(running)) = (holders, super::said(&mut asking)) else {
            return false;
        };
        let parents = super::parents(&running);
        !holders.is_empty()
            && holders.into_iter().all(|pid| {
                parents.contains_key(&pid)
                    && !super::started_here(pid, |pid| parents.get(&pid).copied())
            })
    }
}

#[cfg(any(target_os = "macos", target_os = "windows"))]
fn said(asking: &mut std::process::Command) -> Option<String> {
    crate::said_within(asking, ANSWERS_WITHIN)
        .ok()
        .flatten()
        .map(|(_, said)| said)
}

#[cfg(unix)]
fn started_here(pid: u32, parent: impl Fn(u32) -> Option<u32>) -> bool {
    let own = std::process::id();
    std::iter::successors(Some(pid), |pid| parent(*pid).filter(|above| *above > 1))
        .skip(1)
        .any(|above| above == own)
}

#[cfg(any(target_os = "macos", test))]
fn parents(running: &str) -> HashMap<u32, u32> {
    running
        .lines()
        .filter_map(|line| {
            let (pid, parent) = line.trim().split_once(char::is_whitespace)?;
            Some((pid.parse().ok()?, parent.trim().parse().ok()?))
        })
        .collect()
}

#[cfg(any(target_os = "macos", test))]
fn holders(said: &str, from: SocketAddr, to: SocketAddr) -> Vec<u32> {
    let mut at: Option<u32> = None;
    let mut holders = Vec::new();
    for line in said.lines() {
        if let Some(pid) = line.strip_prefix('p') {
            at = pid.parse().ok();
        } else if is_line_of(line, from, to) {
            holders.extend(at);
        }
    }
    holders
}

#[cfg(any(target_os = "macos", test))]
fn is_line_of(line: &str, from: SocketAddr, to: SocketAddr) -> bool {
    line.strip_prefix('n')
        .and_then(|ends| ends.split_once("->"))
        .is_some_and(|(near, far)| {
            near.parse().is_ok_and(|near| plain(near) == from)
                && far.parse().is_ok_and(|far| plain(far) == to)
        })
}

#[cfg(target_os = "windows")]
mod owner {
    use std::net::SocketAddr;

    use windows::Win32::Foundation::CloseHandle;
    use windows::Win32::Foundation::HANDLE;
    use windows::Win32::Security::EqualSid;
    use windows::Win32::Security::GetTokenInformation;
    use windows::Win32::Security::TOKEN_QUERY;
    use windows::Win32::Security::TOKEN_USER;
    use windows::Win32::Security::TokenUser;
    use windows::Win32::System::Threading::GetCurrentProcess;
    use windows::Win32::System::Threading::OpenProcess;
    use windows::Win32::System::Threading::OpenProcessToken;
    use windows::Win32::System::Threading::PROCESS_QUERY_LIMITED_INFORMATION;

    pub(super) fn opened(from: SocketAddr, to: SocketAddr) -> bool {
        let mut asking = crate::command("netstat");
        asking.args(["-a", "-n", "-o"]);
        super::said(&mut asking).is_some_and(|said| {
            said.lines()
                .find_map(|line| super::opener(line, from, to))
                .is_some_and(is_ours)
        })
    }

    fn is_ours(pid: u32) -> bool {
        // ast-grep-ignore
        // SAFETY: the handle of the own process is always open and needs no closing.
        let own = user(unsafe { GetCurrentProcess() });
        // ast-grep-ignore
        // SAFETY: OpenProcess takes no pointers; the handle it gives is closed below.
        let Ok(process) = (unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid) })
        else {
            return false;
        };
        let other = user(process);
        // ast-grep-ignore
        // SAFETY: `process` is the handle opened above, closed once here.
        let _ = unsafe { CloseHandle(process) };
        let (Some(own), Some(other)) = (own, other) else {
            return false;
        };
        // ast-grep-ignore
        // SAFETY: each buffer starts with a TOKEN_USER whose SID is in it, and outlives the call.
        unsafe {
            let own = own.as_ptr().cast::<TOKEN_USER>().read();
            let other = other.as_ptr().cast::<TOKEN_USER>().read();
            EqualSid(own.User.Sid, other.User.Sid).is_ok()
        }
    }

    fn user(process: HANDLE) -> Option<Vec<u64>> {
        let mut token = HANDLE::default();
        // ast-grep-ignore
        // SAFETY: `process` is open and `token` a live local the call fills.
        unsafe { OpenProcessToken(process, TOKEN_QUERY, &raw mut token) }.ok()?;
        let mut said = vec![0u64; 32];
        let mut length = 0;
        // ast-grep-ignore
        // SAFETY: `token` is open, and the buffer is as long as said and aligned for TOKEN_USER.
        let read = unsafe {
            GetTokenInformation(
                token,
                TokenUser,
                Some(said.as_mut_ptr().cast()),
                u32::try_from(size_of_val(said.as_slice())).ok()?,
                &raw mut length,
            )
        };
        // ast-grep-ignore
        // SAFETY: `token` is the handle opened above, closed once here.
        let _ = unsafe { CloseHandle(token) };
        read.ok().map(|()| said)
    }
}

#[cfg(any(target_os = "windows", test))]
fn opener(line: &str, from: SocketAddr, to: SocketAddr) -> Option<u32> {
    let said: Vec<&str> = line.split_whitespace().collect();
    let ["TCP", near, far, .., pid] = said.as_slice() else {
        return None;
    };
    let opened = near.parse().is_ok_and(|near| plain(near) == from)
        && far.parse().is_ok_and(|far| plain(far) == to);
    opened.then(|| pid.parse().ok()).flatten()
}

#[cfg(test)]
#[path = "visitor.test.rs"]
mod tests;
