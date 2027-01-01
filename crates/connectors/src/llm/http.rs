use std::error::Error;
use std::io;
use std::time::Duration;

use dotori_core::llm::CheckError;
use dotori_core::llm::Failure;
use dotori_core::llm::ModelError;
use reqwest::Client;
use reqwest::RequestBuilder;
use reqwest::StatusCode;
use reqwest::header::RETRY_AFTER;
use serde::Deserialize;

/// How long one request may take. Replies are not streamed, so a long reply waits this long.
pub(crate) const REQUEST_TIMEOUT: Duration = Duration::from_secs(600);

/// How often a request that failed for a passing reason is tried, and how long to wait between.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Retry {
    pub(crate) attempts: u32,
    pub(crate) first_wait: Duration,
    pub(crate) max_wait: Duration,
}

const BODY_SHOWN: usize = 300;

pub(crate) const RETRY: Retry = Retry {
    attempts: 3,
    first_wait: Duration::from_secs(1),
    max_wait: Duration::from_secs(60),
};

#[derive(Deserialize)]
struct ErrorBody {
    error: ErrorDetail,
}

#[derive(Deserialize)]
struct ErrorDetail {
    #[serde(rename = "type")]
    kind: Option<String>,
    message: Option<String>,
    param: Option<String>,
}

pub(crate) fn client() -> Result<Client, String> {
    dotori_http::client()
        .timeout(REQUEST_TIMEOUT)
        .build()
        .map_err(|error| chain(&error))
}

/// Sends the request and returns the body of a success. It is sent again after an overload, a
/// server error or a lost connection, also one lost in the middle of the answer: an answer is
/// only used once it is whole, so nothing of a cut one was shown or run. It is not sent again
/// once [`REQUEST_TIMEOUT`] is up.
pub(crate) async fn send(
    provider: &str,
    retry: Retry,
    request: impl Fn() -> RequestBuilder,
) -> Result<String, ModelError> {
    let mut wait = retry.first_wait;
    let mut attempt = 1;
    loop {
        let failure = match request().send().await {
            Ok(response) => {
                let status = response.status();
                let retry_after = response
                    .headers()
                    .get(RETRY_AFTER)
                    .and_then(|value| value.to_str().ok())
                    .and_then(|value| value.parse::<u64>().ok())
                    .map(Duration::from_secs);
                match response.text().await {
                    Ok(body) if status.is_success() => return Ok(body),
                    Ok(body) => {
                        let detail = status_detail(provider, status, &body);
                        if !passing(status) {
                            return Err(ModelError {
                                failure: refused(status),
                                detail,
                            });
                        }
                        (Failure::Busy, detail, retry_after)
                    }
                    Err(error) => (
                        Failure::Unreachable,
                        lost(&error, format!("{provider} reply cut off"))?,
                        retry_after,
                    ),
                }
            }
            Err(error) if error.is_connect() => (
                Failure::Unreachable,
                format!("{provider} unreachable: {}", chain(&error)),
                None,
            ),
            Err(error) => (
                Failure::Unreachable,
                lost(&error, format!("{provider} request failed"))?,
                None,
            ),
        };
        if attempt >= retry.attempts {
            return Err(ModelError {
                failure: failure.0,
                detail: format!("{} after {attempt} attempts", failure.1),
            });
        }
        tokio::time::sleep(failure.2.unwrap_or(wait).min(retry.max_wait)).await;
        wait = (wait * 2).min(retry.max_wait);
        attempt += 1;
    }
}

fn lost(error: &reqwest::Error, what: String) -> Result<String, ModelError> {
    let detail = format!("{what}: {}", chain(error));
    let time_is_up = error.is_timeout() && !system_gave_up(error);
    if error.is_builder() || time_is_up {
        return Err(ModelError {
            failure: Failure::Unreachable,
            detail,
        });
    }
    Ok(detail)
}

fn system_gave_up(error: &(dyn Error + 'static)) -> bool {
    std::iter::successors(Some(error), |error| (*error).source())
        .filter_map(|error| error.downcast_ref::<io::Error>())
        .any(|error| error.kind() == io::ErrorKind::TimedOut)
}

const ANSWERED: &str = " answered ";
const CHECK_TIMEOUT: Duration = Duration::from_secs(15);

/// Sends `request` once to see whether the provider answers and takes the key. Only a refused key
/// and an address that does not answer fail; anything else, such as a busy provider or a server
/// that does not list its models, passes.
pub(crate) async fn check(request: RequestBuilder) -> Result<(), CheckError> {
    match request.timeout(CHECK_TIMEOUT).send().await {
        Ok(response)
            if matches!(
                response.status(),
                StatusCode::UNAUTHORIZED | StatusCode::FORBIDDEN
            ) =>
        {
            Err(CheckError::KeyRefused)
        }
        Ok(_) => Ok(()),
        Err(error) if error.is_connect() || error.is_timeout() => Err(CheckError::NoAnswer),
        Err(_) => Ok(()),
    }
}

/// Sends `request` once and gives back the body of a successful answer. A refused key and an
/// address that does not answer fail as in `check`; any other failure answers `NoAnswer`.
pub(crate) async fn fetch(request: RequestBuilder) -> Result<String, CheckError> {
    match request.timeout(CHECK_TIMEOUT).send().await {
        Ok(response)
            if matches!(
                response.status(),
                StatusCode::UNAUTHORIZED | StatusCode::FORBIDDEN
            ) =>
        {
            Err(CheckError::KeyRefused)
        }
        Ok(response) if response.status().is_success() => {
            response.text().await.map_err(|_| CheckError::NoAnswer)
        }
        Ok(_) | Err(_) => Err(CheckError::NoAnswer),
    }
}

fn refused(status: StatusCode) -> Failure {
    match status.as_u16() {
        401 | 403 => Failure::Key,
        404 => Failure::Missing,
        _ => Failure::Other,
    }
}

fn passing(status: StatusCode) -> bool {
    matches!(status.as_u16(), 408 | 409 | 429 | 500..=599)
}

/// Whether `error` says that the provider was too busy for any request, not that something in this
/// one broke it.
pub(crate) fn overloaded(error: &ModelError) -> bool {
    let status = error
        .detail
        .split_once(ANSWERED)
        .and_then(|(_, rest)| rest.get(..3));
    error.failure == Failure::Busy && !matches!(status, Some("500" | "501"))
}

fn status_detail(provider: &str, status: StatusCode, body: &str) -> String {
    match serde_json::from_str::<ErrorBody>(body) {
        Ok(ErrorBody { error }) => {
            let param = error.param.map(|param| format!("(param `{param}`)"));
            let said: Vec<String> = [error.kind, error.message, param]
                .into_iter()
                .flatten()
                .filter(|part| !part.is_empty())
                .collect();
            format!("{provider}{ANSWERED}{status}: {}", said.join(" "))
                .trim_end()
                .to_owned()
        }
        Err(_) => {
            let body: String = body.trim().chars().take(BODY_SHOWN).collect();
            format!("{provider}{ANSWERED}{status}: {body}")
        }
    }
}

fn chain(error: &dyn Error) -> String {
    let mut text = error.to_string();
    let mut source = error.source();
    while let Some(cause) = source {
        text.push_str(&format!(": {cause}"));
        source = cause.source();
    }
    text
}

#[cfg(test)]
#[path = "http.test.rs"]
mod tests;
