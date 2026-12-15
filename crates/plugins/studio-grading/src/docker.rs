use std::borrow::Cow;
use std::process::{ExitStatus, Stdio};
use std::time::Duration;

use async_trait::async_trait;
use serde::{Deserialize, Serialize};
use studio_ports::grading::{CheckResult, GradingError, GradingOutcome, GradingRun, GradingRunner};
use studio_ports::value::InvalidValue;
use tokio::io::{AsyncRead, AsyncReadExt, AsyncWriteExt};
use tokio::process::{Child, Command};
use uuid::Uuid;

pub(crate) const DRIVER: &str = include_str!("grade.py");
pub(crate) const KERNEL_START_ALLOWANCE: Duration = Duration::from_secs(60);
const REMOVE_TIMEOUT: Duration = Duration::from_secs(15);
pub(crate) const LONGEST_REPORT: u64 = 64 * 1024 * 1024;
const LONGEST_ERROR: u64 = 16 * 1024;
const KILLED: i32 = 137;
const LONGEST_IMAGE_NAME: usize = 255;

pub struct DockerRunner {
    image: String,
}

#[derive(Serialize)]
pub(crate) struct Request<'a> {
    notebook: Cow<'a, str>,
    checks: Cow<'a, str>,
    time_limit: u32,
}

#[derive(Deserialize)]
#[serde(tag = "outcome", rename_all = "snake_case")]
enum Report {
    Checked {
        executed: String,
        checks: Vec<ReportedCheck>,
    },
    TimedOut {
        executed: Option<String>,
    },
    Stopped {
        executed: Option<String>,
        reason: String,
    },
}

#[derive(Deserialize)]
struct ReportedCheck {
    name: String,
    points: u32,
    passed: bool,
    message: String,
}

struct Exit {
    status: ExitStatus,
    report: Vec<u8>,
    errors: Vec<u8>,
}

impl DockerRunner {
    pub fn new(image: &str) -> Result<Self, InvalidValue> {
        let well_formed = !image.is_empty()
            && image.len() <= LONGEST_IMAGE_NAME
            && !image.starts_with('-')
            && image.bytes().all(|byte| {
                byte.is_ascii_lowercase()
                    || byte.is_ascii_digit()
                    || matches!(byte, b'.' | b'_' | b'-' | b'/' | b':' | b'@')
            });
        if !well_formed {
            return Err(InvalidValue::new(
                "grading image",
                image,
                "it must be a Docker image reference such as registry.example.org/notebook:2026.1",
            ));
        }
        Ok(Self {
            image: image.to_owned(),
        })
    }

    fn arguments<'a>(&'a self, name: &'a str) -> [&'a str; 30] {
        [
            "run",
            "--rm",
            "--interactive",
            "--name",
            name,
            "--network",
            "none",
            "--read-only",
            "--tmpfs",
            "/tmp:rw,size=256m,mode=1777",
            "--memory",
            "1g",
            "--memory-swap",
            "1g",
            "--cpus",
            "1",
            "--pids-limit",
            "256",
            "--cap-drop",
            "ALL",
            "--security-opt",
            "no-new-privileges",
            "--user",
            "65534:65534",
            "--env",
            "HOME=/tmp",
            &self.image,
            "python3",
            "-c",
            DRIVER,
        ]
    }

    async fn remove(name: &str) {
        let removed = tokio::time::timeout(
            REMOVE_TIMEOUT,
            Command::new("docker")
                .args(["rm", "--force", name])
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .status(),
        )
        .await;
        if !matches!(removed, Ok(Ok(status)) if status.success()) {
            tracing::warn!(
                container = name,
                "a timed-out grading container could not be removed"
            );
        }
    }
}

#[async_trait]
impl GradingRunner for DockerRunner {
    async fn grade(&self, run: &GradingRun) -> Result<GradingOutcome, GradingError> {
        let request = serde_json::to_vec(&request(run))
            .map_err(|error| unavailable("the request could not be encoded", &error))?;
        let name = format!("studio-grading-{}", Uuid::new_v4().simple());
        let child = Command::new("docker")
            .args(self.arguments(&name))
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .kill_on_drop(true)
            .spawn()
            .map_err(|error| unavailable("docker could not be started", &error))?;
        let backstop = run
            .time_limit
            .duration()
            .saturating_add(KERNEL_START_ALLOWANCE);
        if let Ok(exit) = tokio::time::timeout(backstop, exchange(child, request)).await {
            interpret(&exit?)
        } else {
            Self::remove(&name).await;
            Ok(GradingOutcome::TimedOut { executed: None })
        }
    }
}

pub(crate) fn request(run: &GradingRun) -> Request<'_> {
    Request {
        notebook: String::from_utf8_lossy(&run.notebook),
        checks: String::from_utf8_lossy(&run.checks),
        time_limit: run.time_limit.seconds(),
    }
}

pub(crate) fn unavailable(what: &str, error: &dyn std::fmt::Display) -> GradingError {
    GradingError::Unavailable(format!("{what}: {error}"))
}

async fn exchange(mut child: Child, request: Vec<u8>) -> Result<Exit, GradingError> {
    let detached =
        || GradingError::Unavailable("docker's standard streams were not connected".to_owned());
    let mut input = child.stdin.take().ok_or_else(detached)?;
    let output = child.stdout.take().ok_or_else(detached)?;
    let errors = child.stderr.take().ok_or_else(detached)?;
    let write = async move {
        input.write_all(&request).await?;
        input.shutdown().await
    };
    let (written, report, errors) = tokio::join!(
        write,
        read_at_most(output, LONGEST_REPORT),
        read_at_most(errors, LONGEST_ERROR)
    );
    let status = child.wait().await;
    let broken = |error: std::io::Error| unavailable("docker could not be read", &error);
    written.map_err(broken)?;
    Ok(Exit {
        status: status.map_err(broken)?,
        report: report.map_err(broken)?,
        errors: errors.map_err(broken)?,
    })
}

pub(crate) async fn read_at_most(
    stream: impl AsyncRead + Unpin,
    limit: u64,
) -> std::io::Result<Vec<u8>> {
    let mut bytes = Vec::new();
    stream.take(limit).read_to_end(&mut bytes).await?;
    Ok(bytes)
}

fn interpret(exit: &Exit) -> Result<GradingOutcome, GradingError> {
    if exit.status.code() == Some(KILLED) {
        return Ok(GradingOutcome::Stopped {
            executed: None,
            reason: "The notebook used more than the 1 GB of memory a grading run may use and was stopped. Use less memory, then submit again.".to_owned(),
        });
    }
    if !exit.status.success() {
        return Err(GradingError::Unavailable(format!(
            "the grading container ended with {}: {}",
            exit.status,
            String::from_utf8_lossy(&exit.errors).trim()
        )));
    }
    outcome(&exit.report)
}

pub(crate) fn outcome(report: &[u8]) -> Result<GradingOutcome, GradingError> {
    let report: Report = serde_json::from_slice(report)
        .map_err(|error| unavailable("the grading container's report could not be read", &error))?;
    Ok(match report {
        Report::Checked { executed, checks } => GradingOutcome::Checked {
            executed: executed.into_bytes(),
            checks: checks
                .into_iter()
                .map(|check| CheckResult {
                    name: check.name,
                    points: check.points,
                    passed: check.passed,
                    message: check.message,
                })
                .collect(),
        },
        Report::TimedOut { executed } => GradingOutcome::TimedOut {
            executed: executed.map(String::into_bytes),
        },
        Report::Stopped { executed, reason } => GradingOutcome::Stopped {
            executed: executed.map(String::into_bytes),
            reason,
        },
    })
}
