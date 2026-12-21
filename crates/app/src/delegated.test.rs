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
        about: String::from("Find this week's weather."),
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
    for _ in 0..SHOWN + 5 {
        steps.step(Step::Look);
    }
    let now = &app.jobs_now()[0];
    assert_eq!(now.steps.len(), SHOWN);
    assert_eq!(now.count, u32::try_from(SHOWN + 5).expect("small"));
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
