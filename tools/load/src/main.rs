#![forbid(unsafe_code)]

use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::sync::Arc;

use anyhow::{Context, bail};
use studio_load::accounts;
use studio_load::class;
use studio_load::host::Host;
use studio_load::report::Report;
use studio_load::scenario::Scenario;

#[tokio::main]
async fn main() -> anyhow::Result<ExitCode> {
    let mut arguments = std::env::args_os().skip(1).map(PathBuf::from);
    let (Some(scenario_path), Some(accounts_path), None) =
        (arguments.next(), arguments.next(), arguments.next())
    else {
        bail!("usage: studio-load <scenario.toml> <accounts.toml>");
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
