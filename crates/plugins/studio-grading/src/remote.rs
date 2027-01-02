use std::num::NonZeroU32;
use std::time::Duration;

use async_trait::async_trait;
use studio_ports::grading::{GradingError, GradingOutcome, GradingRun, GradingRunner};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpStream;

use crate::docker::{
    DRIVER, KERNEL_START_ALLOWANCE, LONGEST_REPORT, outcome, read_at_most, request, unavailable,
};

const CONNECT_LIMIT: Duration = Duration::from_secs(10);
const RUNS_AT_ONCE: NonZeroU32 = NonZeroU32::MIN.saturating_add(3);
const LONGEST_WAIT: Duration = Duration::from_secs(15 * 60);

pub struct RemoteRunner {
    address: String,
    at_once: NonZeroU32,
}

impl RemoteRunner {
    #[must_use]
    pub fn new(address: &str) -> Self {
        Self {
            address: address.to_owned(),
            at_once: RUNS_AT_ONCE,
        }
    }

    #[must_use]
    pub fn at_most(mut self, at_once: NonZeroU32) -> Self {
        self.at_once = at_once;
        self
    }
}

#[async_trait]
impl GradingRunner for RemoteRunner {
    fn at_once(&self) -> NonZeroU32 {
        self.at_once
    }

    async fn grade(&self, run: &GradingRun) -> Result<GradingOutcome, GradingError> {
        let message = serde_json::to_vec(&serde_json::json!({
            "driver": DRIVER,
            "request": request(run),
        }))
        .map_err(|error| unavailable("the request could not be encoded", &error))?;
        let broken = |error: std::io::Error| unavailable("the grading service failed", &error);
        let late = |_| GradingError::Unavailable("the grading service did not answer".to_owned());
        let mut service = tokio::time::timeout(CONNECT_LIMIT, TcpStream::connect(&self.address))
            .await
            .map_err(late)?
            .map_err(broken)?;
        tokio::time::timeout(LONGEST_WAIT, service.read_u8())
            .await
            .map_err(late)?
            .map_err(broken)?;
        let exchange = async {
            service.write_all(&message).await?;
            service.shutdown().await?;
            read_at_most(service, LONGEST_REPORT).await
        };
        let limit = run
            .time_limit
            .duration()
            .saturating_add(KERNEL_START_ALLOWANCE);
        let report = tokio::time::timeout(limit, exchange)
            .await
            .map_err(late)?
            .map_err(broken)?;
        outcome(&report)
    }
}

#[cfg(test)]
mod tests {
    use studio_ports::grading::TimeLimit;
    use tokio::net::TcpListener;

    use super::*;

    async fn answered_with(report: &'static [u8]) -> Result<GradingOutcome, GradingError> {
        let broken = |error: std::io::Error| unavailable("the test service failed", &error);
        let listener = TcpListener::bind("127.0.0.1:0").await.map_err(broken)?;
        let address = listener.local_addr().map_err(broken)?.to_string();
        let service = async move {
            let (mut connection, _) = listener.accept().await?;
            connection.write_all(b"\n").await?;
            let mut sent = Vec::new();
            connection.read_to_end(&mut sent).await?;
            connection.write_all(report).await?;
            Ok::<_, std::io::Error>(sent)
        };
        let run = GradingRun {
            notebook: b"{}".to_vec(),
            checks: b"def check_it(): pass".to_vec(),
            time_limit: TimeLimit::from_seconds(30)
                .map_err(|error| unavailable("time limit", &error))?,
        };
        let runner = RemoteRunner::new(&address);
        let (sent, graded) = tokio::join!(service, runner.grade(&run));
        let sent: serde_json::Value = serde_json::from_slice(&sent.map_err(broken)?)
            .map_err(|error| unavailable("the request", &error))?;
        assert_eq!(sent["request"]["time_limit"], 30);
        assert_eq!(sent["request"]["checks"], "def check_it(): pass");
        graded
    }

    #[tokio::test]
    async fn a_report_from_the_service_becomes_the_outcome() {
        let graded = answered_with(br#"{"outcome":"checked","executed":"{}","checks":[{"name":"it","points":2,"passed":true,"message":""}]}"#).await;
        assert!(matches!(
            graded,
            Ok(GradingOutcome::Checked { ref checks, .. }) if checks.len() == 1 && checks[0].points == 2
        ));
    }

    #[tokio::test]
    async fn an_empty_report_is_an_outage_and_not_a_score() {
        assert!(matches!(
            answered_with(b"").await,
            Err(GradingError::Unavailable(_))
        ));
    }
}
