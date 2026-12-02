mod names;
mod operations;
mod schemas;

use std::env;
use std::error::Error;
use std::fs;
use std::path::PathBuf;

use serde_json::Value;

fn main() -> Result<(), Box<dyn Error>> {
    let document_path = PathBuf::from(env::var("CARGO_MANIFEST_DIR")?)
        .join("../../spec/plugin-protocol/host-api.openapi.json");
    println!("cargo:rerun-if-changed={}", document_path.display());
    let document: Value = serde_json::from_str(&fs::read_to_string(&document_path)?)?;
    let schemas = document
        .pointer("/components/schemas")
        .and_then(Value::as_object)
        .ok_or("host-api.openapi.json has no components.schemas")?;
    let code = schemas::render_schemas(schemas)? + &operations::render_operations(&document)?;
    fs::write(
        PathBuf::from(env::var("OUT_DIR")?).join("host_api.rs"),
        code,
    )?;
    Ok(())
}
