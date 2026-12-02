use std::future::Future;
use std::time::Duration;

const OUTBOUND_TIMEOUT: Duration = Duration::from_secs(10);

pub async fn answer<T, E>(
    call: impl Future<Output = Result<T, E>>,
    unavailable: impl FnOnce(String) -> E,
) -> Result<T, E> {
    tokio::time::timeout(OUTBOUND_TIMEOUT, call)
        .await
        .unwrap_or_else(|_| {
            Err(unavailable(format!(
                "no answer within {} seconds",
                OUTBOUND_TIMEOUT.as_secs()
            )))
        })
}
