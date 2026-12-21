use super::*;

#[derive(Debug, Serialize, Deserialize, PartialEq)]
struct Login {
    user: String,
    token: Secret<String>,
    spare: Option<Secret<String>>,
}

fn login() -> Login {
    Login {
        user: "ada".into(),
        token: Secret::new("hunter2".into()),
        spare: Some(Secret::new("swordfish".into())),
    }
}

#[test]
fn debug_prints_only_the_mask() {
    let shown = format!("{:?} {:#?}", login(), Secret::new([7u8; 4]));
    assert!(shown.contains("ada"));
    assert!(!shown.contains("hunter2"));
    assert!(!shown.contains("swordfish"));
    assert!(!shown.contains('7'));
    assert!(shown.contains(MASK));
}

#[test]
fn serde_keeps_the_json_shape_of_the_inner_value() {
    let json = serde_json::to_string(&login()).unwrap();
    assert_eq!(
        json,
        r#"{"user":"ada","token":"hunter2","spare":"swordfish"}"#
    );
    assert_eq!(serde_json::from_str::<Login>(&json).unwrap(), login());
}

#[test]
fn expose_gives_back_the_value() {
    let secret = Secret::new(String::from("hunter2"));
    assert_eq!(secret.expose(), "hunter2");
    assert_eq!(secret.into_inner(), "hunter2");
}

#[test]
fn a_text_and_a_copy_value_convert_and_copy_freely() {
    let text: Secret<String> = "hunter2".into();
    assert_eq!(text.expose(), "hunter2");
    let bytes = Secret::new([1u8; 4]);
    let again = bytes;
    assert_eq!(bytes.expose(), again.expose());
}

#[test]
fn secrets_of_bytes_match_only_the_same_bytes() {
    let token = Secret::new(String::from("hunter2"));

    assert!(token.matches(b"hunter2"));
    assert!(!token.matches(b"hunter3"));
    assert!(!token.matches(b"hunter"));
    assert!(!token.matches(b""));
    assert_eq!(token, Secret::from("hunter2"));
    assert_ne!(token, Secret::from("hunter22"));
}
