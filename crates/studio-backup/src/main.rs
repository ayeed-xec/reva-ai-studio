#![forbid(unsafe_code)]

mod backup;
mod config;
mod copy;
mod error;
mod manifest;
mod pg;
mod record;
mod restore;
mod store;

use std::collections::BTreeMap;
use std::num::NonZeroUsize;
use std::path::PathBuf;
use std::process::ExitCode;

use error::BackupError;
use restore::Targets;

const USAGE: &str = "Usage:
  studio-backup backup --config <studio.toml> --out <dir> [--secrets <dir>] [--keep <count>] [--copy-to <dir>]
  studio-backup restore --archive <file> --database-url <url> --blobs <dir> [--config-dir <dir>] [--secrets-dir <dir>]
  studio-backup verify --archive <file> --database-url <url>";

enum Command {
    Backup {
        config: PathBuf,
        out: PathBuf,
        secrets: Option<PathBuf>,
        keep: Option<NonZeroUsize>,
        copy_to: Option<PathBuf>,
    },
    Restore {
        archive: PathBuf,
        database_url: String,
        targets: Targets,
    },
    Verify {
        archive: PathBuf,
        database_url: String,
    },
}

fn usage(problem: &str) -> BackupError {
    BackupError::Usage(format!("{problem}\n{USAGE}"))
}

fn flags(args: &[String], allowed: &[&str]) -> Result<BTreeMap<String, String>, BackupError> {
    let mut found = BTreeMap::new();
    let mut remaining = args.iter();
    while let Some(flag) = remaining.next() {
        let name = flag
            .strip_prefix("--")
            .filter(|name| allowed.contains(name))
            .ok_or_else(|| usage(&format!("{flag} is not an option here.")))?;
        let value = remaining
            .next()
            .ok_or_else(|| usage(&format!("{flag} needs a value.")))?;
        if found.insert(name.to_owned(), value.clone()).is_some() {
            return Err(usage(&format!("{flag} is given twice.")));
        }
    }
    Ok(found)
}

fn required(found: &mut BTreeMap<String, String>, name: &str) -> Result<String, BackupError> {
    found
        .remove(name)
        .ok_or_else(|| usage(&format!("--{name} is required.")))
}

fn parse(args: &[String]) -> Result<Command, BackupError> {
    let Some((command, rest)) = args.split_first() else {
        return Err(usage("Say what to do."));
    };
    match command.as_str() {
        "backup" => {
            let mut found = flags(rest, &["config", "out", "secrets", "keep", "copy-to"])?;
            let keep = found
                .remove("keep")
                .map(|text| {
                    text.parse::<NonZeroUsize>()
                        .map_err(|_| usage("--keep must be a whole number of at least 1."))
                })
                .transpose()?;
            Ok(Command::Backup {
                config: required(&mut found, "config")?.into(),
                out: required(&mut found, "out")?.into(),
                secrets: found.remove("secrets").map(PathBuf::from),
                keep,
                copy_to: found.remove("copy-to").map(PathBuf::from),
            })
        }
        "restore" => {
            let mut found = flags(
                rest,
                &[
                    "archive",
                    "database-url",
                    "blobs",
                    "config-dir",
                    "secrets-dir",
                ],
            )?;
            Ok(Command::Restore {
                archive: required(&mut found, "archive")?.into(),
                database_url: required(&mut found, "database-url")?,
                targets: Targets {
                    blobs: required(&mut found, "blobs")?.into(),
                    config_dir: found.remove("config-dir").map(PathBuf::from),
                    secrets_dir: found.remove("secrets-dir").map(PathBuf::from),
                },
            })
        }
        "verify" => {
            let mut found = flags(rest, &["archive", "database-url"])?;
            Ok(Command::Verify {
                archive: required(&mut found, "archive")?.into(),
                database_url: required(&mut found, "database-url")?,
            })
        }
        other => Err(usage(&format!("{other} is not a command."))),
    }
}

async fn run(args: &[String]) -> Result<String, BackupError> {
    match parse(args)? {
        Command::Backup {
            config,
            out,
            secrets,
            keep,
            copy_to,
        } => {
            let archive =
                backup::backup(&config, &out, secrets.as_deref(), keep, copy_to.as_deref()).await?;
            Ok(archive.display().to_string())
        }
        Command::Restore {
            archive,
            database_url,
            targets,
        } => restore::restore(&archive, &database_url, &targets).await,
        Command::Verify {
            archive,
            database_url,
        } => restore::verify(&archive, &database_url).await,
    }
}

#[tokio::main]
async fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    match run(&args).await {
        Ok(message) => {
            println!("{message}");
            ExitCode::SUCCESS
        }
        Err(error) => {
            eprintln!("studio-backup: {error}");
            ExitCode::FAILURE
        }
    }
}
