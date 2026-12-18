use std::collections::BTreeMap;
use std::fmt::Write as _;
use std::io::{Cursor, Read};

use base64::Engine as _;
use base64::engine::general_purpose::STANDARD;
use calamine::{Data, Reader, Xlsx, open_workbook_from_rs};
use quick_xml::events::Event;
use zip::ZipArchive;

pub const MAX_FILE_BYTES: usize = 20 * 1024 * 1024;
pub const MAX_IMAGE_BYTES: usize = 4 * 1024 * 1024;
pub const MAX_TEXT_CHARS: usize = 24_000;
pub const MAX_PAGES: usize = 30;
pub const MAX_SLIDES: usize = 40;
pub const MAX_SHEETS: usize = 5;
pub const MAX_ROWS: usize = 200;
pub const MAX_COLUMNS: usize = 30;
pub const MAX_IMAGES: usize = 8;
const MAX_ZIP_ENTRIES: usize = 2_000;
const MAX_ZIP_ENTRY_BYTES: u64 = 50 * 1024 * 1024;
const MAX_ZIP_TOTAL_BYTES: u64 = 150 * 1024 * 1024;
const MAX_ZIP_RATIO: u64 = 200;
const MAX_ZIP_DEPTH: usize = 12;
const LITTLE_TEXT: usize = 200;
pub const NO_TEXT: &str =
    "No text was found in it: it may be a scanned document, and text is not read from page images.";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Pdf,
    Png,
    Jpeg,
    Webp,
    Gif,
    Xlsx,
    Pptx,
    Docx,
    Csv,
}

impl Kind {
    pub fn key(self) -> &'static str {
        match self {
            Self::Pdf => "pdf",
            Self::Png => "png",
            Self::Jpeg => "jpeg",
            Self::Webp => "webp",
            Self::Gif => "gif",
            Self::Xlsx => "xlsx",
            Self::Pptx => "pptx",
            Self::Docx => "docx",
            Self::Csv => "csv",
        }
    }

    pub fn parse(key: &str) -> Option<Self> {
        [
            Self::Pdf,
            Self::Png,
            Self::Jpeg,
            Self::Webp,
            Self::Gif,
            Self::Xlsx,
            Self::Pptx,
            Self::Docx,
            Self::Csv,
        ]
        .into_iter()
        .find(|kind| kind.key() == key)
    }

    pub fn is_image(self) -> bool {
        matches!(self, Self::Png | Self::Jpeg | Self::Webp | Self::Gif)
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Pdf => "PDF",
            Self::Png => "PNG image",
            Self::Jpeg => "JPEG image",
            Self::Webp => "WebP image",
            Self::Gif => "GIF image",
            Self::Xlsx => "Excel workbook",
            Self::Pptx => "PowerPoint deck",
            Self::Docx => "Word document",
            Self::Csv => "CSV table",
        }
    }
}

#[derive(Debug, PartialEq, Eq)]
pub enum Refusal {
    TooLarge,
    Unsupported,
    Encrypted,
    Unsafe(&'static str),
    Malformed(String),
}

impl std::fmt::Display for Refusal {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str(&self.message())
    }
}

impl std::error::Error for Refusal {}

impl Refusal {
    pub fn message(&self) -> String {
        match self {
            Self::TooLarge => format!(
                "The file is larger than {} MB. Attach a smaller file or only the pages you need.",
                MAX_FILE_BYTES / 1024 / 1024
            ),
            Self::Unsupported => {
                "Attach a PDF, Word (.docx), PNG, JPEG, WebP, GIF, Excel (.xlsx), CSV or PowerPoint (.pptx) file."
                    .to_owned()
            }
            Self::Encrypted => {
                "The file is password-protected. Remove the password and attach it again."
                    .to_owned()
            }
            Self::Unsafe(why) => format!("The file was refused because {why}."),
            Self::Malformed(why) => format!("The file could not be read: {why}."),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Image {
    pub mime: &'static str,
    pub bytes: Vec<u8>,
}

impl Image {
    pub fn data_url(&self) -> String {
        format!("data:{};base64,{}", self.mime, STANDARD.encode(&self.bytes))
    }
}

#[derive(Debug, Default, PartialEq, Eq)]
pub struct Extracted {
    pub text: String,
    pub images: Vec<Image>,
    pub notes: Vec<String>,
    pub textless: bool,
}

pub fn sniff(bytes: &[u8]) -> Result<Kind, Refusal> {
    if bytes.len() > MAX_FILE_BYTES {
        return Err(Refusal::TooLarge);
    }
    if let Some(mime) = image_type(bytes) {
        return Ok(match mime {
            "image/png" => Kind::Png,
            "image/jpeg" => Kind::Jpeg,
            "image/gif" => Kind::Gif,
            _ => Kind::Webp,
        });
    }
    if bytes.starts_with(b"%PDF-") {
        return Ok(Kind::Pdf);
    }
    if bytes.starts_with(b"PK\x03\x04") {
        let archive = ZipArchive::new(Cursor::new(bytes))
            .map_err(|error| Refusal::Malformed(error.to_string()))?;
        let has = |name: &str| archive.index_for_name(name).is_some();
        return if has("xl/workbook.xml") {
            Ok(Kind::Xlsx)
        } else if has("ppt/presentation.xml") {
            Ok(Kind::Pptx)
        } else if has("word/document.xml") {
            Ok(Kind::Docx)
        } else {
            Err(Refusal::Unsupported)
        };
    }
    let text = bytes.strip_prefix(b"\xEF\xBB\xBF").unwrap_or(bytes);
    if !text.is_empty() && !text.contains(&0) && std::str::from_utf8(text).is_ok() {
        return Ok(Kind::Csv);
    }
    Err(Refusal::Unsupported)
}

pub fn image_type(bytes: &[u8]) -> Option<&'static str> {
    if bytes.starts_with(b"\x89PNG\r\n\x1a\n") {
        Some("image/png")
    } else if bytes.starts_with(b"GIF87a") || bytes.starts_with(b"GIF89a") {
        Some("image/gif")
    } else if bytes.starts_with(b"\xFF\xD8\xFF") {
        Some("image/jpeg")
    } else if bytes.len() > 12 && bytes.starts_with(b"RIFF") && &bytes[8..12] == b"WEBP" {
        Some("image/webp")
    } else {
        None
    }
}

pub fn extract(kind: Kind, bytes: &[u8]) -> Result<Extracted, Refusal> {
    if bytes.len() > MAX_FILE_BYTES {
        return Err(Refusal::TooLarge);
    }
    let mut extracted = match kind {
        Kind::Png | Kind::Jpeg | Kind::Webp | Kind::Gif => image(bytes)?,
        Kind::Pdf => pdf(bytes)?,
        Kind::Csv => csv_table(bytes)?,
        Kind::Xlsx => {
            guard_zip(bytes)?;
            workbook(bytes)?
        }
        Kind::Pptx => {
            guard_zip(bytes)?;
            deck(bytes)?
        }
        Kind::Docx => {
            guard_zip(bytes)?;
            document(bytes)?
        }
    };
    if extracted.text.chars().count() > MAX_TEXT_CHARS {
        extracted.text = extracted.text.chars().take(MAX_TEXT_CHARS).collect();
        extracted.notes.push(format!(
            "Only the first {MAX_TEXT_CHARS} characters of text were kept."
        ));
    }
    Ok(extracted)
}

pub fn describe(kind: Kind, name: &str, extracted: &Extracted) -> String {
    let mut text = format!("Attached file \"{name}\" ({}).", kind.label());
    for note in &extracted.notes {
        text.push(' ');
        text.push_str(note);
    }
    if !extracted.text.is_empty() {
        text.push_str("\n\n");
        text.push_str(&extracted.text);
    }
    text
}

fn image(bytes: &[u8]) -> Result<Extracted, Refusal> {
    let mime = image_type(bytes).ok_or(Refusal::Unsupported)?;
    if bytes.len() > MAX_IMAGE_BYTES {
        return Err(Refusal::Unsafe("an image may be at most 4 MB"));
    }
    Ok(Extracted {
        text: String::new(),
        images: vec![Image {
            mime,
            bytes: bytes.to_vec(),
        }],
        notes: Vec::new(),
        textless: false,
    })
}

fn pdf(bytes: &[u8]) -> Result<Extracted, Refusal> {
    if bytes.windows(8).any(|window| window == b"/Encrypt") {
        return Err(Refusal::Encrypted);
    }
    let document =
        lopdf::Document::load_mem(bytes).map_err(|error| Refusal::Malformed(error.to_string()))?;
    if document.is_encrypted() || document.was_encrypted() {
        return Err(Refusal::Encrypted);
    }
    let pages = document.get_pages();
    let mut extracted = Extracted::default();
    if pages.len() > MAX_PAGES {
        extracted.notes.push(format!(
            "It has {} pages; only the first {MAX_PAGES} were read.",
            pages.len()
        ));
    } else {
        extracted
            .notes
            .push(format!("It has {} pages.", pages.len()));
    }
    extracted.textless = true;
    for (&number, &id) in pages.iter().take(MAX_PAGES) {
        let text = document
            .extract_text_with_limit(&[number], MAX_FILE_BYTES)
            .unwrap_or_default();
        let text = text.trim();
        extracted.textless &= text.is_empty();
        let _ = write!(extracted.text, "--- Page {number} ---\n{text}\n\n");
        if text.chars().count() < LITTLE_TEXT && extracted.images.len() < MAX_IMAGES {
            let scan = document
                .get_page_images(id)
                .unwrap_or_default()
                .into_iter()
                .filter(|image| {
                    image
                        .filters
                        .as_deref()
                        .is_some_and(|filters| filters == ["DCTDecode"])
                        && image.content.len() <= MAX_IMAGE_BYTES
                        && image_type(image.content) == Some("image/jpeg")
                })
                .max_by_key(|image| image.width.saturating_mul(image.height));
            if let Some(scan) = scan {
                extracted.images.push(Image {
                    mime: "image/jpeg",
                    bytes: scan.content.to_vec(),
                });
                let _ = write!(
                    extracted.text,
                    "(Page {number} has little text; its scanned image is attached.)\n\n"
                );
            }
        }
    }
    if extracted.textless {
        extracted.notes.push(NO_TEXT.to_owned());
    }
    extracted.text = extracted.text.trim_end().to_owned();
    Ok(extracted)
}

fn csv_table(bytes: &[u8]) -> Result<Extracted, Refusal> {
    let text = bytes.strip_prefix(b"\xEF\xBB\xBF").unwrap_or(bytes);
    let first = text.split(|&byte| byte == b'\n').next().unwrap_or_default();
    let delimiter = b",;\t"
        .iter()
        .copied()
        .max_by_key(|&delimiter| first.split(|&byte| byte == delimiter).count())
        .unwrap_or(b',');
    let mut reader = csv::ReaderBuilder::new()
        .has_headers(false)
        .flexible(true)
        .delimiter(delimiter)
        .from_reader(text);
    let mut rows = Vec::new();
    let mut total = 0usize;
    for record in reader.records() {
        let record = record.map_err(|error| Refusal::Malformed(error.to_string()))?;
        total += 1;
        if rows.len() <= MAX_ROWS {
            rows.push(record.iter().map(str::to_owned).collect::<Vec<_>>());
        }
    }
    if rows.is_empty() {
        return Err(Refusal::Malformed("the table is empty".to_owned()));
    }
    let mut extracted = Extracted::default();
    table("Table", &rows, total, &mut extracted);
    Ok(extracted)
}

fn workbook(bytes: &[u8]) -> Result<Extracted, Refusal> {
    let mut book: Xlsx<Cursor<&[u8]>> = open_workbook_from_rs(Cursor::new(bytes))
        .map_err(|error: calamine::XlsxError| Refusal::Malformed(error.to_string()))?;
    let names = book.sheet_names();
    let mut extracted = Extracted::default();
    if names.len() > MAX_SHEETS {
        extracted.notes.push(format!(
            "It has {} sheets; only the first {MAX_SHEETS} were read.",
            names.len()
        ));
    }
    for name in names.iter().take(MAX_SHEETS) {
        let range: calamine::Range<Data> = book
            .worksheet_range(name)
            .map_err(|error| Refusal::Malformed(error.to_string()))?;
        let total = range.height();
        let rows: Vec<Vec<String>> = range
            .rows()
            .take(MAX_ROWS + 1)
            .map(|row| row.iter().map(cell).collect())
            .collect();
        if rows.is_empty() {
            let _ = write!(extracted.text, "Sheet \"{name}\" is empty.\n\n");
            continue;
        }
        table(&format!("Sheet \"{name}\""), &rows, total, &mut extracted);
    }
    extracted.text = extracted.text.trim_end().to_owned();
    Ok(extracted)
}

fn cell(data: &Data) -> String {
    match data {
        Data::Empty => String::new(),
        Data::Error(error) => format!("#{error:?}"),
        other => other.to_string(),
    }
}

fn table(title: &str, rows: &[Vec<String>], total: usize, extracted: &mut Extracted) {
    let width = rows.iter().map(Vec::len).max().unwrap_or(0);
    let shown = width.min(MAX_COLUMNS);
    let body = total.saturating_sub(1);
    let _ = write!(
        extracted.text,
        "{title}: {body} data rows and {width} columns"
    );
    if total > MAX_ROWS + 1 || width > MAX_COLUMNS {
        let _ = write!(
            extracted.text,
            " (showing the first {} rows and {shown} columns)",
            rows.len().saturating_sub(1)
        );
    }
    extracted.text.push_str(".\n");
    let numbers: Vec<String> = (0..shown)
        .filter_map(|column| {
            let values: Vec<f64> = rows
                .iter()
                .skip(1)
                .filter_map(|row| row.get(column)?.trim().parse::<f64>().ok())
                .filter(|value| value.is_finite())
                .collect();
            if values.len() < 2 || values.len() * 2 < body.min(MAX_ROWS) {
                return None;
            }
            let min = values.iter().copied().fold(f64::INFINITY, f64::min);
            let max = values.iter().copied().fold(f64::NEG_INFINITY, f64::max);
            let count = u32::try_from(values.len()).unwrap_or(u32::MAX);
            let mean = values.iter().sum::<f64>() / f64::from(count);
            let header = rows[0].get(column).map_or("", String::as_str);
            Some(format!(
                "{}: min {min}, max {max}, mean {mean:.4}",
                if header.is_empty() { "column" } else { header }
            ))
        })
        .collect();
    if !numbers.is_empty() {
        let _ = writeln!(extracted.text, "Numeric columns: {}.", numbers.join("; "));
    }
    extracted.text.push('\n');
    for (index, row) in rows.iter().enumerate() {
        extracted.text.push('|');
        for column in 0..shown {
            let value = row.get(column).map_or("", String::as_str);
            extracted.text.push(' ');
            extracted
                .text
                .push_str(&value.replace('|', "\\|").replace(['\r', '\n'], " "));
            extracted.text.push_str(" |");
        }
        extracted.text.push('\n');
        if index == 0 {
            extracted.text.push('|');
            extracted.text.push_str(&" --- |".repeat(shown));
            extracted.text.push('\n');
        }
    }
    extracted.text.push('\n');
}

fn guard_zip(bytes: &[u8]) -> Result<(), Refusal> {
    let mut archive = ZipArchive::new(Cursor::new(bytes))
        .map_err(|error| Refusal::Malformed(error.to_string()))?;
    if archive.len() > MAX_ZIP_ENTRIES {
        return Err(Refusal::Unsafe("it holds too many files"));
    }
    let mut total = 0u64;
    for index in 0..archive.len() {
        let mut entry = archive
            .by_index(index)
            .map_err(|error| Refusal::Malformed(error.to_string()))?;
        if entry.encrypted() {
            return Err(Refusal::Encrypted);
        }
        let depth = entry
            .name()
            .map_err(|error| Refusal::Malformed(error.to_string()))?
            .split('/')
            .count();
        if depth > MAX_ZIP_DEPTH {
            return Err(Refusal::Unsafe("its folders are nested too deeply"));
        }
        let declared = entry.size();
        if declared > MAX_ZIP_ENTRY_BYTES
            || declared > entry.compressed_size().max(1).saturating_mul(MAX_ZIP_RATIO)
        {
            return Err(Refusal::Unsafe("it unpacks to far more than its size"));
        }
        let mut sink = std::io::sink();
        let read = std::io::copy(&mut (&mut entry).take(MAX_ZIP_ENTRY_BYTES + 1), &mut sink)
            .map_err(|error| Refusal::Malformed(error.to_string()))?;
        if read != declared || read > MAX_ZIP_ENTRY_BYTES {
            return Err(Refusal::Unsafe(
                "a part unpacks to a different size than declared",
            ));
        }
        total = total.saturating_add(read);
        if total > MAX_ZIP_TOTAL_BYTES {
            return Err(Refusal::Unsafe("it unpacks to far more than its size"));
        }
    }
    Ok(())
}

fn read_entry(archive: &mut ZipArchive<Cursor<&[u8]>>, name: &str) -> Option<Vec<u8>> {
    let entry = archive.by_name(name).ok()?;
    let mut bytes = Vec::new();
    entry
        .take(MAX_ZIP_ENTRY_BYTES)
        .read_to_end(&mut bytes)
        .ok()?;
    Some(bytes)
}

fn deck(bytes: &[u8]) -> Result<Extracted, Refusal> {
    let mut archive = ZipArchive::new(Cursor::new(bytes))
        .map_err(|error| Refusal::Malformed(error.to_string()))?;
    let mut slides: BTreeMap<u32, String> = BTreeMap::new();
    for name in archive.file_names().flatten() {
        if let Some(number) = name
            .strip_prefix("ppt/slides/slide")
            .and_then(|rest| rest.strip_suffix(".xml"))
            .and_then(|number| number.parse().ok())
        {
            slides.insert(number, name.into_owned());
        }
    }
    let mut extracted = Extracted::default();
    if slides.len() > MAX_SLIDES {
        extracted.notes.push(format!(
            "It has {} slides; only the first {MAX_SLIDES} were read.",
            slides.len()
        ));
    } else {
        extracted
            .notes
            .push(format!("It has {} slides.", slides.len()));
    }
    for (number, name) in slides.iter().take(MAX_SLIDES) {
        let xml = read_entry(&mut archive, name)
            .ok_or_else(|| Refusal::Malformed(format!("slide {number} is missing")))?;
        let _ = write!(
            extracted.text,
            "--- Slide {number} ---\n{}\n",
            slide_text(&xml)?
        );
        let rels_name = format!("ppt/slides/_rels/slide{number}.xml.rels");
        for (kind, target) in read_entry(&mut archive, &rels_name)
            .map(|rels| relationships(&rels))
            .transpose()?
            .unwrap_or_default()
        {
            let Some(path) = resolve("ppt/slides", &target) else {
                continue;
            };
            if kind.ends_with("/notesSlide") {
                if let Some(notes) = read_entry(&mut archive, &path) {
                    let notes = slide_text(&notes)?;
                    if !notes.trim().is_empty() {
                        let _ = writeln!(extracted.text, "Speaker notes: {}", notes.trim());
                    }
                }
            } else if kind.ends_with("/image")
                && extracted.images.len() < MAX_IMAGES
                && let Some(bytes) = read_entry(&mut archive, &path)
                && bytes.len() <= MAX_IMAGE_BYTES
                && let Some(mime) = image_type(&bytes)
                && !extracted.images.iter().any(|image| image.bytes == bytes)
            {
                extracted.images.push(Image { mime, bytes });
            }
        }
        extracted.text.push('\n');
    }
    extracted.text = extracted.text.trim_end().to_owned();
    Ok(extracted)
}

fn document(bytes: &[u8]) -> Result<Extracted, Refusal> {
    let mut archive = ZipArchive::new(Cursor::new(bytes))
        .map_err(|error| Refusal::Malformed(error.to_string()))?;
    if archive
        .file_names()
        .flatten()
        .any(|name| name.to_ascii_lowercase().ends_with("vbaproject.bin"))
    {
        return Err(Refusal::Unsafe("it contains macros"));
    }
    let xml = read_entry(&mut archive, "word/document.xml")
        .ok_or_else(|| Refusal::Malformed("the document body is missing".to_owned()))?;
    Ok(Extracted {
        text: slide_text(&xml)?,
        images: Vec::new(),
        notes: Vec::new(),
        textless: false,
    })
}

fn slide_text(xml: &[u8]) -> Result<String, Refusal> {
    let mut reader = quick_xml::Reader::from_reader(xml);
    let mut text = String::new();
    let mut in_text = false;
    let mut buffer = Vec::new();
    loop {
        match reader.read_event_into(&mut buffer) {
            Ok(Event::Start(tag)) if tag.local_name().as_ref() == "t" => in_text = true,
            Ok(Event::End(tag)) => match tag.local_name().as_ref() {
                "t" => in_text = false,
                "p" => text.push('\n'),
                _ => {}
            },
            Ok(Event::Text(chunk)) if in_text => {
                text.push_str(&chunk.xml10_content());
            }
            Ok(Event::GeneralRef(entity)) if in_text => {
                if let Ok(Some(character)) = entity.resolve_char_ref() {
                    text.push(character);
                }
                text.push_str(match entity.as_ref() {
                    "amp" => "&",
                    "lt" => "<",
                    "gt" => ">",
                    "quot" => "\"",
                    "apos" => "'",
                    _ => "",
                });
            }
            Ok(Event::Eof) => break,
            Err(error) => return Err(Refusal::Malformed(error.to_string())),
            Ok(_) => {}
        }
        buffer.clear();
    }
    Ok(text.trim().to_owned())
}

fn relationships(xml: &[u8]) -> Result<Vec<(String, String)>, Refusal> {
    let mut reader = quick_xml::Reader::from_reader(xml);
    let mut found = Vec::new();
    let mut buffer = Vec::new();
    loop {
        match reader.read_event_into(&mut buffer) {
            Ok(Event::Empty(tag) | Event::Start(tag))
                if tag.local_name().as_ref() == "Relationship" =>
            {
                let mut kind = String::new();
                let mut target = String::new();
                let mut external = false;
                for attribute in tag.attributes().flatten() {
                    let value = attribute.value.into_owned();
                    match attribute.key.as_ref() {
                        "Type" => kind = value,
                        "Target" => target = value,
                        "TargetMode" => external = value.eq_ignore_ascii_case("External"),
                        _ => {}
                    }
                }
                if !external {
                    found.push((kind, target));
                }
            }
            Ok(Event::Eof) => break,
            Err(error) => return Err(Refusal::Malformed(error.to_string())),
            Ok(_) => {}
        }
        buffer.clear();
    }
    Ok(found)
}

fn resolve(base: &str, target: &str) -> Option<String> {
    if target.contains("://") || target.starts_with('/') {
        return None;
    }
    let mut parts: Vec<&str> = base.split('/').collect();
    for part in target.split('/') {
        match part {
            ".." => {
                parts.pop()?;
            }
            "." | "" => {}
            other => parts.push(other),
        }
    }
    parts
        .first()
        .is_some_and(|first| *first == "ppt")
        .then(|| parts.join("/"))
}

#[cfg(test)]
mod tests;
