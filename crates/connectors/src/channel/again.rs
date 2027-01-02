//! Sending again what a chat service surely did not take: a connection that never opened, or a
//! send it turned down as too soon. What may have been taken is not sent twice, so a send that
//! went out and was never answered is left as it is.

use std::time::Duration;

use tokio::time;

const TRIES: usize = 5;
const FIRST_WAIT: Duration = Duration::from_secs(1);
const MOST_WAIT: Duration = Duration::from_secs(60);

/// Whether a failed send surely left nothing with the service.
pub(crate) trait NotTaken {
    /// How long to wait before the same is sent again, or `None` when it may not be sent again.
    fn again(&self, next: Duration) -> Option<Duration>;
}

/// Runs `send` until it goes through, fails for good, or has been tried enough.
pub(crate) async fn again<T, E: NotTaken, F: Future<Output = Result<T, E>>>(
    mut send: impl FnMut() -> F,
) -> Result<T, E> {
    let mut next = FIRST_WAIT;
    for _ in 1..TRIES {
        let error = match send().await {
            Ok(done) => return Ok(done),
            Err(error) => error,
        };
        let Some(wait) = error.again(next).filter(|wait| *wait <= MOST_WAIT) else {
            return Err(error);
        };
        time::sleep(wait).await;
        next *= 2;
    }
    send().await
}
