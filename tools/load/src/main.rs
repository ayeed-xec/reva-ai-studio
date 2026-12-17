#![forbid(unsafe_code)]

use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::sync::Arc;

use anyhow::{Context, bail};
use studio_load::accounts;
use studio_load::class;
use studio_load::drill::{self, DrillReport};
use studio_load::host::Host;
use studio_load::report::Report;
use studio_load::scenario::Scenario;

#[tokio::main]
async fn main() -> anyhow::Result<ExitCode> {
    let arguments: Vec<PathBuf> = std::env::args_os().skip(1).map(PathBuf::from).collect();
    if let Some(name) = arguments
        .first()
        .and_then(|first| first.to_str())
        .filter(|name| {
            matches!(
                *name,
                "lab-day" | "ai-crowd" | "booking-storm" | "agentic-ramp"
            )
        })
    {
        return run_drill(name, &arguments[1..]).await;
    }
    let mut arguments = arguments.into_iter();
    let (Some(scenario_path), Some(accounts_path), None) =
        (arguments.next(), arguments.next(), arguments.next())
    else {
        bail!(
            "usage: studio-load <scenario.toml> <accounts.toml>\n       studio-load lab-day|booking-storm <drill.toml> <students.toml> <staff.toml>\n       studio-load ai-crowd <drill.toml> <students.toml>\n       studio-load agentic-ramp <drill.toml> <token-file>"
        );
    };
    let scenario = Scenario::load(&scenario_path)?;
    let accounts = accounts::load(&accounts_path, scenario.class_size)?;
    let host = Arc::new(Host::new(&scenario.host)?);

    let plan = class::prepare(&host, &scenario, &accounts).await?;
    println!(
        "Starting a class of {} at {}: arrivals over {}, one question every {}, {} rounds",
        scenario.class_size,
        scenario.host,
        scenario.ramp_seconds,
        scenario.ask_every_seconds,
        scenario.rounds,
    );
    let samples = class::run(host, &scenario, accounts, &plan).await?;
    let report = Report::new(&scenario, &plan, &samples);
    print!("\n{report}");

    if let Some(path) = &scenario.report {
        write_report(path, &report)?;
    }
    Ok(if report.passed() {
        ExitCode::SUCCESS
    } else {
        ExitCode::FAILURE
    })
}

async fn run_ramp(rest: &[PathBuf]) -> anyhow::Result<ExitCode> {
    let [drill_path, token_path] = rest else {
        bail!("usage: studio-load agentic-ramp <drill.toml> <token-file>");
    };
    let config: drill::agentic::AgenticRamp = drill::load(drill_path)?;
    let bearer = drill::agentic::Bearer::read(token_path)?;
    let path = config.report.clone();
    println!(
        "Starting an agentic ramp at {}: steps of {:?} concurrent sessions, {} each",
        config.base_url, config.steps, config.step_seconds,
    );
    let report = drill::agentic::run(config, bearer).await?;
    save(path.as_deref(), &report)?;
    print!("\n{report}");
    Ok(if report.passed {
        ExitCode::SUCCESS
    } else {
        ExitCode::FAILURE
    })
}

async fn run_drill(name: &str, rest: &[PathBuf]) -> anyhow::Result<ExitCode> {
    if name == "agentic-ramp" {
        return run_ramp(rest).await;
    }
    let (Some(drill_path), Some(students_path)) = (rest.first(), rest.get(1)) else {
        bail!("usage: studio-load {name} <drill.toml> <students.toml> [<staff.toml>]");
    };
    let students = accounts::load_all(students_path)?;
    let staff = match rest.get(2) {
        Some(path) => accounts::load_all(path)?,
        None => Vec::new(),
    };
    let report: DrillReport = match name {
        "lab-day" => {
            let config: drill::lab_day::LabDay = drill::load(drill_path)?;
            let path = config.common.report.clone();
            let report = drill::lab_day::run(config, students, staff).await?;
            save(path.as_deref(), &report)?;
            report
        }
        "booking-storm" => {
            let config: drill::booking::BookingStorm = drill::load(drill_path)?;
            let path = config.common.report.clone();
            let report = drill::booking::run(config, students, staff).await?;
            save(path.as_deref(), &report)?;
            report
        }
        _ => {
            let config: drill::ai_crowd::AiCrowd = drill::load(drill_path)?;
            let path = config.common.report.clone();
            let report = drill::ai_crowd::run(config, students).await?;
            save(path.as_deref(), &report)?;
            report
        }
    };
    print!("\n{report}");
    Ok(if report.passed {
        ExitCode::SUCCESS
    } else {
        ExitCode::FAILURE
    })
}

fn save<T: serde::Serialize>(path: Option<&Path>, report: &T) -> anyhow::Result<()> {
    let Some(path) = path else {
        return Ok(());
    };
    if let Some(directory) = path
        .parent()
        .filter(|parent| !parent.as_os_str().is_empty())
    {
        std::fs::create_dir_all(directory)
            .with_context(|| format!("could not create {}", directory.display()))?;
    }
    let json = serde_json::to_vec_pretty(report).context("the report could not be encoded")?;
    std::fs::write(path, json).with_context(|| format!("could not write {}", path.display()))
}

fn write_report(path: &Path, report: &Report) -> anyhow::Result<()> {
    if let Some(directory) = path
        .parent()
        .filter(|parent| !parent.as_os_str().is_empty())
    {
        std::fs::create_dir_all(directory)
            .with_context(|| format!("could not create {}", directory.display()))?;
    }
    let json = serde_json::to_vec_pretty(report).context("the report could not be encoded")?;
    std::fs::write(path, json).with_context(|| format!("could not write {}", path.display()))
}
