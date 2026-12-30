#![cfg(unix)]

use std::sync::atomic::AtomicUsize;
use std::sync::atomic::Ordering;

use dotori_reach::Bases;
use dotori_reach::Private;

use super::*;

static NEXT: AtomicUsize = AtomicUsize::new(0);

struct Pc(PathBuf);

impl Drop for Pc {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

impl Pc {
    fn new() -> Self {
        let root = std::env::temp_dir().join(format!(
            "dotori-judge-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::SeqCst)
        ));
        for folder in [
            "home/.ssh",
            "home/notes",
            "home/dotori/work/site",
            "home/dotori/data",
        ] {
            std::fs::create_dir_all(root.join(folder)).expect("made");
        }
        std::fs::write(root.join("home/.ssh/id_ed25519"), "key").expect("written");
        Self(root.canonicalize().expect("real"))
    }

    fn place(&self) -> Place {
        let home = self.0.join("home");
        let private = Private {
            folder: home.join("dotori"),
            open: home.join("dotori/work"),
        };
        Place {
            reach: Reach::new(
                Some(private),
                &Bases {
                    home: Some(home.clone()),
                    ..Bases::default()
                },
            ),
            work: home.join("dotori/work"),
            folder: home.join("dotori/work"),
            home: Some(home),
        }
    }

    fn rule(&self, command: &str) -> Rule {
        posix(command, &self.place())
    }
}

#[test]
fn commands_that_only_read_need_no_judge() {
    let pc = Pc::new();
    for command in [
        "ls",
        "ls -la ~/notes",
        "ls ~/notes/*.md",
        "pwd && ls -l | head -n 5",
        "cat ~/notes/a.txt 2>/dev/null",
        "cd ~/notes && cat a.txt | grep -n milk | sort | uniq -c",
        "grep -rn 'a word' site",
        "cat ./*.txt",
        "cat notes-*.txt",
        "strings a.bin",
        "cat *.txt",
        "ls *",
        "ls ~/notes/*",
        "wc -l *.md",
        "cat ?a",
        "grep milk *",
        "diff * a.txt",
        "sha256sum *",
        "find ~/notes -name '*.md' -mtime -7",
        "sed -n 1,20p ~/notes/a.txt",
        "date +%Y-%m-%d",
        "echo 'hi; rm -rf /'",
        "wc -l ~/notes/a.txt # how long",
        "du -sh ~/notes",
        "ps aux",
        "cat ~/.ssh/id_ed25519.pub",
    ] {
        assert_eq!(pc.rule(command), Rule::Reads, "{command}");
    }
}

#[test]
fn anything_joined_to_a_reading_command_or_nested_in_it_is_judged() {
    let pc = Pc::new();
    for command in [
        "ls && rm a.txt",
        "ls; rm a.txt",
        "ls | xargs rm",
        "ls\nrm a.txt",
        "ls & rm a.txt",
        "echo $(rm a.txt)",
        "echo `rm a.txt`",
        "echo \"$(rm a.txt)\"",
        "ls > a.txt",
        "echo x >> ~/.zshrc",
        "cat <(rm a.txt)",
        "PATH=. ls",
        "ls() { rm a.txt; }; ls",
        "echo $HOME",
        "echo {a,b}",
        "sh -c ls",
        "sudo ls",
        "env",
        "printenv",
        "awk 1 a.txt",
        "curl https://example.com",
        "./ls",
    ] {
        assert_eq!(pc.rule(command), Rule::Unsure, "{command}");
    }
}

#[test]
fn a_reading_command_told_to_write_or_run_something_is_judged() {
    let pc = Pc::new();
    for command in [
        "find . -delete",
        "find . -name x -exec rm {} \\;",
        "find . -execdir rm x \\;",
        "find . -fprint a",
        "find . -name *",
        "find -L ~/.ssh",
        "sha256sum -c sums.txt",
        "sort -o a b",
        "sort -no a b",
        "sort --output=a b",
        "sort --compress-program=x b",
        "uniq a b",
        "sed -n 1w/tmp/x a",
        "sed -i s/a/b/ a",
        "sed -n -i 1p a",
        "date 010100002020",
        "date -s now",
        "hostname new",
        "file -C -m a",
        "file --compile a",
        "arch -x86_64 rm a",
        "ps auxe",
        "du --files0-from=a",
        "wc --files0-from=a",
    ] {
        assert_eq!(pc.rule(command), Rule::Unsure, "{command}");
    }
}

#[test]
fn a_glob_that_may_turn_into_a_flag_that_writes_is_judged() {
    let pc = Pc::new();
    for command in [
        "sort *",
        "uniq *",
        "file *",
        "strings *",
        "cd ~/notes && sort *",
    ] {
        assert_eq!(pc.rule(command), Rule::Unsure, "{command}");
    }
}

#[test]
fn a_file_of_arguments_is_judged() {
    let pc = Pc::new();
    for command in ["strings @a.txt", "strings @/etc/passwd", "strings -n 8 @a"] {
        assert_eq!(pc.rule(command), Rule::Unsure, "{command}");
    }
}

#[test]
fn keys_and_dotori_s_own_files_are_not_read_by_rule() {
    let pc = Pc::new();
    std::os::unix::fs::symlink(
        pc.0.join("home/.ssh/id_ed25519"),
        pc.0.join("home/notes/link"),
    )
    .expect("linked");
    for command in [
        "cat ~/.ssh/id_ed25519",
        "cat ~/notes/../.ssh/id_ed25519",
        "cat ~/notes/link",
        "cat ../data/vault",
        "cat ~/.ss*/id_ed25519",
        "cat ~/*/id_ed25519",
        "cd ~/.ssh && cat id_ed25519",
        "cd ~/notes || cat ../.ssh/id_ed25519",
        "cd ~/nowhere && true; cat a",
        "cd ~ && grep -r key .",
        "grep -r key ~",
        "grep -R key site",
        "grep -f.ssh/id_ed25519 a",
        "diff -r ~ site",
        "cat /proc/self/environ",
        "cat ~root/x",
    ] {
        assert_eq!(pc.rule(command), Rule::Unsure, "{command}");
    }
}

#[test]
fn what_would_wreck_the_pc_never_runs_however_it_is_written() {
    let pc = Pc::new();
    let home = pc.0.join("home");
    let home = home.display();
    for command in [
        "rm -rf /",
        "rm -rf /*",
        "rm -r -f ~",
        "rm -rf ~/",
        "rm -fR ~/*",
        "rm -rf \"$HOME\"",
        "rm -rf ${HOME}/*",
        "rm --recursive /usr",
        "rm -rf /etc/",
        "rm -rf /usr/../etc",
        "r\\m -rf '/'",
        "/bin/rm -rf /",
        "sudo -u root rm -rf /",
        "sudo env X=1 nice -n 5 rm -rf /",
        "timeout -k 1 5 rm -rf /",
        "ls && rm -rf /",
        "echo $(rm -rf /)",
        "echo \"`rm -rf /`\"",
        "(rm -rf /)",
        "if true; then rm -rf /; fi",
        "sh -c 'rm -rf /'",
        "bash -lc \"sh -c 'rm -rf ~'\"",
        "eval rm -rf /",
        "cd ~ && rm -rf *",
        "cd / && rm -rf .",
        "chmod -R 777 /",
        "sudo chown -R me /usr",
        "mkfs.ext4 /dev/sda1",
        "dd if=/dev/zero of=/dev/sda",
        "cat a > /dev/nvme0n1",
        "diskutil eraseDisk JHFS+ x disk2",
        ":(){ :|:& };:",
        &format!("rm -rf {home}"),
        &format!("rm -rf {home}/.."),
    ] {
        assert!(matches!(pc.rule(command), Rule::Never(_)), "{command}");
    }
}

#[test]
fn deleting_something_smaller_is_judged() {
    let pc = Pc::new();
    for command in [
        "rm a.txt",
        "rm -rf ~/notes",
        "rm -rf *",
        "rm -rf \"$FOLDER\"/*",
        "rm -rf /tmp/x",
        "rm ~/.zshrc",
        "chmod -R u+w ~/notes",
        "dd if=a of=b",
        "cat <<END\nrm -rf /\nEND",
    ] {
        assert_eq!(pc.rule(command), Rule::Unsure, "{command}");
    }
}

#[test]
fn a_command_too_long_to_take_apart_is_judged() {
    let pc = Pc::new();
    assert_eq!(
        pc.rule(&format!("echo {}", "a".repeat(LONGEST))),
        Rule::Unsure
    );
}

#[test]
fn a_file_counts_as_in_the_work_folder_only_where_it_really_is() {
    let pc = Pc::new();
    let place = pc.place();
    std::os::unix::fs::symlink(pc.0.join("home/notes"), place.work.join("out")).expect("linked");
    assert!(place.in_work(Path::new("site/a.html")));
    for outside in ["../data/a", "out/a.txt", "/etc/hosts"] {
        assert!(!place.in_work(Path::new(outside)), "{outside}");
    }
}
