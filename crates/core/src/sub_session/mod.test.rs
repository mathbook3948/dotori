use super::*;

fn spec(title: &str, pc: Option<&str>) -> SubSessionSpec {
    SubSessionSpec {
        title: title.to_owned(),
        brief: String::from("do it"),
        folder: None,
        provider: None,
        pc: pc.map(str::to_owned),
        ..SubSessionSpec::default()
    }
}

fn delegated(spec: SubSessionSpec) -> Entry {
    Entry::Acted {
        actions: vec![Action::Delegate(spec)],
        answered: 0,
        trace: None,
        more: false,
    }
}

fn returned(spec: SubSessionSpec) -> Entry {
    Entry::SubSessionReturned {
        spec,
        outcome: SubSessionOutcome::Finished(String::from("done")),
        session: None,
        files: ResultFiles::default(),
        ran: None,
    }
}

#[test]
fn a_delegation_belongs_to_the_pc_it_names_wherever_it_was_recorded() {
    let marked = vec![
        (delegated(spec("work", Some("work-pc"))), false),
        (delegated(spec("home", Some("home-pc"))), true),
    ];

    assert_eq!(
        open_here(&marked, Some("work-pc")),
        [spec("work", Some("work-pc"))]
    );
    assert_eq!(
        open_here(&marked, Some("home-pc")),
        [spec("home", Some("home-pc"))]
    );
}

#[test]
fn a_delegation_naming_no_pc_belongs_to_the_pc_that_recorded_it() {
    let marked = vec![
        (delegated(spec("mine", None)), true),
        (delegated(spec("theirs", None)), false),
    ];

    assert_eq!(open_here(&marked, Some("here")), [spec("mine", None)]);
    assert_eq!(open_here(&marked, None), [spec("mine", None)]);
}

#[test]
fn a_result_any_pc_recorded_closes_a_delegation() {
    let marked = vec![
        (delegated(spec("work", Some("work-pc"))), false),
        (delegated(spec("work", Some("work-pc"))), false),
        (returned(spec("work", Some("work-pc"))), false),
    ];

    assert_eq!(
        open_here(&marked, Some("work-pc")),
        [spec("work", Some("work-pc"))]
    );
}

#[test]
fn a_result_another_pc_recorded_leaves_a_delegation_naming_no_pc_open() {
    let marked = vec![
        (delegated(spec("research", None)), true),
        (returned(spec("research", None)), false),
    ];

    assert_eq!(open_here(&marked, Some("here")), [spec("research", None)]);
}

#[test]
fn open_jobs_are_those_without_a_result_on_any_pc() {
    let refused = SubSessionSpec {
        job: Some(String::from("job-1")),
        ..spec("cannot go on", None)
    };
    let goes_on = SubSessionSpec {
        session: Some(String::from("sess-1")),
        ..refused.clone()
    };
    let conversation = [
        delegated(spec("done", Some("work-pc"))),
        delegated(spec("open", Some("home-pc"))),
        returned(spec("done", Some("work-pc"))),
        delegated(refused),
        delegated(goes_on.clone()),
    ];

    assert_eq!(
        open_jobs(&conversation),
        [spec("open", Some("home-pc")), goes_on]
    );
}
