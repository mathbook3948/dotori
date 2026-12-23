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
    delegated.settled(&job, &lost);
    let now = app.jobs_now();
    assert_eq!(now[0].count, 3);
    assert_eq!(now[0].started, 5);
    assert!(!now[0].ended.expect("ended").finished);
    delegated.settled(&job, &SubSessionOutcome::Finished(String::from("ok")));
    assert!(!app.jobs_now()[0].ended.expect("ended").finished);
}

#[tokio::test]
async fn a_job_never_heard_from_still_ends() {
    let (delegated, app) = served();
    delegated.settled(
        &spec("job-quiet"),
        &SubSessionOutcome::Finished(String::from("ok")),
    );
    assert!(app.jobs_now()[0].ended.expect("ended").finished);
}
