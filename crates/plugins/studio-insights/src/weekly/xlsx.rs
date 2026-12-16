use std::fmt::Write as _;
use std::io::{Cursor, Write};

use zip::write::SimpleFileOptions;
use zip::{CompressionMethod, ZipWriter};

use super::{Cell, Sheet};

pub(crate) fn workbook(sheets: &[Sheet]) -> Result<Vec<u8>, zip::result::ZipError> {
    let mut writer = ZipWriter::new(Cursor::new(Vec::new()));
    let options = SimpleFileOptions::default().compression_method(CompressionMethod::Deflated);
    let mut put = |name: &str, text: String| -> Result<(), zip::result::ZipError> {
        writer.start_file(name, options)?;
        writer.write_all(text.as_bytes())?;
        Ok(())
    };
    put("[Content_Types].xml", content_types(sheets.len()))?;
    put(
        "_rels/.rels",
        r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?><Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/officeDocument" Target="xl/workbook.xml"/></Relationships>"#.to_owned(),
    )?;
    put("xl/workbook.xml", workbook_xml(sheets))?;
    put("xl/_rels/workbook.xml.rels", workbook_rels(sheets.len()))?;
    put(
        "xl/styles.xml",
        r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?><styleSheet xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main"><fonts count="2"><font><sz val="11"/><name val="Calibri"/></font><font><b/><sz val="11"/><name val="Calibri"/></font></fonts><fills count="2"><fill><patternFill patternType="none"/></fill><fill><patternFill patternType="gray125"/></fill></fills><borders count="1"><border/></borders><cellStyleXfs count="1"><xf/></cellStyleXfs><cellXfs count="2"><xf/><xf fontId="1" applyFont="1"/></cellXfs></styleSheet>"#.to_owned(),
    )?;
    for (index, sheet) in sheets.iter().enumerate() {
        put(
            &format!("xl/worksheets/sheet{}.xml", index + 1),
            sheet_xml(sheet),
        )?;
    }
    Ok(writer.finish()?.into_inner())
}

fn content_types(count: usize) -> String {
    let sheets = (1..=count).fold(String::new(), |mut out, number| {
        let _ = write!(
            out,r#"<Override PartName="/xl/worksheets/sheet{number}.xml" ContentType="application/vnd.openxmlformats-officedocument.spreadsheetml.worksheet+xml"/>"#
        );
        out
    });
    format!(
        r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?><Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types"><Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/><Default Extension="xml" ContentType="application/xml"/><Override PartName="/xl/workbook.xml" ContentType="application/vnd.openxmlformats-officedocument.spreadsheetml.sheet.main+xml"/><Override PartName="/xl/styles.xml" ContentType="application/vnd.openxmlformats-officedocument.spreadsheetml.styles+xml"/>{sheets}</Types>"#
    )
}

fn workbook_xml(sheets: &[Sheet]) -> String {
    let entries = sheets
        .iter()
        .enumerate()
        .fold(String::new(), |mut out, (index, sheet)| {
            let _ = write!(
                out,
                r#"<sheet name="{}" sheetId="{}" r:id="rId{}"/>"#,
                escape(&sheet.name),
                index + 1,
                index + 1
            );
            out
        });
    format!(
        r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?><workbook xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main" xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships"><sheets>{entries}</sheets></workbook>"#
    )
}

fn workbook_rels(count: usize) -> String {
    let mut links = (1..=count).fold(String::new(), |mut out, number| {
        let _ = write!(
            out,r#"<Relationship Id="rId{number}" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/worksheet" Target="worksheets/sheet{number}.xml"/>"#
        );
        out
    });
    let _ = write!(
        links,
        r#"<Relationship Id="rId{}" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/styles" Target="styles.xml"/>"#,
        count + 1
    );
    format!(
        r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?><Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">{links}</Relationships>"#
    )
}

fn sheet_xml(sheet: &Sheet) -> String {
    let mut rows = String::new();
    let header = std::iter::once(
        sheet
            .columns
            .iter()
            .map(|column| Cell::Text((*column).to_owned()))
            .collect::<Vec<_>>(),
    );
    for (row_index, row) in header.chain(sheet.rows.iter().cloned()).enumerate() {
        let number = row_index + 1;
        let _ = write!(rows, r#"<row r="{number}">"#);
        for (column_index, cell) in row.iter().enumerate() {
            let reference = format!("{}{number}", column_name(column_index));
            let style = if row_index == 0 { r#" s="1""# } else { "" };
            match cell {
                Cell::Text(text) => {
                    let _ = write!(
                        rows,
                        r#"<c r="{reference}" t="inlineStr"{style}><is><t>{}</t></is></c>"#,
                        escape(text)
                    );
                }
                Cell::Number(value) => {
                    let _ = write!(rows, r#"<c r="{reference}"{style}><v>{value}</v></c>"#);
                }
            }
        }
        rows.push_str("</row>");
    }
    format!(
        r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?><worksheet xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main"><sheetData>{rows}</sheetData></worksheet>"#
    )
}

fn column_name(mut index: usize) -> String {
    let mut name = Vec::new();
    loop {
        name.push(b'A' + u8::try_from(index % 26).unwrap_or(0));
        if index < 26 {
            break;
        }
        index = index / 26 - 1;
    }
    name.reverse();
    String::from_utf8(name).unwrap_or_default()
}

fn escape(text: &str) -> String {
    text.chars()
        .filter(|c| {
            (!c.is_control() || *c == '\n' || *c == '\t') && !matches!(c, '\u{FFFE}' | '\u{FFFF}')
        })
        .fold(String::with_capacity(text.len()), |mut out, c| {
            match c {
                '&' => out.push_str("&amp;"),
                '<' => out.push_str("&lt;"),
                '>' => out.push_str("&gt;"),
                '"' => out.push_str("&quot;"),
                _ => out.push(c),
            }
            out
        })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn columns_are_named_like_a_spreadsheet() {
        assert_eq!(column_name(0), "A");
        assert_eq!(column_name(25), "Z");
        assert_eq!(column_name(26), "AA");
        assert_eq!(column_name(27), "AB");
    }

    #[test]
    fn text_is_escaped_for_xml() {
        assert_eq!(escape("A & <B>\u{7}\u{FFFE}\u{FFFF}"), "A &amp; &lt;B&gt;");
    }
}
