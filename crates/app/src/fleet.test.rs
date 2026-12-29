use super::*;

struct Nothing;

impl Toolbox for Nothing {
    fn specs(&self) -> Vec<ToolSpec> {
        Vec::new()
    }

    fn run(&self, call: ToolCall) -> BoxFuture<'_, Result<ToolOutput, ToolError>> {
        Box::pin(async move { Ok(ToolOutput::from(format!("ran {}", call.name))) })
    }
}

fn listed(id: &str, label: &str) -> Listed {
    Listed {
        id: id.to_owned(),
        label: label.to_owned(),
        kind: RunnerKind::ClaudeCode,
    }
}

fn call(name: &str) -> ToolCall {
    ToolCall {
        id: dotori_core::tool::ToolCallId::new("1"),
        name: name.to_owned(),
        input: String::from("{}"),
    }
}

#[test]
fn alone_a_job_runs_here_on_an_own_id_or_on_none_and_nowhere_otherwise() {
    let fleet = Fleet::default();

    assert!(matches!(fleet.place(None), Place::Nowhere(_)));

    fleet.set_own(vec![listed("work-id", "Work")]);

    assert_eq!(fleet.place(None), Place::Here);
    assert_eq!(fleet.default_provider().as_deref(), Some("work-id"));
    assert_eq!(fleet.place(Some("work-id")), Place::Here);
    let Place::Nowhere(why) = fleet.place(Some("Work")) else {
        panic!("a label is no id");
    };
    assert!(why.contains("list_providers"), "{why}");
    assert_eq!(fleet.runs_on(Some("work-id")), None);
}

#[tokio::test]
async fn list_providers_is_offered_only_while_there_is_a_provider_and_lists_ids() {
    let fleet = Arc::new(Fleet::default());
    let listing = Listing {
        fleet: Arc::clone(&fleet),
        rest: Arc::new(Nothing),
    };

    assert!(listing.specs().is_empty());

    fleet.set_own(vec![listed("work-id", "Work")]);
    let names: Vec<String> = listing
        .specs()
        .into_iter()
        .map(|spec| spec.name.to_string())
        .collect();
    let listed: Value = serde_json::from_str(
        &listing
            .run(call(LIST_PROVIDERS))
            .await
            .expect("listed")
            .text,
    )
    .expect("json");

    assert_eq!(names, [LIST_PROVIDERS]);
    assert_eq!(listed[0]["id"], "work-id");
    assert_eq!(listed[0]["name"], "Work");
    assert_eq!(listed[0]["kind"], "claude-code");
    assert!(listed[0].get("here").is_none(), "{listed}");
    assert_eq!(
        listing.run(call("read_file")).await.expect("ran"),
        ToolOutput::from("ran read_file")
    );
}

#[test]
fn a_list_another_pc_sent_is_kept_and_a_broken_entry_is_skipped() {
    let fleet = Fleet::default();
    let heard = Heard {
        line: 0,
        public_key: String::from("work-pc"),
        device: String::from("work"),
        message: json!({
            "kind": "providers",
            "providers": [
                {"id": "work-id", "label": "Work", "kind": "claude-code"},
                {"id": "odd-id", "label": "Odd", "kind": "cursor"}
            ]
        }),
    };

    assert!(fleet.hear(&heard));

    let kept = fleet
        .others
        .lock()
        .expect("unpoisoned")
        .get("work-pc")
        .cloned();
    assert_eq!(
        kept,
        Some(Told {
            listed: vec![listed("work-id", "Work")],
            carries: true,
            bound_logins: 0,
            answers_again: false,
        })
    );
}

#[test]
fn a_pc_that_cannot_carry_the_conversation_says_so_and_one_that_says_nothing_can() {
    let fleet = Fleet::default();
    let heard = |key: &str, message: Value| Heard {
        line: 0,
        public_key: key.to_owned(),
        device: key.to_owned(),
        message,
    };

    fleet.set_carries(false);
    fleet.set_bound_logins(2);
    assert!(fleet.hear(&heard(
        "home-pc",
        json!({ "kind": "providers", "providers": [], "carries": false, "bound_logins": 1 })
    )));
    assert!(fleet.hear(&heard(
        "old-pc",
        json!({ "kind": "providers", "providers": [] })
    )));

    let others = fleet.others.lock().expect("unpoisoned");
    assert!(!others["home-pc"].carries);
    assert_eq!(others["home-pc"].bound_logins, 1);
    assert!(others["old-pc"].carries);
    assert_eq!(others["old-pc"].bound_logins, 0);
    assert!(!others["old-pc"].answers_again);
    let sent = message(&fleet.own.lock().expect("unpoisoned"));
    assert_eq!(sent["carries"], false);
    assert_eq!(sent["bound_logins"], 2);
    assert_eq!(sent["answers_again"], true);
}
