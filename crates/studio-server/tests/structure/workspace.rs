use std::error::Error;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

use serde_json::Value;

use crate::lexer::Syntax;

const SKIPPED_DIRECTORIES: [&str; 6] = [".git", ".sqlx", "dist", "docs", "node_modules", "target"];

pub struct SourceFile {
    pub relative: String,
    pub text: String,
    pub syntax: Syntax,
}

pub fn root() -> Result<PathBuf, Box<dyn Error>> {
    Ok(Path::new(env!("CARGO_MANIFEST_DIR"))
        .ancestors()
        .nth(2)
        .ok_or("the server crate is not two levels below the workspace root")?
        .to_owned())
}

pub fn source_files() -> Result<Vec<SourceFile>, Box<dyn Error>> {
    let root = root()?;
    let mut files = Vec::new();
    collect(&root, &root, &mut files)?;
    Ok(files)
}

pub fn metadata() -> Result<Value, Box<dyn Error>> {
    let output = Command::new(env!("CARGO"))
        .args([
            "metadata",
            "--format-version",
            "1",
            "--no-deps",
            "--offline",
            "--manifest-path",
        ])
        .arg(root()?.join("Cargo.toml"))
        .output()?;
    if !output.status.success() {
        return Err(String::from_utf8_lossy(&output.stderr).into_owned().into());
    }
    Ok(serde_json::from_slice(&output.stdout)?)
}

fn collect(
    root: &Path,
    directory: &Path,
    files: &mut Vec<SourceFile>,
) -> Result<(), Box<dyn Error>> {
    for entry in fs::read_dir(directory)? {
        let path = entry?.path();
        let name = path
            .file_name()
            .and_then(|name| name.to_str())
            .unwrap_or_default();
        if path.is_dir() {
            if !SKIPPED_DIRECTORIES.contains(&name) {
                collect(root, &path, files)?;
            }
            continue;
        }
        let syntax = match path.extension().and_then(|extension| extension.to_str()) {
            Some("rs") => Syntax::Rust,
            Some("ts" | "tsx") => Syntax::TypeScript,
            _ => continue,
        };
        files.push(SourceFile {
            relative: path
                .strip_prefix(root)?
                .to_string_lossy()
                .replace('\\', "/"),
            text: fs::read_to_string(&path)?,
            syntax,
        });
    }
    Ok(())
}
