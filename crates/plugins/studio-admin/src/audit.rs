use serde::{Deserialize, Serialize};
use studio_db::audit::{AuditEvent, AuditFilter, AuditId, AuditPosition};
use time::OffsetDateTime;
use time::format_description::well_known::Rfc3339;
use uuid::Uuid;

use crate::people::{Names, Person};
use crate::summary::summary;

const CSV_HEADER: &str = "time,actor,actor_id,method,path,plugin,status,request_id,detail";
const HOST_AREA: &str = "host";
const FORMULA_STARTS: [char; 6] = ['=', '+', '-', '@', '\t', '\r'];

#[derive(Clone, Debug, Default, Deserialize)]
pub(crate) struct AuditQuery {
    actor: Option<Uuid>,
    action: Option<String>,
    #[serde(default, with = "time::serde::rfc3339::option")]
    from: Option<OffsetDateTime>,
    #[serde(default, with = "time::serde::rfc3339::option")]
    to: Option<OffsetDateTime>,
    area: Option<String>,
    #[serde(default)]
    anonymous_refusals: bool,
}

#[derive(Clone, Debug, Default, Deserialize)]
pub(crate) struct PageQuery {
    cursor: Option<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
pub(crate) enum AuditQueryError {
    #[error("The time range ends before it starts. Choose a To date after the From date.")]
    EmptyRange,
    #[error("The link to older entries is not valid. Reload the audit log and try again.")]
    BadCursor,
    #[error(
        "The filters match more than {limit} entries, which is more than one export holds. Narrow the time range or the action and export again."
    )]
    TooManyToExport { limit: u32 },
}

impl AuditQuery {
    pub(crate) fn filter(&self) -> Result<AuditFilter<'_>, AuditQueryError> {
        if let (Some(from), Some(to)) = (self.from, self.to)
            && from >= to
        {
            return Err(AuditQueryError::EmptyRange);
        }
        Ok(AuditFilter {
            actor: self.actor,
            action: self
                .action
                .as_deref()
                .map(str::trim)
                .filter(|action| !action.is_empty()),
            from: self.from,
            to: self.to,
            plugin: self.area.as_deref().map(|area| match area {
                HOST_AREA => "",
                plugin => plugin,
            }),
            hide_anonymous_refusals: !self.anonymous_refusals,
        })
    }
}

impl PageQuery {
    pub(crate) fn after(&self) -> Result<Option<AuditPosition>, AuditQueryError> {
        self.cursor.as_deref().map(position).transpose()
    }
}

fn position(cursor: &str) -> Result<AuditPosition, AuditQueryError> {
    let (nanos, id) = cursor.split_once('.').ok_or(AuditQueryError::BadCursor)?;
    let at = nanos
        .parse::<i128>()
        .ok()
        .and_then(|nanos| OffsetDateTime::from_unix_timestamp_nanos(nanos).ok())
        .ok_or(AuditQueryError::BadCursor)?;
    let id = Uuid::try_parse(id).map_err(|_| AuditQueryError::BadCursor)?;
    Ok(AuditPosition {
        at,
        id: AuditId::from_uuid(id),
    })
}

pub(crate) fn cursor_after(event: &AuditEvent) -> String {
    format!(
        "{}.{}",
        event.created_at.unix_timestamp_nanos(),
        event.id.as_uuid().simple()
    )
}

#[derive(Clone, Debug, Serialize)]
pub(crate) struct AuditEntry {
    id: Uuid,
    #[serde(with = "time::serde::rfc3339")]
    at: OffsetDateTime,
    actor: Option<Person>,
    summary: String,
    method: String,
    path: String,
    plugin: Option<String>,
    status: Option<u16>,
    request_id: String,
    target: Option<Person>,
    detail: Option<String>,
}

impl AuditEntry {
    pub(crate) fn new(event: AuditEvent, names: &Names) -> Self {
        Self {
            id: event.id.as_uuid(),
            at: event.created_at,
            actor: event.actor.map(|actor| names.person(actor)),
            summary: event
                .detail
                .clone()
                .unwrap_or_else(|| summary(&event.method, &event.path, event.plugin.as_deref())),
            method: event.method,
            path: event.path,
            plugin: event.plugin,
            status: event.status,
            request_id: event.request_id,
            target: event.target.map(|target| names.person(target)),
            detail: event.detail,
        }
    }

    fn cells(&self) -> Result<[String; 9], time::error::Format> {
        Ok([
            self.at.format(&Rfc3339)?,
            self.actor
                .as_ref()
                .and_then(|actor| actor.display_name.clone())
                .unwrap_or_default(),
            self.actor
                .as_ref()
                .map(|actor| actor.id.to_string())
                .unwrap_or_default(),
            self.method.clone(),
            self.path.clone(),
            self.plugin.clone().unwrap_or_default(),
            self.status
                .map(|status| status.to_string())
                .unwrap_or_default(),
            self.request_id.clone(),
            self.detail.clone().unwrap_or_default(),
        ])
    }
}

#[derive(Clone, Debug, Serialize)]
pub(crate) struct AuditPage {
    pub(crate) entries: Vec<AuditEntry>,
    pub(crate) next_cursor: Option<String>,
}

pub(crate) fn csv(entries: &[AuditEntry]) -> Result<String, time::error::Format> {
    let mut lines = Vec::with_capacity(entries.len().saturating_add(1));
    lines.push(CSV_HEADER.to_owned());
    for entry in entries {
        let cells = entry.cells()?;
        lines.push(
            cells
                .iter()
                .map(|text| cell(text))
                .collect::<Vec<_>>()
                .join(","),
        );
    }
    let mut document = lines.join("\r\n");
    document.push_str("\r\n");
    Ok(document)
}

fn cell(text: &str) -> String {
    let inert = if text.starts_with(FORMULA_STARTS) {
        format!("'{text}")
    } else {
        text.to_owned()
    };
    if inert.contains([',', '"', '\n', '\r']) {
        format!("\"{}\"", inert.replace('"', "\"\""))
    } else {
        inert
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn entry(
        display_name: Option<&str>,
        path: &str,
    ) -> Result<AuditEntry, Box<dyn std::error::Error>> {
        Ok(AuditEntry {
            id: Uuid::nil(),
            at: OffsetDateTime::from_unix_timestamp(1_796_115_600)?,
            actor: Some(Person {
                id: Uuid::nil(),
                display_name: display_name.map(str::to_owned),
            }),
            summary: "Changed the studio settings".to_owned(),
            method: "PUT".to_owned(),
            path: path.to_owned(),
            plugin: Some("admin".to_owned()),
            status: Some(200),
            request_id: "fixture-request".to_owned(),
            target: None,
            detail: None,
        })
    }

    #[test]
    fn writes_a_header_and_one_line_per_entry() -> Result<(), Box<dyn std::error::Error>> {
        let document = csv(&[entry(Some("Lakshmi Anand"), "/api/admin/settings")?])?;

        assert_eq!(
            document,
            "time,actor,actor_id,method,path,plugin,status,request_id,detail\r\n2026-12-01T09:00:00Z,Lakshmi Anand,00000000-0000-0000-0000-000000000000,PUT,/api/admin/settings,admin,200,fixture-request,\r\n"
        );
        Ok(())
    }

    #[test]
    fn quotes_cells_holding_commas_and_quotes() {
        assert_eq!(cell("Nair, Priya"), "\"Nair, Priya\"");
        assert_eq!(cell("the \"lab\" admin"), "\"the \"\"lab\"\" admin\"");
    }

    #[test]
    fn keeps_spreadsheets_from_running_a_cell_as_a_formula() {
        assert_eq!(cell("=HYPERLINK(\"x\")"), "\"'=HYPERLINK(\"\"x\"\")\"");
        assert_eq!(cell("@sum"), "'@sum");
    }

    #[test]
    fn reads_back_the_position_a_cursor_names() -> Result<(), Box<dyn std::error::Error>> {
        let event = AuditEvent {
            id: AuditId::generate(),
            request_id: "fixture-request".to_owned(),
            actor: None,
            method: "PUT".to_owned(),
            path: "/api/admin/settings".to_owned(),
            plugin: None,
            status: None,
            created_at: OffsetDateTime::from_unix_timestamp_nanos(1_796_115_600_123_456_000)?,
            target: None,
            detail: None,
        };
        let page = PageQuery {
            cursor: Some(cursor_after(&event)),
        };

        assert_eq!(
            page.after()?,
            Some(AuditPosition {
                at: event.created_at,
                id: event.id
            })
        );
        Ok(())
    }

    #[test]
    fn refuses_a_damaged_cursor_and_a_range_that_ends_first()
    -> Result<(), Box<dyn std::error::Error>> {
        let damaged = PageQuery {
            cursor: Some("yesterday".to_owned()),
        };
        let start = OffsetDateTime::from_unix_timestamp(1_796_115_600)?;
        let backwards = AuditQuery {
            from: Some(start),
            to: Some(start),
            ..AuditQuery::default()
        };

        assert_eq!(damaged.after(), Err(AuditQueryError::BadCursor));
        assert_eq!(backwards.filter().err(), Some(AuditQueryError::EmptyRange));
        Ok(())
    }

    #[test]
    fn ignores_a_blank_action() {
        let blank = AuditQuery {
            action: Some("   ".to_owned()),
            ..AuditQuery::default()
        };

        assert_eq!(blank.filter().map(|filter| filter.action), Ok(None));
    }
}
