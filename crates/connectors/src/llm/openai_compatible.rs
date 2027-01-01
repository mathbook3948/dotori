use std::sync::Arc;
use std::sync::atomic::AtomicBool;
use std::sync::atomic::Ordering;
use std::time::Duration;

use dotori_core::BoxFuture;
use dotori_core::carried::DEFAULT_REPLY_TOKENS;
use dotori_core::carried::Room;
use dotori_core::llm::CheckError;
use dotori_core::llm::Failure;
use dotori_core::llm::Meter;
use dotori_core::llm::Model;
use dotori_core::llm::ModelError;
use dotori_core::llm::ModelReply;
use dotori_core::llm::ModelRequest;
use dotori_core::llm::SummaryRequest;
use dotori_core::llm::TaskRequest;
use dotori_core::llm::Work;
use dotori_secret::Secret;
use reqwest::Client;

use crate::llm::ConnectorError;
use crate::llm::DEFAULT_SYSTEM;
use crate::llm::capacity;
use crate::llm::capacity::Capacity;
use crate::llm::files;
use crate::llm::http;
use crate::llm::http::Retry;
use crate::llm::listing;
use crate::llm::reply::cache_line;
use crate::llm::sight::Sight;

const PROVIDER: &str = "openai-compatible";
const PARALLEL: &str = "parallel_tool_calls";
const CACHE_CONTROL: &str = "cache_control";
const REASONING_DETAILS: &str = "reasoning_details";
const REASONING_CONTENT: &str = "reasoning_content";
const REASONING: &str = "reasoning";
const EFFORT: &str = "reasoning_effort";
const CACHE: Duration = Duration::from_secs(5 * 60);

/// Settings for any server that speaks the OpenAI chat completions API.
/// The user always picks the address and the model.
#[derive(Clone, Debug)]
pub struct OpenAiCompatibleConfig {
    /// Up to and including the version path, such as `https://api.openai.com/v1`.
    pub base_url: String,
    pub model: String,
    /// Sent as a bearer token. Local servers often need none.
    pub api_key: Option<Secret<String>>,
    /// `None` leaves the reply length to the server.
    pub max_tokens: Option<u32>,
    /// The model's context window in tokens. `None` carries the default amount of conversation.
    pub context_window: Option<u32>,
    /// How hard the model thinks, such as `none`, `low`, or `high`. `None` leaves the server default.
    pub effort: Option<String>,
    pub system: String,
    /// Where the tokens of each answered call are counted. `None` counts nothing.
    pub meter: Option<Arc<dyn Meter>>,
}

impl OpenAiCompatibleConfig {
    pub fn new(base_url: impl Into<String>, model: impl Into<String>) -> Self {
        Self {
            base_url: base_url.into(),
            model: model.into(),
            api_key: None,
            max_tokens: None,
            context_window: None,
            effort: None,
            system: String::from(DEFAULT_SYSTEM),
            meter: None,
        }
    }
}

/// The main session's model on an OpenAI-compatible server.
#[derive(Debug)]
pub struct OpenAiCompatible {
    config: OpenAiCompatibleConfig,
    client: Client,
    retry: Retry,
    capacity: Capacity,
    sight: Sight,
    parallel: AtomicBool,
    cache_control: AtomicBool,
    reasoning: AtomicBool,
    caches: AtomicBool,
}

#[derive(Clone, Copy, PartialEq, Eq)]
struct Extras {
    parallel: bool,
    cache_control: bool,
    reasoning: bool,
}

impl Extras {
    fn without_refused(self, error: &ModelError) -> Option<Extras> {
        let refused = |field: &str| error.failure == Failure::Other && error.detail.contains(field);
        let left = Extras {
            parallel: self.parallel && !refused(PARALLEL),
            cache_control: self.cache_control && !refused(CACHE_CONTROL),
            reasoning: self.reasoning
                && !(error.failure == Failure::Other && names_thinking(&error.detail)),
        };
        (left != self).then_some(left)
    }
}

fn names_thinking(detail: &str) -> bool {
    let quote = |letter: Option<char>| letter.is_some_and(|letter| "'\"`\\".contains(letter));
    detail.contains(REASONING_DETAILS)
        || detail.contains(REASONING_CONTENT)
        || detail.match_indices(REASONING).any(|(at, name)| {
            let before = detail[..at].chars().next_back();
            (quote(before) || before == Some('.'))
                && quote(detail[at + name.len()..].chars().next())
        })
}

impl OpenAiCompatible {
    pub fn new(config: OpenAiCompatibleConfig) -> Result<Self, ConnectorError> {
        let client = http::client().map_err(|detail| ConnectorError { detail })?;
        Ok(Self {
            capacity: Capacity::new(config.context_window),
            sight: Sight::of(&config.model),
            config,
            client,
            retry: http::RETRY,
            parallel: AtomicBool::new(true),
            cache_control: AtomicBool::new(true),
            reasoning: AtomicBool::new(true),
            caches: AtomicBool::new(false),
        })
    }

    /// The models the server lists at `/models`, sorted by name.
    pub async fn models(&self) -> Result<Vec<String>, CheckError> {
        let url = format!("{}/models", self.config.base_url.trim_end_matches('/'));
        let request = self.client.get(url);
        let request = match &self.config.api_key {
            Some(key) => request.bearer_auth(key.expose()),
            None => request,
        };
        listing::model_ids(&http::fetch(request).await?).ok_or(CheckError::NoAnswer)
    }

    fn room(&self) -> Room {
        self.capacity
            .room(self.config.max_tokens.unwrap_or(DEFAULT_REPLY_TOKENS))
    }

    fn authorized(&self, request: reqwest::RequestBuilder) -> reqwest::RequestBuilder {
        match &self.config.api_key {
            Some(key) => request.bearer_auth(key.expose()),
            None => request,
        }
    }

    fn extras(&self) -> Extras {
        Extras {
            parallel: self.parallel.load(Ordering::Relaxed),
            cache_control: self.cache_control.load(Ordering::Relaxed),
            reasoning: self.reasoning.load(Ordering::Relaxed),
        }
    }

    async fn post_with(
        &self,
        work: Work,
        write: impl Fn(Extras, Room) -> Result<String, ModelError>,
    ) -> Result<String, ModelError> {
        let mut extras = self.extras();
        let mut resizing = self.capacity.resizing();
        let mut body = write(extras, self.room())?;
        loop {
            let answer = self.post(work, body.clone()).await;
            if let Ok(text) = &answer
                && shows_a_cache(text)
            {
                self.caches.store(true, Ordering::Relaxed);
            }
            match answer {
                Err(error) => match extras.without_refused(&error) {
                    Some(left) => {
                        self.parallel.store(left.parallel, Ordering::Relaxed);
                        self.cache_control
                            .store(left.cache_control, Ordering::Relaxed);
                        self.reasoning.store(left.reasoning, Ordering::Relaxed);
                        extras = left;
                        body = write(extras, self.room())?;
                    }
                    None => {
                        let rebuilt = || write(extras, self.room());
                        match resizing.smaller(&error, &body, rebuilt) {
                            Some(smaller) => body = smaller,
                            None => return Err(error),
                        }
                    }
                },
                answer => return answer,
            }
        }
    }

    async fn call(&self, request: ModelRequest) -> Result<ModelReply, ModelError> {
        let files = files::look(&request, self.room()).await;
        let mut showing = self.sight.showing(&files);
        let answer = loop {
            let answer = self
                .post_with(Work::Reply, |extras, room| {
                    body(&self.config, &request, &showing.files, extras, room)
                })
                .await;
            if !showing.again(&answer) {
                break answer?;
            }
        };
        parse(&answer)
    }

    async fn summary(&self, request: SummaryRequest) -> Result<String, ModelError> {
        let files = files::look_branch(&request, self.room()).await;
        let mut showing = self.sight.showing(&files);
        let answer = loop {
            let answer = self
                .post_with(Work::Summary, |extras, room| {
                    summary_body(&self.config, &request, &showing.files, extras, room)
                })
                .await;
            if !showing.again(&answer) {
                break answer?;
            }
        };
        if request.branch.is_some()
            && let Some(tokens) = tokens(&answer)
        {
            eprintln!("dotori: {}", cache_line(PROVIDER, &tokens));
        }
        parse_summary(&answer)
    }

    async fn task_answer(&self, request: TaskRequest) -> Result<String, ModelError> {
        parse_task(
            &self
                .post(Work::Task, task_body(&self.config, &request)?)
                .await?,
            request.tool.name.as_str(),
        )
    }

    async fn post(&self, work: Work, body: String) -> Result<String, ModelError> {
        let url = format!(
            "{}/chat/completions",
            self.config.base_url.trim_end_matches('/')
        );
        let answer = http::send(PROVIDER, self.retry, || {
            let builder = self
                .client
                .post(&url)
                .header("content-type", "application/json")
                .body(body.clone());
            match &self.config.api_key {
                Some(key) => builder.bearer_auth(key.expose()),
                None => builder,
            }
        })
        .await?;
        if let Some(meter) = &self.config.meter
            && let Some(tokens) = tokens(&answer)
        {
            meter.count(&self.config.model, work, tokens);
        }
        Ok(answer)
    }
}

impl Model for OpenAiCompatible {
    fn complete(&self, request: ModelRequest) -> BoxFuture<'_, Result<ModelReply, ModelError>> {
        Box::pin(self.call(request))
    }

    fn summarize(&self, request: SummaryRequest) -> BoxFuture<'_, Result<String, ModelError>> {
        Box::pin(self.summary(request))
    }

    fn task(&self, request: TaskRequest) -> BoxFuture<'_, Result<String, ModelError>> {
        Box::pin(self.task_answer(request))
    }

    fn room(&self) -> Room {
        OpenAiCompatible::room(self)
    }

    fn measure(&self) -> BoxFuture<'_, ()> {
        Box::pin(async {
            let base = self.config.base_url.trim_end_matches('/');
            let listing = self.authorized(self.client.get(format!("{base}/models")));
            let listed = http::fetch(listing)
                .await
                .ok()
                .and_then(|body| capacity::listed(&body, &self.config.model));
            let tokens = match listed {
                Some(tokens) => Some(tokens),
                None => {
                    let root = base.strip_suffix("/v1").unwrap_or(base);
                    let props = self.authorized(self.client.get(format!("{root}/props")));
                    http::fetch(props)
                        .await
                        .ok()
                        .and_then(|body| capacity::served(&body))
                }
            };
            if let Some(tokens) = tokens {
                self.capacity.hold(tokens);
            }
        })
    }

    fn cache(&self) -> Option<Duration> {
        self.caches.load(Ordering::Relaxed).then_some(CACHE)
    }

    fn check(&self) -> BoxFuture<'_, Result<(), CheckError>> {
        let url = format!("{}/models", self.config.base_url.trim_end_matches('/'));
        let request = self.client.get(url);
        let request = match &self.config.api_key {
            Some(key) => request.bearer_auth(key.expose()),
            None => request,
        };
        Box::pin(http::check(request))
    }
}

mod bodies;
mod replies;

use bodies::body;
use bodies::summary_body;
use bodies::task_body;
use replies::parse;
use replies::parse_summary;
use replies::parse_task;
use replies::shows_a_cache;
use replies::tokens;

#[cfg(test)]
#[path = "openai_compatible.test.rs"]
mod tests;
