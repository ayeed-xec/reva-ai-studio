use serde::{Deserialize, Serialize};
use serde_json::Value;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum CellKind {
    Markdown,
    Code,
    Raw,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Cell {
    pub kind: CellKind,
    pub source: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Notebook {
    pub cells: Vec<Cell>,
}

#[derive(Deserialize)]
struct Stored {
    nbformat: u32,
    cells: Vec<StoredCell>,
}

#[derive(Deserialize)]
struct StoredCell {
    cell_type: String,
    #[serde(default)]
    source: Value,
}

fn source_text(source: &Value) -> Option<String> {
    match source {
        Value::String(text) => Some(text.clone()),
        Value::Array(lines) => lines
            .iter()
            .map(Value::as_str)
            .collect::<Option<Vec<_>>>()
            .map(|lines| lines.concat()),
        Value::Null => Some(String::new()),
        _ => None,
    }
}

pub fn read(bytes: &[u8]) -> Result<Notebook, String> {
    let stored: Stored = serde_json::from_slice(bytes)
        .map_err(|error| format!("is not a Jupyter notebook ({error})"))?;
    if stored.nbformat != 4 {
        return Err(format!(
            "uses notebook format {}; save it with Jupyter 4 or later",
            stored.nbformat
        ));
    }
    stored
        .cells
        .iter()
        .map(|cell| {
            let kind = match cell.cell_type.as_str() {
                "markdown" => CellKind::Markdown,
                "code" => CellKind::Code,
                "raw" => CellKind::Raw,
                other => return Err(format!("has a cell of unknown type {other}")),
            };
            let source = source_text(&cell.source)
                .ok_or_else(|| "has a cell whose text cannot be read".to_owned())?;
            Ok(Cell { kind, source })
        })
        .collect::<Result<_, _>>()
        .map(|cells| Notebook { cells })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cells_keep_their_kind_and_joined_text() -> Result<(), String> {
        let notebook = read(
            br##"{"nbformat": 4, "nbformat_minor": 5, "metadata": {}, "cells": [
                {"cell_type": "markdown", "metadata": {}, "source": ["# Shapes\n", "Sort them."]},
                {"cell_type": "code", "metadata": {}, "source": "x = 1", "outputs": [], "execution_count": null}
            ]}"##,
        )?;

        assert_eq!(
            notebook.cells,
            [
                Cell {
                    kind: CellKind::Markdown,
                    source: "# Shapes\nSort them.".to_owned(),
                },
                Cell {
                    kind: CellKind::Code,
                    source: "x = 1".to_owned(),
                },
            ]
        );
        Ok(())
    }

    #[test]
    fn old_formats_and_other_json_are_refused() {
        assert!(read(br#"{"nbformat": 3, "cells": []}"#).is_err());
        assert!(read(br#"{"cells": "none"}"#).is_err());
        assert!(read(b"print('hi')").is_err());
    }
}
