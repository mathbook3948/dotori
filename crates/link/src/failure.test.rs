use serde_json::json;

use super::*;

#[derive(Debug, Deserialize, Serialize)]
struct Said {
    #[serde(with = "FailureForm")]
    failure: Failure,
}

#[test]
fn a_failure_this_dotori_does_not_know_reads_as_another_failure() {
    let read = |failure: &str| {
        serde_json::from_value::<Said>(json!({ "failure": failure }))
            .expect("read")
            .failure
    };

    assert_eq!(read("no_agent"), Failure::NoAgent);
    assert_eq!(read("from_a_later_dotori"), Failure::Other);
    assert_eq!(
        serde_json::to_value(Said {
            failure: Failure::NoAgent
        })
        .expect("written"),
        json!({ "failure": "no_agent" })
    );
}
