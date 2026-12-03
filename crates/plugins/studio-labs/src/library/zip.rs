use miniz_oxide::inflate::decompress_to_vec_with_limit;

const END_OF_DIRECTORY: u32 = 0x0605_4b50;
const DIRECTORY_ENTRY: u32 = 0x0201_4b50;
const LOCAL_HEADER: u32 = 0x0403_4b50;
const END_LENGTH: usize = 22;
const ENTRY_LENGTH: usize = 46;
const LOCAL_LENGTH: usize = 30;
const MAX_COMMENT: usize = 0xffff;
const STORED: u16 = 0;
const DEFLATED: u16 = 8;
const ENCRYPTED: u16 = 1;
const MIB: usize = 1024 * 1024;

pub struct Limits {
    pub entries: usize,
    pub file_bytes: usize,
    pub total_bytes: usize,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Entry {
    pub path: String,
    pub bytes: Vec<u8>,
}

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum ZipError {
    #[error(
        "The file is not a .zip archive. Make the bundle with your computer's \"Compress\" or with zip -r."
    )]
    NotZip,
    #[error("The .zip archive is damaged: {0}. Make the bundle again and upload the new file.")]
    Damaged(&'static str),
    #[error(
        "{0} is encrypted. Make the bundle again without a password; the studio keeps it private."
    )]
    Encrypted(String),
    #[error(
        "{0} is packed in a way the studio cannot read. Make the bundle with your computer's \"Compress\" or with zip -r."
    )]
    Unsupported(String),
    #[error("{0} is not a safe path inside the bundle. Keep every file inside its lab folder.")]
    UnsafePath(String),
    #[error("{0} is larger than {1} MB. Keep each file in the bundle under {1} MB.")]
    FileTooLarge(String, usize),
    #[error("The bundle unpacks to more than {0} MB. Split it into smaller bundles.")]
    TooLarge(usize),
    #[error("The bundle holds more than {0} files. Split it into smaller bundles.")]
    TooManyFiles(usize),
}

const CRC_TABLE: [u32; 256] = crc_table();

#[allow(clippy::cast_possible_truncation)]
const fn crc_table() -> [u32; 256] {
    let mut table = [0_u32; 256];
    let mut index = 0;
    while index < 256 {
        let mut value = index as u32;
        let mut bit = 0;
        while bit < 8 {
            value = if value & 1 == 1 {
                0xedb8_8320 ^ (value >> 1)
            } else {
                value >> 1
            };
            bit += 1;
        }
        table[index] = value;
        index += 1;
    }
    table
}

pub fn crc32(bytes: &[u8]) -> u32 {
    !bytes.iter().fold(!0_u32, |crc, &byte| {
        let low = crc.to_le_bytes()[0];
        CRC_TABLE[usize::from(low ^ byte)] ^ (crc >> 8)
    })
}

fn u16_at(bytes: &[u8], at: usize) -> Result<u16, ZipError> {
    bytes
        .get(at..at.saturating_add(2))
        .and_then(|slice| slice.try_into().ok())
        .map(u16::from_le_bytes)
        .ok_or(ZipError::Damaged("a record ends early"))
}

fn u32_at(bytes: &[u8], at: usize) -> Result<u32, ZipError> {
    bytes
        .get(at..at.saturating_add(4))
        .and_then(|slice| slice.try_into().ok())
        .map(u32::from_le_bytes)
        .ok_or(ZipError::Damaged("a record ends early"))
}

fn size_at(bytes: &[u8], at: usize) -> Result<usize, ZipError> {
    usize::try_from(u32_at(bytes, at)?).map_err(|_| ZipError::Damaged("a size is too large"))
}

fn end_of_directory(bytes: &[u8]) -> Result<usize, ZipError> {
    let last = bytes
        .len()
        .checked_sub(END_LENGTH)
        .ok_or(ZipError::NotZip)?;
    let first = last.saturating_sub(MAX_COMMENT);
    (first..=last)
        .rev()
        .find(|&at| u32_at(bytes, at).is_ok_and(|signature| signature == END_OF_DIRECTORY))
        .ok_or(ZipError::NotZip)
}

fn is_safe(name: &str) -> bool {
    !name.starts_with('/')
        && !name.contains('\\')
        && !name.contains(':')
        && name.split('/').all(|part| part != ".." && part != ".")
}

fn ignored(path: &str) -> bool {
    path.ends_with('/')
        || path
            .split('/')
            .any(|part| part.starts_with('.') || part == "__MACOSX")
}

fn contents(bytes: &[u8], entry: &[u8], path: &str, limits: &Limits) -> Result<Vec<u8>, ZipError> {
    if u16_at(entry, 8)? & ENCRYPTED != 0 {
        return Err(ZipError::Encrypted(path.to_owned()));
    }
    let method = u16_at(entry, 10)?;
    let crc = u32_at(entry, 16)?;
    let packed = size_at(entry, 20)?;
    let size = size_at(entry, 24)?;
    if size > limits.file_bytes {
        return Err(ZipError::FileTooLarge(
            path.to_owned(),
            limits.file_bytes / MIB,
        ));
    }
    let local = size_at(entry, 42)?;
    if u32_at(bytes, local)? != LOCAL_HEADER {
        return Err(ZipError::Damaged("a file header is missing"));
    }
    let start = local
        .saturating_add(LOCAL_LENGTH)
        .saturating_add(usize::from(u16_at(bytes, local.saturating_add(26))?))
        .saturating_add(usize::from(u16_at(bytes, local.saturating_add(28))?));
    let data = bytes
        .get(start..start.saturating_add(packed))
        .ok_or(ZipError::Damaged("a file ends early"))?;
    let unpacked = match method {
        STORED => data.to_vec(),
        DEFLATED => decompress_to_vec_with_limit(data, limits.file_bytes)
            .map_err(|_| ZipError::Damaged("a file cannot be unpacked"))?,
        _ => return Err(ZipError::Unsupported(path.to_owned())),
    };
    if unpacked.len() != size || crc32(&unpacked) != crc {
        return Err(ZipError::Damaged("a file does not match its checksum"));
    }
    Ok(unpacked)
}

pub fn read(bytes: &[u8], limits: &Limits) -> Result<Vec<Entry>, ZipError> {
    let end = end_of_directory(bytes)?;
    let count = u16_at(bytes, end + 10)?;
    let directory = u32_at(bytes, end + 16)?;
    if count == u16::MAX || directory == u32::MAX {
        return Err(ZipError::Unsupported("The bundle".to_owned()));
    }
    let count = usize::from(count);
    if count > limits.entries {
        return Err(ZipError::TooManyFiles(limits.entries));
    }
    let mut at = size_at(bytes, end + 16)?;
    let mut entries = Vec::new();
    let mut total = 0_usize;
    for _ in 0..count {
        if u32_at(bytes, at)? != DIRECTORY_ENTRY {
            return Err(ZipError::Damaged("the file list is broken"));
        }
        let entry = bytes
            .get(at..at.saturating_add(ENTRY_LENGTH))
            .ok_or(ZipError::Damaged("the file list ends early"))?;
        let name_length = usize::from(u16_at(entry, 28)?);
        let skipped = usize::from(u16_at(entry, 30)?) + usize::from(u16_at(entry, 32)?);
        let name_at = at + ENTRY_LENGTH;
        let name = bytes
            .get(name_at..name_at.saturating_add(name_length))
            .ok_or(ZipError::Damaged("a file name ends early"))?;
        let path = String::from_utf8_lossy(name).into_owned();
        at = name_at.saturating_add(name_length).saturating_add(skipped);
        if !is_safe(&path) {
            return Err(ZipError::UnsafePath(path));
        }
        if ignored(&path) {
            continue;
        }
        let unpacked = contents(bytes, entry, &path, limits)?;
        total = total.saturating_add(unpacked.len());
        if total > limits.total_bytes {
            return Err(ZipError::TooLarge(limits.total_bytes / MIB));
        }
        entries.push(Entry {
            path,
            bytes: unpacked,
        });
    }
    Ok(entries)
}

#[cfg(test)]
pub(crate) mod tests {
    use std::error::Error;

    use super::*;

    pub(crate) fn archive(
        files: &[(&str, &[u8])],
        deflate: bool,
    ) -> Result<Vec<u8>, Box<dyn Error>> {
        let mut archive = Vec::new();
        let mut directory = Vec::new();
        let method = if deflate { DEFLATED } else { STORED };
        for (name, bytes) in files {
            let packed = if deflate {
                miniz_oxide::deflate::compress_to_vec(bytes, 6)
            } else {
                bytes.to_vec()
            };
            let offset = u32::try_from(archive.len())?;
            let size = u32::try_from(bytes.len())?.to_le_bytes();
            let packed_size = u32::try_from(packed.len())?.to_le_bytes();
            let name_length = u16::try_from(name.len())?.to_le_bytes();
            let crc = crc32(bytes).to_le_bytes();
            archive.extend_from_slice(&LOCAL_HEADER.to_le_bytes());
            archive.extend_from_slice(&[20, 0, 0, 0]);
            archive.extend_from_slice(&method.to_le_bytes());
            archive.extend_from_slice(&[0, 0, 0, 0]);
            archive.extend_from_slice(&crc);
            archive.extend_from_slice(&packed_size);
            archive.extend_from_slice(&size);
            archive.extend_from_slice(&name_length);
            archive.extend_from_slice(&[0, 0]);
            archive.extend_from_slice(name.as_bytes());
            archive.extend_from_slice(&packed);
            directory.extend_from_slice(&DIRECTORY_ENTRY.to_le_bytes());
            directory.extend_from_slice(&[20, 0, 20, 0, 0, 0]);
            directory.extend_from_slice(&method.to_le_bytes());
            directory.extend_from_slice(&[0, 0, 0, 0]);
            directory.extend_from_slice(&crc);
            directory.extend_from_slice(&packed_size);
            directory.extend_from_slice(&size);
            directory.extend_from_slice(&name_length);
            directory.extend_from_slice(&[0; 12]);
            directory.extend_from_slice(&offset.to_le_bytes());
            directory.extend_from_slice(name.as_bytes());
        }
        let count = u16::try_from(files.len())?.to_le_bytes();
        let directory_at = u32::try_from(archive.len())?.to_le_bytes();
        let directory_size = u32::try_from(directory.len())?.to_le_bytes();
        archive.extend_from_slice(&directory);
        archive.extend_from_slice(&END_OF_DIRECTORY.to_le_bytes());
        archive.extend_from_slice(&[0, 0, 0, 0]);
        archive.extend_from_slice(&count);
        archive.extend_from_slice(&count);
        archive.extend_from_slice(&directory_size);
        archive.extend_from_slice(&directory_at);
        archive.extend_from_slice(&[0, 0]);
        Ok(archive)
    }

    const LIMITS: Limits = Limits {
        entries: 10,
        file_bytes: 64,
        total_bytes: 100,
    };

    #[test]
    fn crc32_matches_the_published_check_value() {
        assert_eq!(crc32(b"123456789"), 0xcbf4_3926);
    }

    #[test]
    fn stored_and_deflated_files_come_back_with_their_paths() -> Result<(), Box<dyn Error>> {
        let text: &[u8] = b"cells cells cells cells cells";
        for deflate in [false, true] {
            let packed = archive(&[("lab/a.txt", text), ("lab/", b"")], deflate)?;

            assert_eq!(
                read(&packed, &LIMITS)?,
                vec![Entry {
                    path: "lab/a.txt".to_owned(),
                    bytes: text.to_vec(),
                }]
            );
        }
        Ok(())
    }

    #[test]
    fn mac_folders_and_hidden_files_are_left_out() -> Result<(), Box<dyn Error>> {
        let packed = archive(
            &[
                ("__MACOSX/lab/._a.txt", b"x"),
                ("lab/.DS_Store", b"x"),
                ("lab/.ipynb_checkpoints/a.ipynb", b"x"),
                ("lab/a.txt", b"a"),
            ],
            false,
        )?;

        let paths: Vec<String> = read(&packed, &LIMITS)?
            .into_iter()
            .map(|entry| entry.path)
            .collect();
        assert_eq!(paths, ["lab/a.txt"]);
        Ok(())
    }

    #[test]
    fn paths_that_leave_the_bundle_are_refused() -> Result<(), Box<dyn Error>> {
        for name in ["../escape.txt", "/etc/passwd", "lab/../../x", "C:\\x"] {
            let packed = archive(&[(name, b"x")], false)?;
            assert!(matches!(
                read(&packed, &LIMITS),
                Err(ZipError::UnsafePath(_))
            ));
        }
        Ok(())
    }

    #[test]
    fn large_files_and_bundles_are_refused() -> Result<(), Box<dyn Error>> {
        let big = [7_u8; 65];
        assert!(matches!(
            read(&archive(&[("a", &big)], true)?, &LIMITS),
            Err(ZipError::FileTooLarge(..))
        ));
        let half = [7_u8; 60];
        assert!(matches!(
            read(&archive(&[("a", &half), ("b", &half)], false)?, &LIMITS),
            Err(ZipError::TooLarge(_))
        ));
        Ok(())
    }

    #[test]
    fn a_damaged_file_is_caught_by_its_checksum() -> Result<(), Box<dyn Error>> {
        let mut packed = archive(&[("a.txt", b"alpha")], false)?;
        let at = LOCAL_LENGTH + "a.txt".len();
        if let Some(byte) = packed.get_mut(at) {
            *byte = b'A';
        }

        assert!(matches!(read(&packed, &LIMITS), Err(ZipError::Damaged(_))));
        Ok(())
    }

    #[test]
    fn other_files_are_not_zip_archives() {
        assert_eq!(read(b"not a zip", &LIMITS), Err(ZipError::NotZip));
    }
}
