use time::OffsetDateTime;
use uuid::Uuid;

#[derive(Clone, Copy, Debug, PartialEq, Eq, sqlx::Type)]
#[sqlx(transparent)]
pub struct AuditId(Uuid);

impl AuditId {
    pub fn generate() -> Self {
        Self(Uuid::now_v7())
    }
}

pub struct NewAuditEvent<'a> {
    pub id: AuditId,
    pub request_id: &'a str,
    pub actor: Option<Uuid>,
    pub method: &'a str,
    pub path: &'a str,
    pub plugin: Option<&'a str>,
    pub at: OffsetDateTime,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AuditEvent {
    pub id: AuditId,
    pub request_id: String,
    pub actor: Option<Uuid>,
    pub method: String,
    pub path: String,
    pub plugin: Option<String>,
    pub status: Option<u16>,
    pub created_at: OffsetDateTime,
}
