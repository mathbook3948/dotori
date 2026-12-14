use super::*;

#[test]
fn a_tool_of_dotoris_own_is_named_as_a_verb_and_what_it_acts_on() {
    for good in [
        "add_routine",
        "read_page",
        "say",
        "run_in_browser",
        "search_memory",
    ] {
        assert_eq!(ToolName::own(good).as_str(), good);
    }
    for bad in [
        "routine_add",
        "webfetch",
        "Add_routine",
        "add_",
        "add__routine",
        "_add",
        "memory",
        "owner_answered",
        "reword_facts",
        "github__create_issue",
    ] {
        assert!(
            std::panic::catch_unwind(|| ToolName::own(bad)).is_err(),
            "{bad}"
        );
    }
}

#[test]
fn a_relayed_tool_keeps_its_servers_name_for_it() {
    assert_eq!(
        ToolName::relayed("github", "create.issue").map(|name| name.to_string()),
        Some(String::from("github__create_issue"))
    );
    assert_eq!(ToolName::relayed("gh", "bad name!"), None);
    assert_eq!(ToolName::relayed("", "x"), None);
    assert_eq!(ToolName::relayed("a", &"x".repeat(70)), None);
}

#[test]
fn a_listed_name_is_one_dotori_could_have_made() {
    for made in [
        "read_page",
        "github__create_issue",
        "notion__answer_question",
    ] {
        assert_eq!(
            ToolName::listed(made).map(|name| name.to_string()),
            Some(String::from(made))
        );
    }
    for strange in ["owner_answered", "page", "a__b.c", "__x"] {
        assert_eq!(ToolName::listed(strange), None, "{strange}");
    }
}
