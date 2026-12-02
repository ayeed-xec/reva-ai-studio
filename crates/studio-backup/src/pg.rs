use std::path::Path;
use std::process::Output;

use percent_encoding::percent_decode_str;
use tokio::process::Command;
use url::Url;

use crate::error::BackupError;

fn command(
    tool: &'static str,
    database_url: &str,
) -> Result<(Command, String, Option<String>), BackupError> {
    let mut url =
        Url::parse(database_url).map_err(|_| BackupError::DatabaseUrl(redact(database_url)))?;
    let password = url
        .password()
        .map(|raw| percent_decode_str(raw).decode_utf8_lossy().into_owned());
    url.set_password(None)
        .map_err(|()| BackupError::DatabaseUrl(redact(database_url)))?;
    Ok((Command::new(tool), url.into(), password))
}

fn redact(database_url: &str) -> String {
    match Url::parse(database_url) {
        Ok(mut url) => {
            let _ = url.set_password(None);
            url.into()
        }
        Err(_) => "the value given".to_owned(),
    }
}

async fn run(
    tool: &'static str,
    mut command: Command,
    password: Option<String>,
) -> Result<(), BackupError> {
    if let Some(password) = password {
        command.env("PGPASSWORD", password);
    }
    let output: Output = command.output().await.map_err(|error| {
        if error.kind() == std::io::ErrorKind::NotFound {
            BackupError::Tool {
                tool,
                detail: format!(
                    "{tool} was not found on PATH; install the PostgreSQL client tools or add their directory to PATH"
                ),
            }
        } else {
            BackupError::Tool {
                tool,
                detail: error.to_string(),
            }
        }
    })?;
    if output.status.success() {
        return Ok(());
    }
    Err(BackupError::Tool {
        tool,
        detail: String::from_utf8_lossy(&output.stderr).trim().to_owned(),
    })
}

pub async fn dump(database_url: &str, snapshot: &str, file: &Path) -> Result<(), BackupError> {
    let (mut command, url, password) = command("pg_dump", database_url)?;
    command
        .args(["--format=custom", "--no-owner", "--no-acl"])
        .arg(format!("--snapshot={snapshot}"))
        .arg(format!("--file={}", file.display()))
        .arg(url);
    run("pg_dump", command, password).await
}

pub async fn restore(database_url: &str, file: &Path) -> Result<(), BackupError> {
    let (mut command, url, password) = command("pg_restore", database_url)?;
    command
        .args(["--exit-on-error", "--no-owner", "--no-acl"])
        .arg(format!("--dbname={url}"))
        .arg(file);
    run("pg_restore", command, password).await
}
