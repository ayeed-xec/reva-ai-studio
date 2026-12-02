use serde_json::Value;

use crate::lexer::{Syntax, scan};

const RUSTDOC_CRATES: [&str; 2] = ["crates/studio-plugin/src/", "crates/studio-ports/src/"];
const PLUGIN_DIRECTORY: &str = "/crates/plugins/";
const TABLE_KEYWORDS: [&str; 5] = ["from", "join", "into", "update", "table"];
const NOT_TABLES: [&str; 6] = ["set", "only", "lateral", "if", "select", "exists"];
const SQL_FUNCTIONS: [&str; 13] = [
    "query",
    "query_as",
    "query_scalar",
    "query_unchecked",
    "query_as_unchecked",
    "query_scalar_unchecked",
    "query_with",
    "query_as_with",
    "query_scalar_with",
    "query_file",
    "query_file_as",
    "query_file_scalar",
    "raw_sql",
];

pub fn comment_lines(relative: &str, source: &str, syntax: Syntax) -> Vec<usize> {
    let rustdoc_allowed =
        syntax == Syntax::Rust && RUSTDOC_CRATES.iter().any(|dir| relative.starts_with(dir));
    scan(source, syntax)
        .comments
        .into_iter()
        .filter(|comment| !(comment.doc && rustdoc_allowed))
        .map(|comment| comment.line)
        .collect()
}

pub fn names_identifier(code: &str, identifier: &str) -> bool {
    word_starts(code, identifier).next().is_some()
}

pub fn runs_sql(code: &str) -> bool {
    SQL_FUNCTIONS.iter().any(|name| {
        word_starts(code, name).any(|start| {
            code[..start].ends_with("sqlx::")
                || code[start + name.len()..].trim_start().starts_with('!')
        })
    })
}

pub fn foreign_tables(plugin: &str, sql: &[String]) -> Vec<String> {
    let prefix = format!("{plugin}_");
    sql.iter()
        .flat_map(|statement| tables_named(statement))
        .filter(|table| !table.starts_with(&prefix))
        .collect()
}

pub fn plugin_dependencies(metadata: &Value) -> Vec<String> {
    let Some(packages) = metadata["packages"].as_array() else {
        return vec!["cargo metadata returned no packages".to_owned()];
    };
    packages
        .iter()
        .filter(|package| is_plugin_path(&package["manifest_path"]))
        .flat_map(|package| {
            let name = package["name"].as_str().unwrap_or_default().to_owned();
            package["dependencies"]
                .as_array()
                .into_iter()
                .flatten()
                .filter(|dependency| is_plugin_path(&dependency["path"]))
                .map(move |dependency| {
                    format!(
                        "{name} depends on {}",
                        dependency["name"].as_str().unwrap_or_default()
                    )
                })
        })
        .collect()
}

fn is_plugin_path(path: &Value) -> bool {
    path.as_str()
        .is_some_and(|path| path.contains(PLUGIN_DIRECTORY))
}

fn tables_named(statement: &str) -> Vec<String> {
    let lower = statement.to_lowercase();
    let words = words(&lower);
    words
        .windows(2)
        .filter_map(|pair| {
            let (_, keyword) = pair[0];
            let (end, name) = pair[1];
            let is_function = lower[end..].trim_start().starts_with('(');
            (TABLE_KEYWORDS.contains(&keyword) && !NOT_TABLES.contains(&name) && !is_function)
                .then(|| name.trim_start_matches("public.").to_owned())
        })
        .collect()
}

fn words(text: &str) -> Vec<(usize, &str)> {
    let is_word = |c: char| c.is_ascii_alphanumeric() || c == '_' || c == '.';
    let mut found = Vec::new();
    let mut start = None;
    for (index, c) in text.char_indices().chain([(text.len(), ' ')]) {
        match (start, is_word(c)) {
            (None, true) => start = Some(index),
            (Some(from), false) => {
                found.push((index, &text[from..index]));
                start = None;
            }
            _ => {}
        }
    }
    found
}

fn word_starts<'a>(code: &'a str, word: &'a str) -> impl Iterator<Item = usize> + 'a {
    let is_identifier = |c: char| c.is_alphanumeric() || c == '_';
    code.match_indices(word).filter_map(move |(start, _)| {
        let before = code[..start].chars().next_back();
        let after = code[start + word.len()..].chars().next();
        (!before.is_some_and(is_identifier) && !after.is_some_and(is_identifier)).then_some(start)
    })
}
