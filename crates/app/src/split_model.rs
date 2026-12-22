use std::sync::Arc;
use std::sync::atomic::AtomicBool;
use std::sync::atomic::Ordering;
use std::time::Duration;

use dotori_core::BoxFuture;
use dotori_core::carried::Room;
use dotori_core::llm::CheckError;
use dotori_core::llm::Failure;
use dotori_core::llm::Model;
use dotori_core::llm::ModelError;
use dotori_core::llm::ModelReply;
use dotori_core::llm::ModelRequest;
use dotori_core::llm::SummaryRequest;
use dotori_core::llm::TaskRequest;

/// Two models behind one: the `chat` model replies in the conversation, and the `summary` model
/// does the work that goes on behind it: tasks, and summaries that cannot read the chat model's
/// cache. A summary that can stays with the chat model, since reading its cache costs less than
/// sending the whole conversation to any other model. While the provider has no summary model,
/// its work goes to the chat model. Everything about the
/// conversation itself, such as its room and how long its cache lasts, is the chat model's.
pub(crate) struct Split {
    chat: Arc<dyn Model>,
    summary: Arc<dyn Model>,
    told_missing: AtomicBool,
}

impl Split {
    pub(crate) fn new(chat: Arc<dyn Model>, summary: Arc<dyn Model>) -> Self {
        Self {
            chat,
            summary,
            told_missing: AtomicBool::new(false),
        }
    }

    fn missing(&self, error: &ModelError) -> bool {
        let missing = error.failure == Failure::Missing;
        if missing && !self.told_missing.swap(true, Ordering::Relaxed) {
            eprintln!(
                "dotori: the summary model is not there, so the chat model does its work: {}",
                error.detail
            );
        }
        missing
    }
}

impl Model for Split {
    fn complete(&self, request: ModelRequest) -> BoxFuture<'_, Result<ModelReply, ModelError>> {
        self.chat.complete(request)
    }

    fn summarize(&self, request: SummaryRequest) -> BoxFuture<'_, Result<String, ModelError>> {
        if request.branch.is_some() {
            return self.chat.summarize(request);
        }
        Box::pin(async move {
            match self.summary.summarize(request.clone()).await {
                Err(error) if self.missing(&error) => self.chat.summarize(request).await,
                said => said,
            }
        })
    }

    fn task(&self, request: TaskRequest) -> BoxFuture<'_, Result<String, ModelError>> {
        Box::pin(async move {
            match self.summary.task(request.clone()).await {
                Err(error) if self.missing(&error) => self.chat.task(request).await,
                said => said,
            }
        })
    }

    fn restarts_when_dropped(&self) -> bool {
        self.chat.restarts_when_dropped()
    }

    fn room(&self) -> Room {
        self.chat.room()
    }

    fn cache(&self) -> Option<Duration> {
        self.chat.cache()
    }

    fn check(&self) -> BoxFuture<'_, Result<(), CheckError>> {
        self.chat.check()
    }

    fn measure(&self) -> BoxFuture<'_, ()> {
        Box::pin(async {
            tokio::join!(self.chat.measure(), self.summary.measure());
        })
    }
}

#[cfg(test)]
#[path = "split_model.test.rs"]
mod tests;
