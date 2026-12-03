#![forbid(unsafe_code)]

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    studio_extension::extension::run(notices::manifest()?, notices::router).await?;
    Ok(())
}
