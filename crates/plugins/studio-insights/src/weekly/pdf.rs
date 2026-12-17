use std::fmt::Write as _;

use lopdf::content::{Content, Operation};
use lopdf::{Document, Object, Stream, dictionary};

use super::{Cell, Sheet};

const WIDTH: i64 = 842;
const HEIGHT: i64 = 595;
const MARGIN: i64 = 36;
const LINE: i64 = 11;
const FONT_SIZE: i64 = 8;
const COLUMN_CHARS: usize = 16;

pub(crate) fn document(title: &str, sheets: &[Sheet]) -> Result<Vec<u8>, lopdf::Error> {
    let mut lines = vec![(true, plain(title)), (false, String::new())];
    for sheet in sheets {
        lines.push((true, plain(&sheet.name)));
        lines.push((
            true,
            row_text(sheet.columns.iter().map(|c| (*c).to_owned())),
        ));
        for row in &sheet.rows {
            lines.push((false, row_text(row.iter().map(Cell::shown))));
        }
        if sheet.rows.is_empty() {
            lines.push((false, "No activity this week.".to_owned()));
        }
        lines.push((false, String::new()));
    }
    let per_page = usize::try_from((HEIGHT - 2 * MARGIN) / LINE).unwrap_or(40);
    let mut document = Document::with_version("1.5");
    let pages_id = document.new_object_id();
    let regular = document.add_object(dictionary! {
        "Type" => "Font", "Subtype" => "Type1", "BaseFont" => "Courier",
    });
    let bold = document.add_object(dictionary! {
        "Type" => "Font", "Subtype" => "Type1", "BaseFont" => "Courier-Bold",
    });
    let resources = document.add_object(dictionary! {
        "Font" => dictionary! { "F1" => regular, "F2" => bold },
    });
    let mut kids = Vec::new();
    for chunk in lines.chunks(per_page.max(1)) {
        let mut operations = vec![Operation::new("BT", vec![])];
        operations.push(Operation::new(
            "Td",
            vec![MARGIN.into(), (HEIGHT - MARGIN).into()],
        ));
        for (heading, text) in chunk {
            let font = if *heading { "F2" } else { "F1" };
            operations.push(Operation::new("Tf", vec![font.into(), FONT_SIZE.into()]));
            operations.push(Operation::new("Td", vec![0.into(), (-LINE).into()]));
            operations.push(Operation::new(
                "Tj",
                vec![Object::string_literal(text.as_str())],
            ));
        }
        operations.push(Operation::new("ET", vec![]));
        let content = document.add_object(Stream::new(
            dictionary! {},
            Content { operations }.encode()?,
        ));
        let page = document.add_object(dictionary! {
            "Type" => "Page", "Parent" => pages_id, "Contents" => content,
            "Resources" => resources,
            "MediaBox" => vec![0.into(), 0.into(), WIDTH.into(), HEIGHT.into()],
        });
        kids.push(page.into());
    }
    let count = i64::try_from(kids.len()).unwrap_or(1);
    document.objects.insert(
        pages_id,
        Object::Dictionary(dictionary! { "Type" => "Pages", "Kids" => kids, "Count" => count }),
    );
    let catalog = document.add_object(dictionary! { "Type" => "Catalog", "Pages" => pages_id });
    document.trailer.set("Root", catalog);
    let mut bytes = Vec::new();
    document.save_to(&mut bytes)?;
    Ok(bytes)
}

fn row_text(cells: impl Iterator<Item = String>) -> String {
    cells
        .fold(String::new(), |mut out, cell| {
            let cut: String = plain(&cell).chars().take(COLUMN_CHARS - 1).collect();
            let _ = write!(out, "{cut:<COLUMN_CHARS$}");
            out
        })
        .trim_end()
        .to_owned()
}

fn plain(text: &str) -> String {
    text.chars()
        .map(|c| {
            if c.is_ascii_graphic() || c == ' ' {
                c
            } else {
                '?'
            }
        })
        .collect()
}
