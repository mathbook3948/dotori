use dotori_connectors::channel::app::AppChannel;
use dotori_core::sub_session::Step;
use dotori_core::sub_session::SubSessionOutcome;
use dotori_core::sub_session::SubSessionSpec;

use super::*;
use crate::language::Language;
use crate::words::speak;

fn spec(id: &str) -> SubSessionSpec {
    SubSessionSpec {
        id: id.to_owned(),
        title: String::from("Weather"),
        brief: String::from("Search the weather and list it by day."),
        ..SubSessionSpec::default()
    }
}

fn served() -> (Arc<Delegated>, Arc<AppChannel>) {
    let (app, _door) = AppChannel::bind().expect("bound");
    let app = Arc::new(app);
    let delegated = Arc::new(Delegated::default());
    delegated.serve(Arc::clone(&app));
    (delegated, app)
}

#[tokio::test]
async fn a_job_that_runs_here_tells_each_step_in_the_owners_words_until_it_ends() {
    speak(Language::Korean);
    let (delegated, app) = served();
    let job = spec("job-1");
    delegated.started(&job);
    let steps = delegated.steps(&job);
    steps.step(Step::Search(String::from("서울 날씨")));
    steps.step(Step::Read(String::from("notes.md")));
    let now = app.jobs_now();
    assert_eq!(now.len(), 1);
    let said: Vec<&str> = now[0].steps.iter().map(|step| step.said.as_str()).collect();
    assert_eq!(said, ["'서울 날씨'를 검색했어요", "notes.md를 읽었어요"]);
    assert_eq!(now[0].count, 2);
    assert!(now[0].ended.is_none());
    delegated.ended(&job, &SubSessionOutcome::Finished(String::from("ok")));
    let ended = app.jobs_now()[0].ended.expect("ended");
    assert!(ended.finished);
    steps.step(Step::Run);
    assert_eq!(
        app.jobs_now()[0].count,
        2,
        "a step after the end is not told"
    );
}

#[tokio::test]
async fn only_the_last_steps_are_kept_but_all_are_counted() {
    speak(Language::English);
    let (delegated, app) = served();
    let job = spec("job-2");
    delegated.started(&job);
    let steps = delegated.steps(&job);
    for n in 0..SHOWN + 5 {
        steps.step(Step::Read(format!("{n}.md")));
    }
    let now = &app.jobs_now()[0];
    assert_eq!(now.steps.len(), SHOWN);
    assert_eq!(now.count, u32::try_from(SHOWN + 5).expect("small"));
}

#[tokio::test]
async fn a_step_that_reads_like_the_one_before_it_is_told_once() {
    speak(Language::Korean);
    let (delegated, app) = served();
    let job = spec("job-3");
    delegated.started(&job);
    let steps = delegated.steps(&job);
    steps.step(Step::Use(String::from("Mail Box")));
    steps.step(Step::Use(String::from("Mail Box")));
    steps.step(Step::Find(
        String::from("Mail Box"),
        String::from("invoice"),
    ));
    steps.step(Step::Use(String::from("Mail Box")));
    let now = &app.jobs_now()[0];
    let said: Vec<&str> = now.steps.iter().map(|step| step.said.as_str()).collect();
    assert_eq!(
        said,
        [
            "Mail Box를 사용했어요",
            "Mail Box에서 'invoice'를 검색했어요",
            "Mail Box를 사용했어요"
        ]
    );
    assert_eq!(now.count, 3);
}

#[tokio::test]
async fn a_job_from_before_jobs_had_ids_is_not_shown() {
    let (delegated, app) = served();
    let old = spec("");
    delegated.handed(&old);
    delegated.started(&old);
    delegated.steps(&old).step(Step::Run);
    assert!(app.jobs_now().is_empty());
}

#[tokio::test]
async fn a_job_another_pc_ran_ends_here_when_its_outcome_comes_back() {
    let (delegated, app) = served();
    let job = spec("job-there");
    app.job_now(JobNow {
        id: job.id.clone(),
        started: 5,
        count: 3,
        ..JobNow::default()
    });
    let lost = SubSessionOutcome::Failed(String::from("the other PC is not linked now"));
    delegated.settled(&job, &lost.into());
    let now = app.jobs_now();
    assert_eq!(now[0].count, 3);
    assert_eq!(now[0].started, 5);
    assert!(!now[0].ended.expect("ended").finished);
    delegated.settled(
        &job,
        &SubSessionOutcome::Finished(String::from("ok")).into(),
    );
    assert!(!app.jobs_now()[0].ended.expect("ended").finished);
}

#[tokio::test]
async fn a_job_tells_where_it_runs_and_what_runs_it() {
    let (delegated, app) = served();
    let ran = Ran {
        pc: String::from("work"),
        agent: String::from("codex"),
        provider: String::from("Codex"),
        model: None,
    };
    let here = spec("job-here");
    delegated.started(&here);
    delegated.taken(&here, &ran);
    assert_eq!(app.jobs_now()[0].ran, Some(JobRan::of(&ran)));
    delegated.settled(&here, &SubSessionOutcome::Stopped(String::new()).into());
    assert_eq!(app.jobs_now()[0].ran, Some(JobRan::of(&ran)));

    let (delegated, app) = served();
    delegated.settled(
        &spec("job-there"),
        &SubSessionReply {
            ran: Some(ran.clone()),
            ..SubSessionOutcome::Finished(String::from("ok")).into()
        },
    );
    assert_eq!(app.jobs_now()[0].ran, Some(JobRan::of(&ran)));
}

#[tokio::test]
async fn a_job_never_heard_from_still_ends() {
    let (delegated, app) = served();
    delegated.settled(
        &spec("job-quiet"),
        &SubSessionOutcome::Finished(String::from("ok")).into(),
    );
    assert!(app.jobs_now()[0].ended.expect("ended").finished);
}

#[tokio::test]
async fn resuming_a_job_replaces_its_ended_state_on_the_same_card_id() {
    speak(Language::English);
    let (delegated, app) = served();
    let first = spec("job-1");
    delegated.handed(&first);
    delegated.started(&first);
    delegated
        .steps(&first)
        .step(Step::Read(String::from("a.md")));
    delegated.ended(&first, &SubSessionOutcome::Finished(String::from("ok")));
    let first_end = app.jobs_now()[0].ended.expect("first ended");
    let first_started = app.jobs_now()[0].started;

    let resumed = SubSessionSpec {
        id: String::from("job-2"),
        job: Some(String::from("job-1")),
        session: Some(String::from("sess-1")),
        title: String::from("Weather"),
        brief: String::from("Also check Sunday."),
        ..SubSessionSpec::default()
    };
    delegated.handed(&resumed);
    assert!(
        app.jobs_now().is_empty(),
        "handing out a resumed run clears the stale ended status"
    );
    delegated.started(&resumed);
    let now = app.jobs_now();
    assert_eq!(now.len(), 1);
    assert_eq!(now[0].id, "job-1");
    assert!(now[0].started > first_started);
    assert!(now[0].started > first_end.at);
    assert!(now[0].ended.is_none());
    delegated
        .steps(&resumed)
        .step(Step::Read(String::from("b.md")));
    assert_eq!(app.jobs_now()[0].count, 1);
    delegated.ended(&resumed, &SubSessionOutcome::Finished(String::from("done")));
    assert!(app.jobs_now()[0].ended.expect("second ended").finished);
}

#[test]
fn a_job_ended_by_a_usage_limit_shows_when_it_resets() {
    let outcome = SubSessionOutcome::Limited {
        why: String::from("used up"),
        resets: Some(9),
    };
    let shown = end(5, &outcome);
    assert_eq!(shown.limit, Some(JobLimit { resets: Some(9) }));
    assert!(!shown.finished && !shown.stopped);
    let sent = serde_json::to_string(&shown).expect("JSON");
    assert_eq!(
        serde_json::from_str::<JobEnd>(&sent).expect("an end"),
        shown
    );

    let old = r#"{"at":5,"finished":false}"#;
    let plain = end(5, &SubSessionOutcome::Failed(String::new()));
    assert_eq!(serde_json::to_string(&plain).expect("JSON"), old);
    assert_eq!(serde_json::from_str::<JobEnd>(old).expect("an end"), plain);
}
