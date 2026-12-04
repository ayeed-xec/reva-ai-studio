use std::fs::{self, File, OpenOptions};
use std::io::{self, BufWriter, Read, Seek, SeekFrom, Write};
use std::path::Path;

use miniz_oxide::inflate::stream::{InflateState, inflate};
use miniz_oxide::{DataFormat, MZError, MZFlush, MZStatus};

const END_OF_DIRECTORY: u32 = 0x0605_4b50;
const ZIP64_LOCATOR: u32 = 0x0706_4b50;
const ZIP64_END: u32 = 0x0606_4b50;
const DIRECTORY_ENTRY: u32 = 0x0201_4b50;
const LOCAL_HEADER: u32 = 0x0403_4b50;
const END_LENGTH: u64 = 22;
const LOCATOR_LENGTH: u64 = 20;
const ENTRY_LENGTH: usize = 46;
const LOCAL_LENGTH: usize = 30;
const MAX_COMMENT: u64 = 0xffff;
const MAX_DIRECTORY_BYTES: u64 = 64 * 1_024 * 1_024;
const ZIP64_EXTRA: u16 = 0x0001;
const STORED: u16 = 0;
const DEFLATED: u16 = 8;
const ENCRYPTED: u16 = 1;
const CHUNK: usize = 64 * 1_024;
const MAX_COMPONENT_CHARS: usize = 200;
const MAX_DEPTH: usize = 12;
const ZIP_MAGIC: [u8; 4] = [0x50, 0x4b, 0x03, 0x04];
const EMPTY_ZIP_MAGIC: [u8; 4] = [0x50, 0x4b, 0x05, 0x06];

pub(crate) struct Limits {
    pub(crate) total_bytes: u64,
    pub(crate) file_bytes: u64,
    pub(crate) entries: usize,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Unpacked {
    pub(crate) files: u32,
    pub(crate) bytes: u64,
}

#[derive(Debug, thiserror::Error)]
pub(crate) enum UnzipError {
    #[error("The download from Kaggle is not a .zip archive the studio can read.")]
    NotZip,
    #[error("The download from Kaggle is damaged ({0}). Import it again.")]
    Damaged(&'static str),
    #[error("{0} in the download is protected by a password, so the studio cannot unpack it.")]
    Encrypted(String),
    #[error("{0} is packed in a way the studio cannot read.")]
    Unsupported(String),
    #[error("{0} has a name the studio cannot keep as a file.")]
    UnsafePath(String),
    #[error("{0} is larger than the biggest single file the dataset library keeps.")]
    FileTooLarge(String),
    #[error(
        "The dataset unpacks to more than the space you have left. Delete a dataset you no longer need, or ask for more storage."
    )]
    TooLarge,
    #[error("The dataset holds more than {0} files, more than the studio unpacks at once.")]
    TooManyFiles(usize),
    #[error("the download could not be unpacked: {0}")]
    Io(#[from] io::Error),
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

fn crc_update(crc: u32, bytes: &[u8]) -> u32 {
    bytes.iter().fold(crc, |crc, &byte| {
        let low = crc.to_le_bytes()[0];
        CRC_TABLE[usize::from(low ^ byte)] ^ (crc >> 8)
    })
}

fn u16_at(bytes: &[u8], at: usize) -> Result<u16, UnzipError> {
    bytes
        .get(at..at.saturating_add(2))
        .and_then(|slice| slice.try_into().ok())
        .map(u16::from_le_bytes)
        .ok_or(UnzipError::Damaged("a record ends early"))
}

fn u32_at(bytes: &[u8], at: usize) -> Result<u32, UnzipError> {
    bytes
        .get(at..at.saturating_add(4))
        .and_then(|slice| slice.try_into().ok())
        .map(u32::from_le_bytes)
        .ok_or(UnzipError::Damaged("a record ends early"))
}

fn u64_at(bytes: &[u8], at: usize) -> Result<u64, UnzipError> {
    bytes
        .get(at..at.saturating_add(8))
        .and_then(|slice| slice.try_into().ok())
        .map(u64::from_le_bytes)
        .ok_or(UnzipError::Damaged("a record ends early"))
}

fn index(value: u64) -> Result<usize, UnzipError> {
    usize::try_from(value).map_err(|_| UnzipError::Damaged("a size is too large"))
}

fn wide(value: usize) -> u64 {
    u64::try_from(value).unwrap_or(u64::MAX)
}

fn read_at(file: &mut File, at: u64, length: usize) -> Result<Vec<u8>, UnzipError> {
    file.seek(SeekFrom::Start(at))?;
    let mut bytes = vec![0_u8; length];
    file.read_exact(&mut bytes)
        .map_err(|_| UnzipError::Damaged("the archive ends early"))?;
    Ok(bytes)
}

pub(crate) fn is_zip(path: &Path) -> Result<bool, io::Error> {
    let mut start = [0_u8; 4];
    let mut file = File::open(path)?;
    let mut read = 0;
    while let Some(rest) = start.get_mut(read..).filter(|rest| !rest.is_empty()) {
        let now = file.read(rest)?;
        if now == 0 {
            return Ok(false);
        }
        read += now;
    }
    Ok(start == ZIP_MAGIC || start == EMPTY_ZIP_MAGIC)
}

struct Directory {
    count: u64,
    offset: u64,
    size: u64,
}

fn directory(file: &mut File) -> Result<Directory, UnzipError> {
    let length = file.seek(SeekFrom::End(0))?;
    if length < END_LENGTH {
        return Err(UnzipError::NotZip);
    }
    let tail_length = (END_LENGTH + MAX_COMMENT).min(length);
    let tail_start = length - tail_length;
    let tail = read_at(file, tail_start, index(tail_length)?)?;
    let last = tail.len().saturating_sub(index(END_LENGTH)?);
    let end = (0..=last)
        .rev()
        .find(|&at| u32_at(&tail, at).is_ok_and(|signature| signature == END_OF_DIRECTORY))
        .ok_or(UnzipError::NotZip)?;
    let count = u16_at(&tail, end + 10)?;
    let size = u32_at(&tail, end + 12)?;
    let offset = u32_at(&tail, end + 16)?;
    if count != u16::MAX && size != u32::MAX && offset != u32::MAX {
        return Ok(Directory {
            count: u64::from(count),
            offset: u64::from(offset),
            size: u64::from(size),
        });
    }
    let missing = UnzipError::Damaged("the large-archive record is missing");
    let locator_at = (tail_start + wide(end))
        .checked_sub(LOCATOR_LENGTH)
        .ok_or(missing)?;
    let locator = read_at(file, locator_at, index(LOCATOR_LENGTH)?)?;
    if u32_at(&locator, 0)? != ZIP64_LOCATOR {
        return Err(UnzipError::Damaged("the large-archive record is missing"));
    }
    let record = read_at(file, u64_at(&locator, 8)?, 56)?;
    if u32_at(&record, 0)? != ZIP64_END {
        return Err(UnzipError::Damaged("the large-archive record is broken"));
    }
    Ok(Directory {
        count: u64_at(&record, 32)?,
        size: u64_at(&record, 40)?,
        offset: u64_at(&record, 48)?,
    })
}

struct Entry {
    path: String,
    method: u16,
    flags: u16,
    crc: u32,
    packed: u64,
    size: u64,
    local: u64,
}

fn widened(entry: &mut Entry, extra: &[u8]) -> Result<(), UnzipError> {
    let mut at = 0;
    while at + 4 <= extra.len() {
        let id = u16_at(extra, at)?;
        let length = usize::from(u16_at(extra, at + 2)?);
        let body = extra
            .get(at + 4..at + 4 + length)
            .ok_or(UnzipError::Damaged("an extra field ends early"))?;
        if id == ZIP64_EXTRA {
            let mut read = 0;
            if entry.size == u64::from(u32::MAX) {
                entry.size = u64_at(body, read)?;
                read += 8;
            }
            if entry.packed == u64::from(u32::MAX) {
                entry.packed = u64_at(body, read)?;
                read += 8;
            }
            if entry.local == u64::from(u32::MAX) {
                entry.local = u64_at(body, read)?;
            }
            return Ok(());
        }
        at += 4 + length;
    }
    Ok(())
}

fn entries(file: &mut File, limits: &Limits) -> Result<Vec<Entry>, UnzipError> {
    let found = directory(file)?;
    if found.size > MAX_DIRECTORY_BYTES {
        return Err(UnzipError::TooManyFiles(limits.entries));
    }
    let bytes = read_at(file, found.offset, index(found.size)?)?;
    let mut at = 0;
    let mut entries = Vec::new();
    for _ in 0..found.count {
        if u32_at(&bytes, at)? != DIRECTORY_ENTRY {
            return Err(UnzipError::Damaged("the file list is broken"));
        }
        let header = bytes
            .get(at..at + ENTRY_LENGTH)
            .ok_or(UnzipError::Damaged("the file list ends early"))?;
        let name_length = usize::from(u16_at(header, 28)?);
        let extra_length = usize::from(u16_at(header, 30)?);
        let comment_length = usize::from(u16_at(header, 32)?);
        let name_at = at + ENTRY_LENGTH;
        let name = bytes
            .get(name_at..name_at + name_length)
            .ok_or(UnzipError::Damaged("a file name ends early"))?;
        let extra = bytes
            .get(name_at + name_length..name_at + name_length + extra_length)
            .ok_or(UnzipError::Damaged("a file record ends early"))?;
        let mut entry = Entry {
            path: String::from_utf8_lossy(name).into_owned(),
            flags: u16_at(header, 8)?,
            method: u16_at(header, 10)?,
            crc: u32_at(header, 16)?,
            packed: u64::from(u32_at(header, 20)?),
            size: u64::from(u32_at(header, 24)?),
            local: u64::from(u32_at(header, 42)?),
        };
        widened(&mut entry, extra)?;
        at = name_at + name_length + extra_length + comment_length;
        if !ignored(&entry.path) {
            entries.push(entry);
            if entries.len() > limits.entries {
                return Err(UnzipError::TooManyFiles(limits.entries));
            }
        }
    }
    Ok(entries)
}

fn ignored(path: &str) -> bool {
    path.ends_with('/')
        || path.split('/').any(|part| {
            (part.starts_with('.') && !matches!(part, "." | "..")) || part == "__MACOSX"
        })
}

pub(crate) fn safe_path(path: &str) -> bool {
    let parts: Vec<&str> = path.split('/').collect();
    parts.len() <= MAX_DEPTH
        && parts.iter().all(|part| {
            !part.is_empty()
                && !part.starts_with('.')
                && part.chars().count() <= MAX_COMPONENT_CHARS
                && !part
                    .chars()
                    .any(|character| character.is_control() || matches!(character, '\\' | ':'))
        })
}

fn data_start(file: &mut File, entry: &Entry) -> Result<u64, UnzipError> {
    let header = read_at(file, entry.local, LOCAL_LENGTH)?;
    if u32_at(&header, 0)? != LOCAL_HEADER {
        return Err(UnzipError::Damaged("a file header is missing"));
    }
    let skip = u64::from(u16_at(&header, 26)?) + u64::from(u16_at(&header, 28)?);
    Ok(entry.local + wide(LOCAL_LENGTH) + skip)
}

struct Sink {
    out: BufWriter<File>,
    written: u64,
    expected: u64,
    crc: u32,
}

impl Sink {
    fn take(&mut self, bytes: &[u8]) -> Result<(), UnzipError> {
        self.written = self.written.saturating_add(wide(bytes.len()));
        if self.written > self.expected {
            return Err(UnzipError::Damaged("a file is larger than it says"));
        }
        self.crc = crc_update(self.crc, bytes);
        self.out.write_all(bytes)?;
        Ok(())
    }

    fn finish(mut self, crc: u32) -> Result<(), UnzipError> {
        self.out.flush()?;
        if self.written != self.expected || !self.crc != crc {
            return Err(UnzipError::Damaged("a file does not match its checksum"));
        }
        Ok(())
    }
}

fn next_chunk<'a>(
    file: &mut File,
    buffer: &'a mut [u8],
    left: &mut u64,
) -> Result<&'a mut [u8], UnzipError> {
    let take = usize::try_from((*left).min(wide(buffer.len()))).unwrap_or(buffer.len());
    let chunk = buffer
        .get_mut(..take)
        .ok_or(UnzipError::Damaged("a file is broken"))?;
    file.read_exact(chunk)
        .map_err(|_| UnzipError::Damaged("a file ends early"))?;
    *left -= wide(take);
    Ok(chunk)
}

fn copy_stored(file: &mut File, sink: &mut Sink, packed: u64) -> Result<(), UnzipError> {
    let mut left = packed;
    let mut buffer = vec![0_u8; CHUNK];
    while left > 0 {
        let chunk = next_chunk(file, &mut buffer, &mut left)?;
        sink.take(chunk)?;
    }
    Ok(())
}

fn copy_deflated(file: &mut File, sink: &mut Sink, packed: u64) -> Result<(), UnzipError> {
    let mut state = InflateState::new_boxed(DataFormat::Raw);
    let mut input = vec![0_u8; CHUNK];
    let mut output = vec![0_u8; CHUNK];
    let mut left = packed;
    let (mut start, mut end) = (0_usize, 0_usize);
    loop {
        if start == end && left > 0 {
            end = next_chunk(file, &mut input, &mut left)?.len();
            start = 0;
        }
        let available = input
            .get(start..end)
            .ok_or(UnzipError::Damaged("a file is broken"))?;
        let result = inflate(&mut state, available, &mut output, MZFlush::None);
        start += result.bytes_consumed;
        let produced = output
            .get(..result.bytes_written)
            .ok_or(UnzipError::Damaged("a file is broken"))?;
        sink.take(produced)?;
        let stalled = result.bytes_consumed == 0 && result.bytes_written == 0;
        let can_refill = start == end && left > 0;
        match result.status {
            Ok(MZStatus::StreamEnd) => return Ok(()),
            Ok(_) | Err(MZError::Buf) if !stalled || can_refill => {}
            _ => return Err(UnzipError::Damaged("a file cannot be unpacked")),
        }
    }
}

fn unpack_one(file: &mut File, into: &Path, entry: &Entry) -> Result<(), UnzipError> {
    if entry.flags & ENCRYPTED != 0 {
        return Err(UnzipError::Encrypted(entry.path.clone()));
    }
    let start = data_start(file, entry)?;
    let target = into.join(&entry.path);
    if let Some(parent) = target.parent() {
        fs::create_dir_all(parent)?;
    }
    let out = OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&target)
        .map_err(|error| {
            if error.kind() == io::ErrorKind::AlreadyExists {
                UnzipError::UnsafePath(entry.path.clone())
            } else {
                error.into()
            }
        })?;
    let mut sink = Sink {
        out: BufWriter::new(out),
        written: 0,
        expected: entry.size,
        crc: !0,
    };
    file.seek(SeekFrom::Start(start))?;
    match entry.method {
        STORED => copy_stored(file, &mut sink, entry.packed)?,
        DEFLATED => copy_deflated(file, &mut sink, entry.packed)?,
        _ => return Err(UnzipError::Unsupported(entry.path.clone())),
    }
    sink.finish(entry.crc)
}

pub(crate) fn unpack(archive: &Path, into: &Path, limits: &Limits) -> Result<Unpacked, UnzipError> {
    let mut file = File::open(archive)?;
    let entries = entries(&mut file, limits)?;
    let mut total: u64 = 0;
    for entry in &entries {
        if !safe_path(&entry.path) {
            return Err(UnzipError::UnsafePath(entry.path.clone()));
        }
        if entry.size > limits.file_bytes {
            return Err(UnzipError::FileTooLarge(entry.path.clone()));
        }
        total = total.saturating_add(entry.size);
        if total > limits.total_bytes {
            return Err(UnzipError::TooLarge);
        }
    }
    for entry in &entries {
        unpack_one(&mut file, into, entry)?;
    }
    Ok(Unpacked {
        files: u32::try_from(entries.len()).unwrap_or(u32::MAX),
        bytes: total,
    })
}

#[cfg(test)]
mod tests {
    use std::error::Error;
    use std::path::PathBuf;

    use uuid::Uuid;

    use super::{Limits, UnzipError, crc_update, is_zip, safe_path, unpack};

    fn crc32(bytes: &[u8]) -> u32 {
        !crc_update(!0, bytes)
    }

    fn le16(value: usize) -> [u8; 2] {
        u16::try_from(value).unwrap_or(u16::MAX).to_le_bytes()
    }

    fn le32(value: usize) -> [u8; 4] {
        u32::try_from(value).unwrap_or(u32::MAX).to_le_bytes()
    }

    fn zip(files: &[(&str, &[u8], bool)]) -> Vec<u8> {
        let mut out = Vec::new();
        let mut directory = Vec::new();
        for (name, content, deflate) in files {
            let packed = if *deflate {
                miniz_oxide::deflate::compress_to_vec(content, 6)
            } else {
                content.to_vec()
            };
            let method: [u8; 2] = if *deflate { le16(8) } else { le16(0) };
            let local = le32(out.len());
            let crc = crc32(content).to_le_bytes();
            out.extend_from_slice(&0x0403_4b50_u32.to_le_bytes());
            out.extend_from_slice(&le16(20));
            out.extend_from_slice(&le16(0));
            out.extend_from_slice(&method);
            out.extend_from_slice(&[0; 4]);
            out.extend_from_slice(&crc);
            out.extend_from_slice(&le32(packed.len()));
            out.extend_from_slice(&le32(content.len()));
            out.extend_from_slice(&le16(name.len()));
            out.extend_from_slice(&le16(0));
            out.extend_from_slice(name.as_bytes());
            out.extend_from_slice(&packed);
            directory.extend_from_slice(&0x0201_4b50_u32.to_le_bytes());
            directory.extend_from_slice(&le16(20));
            directory.extend_from_slice(&le16(20));
            directory.extend_from_slice(&le16(0));
            directory.extend_from_slice(&method);
            directory.extend_from_slice(&[0; 4]);
            directory.extend_from_slice(&crc);
            directory.extend_from_slice(&le32(packed.len()));
            directory.extend_from_slice(&le32(content.len()));
            directory.extend_from_slice(&le16(name.len()));
            directory.extend_from_slice(&[0; 12]);
            directory.extend_from_slice(&local);
            directory.extend_from_slice(name.as_bytes());
        }
        let offset = le32(out.len());
        out.extend_from_slice(&directory);
        out.extend_from_slice(&0x0605_4b50_u32.to_le_bytes());
        out.extend_from_slice(&[0; 4]);
        out.extend_from_slice(&le16(files.len()));
        out.extend_from_slice(&le16(files.len()));
        out.extend_from_slice(&le32(directory.len()));
        out.extend_from_slice(&offset);
        out.extend_from_slice(&le16(0));
        out
    }

    fn scratch() -> Result<PathBuf, Box<dyn Error>> {
        let folder = std::env::temp_dir().join(format!("kaggle-unzip-{}", Uuid::now_v7()));
        std::fs::create_dir_all(folder.join("out"))?;
        Ok(folder)
    }

    fn roomy() -> Limits {
        Limits {
            total_bytes: 1_000_000,
            file_bytes: 1_000_000,
            entries: 100,
        }
    }

    #[test]
    fn unpacks_stored_and_deflated_files_into_folders() -> Result<(), Box<dyn Error>> {
        let folder = scratch()?;
        let big = "sepal,petal\n".repeat(20_000);
        let archive = folder.join("data.zip");
        std::fs::write(
            &archive,
            zip(&[
                ("Iris.csv", big.as_bytes(), true),
                ("images/a.txt", b"hello", false),
                ("__MACOSX/Iris.csv", b"junk", false),
            ]),
        )?;

        assert!(is_zip(&archive)?);
        let unpacked = unpack(&archive, &folder.join("out"), &roomy())?;

        assert_eq!(unpacked.files, 2);
        assert_eq!(std::fs::read_to_string(folder.join("out/Iris.csv"))?, big);
        assert_eq!(std::fs::read(folder.join("out/images/a.txt"))?, b"hello");
        assert!(!folder.join("out/__MACOSX").exists());
        std::fs::remove_dir_all(folder)?;
        Ok(())
    }

    #[test]
    fn refuses_paths_that_escape_and_archives_over_the_limit() -> Result<(), Box<dyn Error>> {
        let folder = scratch()?;
        let archive = folder.join("bad.zip");
        std::fs::write(&archive, zip(&[("../escape.txt", b"x", false)]))?;
        assert!(matches!(
            unpack(&archive, &folder.join("out"), &roomy()),
            Err(UnzipError::UnsafePath(_))
        ));
        std::fs::write(&archive, zip(&[("big.csv", &[b'a'; 4_000], true)]))?;
        let tight = Limits {
            total_bytes: 1_000,
            file_bytes: 10_000,
            entries: 10,
        };
        assert!(matches!(
            unpack(&archive, &folder.join("out"), &tight),
            Err(UnzipError::TooLarge)
        ));
        std::fs::write(&archive, b"not a zip at all, just some text")?;
        assert!(!is_zip(&archive)?);
        assert!(matches!(
            unpack(&archive, &folder.join("out"), &roomy()),
            Err(UnzipError::NotZip)
        ));
        assert!(!folder.join("escape.txt").exists());
        std::fs::remove_dir_all(folder)?;
        Ok(())
    }

    #[test]
    fn a_file_that_lies_about_its_size_is_refused() -> Result<(), Box<dyn Error>> {
        let folder = scratch()?;
        let mut bytes = zip(&[("a.csv", &[b'a'; 2_000], true)]);
        let at = bytes
            .windows(4)
            .rposition(|window| window == 0x0201_4b50_u32.to_le_bytes())
            .ok_or("no directory")?;
        if let Some(size) = bytes.get_mut(at + 24..at + 28) {
            size.copy_from_slice(&100_u32.to_le_bytes());
        }
        let archive = folder.join("liar.zip");
        std::fs::write(&archive, bytes)?;
        assert!(matches!(
            unpack(&archive, &folder.join("out"), &roomy()),
            Err(UnzipError::Damaged(_))
        ));
        std::fs::remove_dir_all(folder)?;
        Ok(())
    }

    #[test]
    fn safe_paths_stay_inside_the_dataset() {
        assert!(safe_path("train.csv"));
        assert!(safe_path("images/cat 1.png"));
        assert!(!safe_path("../x"));
        assert!(!safe_path("/etc/passwd"));
        assert!(!safe_path("a\\b"));
        assert!(!safe_path("c:x"));
    }
}
