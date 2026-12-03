use serde::Serialize;
use serde_json::Value;

use crate::error::NotebookError;

const IMAGES: [&str; 3] = ["image/png", "image/jpeg", "image/gif"];
const HIDDEN_OUTPUT: &str = "This output shows only inside the notebook.";
const IMAGE_LINE: &str = "(an image)";

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum CellKind {
    Code,
    Markdown,
    Raw,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum OutputKind {
    Text,
    Error,
    Image,
    Other,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub(crate) struct Output {
    pub kind: OutputKind,
    pub text: String,
    pub media_type: Option<String>,
    pub data: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub(crate) struct Cell {
    pub kind: CellKind,
    pub source: String,
    pub execution_count: Option<u32>,
    pub outputs: Vec<Output>,
}

impl Cell {
    pub(crate) fn output_text(&self) -> String {
        self.outputs
            .iter()
            .map(|output| match output.kind {
                OutputKind::Text | OutputKind::Error => output.text.trim_end_matches('\n'),
                OutputKind::Image => IMAGE_LINE,
                OutputKind::Other => HIDDEN_OUTPUT,
            })
            .collect::<Vec<_>>()
            .join("\n")
    }
}

pub(crate) fn cells(text: &str) -> Result<Vec<Cell>, NotebookError> {
    let notebook: Value = serde_json::from_str(text).map_err(|_| NotebookError::NotANotebook)?;
    Ok(notebook
        .get("cells")
        .and_then(Value::as_array)
        .ok_or(NotebookError::NotANotebook)?
        .iter()
        .map(cell)
        .collect())
}

fn cell(value: &Value) -> Cell {
    Cell {
        kind: match value.get("cell_type").and_then(Value::as_str) {
            Some("code") => CellKind::Code,
            Some("markdown") => CellKind::Markdown,
            _ => CellKind::Raw,
        },
        source: joined(value.get("source")),
        execution_count: value
            .get("execution_count")
            .and_then(Value::as_u64)
            .and_then(|count| u32::try_from(count).ok()),
        outputs: value
            .get("outputs")
            .and_then(Value::as_array)
            .map(|outputs| outputs.iter().map(output).collect())
            .unwrap_or_default(),
    }
}

fn joined(value: Option<&Value>) -> String {
    match value {
        Some(Value::String(text)) => text.clone(),
        Some(Value::Array(parts)) => parts.iter().filter_map(Value::as_str).collect(),
        _ => String::new(),
    }
}

fn written(kind: OutputKind, text: String) -> Output {
    Output {
        kind,
        text,
        media_type: None,
        data: None,
    }
}

fn output(value: &Value) -> Output {
    match value.get("output_type").and_then(Value::as_str) {
        Some("stream") => written(OutputKind::Text, without_colour(&joined(value.get("text")))),
        Some("error") => written(OutputKind::Error, error_text(value)),
        Some("execute_result" | "display_data") => rich(value.get("data")),
        _ => written(OutputKind::Other, HIDDEN_OUTPUT.to_owned()),
    }
}

fn error_text(value: &Value) -> String {
    let traceback: Vec<&str> = value
        .get("traceback")
        .and_then(Value::as_array)
        .map(|lines| lines.iter().filter_map(Value::as_str).collect())
        .unwrap_or_default();
    if traceback.is_empty() {
        let field = |name: &str| value.get(name).and_then(Value::as_str).unwrap_or_default();
        format!("{}: {}", field("ename"), field("evalue"))
    } else {
        without_colour(&traceback.join("\n"))
    }
}

fn rich(data: Option<&Value>) -> Output {
    let Some(data) = data else {
        return written(OutputKind::Other, HIDDEN_OUTPUT.to_owned());
    };
    for media_type in IMAGES {
        if let Some(image) = data.get(media_type) {
            return Output {
                kind: OutputKind::Image,
                text: String::new(),
                media_type: Some(media_type.to_owned()),
                data: Some(joined(Some(image)).split_whitespace().collect()),
            };
        }
    }
    match data.get("text/plain") {
        Some(plain) => written(OutputKind::Text, without_colour(&joined(Some(plain)))),
        None => written(OutputKind::Other, HIDDEN_OUTPUT.to_owned()),
    }
}

fn without_colour(text: &str) -> String {
    let mut plain = String::with_capacity(text.len());
    let mut characters = text.chars();
    while let Some(character) = characters.next() {
        if character == '\u{1b}' {
            if characters.next() == Some('[') {
                for code in characters.by_ref() {
                    if code.is_ascii_alphabetic() {
                        break;
                    }
                }
            }
            continue;
        }
        plain.push(character);
    }
    plain
}

#[cfg(test)]
mod tests {
    use super::{CellKind, OutputKind, cells};
    use crate::error::NotebookError;

    #[test]
    fn reads_cells_with_text_errors_and_images() -> Result<(), NotebookError> {
        let notebook = r##"{
            "nbformat": 4,
            "cells": [
                {"cell_type": "markdown", "source": ["# Arrays\n", "with NumPy"]},
                {"cell_type": "code", "execution_count": 3, "source": "print(1)",
                 "outputs": [
                    {"output_type": "stream", "name": "stdout", "text": ["1\n"]},
                    {"output_type": "error", "ename": "ValueError", "evalue": "bad",
                     "traceback": ["\u001b[0;31mValueError\u001b[0m: bad"]},
                    {"output_type": "display_data", "data": {"image/png": "iVBOR\nw0K", "text/plain": "<Figure>"}},
                    {"output_type": "execute_result", "data": {"text/html": "<b>x</b>"}}
                 ]}
            ]
        }"##;
        let read = cells(notebook)?;
        assert_eq!(read.len(), 2);
        assert_eq!(read[0].kind, CellKind::Markdown);
        assert_eq!(read[0].source, "# Arrays\nwith NumPy");
        assert_eq!(read[1].execution_count, Some(3));
        let kinds: Vec<OutputKind> = read[1].outputs.iter().map(|output| output.kind).collect();
        assert_eq!(
            kinds,
            [
                OutputKind::Text,
                OutputKind::Error,
                OutputKind::Image,
                OutputKind::Other
            ]
        );
        assert_eq!(read[1].outputs[1].text, "ValueError: bad");
        assert_eq!(read[1].outputs[2].data.as_deref(), Some("iVBORw0K"));
        assert_eq!(
            read[1].output_text(),
            "1\nValueError: bad\n(an image)\nThis output shows only inside the notebook."
        );
        Ok(())
    }

    #[test]
    fn refuses_files_that_are_not_notebooks() {
        assert!(matches!(
            cells("not json"),
            Err(NotebookError::NotANotebook)
        ));
        assert!(matches!(
            cells(r#"{"cells": 3}"#),
            Err(NotebookError::NotANotebook)
        ));
    }
}
