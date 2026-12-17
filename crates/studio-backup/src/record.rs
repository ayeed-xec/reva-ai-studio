use time::OffsetDateTime;

pub struct Archived {
    pub name: String,
    pub size_bytes: u64,
    pub sha256: String,
    pub tables: usize,
    pub files: usize,
    pub copy: Option<Result<(), String>>,
}

pub struct Run<'a> {
    pub started: OffsetDateTime,
    pub finished: OffsetDateTime,
    pub result: Result<&'a Archived, String>,
}
