use std::fmt::Write as _;
use std::io::{Cursor, Write as _};

use lopdf::content::{Content, Operation};
use lopdf::{Document, Object, Stream, dictionary};
use zip::write::SimpleFileOptions;
use zip::{CompressionMethod, ZipWriter};

use super::{Kind, MAX_FILE_BYTES, MAX_ROWS, Refusal, extract, sniff};

const PNG: &[u8] = b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR";
const JPEG: &[u8] = b"\xFF\xD8\xFF\xE0\0\x10JFIF\0scan";

type Outcome<T = ()> = Result<T, Box<dyn std::error::Error>>;

type Parts<'a> = &'a [(&'a str, &'a [u8])];

fn archive(parts: Parts<'_>, method: CompressionMethod) -> Outcome<Vec<u8>> {
    let mut writer = ZipWriter::new(Cursor::new(Vec::new()));
    let options = SimpleFileOptions::default()
        .compression_method(method)
        .large_file(true);
    for (name, bytes) in parts {
        writer.start_file(*name, options)?;
        writer.write_all(bytes)?;
    }
    Ok(writer.finish()?.into_inner())
}

fn workbook(sheet: &str) -> Outcome<Vec<u8>> {
    archive(
        &[
            (
                "[Content_Types].xml",
                br#"<?xml version="1.0"?><Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types"><Override PartName="/xl/workbook.xml" ContentType="application/vnd.openxmlformats-officedocument.spreadsheetml.sheet.main+xml"/><Override PartName="/xl/worksheets/sheet1.xml" ContentType="application/vnd.openxmlformats-officedocument.spreadsheetml.worksheet+xml"/></Types>"#,
            ),
            (
                "_rels/.rels",
                br#"<?xml version="1.0"?><Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/officeDocument" Target="xl/workbook.xml"/></Relationships>"#,
            ),
            (
                "xl/workbook.xml",
                br#"<?xml version="1.0"?><workbook xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main" xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships"><sheets><sheet name="Readings" sheetId="1" r:id="rId1"/></sheets></workbook>"#,
            ),
            (
                "xl/_rels/workbook.xml.rels",
                br#"<?xml version="1.0"?><Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/worksheet" Target="worksheets/sheet1.xml"/></Relationships>"#,
            ),
            ("xl/worksheets/sheet1.xml", sheet.as_bytes()),
        ],
        CompressionMethod::Deflated,
    )
}

fn sheet(rows: usize) -> String {
    let mut xml = String::from(
        r#"<?xml version="1.0"?><worksheet xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main"><sheetData><row r="1"><c r="A1" t="inlineStr"><is><t>Load (N)</t></is></c><c r="B1" t="inlineStr"><is><t>Extension (mm)</t></is></c></row>"#,
    );
    for row in 2..rows + 2 {
        let _ = write!(
            xml,
            r#"<row r="{row}"><c r="A{row}"><v>{}</v></c><c r="B{row}"><v>{}</v></c></row>"#,
            row * 10,
            row
        );
    }
    xml.push_str("</sheetData></worksheet>");
    xml
}

fn deck() -> Outcome<Vec<u8>> {
    let slide = |text: &str| {
        format!(
            r#"<?xml version="1.0"?><p:sld xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main" xmlns:p="http://schemas.openxmlformats.org/presentationml/2006/main"><p:cSld><p:spTree><p:sp><p:txBody><a:p><a:r><a:t>{text}</a:t></a:r></a:p></p:txBody></p:sp></p:spTree></p:cSld></p:sld>"#
        )
    };
    let first = slide("Beam deflection &amp; stiffness");
    let second = slide("Worked example");
    let notes = slide("Remind the class about units");
    archive(
        &[
            ("ppt/presentation.xml", b"<p:presentation/>"),
            ("ppt/slides/slide1.xml", first.as_bytes()),
            ("ppt/slides/slide2.xml", second.as_bytes()),
            (
                "ppt/slides/_rels/slide1.xml.rels",
                br#"<?xml version="1.0"?><Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/notesSlide" Target="../notesSlides/notesSlide1.xml"/><Relationship Id="rId2" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/image" Target="../media/image1.png"/><Relationship Id="rId3" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/image" Target="https://example.com/tracker.png" TargetMode="External"/><Relationship Id="rId4" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/image" Target="../../../../etc/passwd"/></Relationships>"#,
            ),
            ("ppt/notesSlides/notesSlide1.xml", notes.as_bytes()),
            ("ppt/media/image1.png", PNG),
            ("ppt/vbaProject.bin", b"macro bytes that are never run"),
        ],
        CompressionMethod::Deflated,
    )
}

fn pdf(text: Option<&str>, scan: bool) -> Outcome<Vec<u8>> {
    pdf_with(text, scan, false)
}

fn pdf_with(text: Option<&str>, scan: bool, encrypted: bool) -> Outcome<Vec<u8>> {
    let mut document = Document::with_version("1.5");
    let pages_id = document.new_object_id();
    let font_id = document.add_object(dictionary! {
        "Type" => "Font", "Subtype" => "Type1", "BaseFont" => "Courier",
    });
    let mut resources = dictionary! { "Font" => dictionary! { "F1" => font_id } };
    if scan {
        let image_id = document.add_object(Stream::new(
            dictionary! {
                "Type" => "XObject", "Subtype" => "Image", "Width" => 4, "Height" => 4,
                "ColorSpace" => "DeviceRGB", "BitsPerComponent" => 8, "Filter" => "DCTDecode",
            },
            JPEG.to_vec(),
        ));
        resources.set("XObject", dictionary! { "Im1" => image_id });
    }
    let resources_id = document.add_object(resources);
    let operations = text.map_or_else(Vec::new, |text| {
        vec![
            Operation::new("BT", vec![]),
            Operation::new("Tf", vec!["F1".into(), 12.into()]),
            Operation::new("Td", vec![72.into(), 700.into()]),
            Operation::new("Tj", vec![Object::string_literal(text)]),
            Operation::new("ET", vec![]),
        ]
    });
    let content = Content { operations }.encode()?;
    let content_id = document.add_object(Stream::new(dictionary! {}, content));
    let page = document.add_object(dictionary! {
        "Type" => "Page", "Parent" => pages_id, "Contents" => content_id,
        "Resources" => resources_id, "MediaBox" => vec![0.into(), 0.into(), 595.into(), 842.into()],
    });
    document.objects.insert(
        pages_id,
        Object::Dictionary(
            dictionary! { "Type" => "Pages", "Kids" => vec![page.into()], "Count" => 1 },
        ),
    );
    let catalog_id = document.add_object(dictionary! { "Type" => "Catalog", "Pages" => pages_id });
    document.trailer.set("Root", catalog_id);
    if encrypted {
        let encrypt_id = document.add_object(dictionary! {
            "Filter" => "Standard", "V" => 2, "R" => 3, "Length" => 128, "P" => -4,
            "O" => Object::string_literal(vec![0u8; 32]), "U" => Object::string_literal(vec![0u8; 32]),
        });
        document.trailer.set("Encrypt", encrypt_id);
    }
    let mut bytes = Vec::new();
    document.save_to(&mut bytes)?;
    Ok(bytes)
}

fn docx(extra: Parts<'_>) -> Outcome<Vec<u8>> {
    let body: &[u8] = br#"<?xml version="1.0"?><w:document xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main"><w:body><w:p><w:r><w:t>Viva questions</w:t></w:r></w:p><w:p><w:r><w:t xml:space="preserve">Explain Ohm&apos;s law </w:t></w:r><w:r><w:t>with an example.</w:t></w:r></w:p></w:body></w:document>"#;
    let mut parts: Vec<(&str, &[u8])> = vec![("word/document.xml", body)];
    parts.extend_from_slice(extra);
    archive(&parts, CompressionMethod::Deflated)
}

#[test]
fn file_types_come_from_the_content_not_the_name() -> Outcome {
    assert_eq!(sniff(PNG), Ok(Kind::Png));
    assert_eq!(sniff(JPEG), Ok(Kind::Jpeg));
    assert_eq!(sniff(b"RIFF\x10\0\0\0WEBPVP8 "), Ok(Kind::Webp));
    assert_eq!(sniff(&pdf(Some("Hi"), false)?), Ok(Kind::Pdf));
    assert_eq!(sniff(&workbook(&sheet(1))?), Ok(Kind::Xlsx));
    assert_eq!(sniff(&deck()?), Ok(Kind::Pptx));
    assert_eq!(sniff(b"a,b\n1,2\n"), Ok(Kind::Csv));
    assert_eq!(sniff(b"MZ\x90\0\x03\0\0\0"), Err(Refusal::Unsupported));
    assert_eq!(sniff(&docx(&[])?), Ok(Kind::Docx));
    assert_eq!(sniff(b"GIF89a\x01\0\x01\0"), Ok(Kind::Gif));
    assert_eq!(
        sniff(&archive(
            &[("content.xml", b"<w/>")],
            CompressionMethod::Stored
        )?),
        Err(Refusal::Unsupported)
    );
    assert_eq!(
        sniff(&vec![b'a'; MAX_FILE_BYTES + 1]),
        Err(Refusal::TooLarge)
    );
    Ok(())
}

#[test]
fn images_pass_through_unchanged() -> Outcome {
    let extracted = extract(Kind::Png, PNG)?;
    assert_eq!(extracted.images.len(), 1);
    assert_eq!(extracted.images[0].bytes, PNG);
    assert!(
        extracted.images[0]
            .data_url()
            .starts_with("data:image/png;base64,")
    );
    assert!(matches!(
        extract(Kind::Png, &[PNG, &vec![0; 5 * 1024 * 1024]].concat()),
        Err(Refusal::Unsafe(_))
    ));
    Ok(())
}

#[test]
fn a_pdf_gives_the_text_of_each_page() -> Outcome {
    let extracted = extract(
        Kind::Pdf,
        &pdf(
            Some("Hooke's law: stress is proportional to strain."),
            false,
        )?,
    )?;
    assert!(
        extracted.text.contains("--- Page 1 ---"),
        "{}",
        extracted.text
    );
    assert!(extracted.text.contains("Hooke"), "{}", extracted.text);
    assert_eq!(extracted.images.len(), 0);
    Ok(())
}

#[test]
fn a_scanned_pdf_page_sends_its_image() -> Outcome {
    let extracted = extract(Kind::Pdf, &pdf(None, true)?)?;
    assert_eq!(extracted.images.len(), 1);
    assert_eq!(extracted.images[0].mime, "image/jpeg");
    assert!(extracted.text.contains("scanned image is attached"));
    Ok(())
}

#[test]
fn an_encrypted_pdf_is_refused() -> Outcome {
    let bytes = pdf_with(Some("secret"), false, true)?;
    assert_eq!(extract(Kind::Pdf, &bytes), Err(Refusal::Encrypted));
    Ok(())
}

#[test]
fn a_malformed_pdf_is_refused() {
    assert!(matches!(
        extract(Kind::Pdf, b"%PDF-1.7\nthis is not a pdf"),
        Err(Refusal::Malformed(_))
    ));
}

#[test]
fn a_workbook_becomes_a_bounded_markdown_table_with_a_summary() -> Outcome {
    let extracted = extract(Kind::Xlsx, &workbook(&sheet(3))?)?;
    assert!(
        extracted
            .text
            .contains("Sheet \"Readings\": 3 data rows and 2 columns."),
        "{}",
        extracted.text
    );
    assert!(extracted.text.contains("| Load (N) | Extension (mm) |"));
    assert!(extracted.text.contains("| --- | --- |"));
    assert!(extracted.text.contains("| 20 | 2 |"));
    assert!(extracted.text.contains("Load (N): min 20, max 40, mean 30"));

    let large = extract(Kind::Xlsx, &workbook(&sheet(MAX_ROWS + 50))?)?;
    assert!(
        large
            .text
            .contains(&format!("showing the first {MAX_ROWS} rows"))
    );
    assert_eq!(large.text.matches("\n| ").count(), MAX_ROWS + 2);
    Ok(())
}

#[test]
fn a_malformed_workbook_is_refused() -> Outcome {
    let broken = archive(
        &[("xl/workbook.xml", b"<workbook><sheets><sheet")],
        CompressionMethod::Deflated,
    )?;
    assert!(extract(Kind::Xlsx, &broken).is_err());
    Ok(())
}

#[test]
fn a_csv_file_becomes_a_table() -> Outcome {
    let extracted = extract(Kind::Csv, b"\xEF\xBB\xBFtime;speed\n0;1.5\n1;2.5\n")?;
    assert!(
        extracted.text.contains("| time | speed |"),
        "{}",
        extracted.text
    );
    assert!(extracted.text.contains("speed: min 1.5, max 2.5, mean 2"));
    Ok(())
}

#[test]
fn a_deck_gives_slide_text_notes_and_images_but_never_external_links() -> Outcome {
    let extracted = extract(Kind::Pptx, &deck()?)?;
    assert!(
        extracted
            .text
            .contains("--- Slide 1 ---\nBeam deflection & stiffness"),
        "{}",
        extracted.text
    );
    assert!(
        extracted
            .text
            .contains("Speaker notes: Remind the class about units")
    );
    assert!(extracted.text.contains("--- Slide 2 ---\nWorked example"));
    assert_eq!(extracted.images.len(), 1);
    assert_eq!(extracted.images[0].bytes, PNG);
    assert!(!extracted.text.contains("macro"));
    Ok(())
}

#[test]
fn a_zip_bomb_is_refused() -> Outcome {
    let zeros = vec![0u8; 60 * 1024 * 1024];
    let bomb = archive(
        &[
            ("xl/workbook.xml", b"<workbook/>"),
            ("xl/worksheets/sheet1.xml", &zeros),
        ],
        CompressionMethod::Deflated,
    )?;
    assert!(bomb.len() < MAX_FILE_BYTES);
    assert!(matches!(
        extract(Kind::Xlsx, &bomb),
        Err(Refusal::Unsafe(_))
    ));
    Ok(())
}

#[test]
fn deeply_nested_entries_are_refused() -> Outcome {
    let name = format!("ppt/{}slide.xml", "deeper/".repeat(20));
    let nested = archive(
        &[("ppt/presentation.xml", b"<p/>"), (&name, b"<p/>")],
        CompressionMethod::Stored,
    )?;
    assert!(matches!(
        extract(Kind::Pptx, &nested),
        Err(Refusal::Unsafe(_))
    ));
    Ok(())
}

#[test]
fn a_part_larger_than_it_declares_is_refused() -> Outcome {
    let mut lying = archive(
        &[
            ("ppt/presentation.xml", b"<p/>"),
            ("ppt/slides/slide1.xml", &[b'x'; 4096]),
        ],
        CompressionMethod::Stored,
    )?;
    let size = 4096u32.to_le_bytes();
    let smaller = 16u32.to_le_bytes();
    let mut at = 0;
    while let Some(found) = lying[at..].windows(4).position(|window| window == size) {
        let index = at + found;
        lying[index..index + 4].copy_from_slice(&smaller);
        at = index + 4;
    }
    assert!(extract(Kind::Pptx, &lying).is_err());
    Ok(())
}

#[test]
fn an_oversized_file_is_refused_before_it_is_read() {
    assert_eq!(
        extract(Kind::Csv, &vec![b'a'; MAX_FILE_BYTES + 1]),
        Err(Refusal::TooLarge)
    );
}

#[test]
fn a_word_document_gives_its_paragraphs() -> Outcome {
    let extracted = extract(Kind::Docx, &docx(&[])?)?;
    assert_eq!(
        extracted.text,
        "Viva questions\nExplain Ohm's law with an example."
    );
    assert_eq!(extracted.images.len(), 0);
    Ok(())
}

#[test]
fn a_word_document_with_macros_is_refused() -> Outcome {
    let macros = docx(&[("word/vbaProject.bin", b"\xD0\xCF\x11\xE0")])?;
    assert_eq!(
        extract(Kind::Docx, &macros),
        Err(Refusal::Unsafe("it contains macros"))
    );
    Ok(())
}

#[test]
fn a_word_zip_bomb_is_refused() -> Outcome {
    let zeros = vec![0u8; 60 * 1024 * 1024];
    let bomb = docx(&[("word/media/padding.bin", &zeros)])?;
    assert!(bomb.len() < MAX_FILE_BYTES);
    assert_eq!(sniff(&bomb), Ok(Kind::Docx));
    assert!(matches!(
        extract(Kind::Docx, &bomb),
        Err(Refusal::Unsafe(_))
    ));
    Ok(())
}

#[test]
fn a_pdf_without_a_text_layer_says_so() -> Outcome {
    let extracted = extract(Kind::Pdf, &pdf(None, false)?)?;
    assert!(extracted.textless);
    assert!(extracted.notes.iter().any(|note| note == super::NO_TEXT));
    assert!(!extract(Kind::Pdf, &pdf(Some("Text"), false)?)?.textless);
    Ok(())
}
