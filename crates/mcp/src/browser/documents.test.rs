use super::*;

fn pause(request: &str) -> Pause {
    Pause {
        request: request.to_owned(),
        session: Some(String::from("page")),
    }
}

fn answered(documents: &mut Documents, network: &str, request: &str) -> Option<Verdict> {
    documents.answered(Some(network), pause(request), false)
}

#[test]
fn a_document_from_a_public_address_is_let_in_whichever_event_comes_first() {
    let mut documents = Documents::new(false);
    assert_eq!(documents.sent("first", None).pushed_out, None);
    assert_eq!(documents.reached("first", Some("Public")), None);
    assert_eq!(
        answered(&mut documents, "first", "job-1"),
        Some(Verdict::Let(pause("job-1")))
    );

    assert_eq!(documents.sent("second", None).pushed_out, None);
    assert_eq!(answered(&mut documents, "second", "job-2"), None);
    assert_eq!(
        documents.reached("second", Some("Public")),
        Some(Verdict::Let(pause("job-2")))
    );
    assert_eq!(documents.lapsed("second", "job-2"), None);
}

#[test]
fn a_document_from_this_pc_or_its_network_is_refused_whichever_event_comes_first() {
    for space in ["Loopback", "Local", "Private"] {
        let mut documents = Documents::new(true);
        documents.sent("first", None);
        documents.reached("first", Some(space));
        assert_eq!(
            answered(&mut documents, "first", "job-1"),
            Some(Verdict::Refuse(pause("job-1"))),
            "{space}"
        );

        documents.sent("second", None);
        assert_eq!(answered(&mut documents, "second", "job-2"), None);
        assert_eq!(
            documents.reached("second", Some(space)),
            Some(Verdict::Refuse(pause("job-2"))),
            "{space}"
        );
    }
}

#[test]
fn a_held_document_whose_address_never_comes_is_refused_when_the_wait_ends() {
    let mut documents = Documents::new(true);
    documents.sent("cached", None);
    assert_eq!(answered(&mut documents, "cached", "job-1"), None);
    assert_eq!(documents.lapsed("cached", "job-0"), None);
    assert_eq!(
        documents.lapsed("cached", "job-1"),
        Some(Verdict::Refuse(pause("job-1")))
    );
    assert_eq!(documents.reached("cached", Some("Public")), None);
}

#[test]
fn an_unknown_address_is_let_in_only_behind_a_proxy() {
    for (proxied, space) in [
        (false, Some("Unknown")),
        (false, None),
        (true, Some("Unknown")),
    ] {
        let mut documents = Documents::new(proxied);
        documents.sent("page", None);
        documents.reached("page", space);
        let verdict = answered(&mut documents, "page", "job");
        let expected = if proxied {
            Verdict::Let(pause("job"))
        } else {
            Verdict::Refuse(pause("job"))
        };
        assert_eq!(verdict, Some(expected), "{proxied} {space:?}");
    }
}

#[test]
fn a_response_never_seen_leaving_is_refused() {
    let mut documents = Documents::new(true);
    assert_eq!(
        answered(&mut documents, "stranger", "job"),
        Some(Verdict::Refuse(pause("job")))
    );
    assert_eq!(
        documents.answered(None, pause("nameless"), false),
        Some(Verdict::Refuse(pause("nameless")))
    );
}

#[test]
fn a_response_that_is_a_network_error_goes_on() {
    let mut documents = Documents::new(false);
    documents.sent("page", None);
    assert_eq!(
        documents.answered(Some("page"), pause("job"), true),
        Some(Verdict::Let(pause("job")))
    );
    documents.reached("page", Some("Loopback"));
    assert_eq!(
        answered(&mut documents, "page", "again"),
        Some(Verdict::Refuse(pause("again")))
    );
}

#[test]
fn each_redirect_is_judged_by_its_own_address() {
    let mut documents = Documents::new(false);
    documents.sent("page", None);
    documents.reached("page", Some("Public"));
    assert_eq!(
        answered(&mut documents, "page", "job"),
        Some(Verdict::Let(pause("job")))
    );
    documents.sent("page", None);
    assert_eq!(answered(&mut documents, "page", "job"), None);
    assert_eq!(
        documents.reached("page", Some("Loopback")),
        Some(Verdict::Refuse(pause("job")))
    );
}

#[test]
fn a_flood_of_documents_makes_the_one_it_pushes_out_fail_and_never_pass() {
    let mut documents = Documents::new(false);
    documents.sent("target", None);
    for n in 0..MOST_UNDER_WAY {
        assert_eq!(documents.sent(&format!("frame-{n}"), None).pushed_out, None);
    }
    assert_eq!(
        answered(&mut documents, "target", "job"),
        Some(Verdict::Refuse(pause("job")))
    );
    assert_eq!(documents.reached("target", Some("Loopback")), None);

    let mut documents = Documents::new(false);
    documents.sent("target", None);
    assert_eq!(answered(&mut documents, "target", "job"), None);
    let pushed_out: Vec<Verdict> = (0..MOST_UNDER_WAY)
        .filter_map(|n| documents.sent(&format!("frame-{n}"), None).pushed_out)
        .collect();
    assert_eq!(pushed_out, [Verdict::Refuse(pause("job"))]);
    assert_eq!(documents.reached("target", Some("Public")), None);
}

#[test]
fn a_finished_request_leaves_room_and_its_late_word_is_ignored() {
    let mut documents = Documents::new(false);
    documents.sent("done", None);
    documents.ended("done");
    assert_eq!(documents.reached("done", Some("Public")), None);
    assert_eq!(
        answered(&mut documents, "done", "job"),
        Some(Verdict::Refuse(pause("job")))
    );
}

fn inside(documents: &mut Documents, network: &str, plain: Option<&str>) -> Option<Verdict> {
    documents.sent(network, plain);
    documents.let_out(network, Place::Intranet);
    documents.reached(network, Some("Local"));
    answered(documents, network, "job")
}

#[test]
fn a_document_from_the_owners_network_comes_in_only_for_a_request_let_out_there() {
    let mut documents = Documents::new(false);
    assert_eq!(
        inside(&mut documents, "named", None),
        Some(Verdict::Let(pause("job")))
    );

    for space in ["Loopback", "Private"] {
        documents.sent("other", None);
        documents.let_out("other", Place::Intranet);
        documents.reached("other", Some(space));
        assert_eq!(
            answered(&mut documents, "other", "job"),
            Some(Verdict::Refuse(pause("job"))),
            "{space}"
        );
    }

    documents.sent("again", None);
    documents.let_out("again", Place::Intranet);
    documents.sent("again", None);
    documents.reached("again", Some("Local"));
    assert_eq!(
        answered(&mut documents, "again", "job"),
        Some(Verdict::Refuse(pause("job"))),
        "the next address is let inside on its own"
    );
}

#[test]
fn only_a_redirect_from_an_inside_page_leads_on() {
    let mut documents = Documents::new(false);
    inside(&mut documents, "page", None);
    assert_eq!(documents.sent("page", None).led, Some(Place::Intranet));
    assert_eq!(documents.sent("page", None).led, None, "one step at a time");

    documents.reached("page", Some("Public"));
    answered(&mut documents, "page", "job");
    assert_eq!(documents.sent("page", None).led, None);

    inside(&mut documents, "done", None);
    documents.ended("done");
    assert_eq!(documents.sent("done", None).led, None);
}

#[test]
fn a_document_from_this_pc_comes_in_only_for_a_request_let_out_there_and_leads_on() {
    let mut documents = Documents::new(false);
    documents.sent("server", None);
    documents.let_out("server", Place::ThisPc);
    documents.reached("server", Some("Loopback"));
    assert_eq!(
        answered(&mut documents, "server", "job"),
        Some(Verdict::Let(pause("job")))
    );
    assert_eq!(documents.sent("server", None).led, Some(Place::ThisPc));

    documents.sent("network", None);
    documents.let_out("network", Place::ThisPc);
    documents.reached("network", Some("Local"));
    assert_eq!(
        answered(&mut documents, "network", "job"),
        Some(Verdict::Refuse(pause("job")))
    );
}

#[test]
fn a_name_without_a_certificate_keeps_to_the_side_it_was_first_on() {
    let mut documents = Documents::new(false);
    documents.sent("first", Some("turning.test"));
    documents.reached("first", Some("Public"));
    answered(&mut documents, "first", "job");
    assert_eq!(
        inside(&mut documents, "turned", Some("turning.test")),
        Some(Verdict::Refuse(pause("job")))
    );

    assert_eq!(
        inside(&mut documents, "wiki", Some("wiki.test")),
        Some(Verdict::Let(pause("job")))
    );
    documents.sent("out", Some("wiki.test"));
    documents.reached("out", Some("Public"));
    assert_eq!(
        answered(&mut documents, "out", "job"),
        Some(Verdict::Refuse(pause("job")))
    );
}
