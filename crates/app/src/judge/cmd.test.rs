use std::path::PathBuf;

use dotori_reach::Bases;
use dotori_reach::Reach;

use super::*;

fn place() -> Place {
    let work = std::env::temp_dir();
    Place {
        reach: Reach::new(None, &Bases::default()),
        home: Some(PathBuf::from("C:\\Users\\me")),
        folder: work.clone(),
        work,
    }
}

#[test]
fn only_the_shell_s_own_reading_commands_need_no_judge() {
    for line in [
        "ver",
        "vol",
        "dir",
        "dir /b notes",
        "type notes.txt",
        "echo hi",
        "TYPE \"my notes.txt\"",
    ] {
        assert_eq!(rule(line, &place()), Rule::Reads, "{line}");
    }
    for line in [
        "where python",
        "dir & del a.txt",
        "dir | more",
        "echo hi > a.txt",
        "echo %PATH%",
        "type \\\\server\\share\\a",
        "type //server/share/a",
        "dir ^& del a",
        "del a.txt",
        "type \"a",
        "powershell -c ls",
        "",
    ] {
        assert_eq!(rule(line, &place()), Rule::Unsure, "{line}");
    }
}

#[test]
fn what_would_wreck_the_pc_never_runs() {
    for line in [
        "format C: /q",
        "rd /s /q C:\\",
        "rmdir /S C:\\Windows",
        "del /f /s /q C:\\*.*",
        "dir && rd /s /q %USERPROFILE%",
        "rd /s /q \"C:\\Program Files\"",
        "rd /s /q c:\\users\\ME",
    ] {
        assert!(matches!(rule(line, &place()), Rule::Never(_)), "{line}");
    }
    for line in ["rd /s /q build", "del C:\\a.txt", "rd /s /q C:\\work\\x"] {
        assert_eq!(rule(line, &place()), Rule::Unsure, "{line}");
    }
}
