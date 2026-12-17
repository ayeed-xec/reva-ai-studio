use time::OffsetDateTime;
use uuid::Uuid;

#[derive(Clone, Copy, Debug, PartialEq, Eq, sqlx::Type)]
#[sqlx(transparent)]
pub struct AuditId(Uuid);

impl AuditId {
    pub fn generate() -> Self {
        Self(Uuid::now_v7())
    }

    pub fn from_uuid(id: Uuid) -> Self {
        Self(id)
    }

    pub fn as_uuid(self) -> Uuid {
        self.0
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct AuditFilter<'a> {
    pub actor: Option<Uuid>,
    pub action: Option<&'a str>,
    pub from: Option<OffsetDateTime>,
    pub to: Option<OffsetDateTime>,
    pub plugin: Option<&'a str>,
    pub hide_anonymous_refusals: bool,
}

impl AuditFilter<'_> {
    pub(crate) fn action_pattern(&self) -> Option<String> {
        self.action.map(|text| {
            let escaped = text.chars().fold(String::new(), |mut pattern, c| {
                if matches!(c, '\\' | '%' | '_') {
                    pattern.push('\\');
                }
                pattern.push(c);
                pattern
            });
            format!("%{escaped}%")
        })
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct AuditPosition {
    pub at: OffsetDateTime,
    pub id: AuditId,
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
    pub target: Option<Uuid>,
    pub detail: Option<String>,
}
