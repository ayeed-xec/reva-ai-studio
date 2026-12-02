use anyhow::{Context, bail};
use studio_extension::fake_host::FakeHost;
use studio_extension::manifest::Manifest;
use studio_extension::token::Persona;
use tokio::process::Command;

const USAGE: &str = "Usage: studio-fake-host plugin.json [--port 8790] [--persona student] [-- command that starts the extension]";

struct Arguments {
    manifest: String,
    port: u16,
    persona: Persona,
    command: Vec<String>,
}

fn arguments() -> anyhow::Result<Arguments> {
    let mut raw = std::env::args().skip(1);
    let mut parsed = Arguments {
        manifest: String::new(),
        port: 8790,
        persona: Persona::Student,
        command: Vec::new(),
    };
    while let Some(argument) = raw.next() {
        match argument.as_str() {
            "--" => parsed.command = raw.by_ref().collect(),
            "--port" => parsed.port = raw.next().context(USAGE)?.parse().context(USAGE)?,
            "--persona" => {
                let persona = raw.next().context(USAGE)?;
                parsed.persona =
                    serde_json::from_value(serde_json::Value::String(persona)).context(USAGE)?;
            }
            _ if parsed.manifest.is_empty() => parsed.manifest = argument,
            _ => bail!(USAGE),
        }
    }
    if parsed.manifest.is_empty() {
        bail!(USAGE);
    }
    Ok(parsed)
}

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    let arguments = arguments()?;
    let text = std::fs::read_to_string(&arguments.manifest)
        .with_context(|| format!("could not read {}", arguments.manifest))?;
    let manifest: Manifest = serde_json::from_str(&text)
        .with_context(|| format!("{} is not a valid manifest", arguments.manifest))?;
    let host = FakeHost::start(manifest.clone(), arguments.port, arguments.persona).await?;
    let base = format!("{}/api/ext/{}", host.url(), manifest.id);
    println!(
        "Fake host on {} for {} at {}",
        host.url(),
        manifest.id,
        manifest.base_url
    );
    for route in &manifest.routes {
        println!("  {} {base}{}", route.method, route.path);
    }
    for page in &manifest.pages {
        println!("  page {base}{}", page.path);
    }
    for event in &manifest.events {
        println!(
            "  send {0}: curl -X POST -d '{{}}' {1}/fake/events/{0}",
            event.event,
            host.url()
        );
    }
    let Some((program, program_arguments)) = arguments.command.split_first() else {
        for (name, value) in host.environment() {
            println!("export {name}={value}");
        }
        println!("Start the extension with these variables. Press Ctrl-C to stop.");
        tokio::signal::ctrl_c().await?;
        return Ok(());
    };
    let mut child = Command::new(program)
        .args(program_arguments)
        .envs(host.environment())
        .kill_on_drop(true)
        .spawn()
        .with_context(|| format!("could not start {program}"))?;
    tokio::select! {
        status = child.wait() => {
            let status = status?;
            if !status.success() {
                bail!("{program} stopped with {status}");
            }
        }
        _ = tokio::signal::ctrl_c() => child.kill().await?,
    }
    Ok(())
}
