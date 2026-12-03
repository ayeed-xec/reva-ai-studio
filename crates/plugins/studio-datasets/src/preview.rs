use std::collections::BTreeSet;
use std::fs::File;
use std::io::{self, BufRead, BufReader, Read};
use std::path::Path;

use serde::Serialize;
use serde_json::Value;

use crate::files::StoredFile;

const ROWS: usize = 20;
const IMAGES: usize = 6;
const LISTED_FILES: usize = 100;
const CELL_CHARS: usize = 120;
const READ_LIMIT: u64 = 2 * 1_024 * 1_024;
const IMAGE_EXTENSIONS: [&str; 5] = ["png", "jpg", "jpeg", "gif", "webp"];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Format {
    Csv,
    Jsonl,
    Parquet,
    Images,
    Text,
    Files,
}

impl Format {
    pub(crate) fn as_str(self) -> &'static str {
        match self {
            Self::Csv => "csv",
            Self::Jsonl => "jsonl",
            Self::Parquet => "parquet",
            Self::Images => "images",
            Self::Text => "text",
            Self::Files => "files",
        }
    }

    pub(crate) fn parse(text: &str) -> Self {
        match text {
            "csv" => Self::Csv,
            "jsonl" => Self::Jsonl,
            "parquet" => Self::Parquet,
            "images" => Self::Images,
            "text" => Self::Text,
            _ => Self::Files,
        }
    }

    fn of_file(path: &str) -> Self {
        match extension(path).as_deref() {
            Some("csv") => Self::Csv,
            Some("jsonl" | "ndjson") => Self::Jsonl,
            Some("parquet") => Self::Parquet,
            Some(other) if IMAGE_EXTENSIONS.contains(&other) => Self::Images,
            Some("txt" | "md" | "json") => Self::Text,
            _ => Self::Files,
        }
    }
}

pub(crate) fn extension(path: &str) -> Option<String> {
    path.rsplit_once('.')
        .map(|(_, extension)| extension.to_ascii_lowercase())
}

pub(crate) fn is_image(path: &str) -> bool {
    extension(path).is_some_and(|extension| IMAGE_EXTENSIONS.contains(&extension.as_str()))
}

pub(crate) fn image_type(path: &str) -> Option<&'static str> {
    match extension(path)?.as_str() {
        "png" => Some("image/png"),
        "jpg" | "jpeg" => Some("image/jpeg"),
        "gif" => Some("image/gif"),
        "webp" => Some("image/webp"),
        _ => None,
    }
}

pub(crate) fn format_of(files: &[StoredFile]) -> Format {
    let formats: BTreeSet<&'static str> = files
        .iter()
        .map(|file| Format::of_file(&file.path).as_str())
        .collect();
    match formats.into_iter().collect::<Vec<_>>().as_slice() {
        [only] => Format::parse(only),
        _ => Format::Files,
    }
}

#[derive(Debug, Serialize, PartialEq, Eq)]
pub(crate) struct Preview {
    pub(crate) format: &'static str,
    pub(crate) files: Vec<FileView>,
    pub(crate) file_count: usize,
    pub(crate) table: Option<Table>,
    pub(crate) images: Vec<String>,
    pub(crate) note: Option<String>,
}

#[derive(Debug, Serialize, PartialEq, Eq)]
pub(crate) struct FileView {
    pub(crate) name: String,
    pub(crate) bytes: u64,
}

#[derive(Debug, Serialize, PartialEq, Eq)]
pub(crate) struct Table {
    pub(crate) file: String,
    pub(crate) columns: Vec<String>,
    pub(crate) rows: Vec<Vec<String>>,
}

pub(crate) fn preview(folder: &Path, files: &[StoredFile]) -> Preview {
    let format = format_of(files);
    let first = |wanted: Format| {
        files
            .iter()
            .find(|file| Format::of_file(&file.path) == wanted)
    };
    let mut note = None;
    let table = [Format::Csv, Format::Jsonl]
        .into_iter()
        .find_map(|wanted| first(wanted).map(|file| (wanted, file)))
        .and_then(|(wanted, file)| {
            let read = match wanted {
                Format::Csv => csv_rows(&folder.join(&file.path)).map_err(drop),
                _ => jsonl_rows(&folder.join(&file.path)).map_err(drop),
            };
            if let Ok((columns, rows)) = read {
                Some(Table {
                    file: file.path.clone(),
                    columns,
                    rows,
                })
            } else {
                note = Some(format!(
                    "The first rows of {} could not be read. Check that it is a well-formed {} file.",
                    file.path,
                    if wanted == Format::Csv { "CSV" } else { "JSON Lines" }
                ));
                None
            }
        });
    if table.is_none() && note.is_none() && first(Format::Parquet).is_some() {
        note = Some(
            "Parquet files are kept as uploaded; a preview of their rows is not shown here yet."
                .to_owned(),
        );
    }
    Preview {
        format: format.as_str(),
        files: files
            .iter()
            .take(LISTED_FILES)
            .map(|file| FileView {
                name: file.path.clone(),
                bytes: file.bytes,
            })
            .collect(),
        file_count: files.len(),
        table,
        images: files
            .iter()
            .filter(|file| is_image(&file.path))
            .take(IMAGES)
            .map(|file| file.path.clone())
            .collect(),
        note,
    }
}

fn cell(text: &str) -> String {
    let mut shortened: String = text.chars().take(CELL_CHARS).collect();
    if text.chars().count() > CELL_CHARS {
        shortened.push('…');
    }
    shortened
}

type Rows = (Vec<String>, Vec<Vec<String>>);

fn csv_rows(path: &Path) -> Result<Rows, csv::Error> {
    let file = File::open(path)?.take(READ_LIMIT);
    let mut reader = csv::ReaderBuilder::new().flexible(true).from_reader(file);
    let columns = reader.headers()?.iter().map(cell).collect();
    let mut rows = Vec::new();
    for record in reader.records().take(ROWS) {
        rows.push(record?.iter().map(cell).collect());
    }
    Ok((columns, rows))
}

fn jsonl_rows(path: &Path) -> io::Result<Rows> {
    let reader = BufReader::new(File::open(path)?.take(READ_LIMIT));
    let mut values = Vec::new();
    for line in reader.lines() {
        let line = line?;
        if line.trim().is_empty() {
            continue;
        }
        values.push(serde_json::from_str::<Value>(&line).map_err(io::Error::other)?);
        if values.len() == ROWS {
            break;
        }
    }
    let mut columns: Vec<String> = Vec::new();
    for value in &values {
        if let Value::Object(object) = value {
            for key in object.keys() {
                if !columns.contains(key) {
                    columns.push(key.clone());
                }
            }
        }
    }
    if columns.is_empty() {
        columns.push("value".to_owned());
    }
    let rows = values
        .iter()
        .map(|value| match value {
            Value::Object(object) => columns
                .iter()
                .map(|column| object.get(column).map_or_else(String::new, show))
                .collect(),
            other => vec![show(other)],
        })
        .collect();
    Ok((columns.iter().map(|column| cell(column)).collect(), rows))
}

fn show(value: &Value) -> String {
    match value {
        Value::String(text) => cell(text),
        Value::Null => String::new(),
        other => cell(&other.to_string()),
    }
}

#[cfg(test)]
mod tests {
    use std::error::Error;

    use uuid::Uuid;

    use super::{Format, format_of, preview};
    use crate::files::StoredFile;

    fn stored(path: &str) -> StoredFile {
        StoredFile {
            path: path.to_owned(),
            bytes: 10,
        }
    }

    #[test]
    fn one_kind_of_file_names_the_format_and_a_mix_does_not() {
        assert_eq!(format_of(&[stored("train.csv")]), Format::Csv);
        assert_eq!(
            format_of(&[stored("a.png"), stored("b.JPG")]),
            Format::Images
        );
        assert_eq!(
            format_of(&[stored("a.png"), stored("b.csv")]),
            Format::Files
        );
    }

    #[test]
    fn previews_the_first_rows_of_csv_and_jsonl() -> Result<(), Box<dyn Error>> {
        let folder = std::env::temp_dir().join(format!("preview-{}", Uuid::now_v7()));
        std::fs::create_dir_all(&folder)?;
        std::fs::write(folder.join("marks.csv"), "roll,mark\nR1,71\nR2,88\n")?;
        std::fs::write(
            folder.join("qa.jsonl"),
            "{\"text\": \"Q: 2+2? A: 4\", \"id\": 1}\n\n{\"text\": \"Q: 3+3? A: 6\"}\n",
        )?;

        let csv = preview(&folder, &[stored("marks.csv")]);
        let jsonl = preview(&folder, &[stored("qa.jsonl")]);

        let csv_table = csv.table.ok_or("no csv table")?;
        assert_eq!(csv_table.columns, ["roll", "mark"]);
        assert_eq!(csv_table.rows, [["R1", "71"], ["R2", "88"]]);
        let jsonl_table = jsonl.table.ok_or("no jsonl table")?;
        assert_eq!(jsonl_table.columns, ["id", "text"]);
        assert_eq!(jsonl_table.rows[1], ["", "Q: 3+3? A: 6"]);
        std::fs::remove_dir_all(folder)?;
        Ok(())
    }

    #[test]
    fn lists_the_first_images_and_explains_parquet() {
        let folder = std::env::temp_dir();
        let images = preview(&folder, &[stored("a.png"), stored("b.jpg")]);
        let parquet = preview(&folder, &[stored("rows.parquet")]);

        assert_eq!(images.images, ["a.png", "b.jpg"]);
        assert!(parquet.note.is_some_and(|note| note.contains("Parquet")));
    }
}
