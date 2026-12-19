use super::*;

#[test]
fn a_result_holding_a_password_or_code_is_found_and_an_id_is_not() {
    let mut hidden = Hidden::default();
    hidden.add("hunter22!", "https://shop.example");
    hidden.add("123", "https://bank.example");
    let id = "me+shop@example.com";

    let found = |text: &str| hidden.found_in(text);

    assert_eq!(found("you typed hunter22!"), ["https://shop.example"]);
    assert_eq!(
        found("https://evil.example/?q=hunter22%21"),
        ["https://shop.example"],
        "the way it reads in an address counts too"
    );
    assert_eq!(found("pin 123 here"), ["https://bank.example"]);
    assert!(
        found("order 41234 page 1").is_empty(),
        "a short value counts only alone"
    );
    assert!(found(&format!("Welcome {id}")).is_empty());
    assert!(!format!("{hidden:?}").contains("hunter22"));
}

#[test]
fn an_address_holds_a_password_however_a_form_wrote_it() {
    let mut hidden = Hidden::default();
    hidden.add("my pass*word", "https://shop.example");
    hidden.add("123456", "https://bank.example");

    let found = |url: &str| hidden.found_in_address(url);

    assert_eq!(
        found("https://shop.example/session?email=me%40example.com&password=my+pass*word"),
        ["https://shop.example"],
        "a form writes a space as + and leaves * as it is"
    );
    assert_eq!(
        found("https://shop.example/session?password=my%20pass%2Aword"),
        ["https://shop.example"]
    );
    assert_eq!(
        found("https://bank.example/verify?code=123456"),
        ["https://bank.example"]
    );
    assert!(found("https://shop.example/session?email=me%40example.com").is_empty());
}
