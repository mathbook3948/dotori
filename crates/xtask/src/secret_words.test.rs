use super::*;

fn listed() -> Words {
    parse("prefix access\nprefix user\nword token\nword pass\nword session_id\n").expect("parsed")
}

#[test]
fn one_list_names_fields_in_snake_case_and_types_in_camel_case() {
    let words = listed();
    assert_eq!(
        snake_regex(&words),
        "(?i)(^|_)(access|user)?_?(token|pass|session_?id)s?(_|$)"
    );
    assert_eq!(
        camel_regex(&words),
        "(^|[a-z0-9])(Access|User|ACCESS|USER)?(Token|Pass|SessionId|TOKEN|PASS|SESSIONID)s?([A-Z]|$)"
    );
}

#[test]
fn the_rule_takes_both_regexes_from_the_list_and_keeps_the_rest() {
    let rule = "id: x\nutils:\n  secret-field-name:\n    has:\n      regex: old\n  secret-type-name:\n    has:\n      regex: old\nrule: {}\n";
    let written = rewritten(rule, &listed()).expect("rewritten");
    assert!(written.contains(&format!("      regex: {}\n", snake_regex(&listed()))));
    assert!(written.contains(&format!("      regex: {}\n", camel_regex(&listed()))));
    assert!(written.starts_with("id: x\nutils:\n"));
    assert!(written.ends_with("rule: {}\n"));
    assert_eq!(rewritten(&written, &listed()).expect("again"), written);
}

#[test]
fn a_list_line_that_is_not_a_lowercase_word_is_refused() {
    assert!(parse("word Token\n").is_err());
    assert!(parse("prefix\n").is_err());
    assert!(parse("thing token\n").is_err());
    assert!(parse("prefix access\n").is_err());
}
