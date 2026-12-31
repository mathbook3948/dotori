use std::sync::Mutex;

use dotori_core::conversation::MessageRef;
use dotori_core::id::ChannelId;
use dotori_core::id::ExternalMessageId;
use dotori_core::llm::Branch;
use dotori_core::tool::ToolName;
use dotori_core::tool::ToolSpec;

use super::*;

struct Named {
    name: &'static str,
    room: Room,
    cache: Option<Duration>,
    summaries: Mutex<Vec<SummaryRequest>>,
    tasks: Mutex<Vec<TaskRequest>>,
}

impl Named {
    fn new(name: &'static str, room: Room, cache: Option<Duration>) -> Arc<Self> {
        Arc::new(Self {
            name,
            room,
            cache,
            summaries: Mutex::default(),
            tasks: Mutex::default(),
        })
    }
}

impl Model for Named {
    fn complete(&self, _: ModelRequest) -> BoxFuture<'_, Result<ModelReply, ModelError>> {
        let name = self.name;
        Box::pin(async move { Err(ModelError::other(name)) })
    }

    fn summarize(&self, request: SummaryRequest) -> BoxFuture<'_, Result<String, ModelError>> {
        self.summaries.lock().expect("unpoisoned").push(request);
        let name = self.name;
        Box::pin(async move { Ok(String::from(name)) })
    }

    fn task(&self, request: TaskRequest) -> BoxFuture<'_, Result<String, ModelError>> {
        self.tasks.lock().expect("unpoisoned").push(request);
        let name = self.name;
        Box::pin(async move { Ok(String::from(name)) })
    }

    fn room(&self) -> Room {
        self.room
    }

    fn cache(&self) -> Option<Duration> {
        self.cache
    }

    fn check(&self) -> BoxFuture<'_, Result<(), CheckError>> {
        let refused = self.name == "summary";
        Box::pin(async move {
            if refused {
                Err(CheckError::KeyRefused)
            } else {
                Ok(())
            }
        })
    }
}

fn request() -> ModelRequest {
    ModelRequest {
        conversation: Vec::new(),
        tools: Vec::new(),
        context: None,
        attached: Vec::new(),
        time_zone: None,
        topic: None,
        files: dotori_core::llm::FilesHere::default(),
    }
}

fn summary_request(branch: Option<Branch>) -> SummaryRequest {
    SummaryRequest {
        previous: Some(String::from("before")),
        conversation: Vec::new(),
        time_zone: None,
        branch,
    }
}

fn task_request() -> TaskRequest {
    TaskRequest {
        instructions: String::from("Find the facts."),
        input: String::from("hi"),
        tool: ToolSpec {
            name: ToolName::own("add_facts"),
            description: String::new(),
            input_schema: String::from(r#"{"type":"object"}"#),
        },
    }
}

fn branch() -> Branch {
    Branch {
        request: request(),
        kept: MessageRef {
            channel: ChannelId::parse("app").expect("valid"),
            id: ExternalMessageId::new("m"),
        },
    }
}

fn split() -> (Arc<Named>, Arc<Named>, Split) {
    let chat = Named::new(
        "chat",
        Room::for_window(400_000, 16_000),
        Some(Duration::from_secs(300)),
    );
    let summary = Named::new("summary", Room::DEFAULT, None);
    let model = Split::new(chat.clone(), summary.clone());
    (chat, summary, model)
}

#[tokio::test]
async fn the_conversation_is_the_chat_models() {
    let (_, _, model) = split();

    let error = model.complete(request()).await.expect_err("scripted");

    assert!(error.to_string().ends_with("chat"));
    assert_eq!(model.room(), Room::for_window(400_000, 16_000));
    assert_eq!(model.cache(), Some(Duration::from_secs(300)));
    assert_eq!(model.check().await, Ok(()));
}

#[tokio::test]
async fn a_summary_that_reads_the_chat_cache_is_the_chat_models() {
    let (chat, summary, model) = split();

    let said = model
        .summarize(summary_request(Some(branch())))
        .await
        .expect("answered");

    assert_eq!(said, "chat");
    assert!(summary.summaries.lock().expect("unpoisoned").is_empty());
    let asked = chat.summaries.lock().expect("unpoisoned");
    assert_eq!(asked.len(), 1);
    assert!(asked[0].branch.is_some());
}

#[tokio::test]
async fn a_summary_asked_on_its_own_is_the_summary_models() {
    let (chat, summary, model) = split();

    let said = model
        .summarize(summary_request(None))
        .await
        .expect("answered");

    assert_eq!(said, "summary");
    assert!(chat.summaries.lock().expect("unpoisoned").is_empty());
    let asked = summary.summaries.lock().expect("unpoisoned");
    assert_eq!(asked.len(), 1);
    assert_eq!(asked[0].previous.as_deref(), Some("before"));
}

#[tokio::test]
async fn a_task_is_the_summary_models() {
    let (chat, summary, model) = split();

    let said = model.task(task_request()).await.expect("answered");

    assert_eq!(said, "summary");
    assert!(chat.tasks.lock().expect("unpoisoned").is_empty());
    assert_eq!(summary.tasks.lock().expect("unpoisoned").len(), 1);
}

struct Gone(Failure);

impl Model for Gone {
    fn complete(&self, _: ModelRequest) -> BoxFuture<'_, Result<ModelReply, ModelError>> {
        Box::pin(async { panic!("the summary model never replies in the conversation") })
    }

    fn summarize(&self, _: SummaryRequest) -> BoxFuture<'_, Result<String, ModelError>> {
        let failure = self.0;
        Box::pin(async move {
            Err(ModelError {
                failure,
                detail: String::from("gone"),
            })
        })
    }

    fn task(&self, _: TaskRequest) -> BoxFuture<'_, Result<String, ModelError>> {
        let failure = self.0;
        Box::pin(async move {
            Err(ModelError {
                failure,
                detail: String::from("gone"),
            })
        })
    }
}

#[tokio::test]
async fn the_chat_model_does_the_work_while_the_provider_has_no_summary_model() {
    let chat = Named::new("chat", Room::DEFAULT, None);
    let model = Split::new(chat.clone(), Arc::new(Gone(Failure::Missing)));

    let tasked = model.task(task_request()).await.expect("answered");
    let summarized = model
        .summarize(summary_request(None))
        .await
        .expect("answered");

    assert_eq!((tasked.as_str(), summarized.as_str()), ("chat", "chat"));
    assert_eq!(chat.tasks.lock().expect("unpoisoned").len(), 1);
    assert_eq!(chat.summaries.lock().expect("unpoisoned").len(), 1);
}

#[tokio::test]
async fn any_other_failure_of_the_summary_model_stays_its_own() {
    let chat = Named::new("chat", Room::DEFAULT, None);
    let model = Split::new(chat.clone(), Arc::new(Gone(Failure::Busy)));

    let error = model.task(task_request()).await.expect_err("failed");

    assert_eq!(error.failure, Failure::Busy);
    assert!(chat.tasks.lock().expect("unpoisoned").is_empty());
}
