#![forbid(unsafe_code)]

use anyhow::Context;
use time::UtcOffset;
use time::macros::format_description;

const OFFSET_VARIABLE: &str = "OFFICEHOURS_UTC_OFFSET";

fn local_offset() -> anyhow::Result<UtcOffset> {
    match std::env::var(OFFSET_VARIABLE) {
        Ok(text) => UtcOffset::parse(
            text.trim(),
            format_description!("[offset_hour sign:mandatory]:[offset_minute]"),
        )
        .with_context(|| format!("{OFFSET_VARIABLE} must look like +05:30")),
        Err(_) => Ok(UtcOffset::UTC),
    }
}

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    let offset = local_offset()?;
    studio_extension::extension::run(officehours::manifest()?, |extension| {
        officehours::router(extension, offset)
    })
    .await?;
    Ok(())
}
