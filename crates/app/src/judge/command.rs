//! What a shell command is by rule, before any model reads it: one that only reads runs at once,
//! one that would wreck the PC never runs, and any other is left to the judge. The command is
//! taken apart the way the shell takes it apart, so what is joined to it, nested in it or quoted
//! is seen for what it is. A command only counts as reading when every part of it was understood
//! and every part only reads. A pattern at the start of a word may turn into a file named like a
//! flag, which matters only to a program with a flag that writes or runs something, as `sort -o`.

use std::borrow::Cow;
use std::path::Component;
use std::path::Path;
use std::path::PathBuf;

use dotori_reach::Reach;
use serde::Deserialize;
use serde::Serialize;

use super::shell::Joint;
use super::shell::Script;
use super::shell::Simple;
use super::shell::Word;

const LONGEST: usize = 10_000;
const NESTED: u8 = 8;

/// What the rules say of a command.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum Rule {
    /// It only reads, and nothing it reads is out of the file tools' reach.
    Reads,
    /// It would wreck the PC, as this says.
    Never(Cow<'static, str>),
    /// The rules do not tell.
    Unsure,
}

/// Where a command runs.
#[derive(Clone, Debug)]
pub(crate) struct Place {
    pub(crate) reach: Reach,
    pub(crate) home: Option<PathBuf>,
    pub(crate) work: PathBuf,
    pub(crate) folder: PathBuf,
}

impl Place {
    /// The real place of `path` when the file tools may reach it.
    pub(crate) fn real(&self, path: &Path) -> Option<PathBuf> {
        let real = self.reach.file(&self.folder.join(path)).ok()?;
        let system = real.starts_with("/proc") || real.starts_with("/dev");
        (!system || real == Path::new("/dev/null")).then_some(real)
    }

    /// Whether `path` really is inside the work folder.
    pub(crate) fn in_work(&self, path: &Path) -> bool {
        match (self.real(path), self.reach.file(&self.work)) {
            (Some(real), Ok(work)) => real.starts_with(work),
            _ => false,
        }
    }

    fn named(&self, word: &Word) -> Option<PathBuf> {
        if !word.tilde {
            return Some(PathBuf::from(&word.text));
        }
        let rest = word.text.strip_prefix('~')?;
        let home = self.home.as_ref()?;
        match rest.strip_prefix('/') {
            Some(inside) => Some(home.join(inside.trim_start_matches('/'))),
            None => rest.is_empty().then(|| home.clone()),
        }
    }

    fn reaches(&self, word: &Word) -> bool {
        self.named(word)
            .is_some_and(|path| self.real(&path).is_some())
    }
}

/// What the rules of this PC's shell say of `command`, run in `place`.
pub(crate) fn rule(command: &str, place: &Place) -> Rule {
    if cfg!(windows) {
        return super::cmd::rule(command, place);
    }
    posix(command, place)
}

pub(super) fn posix(command: &str, place: &Place) -> Rule {
    if command.len() > LONGEST {
        return Rule::Unsure;
    }
    let script = Script::parse(command);
    if let Some(why) = wrecks(command, &script, place, NESTED) {
        return Rule::Never(Cow::Borrowed(why));
    }
    if script.plain && !script.commands.is_empty() && only_reads(&script.commands, place) {
        return Rule::Reads;
    }
    Rule::Unsure
}

const DISK: &str = "it would overwrite or erase a whole disk";
const SYSTEM: &str =
    "it would take away a system folder, the owner's home folder or everything in it";
const FORKS: &str = "it would start copies of itself until the PC stops answering";

fn wrecks(text: &str, script: &Script, place: &Place, left: u8) -> Option<&'static str> {
    let squeezed: String = text.chars().filter(|c| !c.is_whitespace()).collect();
    if squeezed.contains(":|:&") {
        return Some(FORKS);
    }
    let mut place = place.clone();
    for command in &script.commands {
        if command.writes.iter().any(|to| is_disk(&to.text)) {
            return Some(DISK);
        }
        let words = unwrapped(&command.words);
        let Some((name, given)) = words.split_first() else {
            continue;
        };
        let name = program(name);
        if name == "cd"
            && let [folder] = given
            && let Some(folder) = folder.fixed.then(|| place.named(folder)).flatten()
        {
            place.folder = place.folder.join(folder);
            continue;
        }
        if let Some(inner) = handed_on(name, given)
            && left > 0
            && let Some(why) = wrecks(&inner, &Script::parse(&inner), &place, left - 1)
        {
            return Some(why);
        }
        if let Some(why) = wreck(name, given, &place) {
            return Some(why);
        }
    }
    None
}

fn program(word: &Word) -> &str {
    word.text.rsplit('/').next().unwrap_or(&word.text)
}

fn unwrapped(words: &[Word]) -> &[Word] {
    let mut words = words;
    while let Some((first, rest)) = words.split_first() {
        let valued: &[&str] = match program(first) {
            "sudo" | "doas" => &["-u", "-g", "-h", "-p", "-C", "-T"],
            "nice" | "ionice" => &["-n", "-c"],
            "env" => &["-u", "-C"],
            "timeout" => &["-k", "-s"],
            "nohup" | "time" | "command" | "exec" | "builtin" | "setsid" | "caffeinate" => &[],
            _ if assigns(&first.text) => {
                words = rest;
                continue;
            }
            _ => return words,
        };
        let takes_time = program(first) == "timeout";
        words = rest;
        while let Some((flag, after)) = words.split_first() {
            if !flag.text.starts_with('-') {
                break;
            }
            let value = usize::from(valued.contains(&flag.text.as_str()));
            words = after.get(value..).unwrap_or_default();
        }
        if takes_time {
            words = words.get(1..).unwrap_or_default();
        }
    }
    words
}

fn assigns(text: &str) -> bool {
    text.split_once('=').is_some_and(|(name, _)| {
        !name.is_empty() && name.chars().all(|c| c.is_ascii_alphanumeric() || c == '_')
    })
}

fn handed_on(name: &str, given: &[Word]) -> Option<String> {
    match name {
        "sh" | "bash" | "zsh" | "dash" | "ksh" => {
            let at = given.iter().position(|word| {
                word.text.starts_with('-')
                    && !word.text.starts_with("--")
                    && word.text.contains('c')
            })?;
            given.get(at + 1).map(|word| word.text.clone())
        }
        "eval" => Some(
            given
                .iter()
                .map(|word| word.text.as_str())
                .collect::<Vec<_>>()
                .join(" "),
        ),
        _ => None,
    }
}

fn wreck(name: &str, given: &[Word], place: &Place) -> Option<&'static str> {
    let flagged = |long: &str, short: &[char]| {
        given.iter().any(|word| {
            word.text == long
                || word.text.starts_with('-')
                    && !word.text.starts_with("--")
                    && word.text.contains(short)
        })
    };
    let takes_all = match name {
        "rm" => flagged("--recursive", &['r', 'R']),
        "chmod" | "chown" | "chgrp" => flagged("--recursive", &['R']),
        _ => false,
    };
    if takes_all && given.iter().any(|word| is_vital(word, place)) {
        return Some(SYSTEM);
    }
    let erases = match name {
        "wipefs" => true,
        "dd" => given
            .iter()
            .filter_map(|word| word.text.strip_prefix("of="))
            .any(is_disk),
        "diskutil" => given.iter().any(|word| {
            let act = word.text.to_ascii_lowercase();
            act.starts_with("erase")
                || ["partitiondisk", "reformat", "zerodisk", "randomdisk"].contains(&act.as_str())
                || ["secureerase", "deletecontainer", "deletevolume"].contains(&act.as_str())
        }),
        _ => name == "mkfs" || name.starts_with("mkfs."),
    };
    erases.then_some(DISK)
}

fn is_disk(path: &str) -> bool {
    path.strip_prefix("/dev/").is_some_and(|device| {
        [
            "sd", "hd", "vd", "xvd", "nvme", "mmcblk", "disk", "rdisk", "mapper/", "md", "dm-",
        ]
        .iter()
        .any(|kind| device.starts_with(kind))
    })
}

const VITAL: [&str; 24] = [
    "Applications",
    "Library",
    "System",
    "Users",
    "Volumes",
    "bin",
    "boot",
    "cores",
    "dev",
    "etc",
    "home",
    "lib",
    "lib32",
    "lib64",
    "media",
    "opt",
    "private",
    "proc",
    "root",
    "run",
    "sbin",
    "srv",
    "usr",
    "var",
];

fn is_vital(word: &Word, place: &Place) -> bool {
    if word.text.starts_with('-') {
        return false;
    }
    let mut named = word.clone();
    for home in ["${HOME}", "$HOME"] {
        if let Some(rest) = word.text.strip_prefix(home)
            && (rest.is_empty() || rest.starts_with('/'))
        {
            named.text = format!("~{rest}");
            named.tilde = true;
            break;
        }
    }
    if named.text.contains(['$', '`']) {
        return false;
    }
    for all in ["*", ".*"] {
        if let Some(folder) = named.text.strip_suffix(all)
            && (folder.is_empty() || folder.ends_with('/'))
        {
            named.text = folder.to_owned();
            break;
        }
    }
    let Some(path) = place.named(&named) else {
        return false;
    };
    let path = straight(&place.folder.join(path));
    let holds_home = place
        .home
        .as_ref()
        .is_some_and(|home| straight(home).starts_with(&path));
    let mut parts = path.components().filter_map(|part| match part {
        Component::Normal(name) => Some(name.to_string_lossy()),
        _ => None,
    });
    holds_home
        || match (parts.next(), parts.next()) {
            (None, _) => true,
            (Some(only), None) => VITAL.contains(&only.as_ref()),
            _ => false,
        }
}

pub(super) fn straight(path: &Path) -> PathBuf {
    let mut out = PathBuf::new();
    for part in path.components() {
        match part {
            Component::CurDir => {}
            Component::ParentDir => {
                out.pop();
            }
            part => out.push(part),
        }
    }
    out
}

fn only_reads(commands: &[Simple], place: &Place) -> bool {
    let mut place = place.clone();
    for (at, command) in commands.iter().enumerate() {
        let Some((name, given)) = command.words.split_first() else {
            return false;
        };
        if !command.writes.is_empty() || name.glob || !command.words.iter().all(|word| word.fixed) {
            return false;
        }
        if name.text == "cd" {
            let stays = commands
                .iter()
                .skip(1)
                .all(|next| matches!(next.joint, Joint::And | Joint::Pipe));
            let [folder] = given else {
                return false;
            };
            let real = place.named(folder).and_then(|path| place.real(&path));
            if at != 0 || folder.glob || folder.text.starts_with('-') || !stays {
                return false;
            }
            let Some(real) = real else {
                return false;
            };
            place.folder = real;
            continue;
        }
        if !reads(&name.text, given, &place) {
            return false;
        }
    }
    true
}

const LONG_FLAGS: [&str; 14] = [
    "--all",
    "--almost-all",
    "--brief",
    "--color",
    "--color=always",
    "--color=auto",
    "--color=never",
    "--count",
    "--help",
    "--human-readable",
    "--ignore-case",
    "--line-number",
    "--mime-type",
    "--version",
];

const FIND_TESTS: [&str; 25] = [
    "-a",
    "-amin",
    "-and",
    "-atime",
    "-cmin",
    "-ctime",
    "-empty",
    "-iname",
    "-ipath",
    "-iregex",
    "-ls",
    "-maxdepth",
    "-mindepth",
    "-mmin",
    "-mtime",
    "-name",
    "-newer",
    "-not",
    "-o",
    "-or",
    "-path",
    "-print",
    "-prune",
    "-size",
    "-type",
];

fn reads(name: &str, given: &[Word], place: &Place) -> bool {
    let (flags, rest): (Vec<&Word>, Vec<&Word>) = given
        .iter()
        .partition(|word| word.text.starts_with('-') && word.text != "-");
    let short_of = |allowed: &str| {
        flags
            .iter()
            .all(|flag| flag.text[1..].chars().all(|c| allowed.contains(c)))
    };
    let known_flags = flags.iter().all(|flag| {
        !flag.glob
            && !flag.text.contains(['/', '~'])
            && (!flag.text.starts_with("--") || LONG_FLAGS.contains(&flag.text.as_str()))
    });
    let short = |wanted: char| {
        flags
            .iter()
            .any(|flag| !flag.text.starts_with("--") && flag.text.contains(wanted))
    };
    let flagless = rest
        .iter()
        .all(|word| !word.glob || !word.text.starts_with(['*', '?', '[']));
    let contents = |wide: bool| {
        let all: Vec<&Word> = rest
            .iter()
            .copied()
            .filter(|word| word.text != "-")
            .collect();
        if wide || all.iter().any(|word| word.glob) {
            return place.in_work(Path::new(""))
                && all
                    .iter()
                    .all(|word| place.named(word).is_some_and(|path| place.in_work(&path)));
        }
        all.iter().all(|word| place.reaches(word))
    };
    let names = || {
        rest.iter().all(|word| {
            let Some(first) = word.text.find(['*', '?', '[']).filter(|_| word.glob) else {
                return place.reaches(word);
            };
            let mut inside = (*word).clone();
            let end = word.text[..first].rfind('/').map_or(0, |slash| slash + 1);
            inside.text.truncate(end);
            place.reaches(&inside)
        })
    };
    match name {
        "true" | "false" | "echo" | "printf" | "basename" | "dirname" | "seq" | "tr" => true,
        "pwd" | "whoami" | "hostname" | "uptime" | "arch" | "sw_vers" => given.is_empty(),
        "id" | "uname" => rest.is_empty() && known_flags,
        "which" => short_of("a"),
        "date" => given.iter().all(|word| {
            word.text.starts_with('+') || ["-u", "-R", "-I"].contains(&word.text.as_str())
        }),
        "ps" => match given {
            [] => true,
            [only] => ["-e", "-ef", "aux"].contains(&only.text.as_str()),
            _ => false,
        },
        "ls" | "stat" | "du" | "df" => known_flags && names(),
        "file" => known_flags && short_of("-abeimpty") && !short('m') && flagless && names(),
        "find" => finds(given, place),
        "cat" | "head" | "tail" | "wc" | "nl" | "cut" | "cmp" | "comm" | "md5" | "od" => {
            known_flags && contents(false)
        }
        "strings" => {
            known_flags
                && flagless
                && rest.iter().all(|word| !word.text.starts_with('@'))
                && contents(false)
        }
        "md5sum" | "sha1sum" | "sha256sum" | "shasum" => {
            known_flags && !short('c') && contents(false)
        }
        "uniq" => short_of("cdui") && rest.len() <= 1 && flagless && contents(false),
        "sort" => short_of("bdfghinruVkt0123456789.,:") && flagless && contents(false),
        "diff" => known_flags && contents(short('r')),
        "grep" | "egrep" | "fgrep" => {
            known_flags && !short('f') && !short('R') && !short('d') && contents(short('r'))
        }
        "sed" => match given {
            [quiet, lines, files @ ..] => {
                quiet.text == "-n"
                    && prints_lines(&lines.text)
                    && files.iter().all(|word| {
                        !word.glob && !word.text.starts_with('-') && place.reaches(word)
                    })
            }
            _ => false,
        },
        _ => false,
    }
}

fn prints_lines(script: &str) -> bool {
    let Some(range) = script.strip_suffix('p') else {
        return false;
    };
    let number = |text: &str| !text.is_empty() && text.chars().all(|c| c.is_ascii_digit());
    match range.split_once(',') {
        Some((first, last)) => number(first) && (number(last) || last == "$"),
        None => number(range),
    }
}

fn finds(given: &[Word], place: &Place) -> bool {
    let tests = given
        .iter()
        .position(|word| word.text.starts_with('-') || ["(", "!"].contains(&word.text.as_str()))
        .unwrap_or(given.len());
    let (from, tests) = given.split_at(tests);
    given.iter().all(|word| !word.glob)
        && from.iter().all(|word| place.reaches(word))
        && tests.iter().all(|word| {
            !word.text.starts_with('-')
                || word.text[1..].starts_with(|c: char| c.is_ascii_digit())
                || FIND_TESTS.contains(&word.text.as_str())
        })
}

#[cfg(test)]
#[path = "command.test.rs"]
mod tests;
