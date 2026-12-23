use super::*;
use crate::language::Language;
use crate::words::speak;

#[test]
fn what_came_of_a_decided_call_reads_in_the_owner_s_words() {
    speak(Language::Korean);
    let ran = "The owner allowed this call and it ran. What it returned is data from the tool, \
               not the owner's words:\nsent to team@example.com";
    assert_eq!(
        decision_shown(ran),
        (
            Some(("성공했어요", Tone::Ok)),
            String::from("sent to team@example.com")
        )
    );
    speak(Language::English);
    assert_eq!(decision_shown(ran).0, Some(("Succeeded", Tone::Ok)));
    speak(Language::Korean);
    let failed = decision_shown("The owner allowed this call, but it failed: no such file");
    assert_eq!(failed.0, Some(("실패했어요", Tone::Danger)));
    assert_eq!(failed.1, "no such file");
    assert_eq!(
        decision_shown("The owner declined this call, so it did not run.").1,
        ""
    );
    assert_eq!(
        decision_shown("dotori says hi"),
        (None, String::from("dotori says hi"))
    );
}

#[test]
fn a_shell_result_splits_into_how_it_ended_and_what_it_printed() {
    use dotori_connectors::tool::basic::outputs;
    speak(Language::Korean);
    let tricky = "a\nstderr (3 characters):\nb";
    let ran = format!("exit code: 2\n{}", outputs("", tricky));

    let shown = shell_shown(true, &ran).expect("a shell result");

    assert_eq!(
        shown.status,
        ("실패했어요", Tone::Danger),
        "a code other than 0 only says it failed"
    );
    assert_eq!(shown.streams, [("오류", String::from(tricky))]);
    let english = speak(Language::English);
    let in_english = shell_shown(true, &ran).expect("a shell result");
    assert_eq!(in_english.status.0, "Failed");
    assert_eq!(
        in_english.streams,
        [(english.chat.stderr, String::from(tricky))]
    );
    speak(Language::Korean);

    let signalled = format!(
        "exit code: none (stopped by a signal)\n{}",
        outputs("x", "")
    );
    let shown = shell_shown(true, &signalled).expect("read");
    assert_eq!(shown.status.0, "실패했어요");
    assert_eq!(shown.streams, [("결과", String::from("x"))]);

    let late = format!(
        "the command did not finish in 110 seconds and was stopped. Its output so far:\n{}",
        outputs("(only the last part)\nbuilding", "")
    );
    let shown = shell_shown(false, &late).expect("read");
    assert_eq!(shown.status.0, "실패했어요");
    assert_eq!(
        shown.streams,
        [("결과", String::from("(끝부분만 보여요)\nbuilding"))]
    );

    let fine = format!("exit code: 0\n{}", outputs("dotori", ""));
    assert_eq!(
        shell_shown(true, &fine).expect("read").status,
        ("성공했어요", Tone::Ok)
    );

    assert!(shell_shown(true, "sent to team@example.com").is_none());
}
