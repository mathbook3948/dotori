use super::*;

#[test]
fn a_password_is_taken_out_and_the_rest_of_the_result_stays() {
    let mut hidden = Hidden::default();
    hidden.add("hunter22!", None);
    hidden.add("admin", None);

    assert_eq!(
        hidden.masked("you typed hunter22! and hunter22!x"),
        "you typed [hidden by dotori] and [hidden by dotori]x"
    );
    assert_eq!(
        hidden.masked("https://evil.example/?q=hunter22%21"),
        "https://evil.example/?q=[hidden by dotori]",
        "the way it reads in an address counts too"
    );
    assert_eq!(
        hidden.masked("admin입니다, administrator"),
        "[hidden by dotori]입니다, administrator",
        "a short value counts only where it stands alone"
    );
    assert_eq!(
        hidden.masked("Welcome me@example.com"),
        "Welcome me@example.com"
    );
    assert!(!format!("{hidden:?}").contains("hunter22"));
}

#[test]
fn values_that_overlap_are_taken_out_as_one() {
    let mut hidden = Hidden::default();
    hidden.add("first-pass", None);
    let hidden = hidden.with(&[Secret::new(String::from("pass-second"))]);

    assert_eq!(
        hidden.masked("a first-pass-second b"),
        "a [hidden by dotori] b"
    );
}

#[test]
fn a_code_is_hidden_only_while_its_page_is_open_and_a_password_stays_hidden() {
    let mut hidden = Hidden::default();
    hidden.add("2026", Some("verify"));
    hidden.add("hunter22!", None);
    assert!(hidden.holds("your code 2026"));

    hidden.spend_codes(&HashSet::from([
        String::from("verify"),
        String::from("other"),
    ]));
    assert!(
        hidden.holds("your code 2026"),
        "the page it was typed into is still open"
    );

    hidden.spend_codes(&HashSet::from([String::from("other")]));

    assert_eq!(hidden.masked("2026-12-30"), "2026-12-30");
    assert!(hidden.holds("hunter22!"));
}

#[test]
fn an_address_holds_a_password_however_a_form_wrote_it() {
    let mut hidden = Hidden::default();
    hidden.add("my pass*word", None);
    hidden.add("admin", None);
    hidden.add("123456", Some("verify"));

    let holds = |url: &str| hidden.in_address(url);

    assert!(
        holds("https://shop.example/session?email=me%40example.com&password=my+pass*word"),
        "a form writes a space as + and leaves * as it is"
    );
    assert!(holds(
        "https://shop.example/session?password=my%20pass%2Aword"
    ));
    assert!(holds("http://nas.example/login?id=me&password=admin"));
    assert!(
        !holds("http://nas.example/admin/index.html?next=admin.css"),
        "a short password is an ordinary word elsewhere in an address"
    );
    assert!(
        !holds("https://bank.example/verify?code=123456"),
        "a site checks a code in an address"
    );
    assert!(!holds(
        "https://shop.example/session?email=me%40example.com"
    ));
}
