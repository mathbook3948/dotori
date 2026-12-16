use super::*;

#[test]
fn a_token_takes_one_hidden_value_and_a_login_an_id_then_a_hidden_password() {
    let token = Form::Secret {
        name: String::from("todoist"),
        hosts: vec![String::from("api.todoist.com")],
        login: false,
        replaces: None,
    };
    let login = Form::Secret {
        name: String::from("shop"),
        hosts: vec![String::from("www.shop.com")],
        login: true,
        replaces: None,
    };
    assert_eq!(token.fields(), &[(VALUE, Entry::Hidden)]);
    assert_eq!(
        login.fields(),
        &[(ID, Entry::Text), (PASSWORD, Entry::Hidden)]
    );
}

#[test]
fn a_connector_takes_a_hidden_token_only_when_it_signs_in_with_one() {
    let connector = |token| Form::Connector {
        name: String::from("github"),
        address: String::from("https://api.githubcopilot.com/mcp/"),
        token,
    };
    assert_eq!(connector(true).fields(), &[(VALUE, Entry::Hidden)]);
    assert!(connector(false).fields().is_empty());
}

#[test]
fn a_form_and_how_it_closed_read_back_as_they_were_written() {
    let form = Form::Secret {
        name: String::from("todoist"),
        hosts: vec![String::from("api.todoist.com")],
        login: false,
        replaces: Some(vec![String::from("api.todoist.com")]),
    };
    let text = serde_json::to_string(&form).expect("written");
    assert_eq!(serde_json::from_str::<Form>(&text).expect("read"), form);
    let closed = Closed::Failed {
        why: String::from("the vault is full"),
    };
    let text = serde_json::to_string(&closed).expect("written");
    assert_eq!(serde_json::from_str::<Closed>(&text).expect("read"), closed);
}

#[test]
fn what_came_of_a_card_heads_the_models_text_and_reads_back() {
    let came = Came {
        id: 3,
        form: Form::Secret {
            name: String::from("todoist"),
            hosts: vec![String::from("api.todoist.com")],
            login: false,
            replaces: None,
        },
        closed: Closed::Kept,
    };
    let told = came.told("The owner gave the secret.\nSecond line.");
    assert_eq!(
        Came::read(&told),
        Some((came, "The owner gave the secret.\nSecond line."))
    );
    assert_eq!(Came::read("The owner gave the secret."), None);
}

#[test]
fn a_grant_kept_before_tools_existed_reads_back_with_none() {
    let old = r#"{"form":"grant","routine":"morning","secrets":[]}"#;
    assert_eq!(
        serde_json::from_str::<Form>(old).expect("read"),
        Form::Grant {
            routine: String::from("morning"),
            secrets: Vec::new(),
            tools: Vec::new(),
        }
    );
}
