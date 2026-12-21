use serde_json::json;

use super::*;

#[derive(Debug, Deserialize, Serialize)]
struct Line {
    #[serde(flatten, with = "told")]
    failure: Failure,
    detail: String,
}

#[derive(Debug, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
enum Older {
    ModelFailed {
        #[serde(with = "FailureForm")]
        failure: Failure,
    },
}

fn read(line: serde_json::Value) -> Failure {
    serde_json::from_value::<Line>(line).expect("read").failure
}

#[test]
fn a_missing_agent_goes_out_as_a_failure_an_older_dotori_knows() {
    let written = serde_json::to_value(Line {
        failure: Failure::NoAgent,
        detail: String::new(),
    })
    .expect("written");

    assert_eq!(
        written,
        json!({ "failure": "other", "cause": "no_agent", "detail": "" })
    );
    assert_eq!(read(written.clone()), Failure::NoAgent);
    let mut entry = written;
    entry["kind"] = json!("model_failed");
    let Older::ModelFailed { failure } =
        serde_json::from_value(entry).expect("an older dotori reads it");
    assert_eq!(failure, Failure::Other);
    assert_eq!(
        serde_json::to_value(Line {
            failure: Failure::Busy,
            detail: String::new(),
        })
        .expect("written"),
        json!({ "failure": "busy", "detail": "" })
    );
}

#[test]
fn a_failure_or_cause_this_dotori_does_not_know_reads_as_what_it_does() {
    assert_eq!(
        read(json!({ "failure": "from_a_later_dotori", "detail": "" })),
        Failure::Other
    );
    assert_eq!(
        read(json!({ "failure": "busy", "cause": "later", "detail": "" })),
        Failure::Busy
    );
    assert_eq!(read(json!({ "detail": "" })), Failure::Other);
}
