use super::*;

fn words(command: &Simple) -> Vec<&str> {
    command
        .words
        .iter()
        .map(|word| word.text.as_str())
        .collect()
}

fn all(text: &str) -> Vec<Vec<String>> {
    Script::parse(text)
        .commands
        .iter()
        .map(|command| words(command).into_iter().map(str::to_owned).collect())
        .collect()
}

#[test]
fn every_joined_command_is_seen_with_its_words_unquoted() {
    let script = Script::parse("ls -l 'a b' && grep \"x y\"\\ z f | sort; pwd\nid || date");
    assert!(script.plain);
    let joints: Vec<Joint> = script
        .commands
        .iter()
        .map(|command| command.joint)
        .collect();
    assert_eq!(
        joints,
        [
            Joint::Next,
            Joint::And,
            Joint::Pipe,
            Joint::Next,
            Joint::Next,
            Joint::Or
        ]
    );
    assert_eq!(words(&script.commands[0]), ["ls", "-l", "a b"]);
    assert_eq!(words(&script.commands[1]), ["grep", "x y z", "f"]);
}

#[test]
fn quotes_split_across_a_name_still_name_it() {
    assert_eq!(all("r'm' -r\"f\" \\/"), [["rm", "-rf", "/"]]);
}

#[test]
fn what_is_nested_is_seen_and_leaves_the_word_open() {
    for text in [
        "echo $(rm x)",
        "echo \"$(rm x)\"",
        "echo `rm x`",
        "echo \"`rm x`\"",
    ] {
        let script = Script::parse(text);
        assert_eq!(words(&script.commands[0]), ["rm", "x"], "{text}");
        assert!(!script.commands[1].words[1].fixed, "{text}");
    }
    assert_eq!(all("(cd a; rm x)"), [vec!["cd", "a"], vec!["rm", "x"]]);
}

#[test]
fn what_is_not_only_words_and_joints_is_not_plain() {
    for text in [
        "ls &",
        "(ls)",
        "{ ls; }",
        "if ls; then pwd; fi",
        "for x in a; do ls; done",
        "ls < a",
        "ls <<END\nx\nEND",
        "ls 'a",
        "ls \"a",
        "echo $(ls",
        "ls && ",
        "| ls",
        "ls \\",
        "f() { ls; }",
        "ls $'\\x41'",
        "ls\r",
        "ls\u{a0}x",
        "ls >",
    ] {
        assert!(!Script::parse(text).plain, "{text:?}");
    }
}

#[test]
fn output_kept_anywhere_but_nowhere_is_a_write() {
    for text in [
        "ls > a", "ls >> a", "ls 2> a", "ls >| a", "ls >& a", "ls > $x", "> a",
    ] {
        let writes = &Script::parse(text).commands[0].writes;
        assert_eq!(writes.len(), 1, "{text}");
    }
    for text in ["ls > /dev/null", "ls 2>&1", "ls 2>/dev/null", "ls >&2 -l"] {
        let script = Script::parse(text);
        assert!(
            script.plain && script.commands[0].writes.is_empty(),
            "{text}"
        );
    }
    assert_eq!(all("ls a2>b"), [["ls", "a2"]]);
}

#[test]
fn the_text_of_a_heredoc_is_not_a_command() {
    assert_eq!(all("cat <<'END'\nrm -rf /\nEND\npwd"), [["cat"], ["pwd"]]);
}

#[test]
fn what_the_shell_fills_in_is_not_fixed() {
    for text in ["$x", "\"$x\"", "${x}", "$1", "$?", "{a,b}", "~\"/a\""] {
        let script = Script::parse(text);
        assert!(!script.commands[0].words[0].fixed, "{text}");
    }
    for text in ["'$x'", "\\$x", "\"a b\"", "5$"] {
        let script = Script::parse(text);
        assert!(script.commands[0].words[0].fixed, "{text}");
    }
}

#[test]
fn deep_nesting_ends_without_an_answer() {
    assert!(!Script::parse(&"$(".repeat(5_000)).plain);
    assert!(!Script::parse(&"(".repeat(5_000)).plain);
}
