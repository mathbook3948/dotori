use super::*;

fn file(path: &str) -> Attachment {
    Attachment {
        path: path.to_owned(),
        size: 1,
        modified_ms: 0,
        image: None,
        pc: None,
    }
}

#[test]
fn a_job_shows_all_the_assistant_chose_and_its_files_as_the_assistant_named_them() {
    let spec = SubSessionSpec {
        id: String::from("run-2"),
        title: String::from("Report"),
        brief: String::from("write it"),
        folder: Some(String::from("/work/report")),
        provider: Some(String::from("p1")),
        pc: Some(String::from("office-key")),
        job: Some(String::from("run-1")),
        session: Some(String::from("agent-session")),
        topic: None,
        files: Vec::new(),
    };
    let mut brought = Brought::default();
    brought.came("/kept/1/plan.pdf", "C:\\docs\\plan.pdf", Some("Home"));
    brought.go_to("run-2", &[file("/kept/1/plan.pdf"), file("/work/a.txt")]);

    let provider = json!({ "id": "p1", "name": "Work", "kind": "codex" });
    let call = call(
        &spec,
        Some(provider.clone()),
        Some(String::from("Office")),
        &brought,
    );

    assert_eq!(call.id.as_str(), "run-2");
    assert_eq!(
        serde_json::from_str::<Value>(&call.input).expect("json"),
        json!({
            "job": "run-1",
            "continues": true,
            "title": "Report",
            "brief": "write it",
            "folder": "/work/report",
            "provider": provider,
            "pc": "Office",
            "files": [
                { "path": "C:\\docs\\plan.pdf", "pc": "Home" },
                { "path": "/work/a.txt" },
            ],
        })
    );
}
