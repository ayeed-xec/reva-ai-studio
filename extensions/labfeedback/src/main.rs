#![forbid(unsafe_code)]

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    studio_extension::extension::run(labfeedback::manifest()?, labfeedback::router).await?;
    Ok(())
}
