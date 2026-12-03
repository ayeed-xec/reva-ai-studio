use std::num::NonZeroU32;

use studio_db::audit::{AuditEvent, AuditFilter, AuditPosition};
use studio_plugin::{Caller, PluginState};
use studio_ports::inference::InferenceBackend;
use uuid::Uuid;

use crate::audit::{
    AuditEntry, AuditPage, AuditQuery, AuditQueryError, PageQuery, csv, cursor_after,
};
use crate::error::AdminError;
use crate::people::{Names, Person};
use crate::settings::{PlatformSettings, SettingsChange, SettingsForm, SettingsView};
use crate::store::{self, Resolution};
use crate::switch::{self, Note, ResolutionForm, SwitchForm, SwitchRefused, SwitchView};

const PAGE_ROWS: u32 = 100;
const EXPORT_ROWS: u32 = 10_000;
const SWITCH_HISTORY: i64 = 100;

pub(crate) async fn settings(state: &PluginState) -> Result<SettingsView, AdminError> {
    let pool = state.db.pool();
    let Some(stored) = store::settings(pool).await? else {
        return Ok(SettingsView::new(PlatformSettings::default(), None));
    };
    let settings = PlatformSettings::try_from(stored.form).map_err(AdminError::StoredSetting)?;
    let names = Names::load(pool).await?;
    Ok(SettingsView::new(
        settings,
        Some(SettingsChange {
            by: names.person(stored.updated_by),
            at: stored.updated_at,
        }),
    ))
}

pub(crate) async fn contact(state: &PluginState) -> Result<Option<String>, AdminError> {
    Ok(store::settings(state.db.pool())
        .await?
        .map(|stored| stored.form.admin_contact)
        .filter(|contact| !contact.is_empty()))
}

pub(crate) async fn save_settings(
    state: &PluginState,
    caller: &Caller,
    form: SettingsForm,
) -> Result<SettingsView, AdminError> {
    let settings = PlatformSettings::try_from(form)?;
    let pool = state.db.pool();
    let by = caller.user().as_uuid();
    let at = state.clock.now();
    store::save_settings(pool, &settings, by, at).await?;
    let names = Names::load(pool).await?;
    Ok(SettingsView::new(
        settings,
        Some(SettingsChange {
            by: names.person(by),
            at,
        }),
    ))
}

pub(crate) async fn switches(state: &PluginState) -> Result<Vec<SwitchView>, AdminError> {
    let pool = state.db.pool();
    let rows = store::switches(pool, SWITCH_HISTORY).await?;
    let names = Names::load(pool).await?;
    Ok(rows
        .into_iter()
        .map(|row| SwitchView::new(row, &names))
        .collect())
}

pub(crate) async fn request_switch(
    state: &PluginState,
    inference: &dyn InferenceBackend,
    caller: &Caller,
    form: SwitchForm,
) -> Result<SwitchView, AdminError> {
    let tier = form.tier;
    let served = inference
        .models(tier.port())
        .await
        .map_err(|source| AdminError::RouterUnavailable { tier, source })?;
    let request = form.check(&served)?;
    let pool = state.db.pool();
    let row = store::insert_switch(
        pool,
        Uuid::now_v7(),
        &request,
        caller.user().as_uuid(),
        state.clock.now(),
    )
    .await
    .map_err(|error| {
        if error
            .as_database_error()
            .is_some_and(sqlx::error::DatabaseError::is_unique_violation)
        {
            AdminError::Switch(SwitchRefused::AlreadyOpen { tier })
        } else {
            AdminError::Database(error)
        }
    })?;
    let names = Names::load(pool).await?;
    Ok(SwitchView::new(row, &names))
}

pub(crate) async fn resolve_switch(
    state: &PluginState,
    caller: &Caller,
    id: Uuid,
    form: ResolutionForm,
) -> Result<SwitchView, AdminError> {
    let note = Note::new("note", &form.note)?;
    let pool = state.db.pool();
    let mut transaction = pool.begin().await?;
    let waiting = store::switch_for_update(&mut *transaction, id)
        .await?
        .ok_or(AdminError::UnknownSwitch(id))?;
    let resolution = Resolution {
        state: switch::resolve(waiting.state, form.outcome)?,
        by: caller.user().as_uuid(),
        note: &note,
        at: state.clock.now(),
    };
    let row = store::resolve_switch(&mut *transaction, id, &resolution).await?;
    transaction.commit().await?;
    let names = Names::load(pool).await?;
    Ok(SwitchView::new(row, &names))
}

pub(crate) async fn audit_page(
    state: &PluginState,
    query: &AuditQuery,
    page: &PageQuery,
) -> Result<AuditPage, AdminError> {
    let filter = query.filter()?;
    let after = page.after()?;
    let mut events = audit_events(state, &filter, after, PAGE_ROWS).await?;
    let more = exceeds(&events, PAGE_ROWS);
    if more {
        events.pop();
    }
    let next_cursor = events.last().filter(|_| more).map(cursor_after);
    let names = Names::load(state.db.pool()).await?;
    Ok(AuditPage {
        entries: entries(events, &names),
        next_cursor,
    })
}

pub(crate) async fn export_audit(
    state: &PluginState,
    query: &AuditQuery,
) -> Result<String, AdminError> {
    let filter = query.filter()?;
    let events = audit_events(state, &filter, None, EXPORT_ROWS).await?;
    if exceeds(&events, EXPORT_ROWS) {
        return Err(AuditQueryError::TooManyToExport { limit: EXPORT_ROWS }.into());
    }
    let names = Names::load(state.db.pool()).await?;
    Ok(csv(&entries(events, &names))?)
}

pub(crate) async fn actors(state: &PluginState) -> Result<Vec<Person>, AdminError> {
    Ok(Names::load(state.db.pool()).await?.everyone())
}

async fn audit_events(
    state: &PluginState,
    filter: &AuditFilter<'_>,
    after: Option<AuditPosition>,
    rows: u32,
) -> Result<Vec<AuditEvent>, AdminError> {
    let one_more = NonZeroU32::MIN.saturating_add(rows);
    Ok(studio_db::store::audit_events(state.db.pool(), filter, after, one_more).await?)
}

fn exceeds(events: &[AuditEvent], rows: u32) -> bool {
    u32::try_from(events.len()).map_or(true, |count| count > rows)
}

fn entries(events: Vec<AuditEvent>, names: &Names) -> Vec<AuditEntry> {
    events
        .into_iter()
        .map(|event| AuditEntry::new(event, names))
        .collect()
}
