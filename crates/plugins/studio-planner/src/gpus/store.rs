use sqlx::{PgConnection, Row};
use time::OffsetDateTime;

use crate::error::PlannerError;
use crate::gpus::{
    Changed, Gpu, GpuForm, GpuRole, Share, ShareChange, Stranded, plannable, planned_shares,
    share_id,
};
use crate::service::{self, Actor, Ctx};
use crate::settings::PlannerSettings;

const BOOKED: &str = "state IN ('planned', 'notified', 'active') AND ends_at > $2";

fn unsigned(value: i32) -> u32 {
    u32::try_from(value).unwrap_or(0)
}

fn signed(value: u32) -> i32 {
    i32::try_from(value).unwrap_or(i32::MAX)
}

pub(crate) fn role_text(role: GpuRole) -> &'static str {
    match role {
        GpuRole::StudentLab => "student_lab",
        GpuRole::Research => "research",
        GpuRole::AiAnswers => "ai_answers",
        GpuRole::Unassigned => "unassigned",
    }
}

fn role_of(text: &str) -> Result<GpuRole, PlannerError> {
    match text {
        "student_lab" => Ok(GpuRole::StudentLab),
        "research" => Ok(GpuRole::Research),
        "ai_answers" => Ok(GpuRole::AiAnswers),
        "unassigned" => Ok(GpuRole::Unassigned),
        other => Err(PlannerError::Invalid(format!("unknown GPU role {other}"))),
    }
}

fn clip(text: &str) -> String {
    text.chars().take(300).collect()
}

fn missing() -> PlannerError {
    PlannerError::NotFound("There is no such GPU.".to_owned())
}

pub async fn list(ctx: Ctx<'_>, now: OffsetDateTime) -> Result<Vec<Gpu>, PlannerError> {
    let mut connection = ctx.pool.acquire().await?;
    gpus_on(&mut connection, None, now).await
}

async fn gpus_on(
    connection: &mut PgConnection,
    only: Option<&str>,
    now: OffsetDateTime,
) -> Result<Vec<Gpu>, PlannerError> {
    let rows = sqlx::query(
        "SELECT id, node, gpu_index, memory_gb, role::text AS role, in_service FROM planner_gpus
         WHERE $1::text IS NULL OR id = $1 ORDER BY node, gpu_index",
    )
    .bind(only)
    .fetch_all(&mut *connection)
    .await?;
    let mut gpus = Vec::with_capacity(rows.len());
    for row in rows {
        let id: String = row.try_get("id")?;
        let role: String = row.try_get("role")?;
        let shares = shares_of(connection, &id, now).await?;
        gpus.push(Gpu {
            node: row.try_get("node")?,
            gpu_index: unsigned(row.try_get("gpu_index")?),
            memory_gb: unsigned(row.try_get("memory_gb")?),
            role: role_of(&role)?,
            in_service: row.try_get("in_service")?,
            shares,
            id,
        });
    }
    Ok(gpus)
}

async fn gpu_on(
    connection: &mut PgConnection,
    id: &str,
    now: OffsetDateTime,
) -> Result<Gpu, PlannerError> {
    gpus_on(connection, Some(id), now)
        .await?
        .into_iter()
        .next()
        .ok_or_else(missing)
}

async fn shares_of(
    connection: &mut PgConnection,
    gpu: &str,
    now: OffsetDateTime,
) -> Result<Vec<Share>, PlannerError> {
    let rows = sqlx::query(&format!(
        "SELECT s.id, s.share_index, s.memory_gb, s.in_service,
                (SELECT count(*) FROM planner_turns WHERE share_id = s.id AND {BOOKED}) AS booked
         FROM planner_shares s WHERE s.gpu_id = $1 ORDER BY s.share_index"
    ))
    .bind(gpu)
    .bind(now)
    .fetch_all(&mut *connection)
    .await?;
    rows.iter()
        .map(|row| {
            let booked: i64 = row.try_get("booked")?;
            Ok(Share {
                id: row.try_get("id")?,
                share_index: unsigned(row.try_get("share_index")?),
                memory_gb: unsigned(row.try_get("memory_gb")?),
                in_service: row.try_get("in_service")?,
                booked_turns: u32::try_from(booked).unwrap_or(u32::MAX),
            })
        })
        .collect()
}

pub async fn one(ctx: Ctx<'_>, id: &str, now: OffsetDateTime) -> Result<Gpu, PlannerError> {
    let mut connection = ctx.pool.acquire().await?;
    gpu_on(&mut connection, id, now).await
}

async fn settings_under_lock(ctx: Ctx<'_>) -> Result<PlannerSettings, PlannerError> {
    service::settings(ctx).await
}

fn refuse_booked(booked: u32, what: &str) -> PlannerError {
    PlannerError::Conflict(format!(
        "{what} has {booked} confirmed turns now or later. Move or cancel them first, or give a reason to override; the turns are kept and the override is recorded."
    ))
}

async fn stranded_on(
    connection: &mut PgConnection,
    shares: &[String],
    now: OffsetDateTime,
) -> Result<Vec<Stranded>, PlannerError> {
    let rows = sqlx::query(
        "SELECT t.id, t.user_id, t.starts_at, t.ends_at, r.id AS reservation_id, r.title, r.requested_by
         FROM planner_turns t JOIN planner_reservations r ON r.id = t.reservation_id
         WHERE t.share_id = ANY($1) AND t.state IN ('planned', 'notified', 'active') AND t.ends_at > $2
           AND t.user_id IS NOT NULL
         ORDER BY t.starts_at, t.id",
    )
    .bind(shares)
    .bind(now)
    .fetch_all(&mut *connection)
    .await?;
    rows.iter()
        .map(|row| {
            Ok(Stranded {
                turn: row.try_get("id")?,
                student: row.try_get("user_id")?,
                mentor: row.try_get("requested_by")?,
                reservation: row.try_get("reservation_id")?,
                title: row.try_get("title")?,
                starts_at: row.try_get("starts_at")?,
                ends_at: row.try_get("ends_at")?,
            })
        })
        .collect()
}

async fn place_taken(
    connection: &mut PgConnection,
    form: &GpuForm,
    except: Option<&str>,
) -> Result<bool, PlannerError> {
    Ok(sqlx::query_scalar(
        "SELECT EXISTS (SELECT 1 FROM planner_gpus
         WHERE (id = $1 AND $4::text IS NULL) OR (node = $2 AND gpu_index = $3 AND ($4::text IS NULL OR id <> $4)))",
    )
    .bind(&form.id)
    .bind(form.node.trim())
    .bind(signed(form.gpu_index))
    .bind(except)
    .fetch_one(&mut *connection)
    .await?)
}

pub async fn add(
    ctx: Ctx<'_>,
    actor: Actor,
    form: &GpuForm,
    now: OffsetDateTime,
) -> Result<Gpu, PlannerError> {
    form.check()?;
    let mut transaction = service::locked_transaction(ctx.pool).await?;
    let settings = settings_under_lock(ctx).await?;
    let sizes = planned_shares(form.role, form.memory_gb, &settings)?;
    if place_taken(&mut transaction, form, None).await? {
        return Err(PlannerError::Conflict(
            "A GPU with this name, or this node and index, already exists.".to_owned(),
        ));
    }
    sqlx::query(
        "INSERT INTO planner_gpus (id, node, gpu_index, memory_gb, role, in_service, updated_at)
         VALUES ($1, $2, $3, $4, $5::planner_gpu_role, $6, $7)",
    )
    .bind(&form.id)
    .bind(form.node.trim())
    .bind(signed(form.gpu_index))
    .bind(signed(form.memory_gb))
    .bind(role_text(form.role))
    .bind(form.in_service)
    .bind(now)
    .execute(&mut *transaction)
    .await?;
    write_shares(&mut transaction, &form.id, &sizes).await?;
    service::audit(
        &mut transaction,
        actor.id,
        &format!("/api/planner/gpus/{}", form.id),
        &format!("added GPU {} as {}", form.id, role_text(form.role)),
        now,
    )
    .await?;
    let gpu = gpu_on(&mut transaction, &form.id, now).await?;
    transaction.commit().await?;
    Ok(gpu)
}

async fn write_shares(
    connection: &mut PgConnection,
    gpu: &str,
    sizes: &[u32],
) -> Result<(), PlannerError> {
    for (index, size) in (0u32..).zip(sizes) {
        sqlx::query(
            "INSERT INTO planner_shares (id, gpu_id, share_index, memory_gb, in_service)
             VALUES ($1, $2, $3, $4, true)
             ON CONFLICT (gpu_id, share_index) DO UPDATE SET memory_gb = EXCLUDED.memory_gb",
        )
        .bind(share_id(gpu, index))
        .bind(gpu)
        .bind(signed(index))
        .bind(signed(*size))
        .execute(&mut *connection)
        .await?;
    }
    sqlx::query(
        "UPDATE planner_shares SET in_service = false WHERE gpu_id = $1 AND share_index >= $2",
    )
    .bind(gpu)
    .bind(i32::try_from(sizes.len()).unwrap_or(i32::MAX))
    .execute(&mut *connection)
    .await?;
    Ok(())
}

fn assigned_shares(
    before: &Gpu,
    form: &GpuForm,
    settings: &PlannerSettings,
) -> Result<Option<Vec<u32>>, PlannerError> {
    if before.role != GpuRole::Unassigned || form.role == GpuRole::Unassigned {
        return Ok(None);
    }
    planned_shares(form.role, form.memory_gb, settings).map(Some)
}

pub async fn edit(
    ctx: Ctx<'_>,
    actor: Actor,
    id: &str,
    form: &GpuForm,
    now: OffsetDateTime,
) -> Result<Changed, PlannerError> {
    form.check()?;
    if form.id != id {
        return Err(PlannerError::Invalid("A GPU cannot be renamed.".to_owned()));
    }
    let mut transaction = service::locked_transaction(ctx.pool).await?;
    let settings = settings_under_lock(ctx).await?;
    let before = gpu_on(&mut transaction, id, now).await?;
    if place_taken(&mut transaction, form, Some(id)).await? {
        return Err(PlannerError::Conflict(
            "Another GPU already uses this node and GPU number.".to_owned(),
        ));
    }
    let assigned = assigned_shares(&before, form, &settings)?;
    let memory_changed = before.memory_gb != form.memory_gb;
    if memory_changed {
        let in_use: u32 = before
            .shares
            .iter()
            .filter(|share| share.in_service)
            .map(|share| share.memory_gb)
            .sum();
        if in_use > form.memory_gb {
            return Err(PlannerError::Invalid(format!(
                "The shares in service use {in_use} GB, more than {} GB. Lower the share size in the settings and make the shares again first.",
                form.memory_gb
            )));
        }
        planned_shares(form.role, form.memory_gb, &settings)?;
    }
    let booked: u32 = before.shares.iter().map(|share| share.booked_turns).sum();
    let out_of_service = before.in_service && !form.in_service;
    let out_of_pool = plannable(before.role, &settings) && !plannable(form.role, &settings);
    let leaving = out_of_service || out_of_pool || memory_changed;
    if leaving && booked > 0 && form.reason().is_none() {
        return Err(refuse_booked(booked, "This GPU"));
    }
    let stranded = if leaving && booked > 0 {
        let shares: Vec<String> = before.shares.iter().map(|share| share.id.clone()).collect();
        stranded_on(&mut transaction, &shares, now).await?
    } else {
        Vec::new()
    };
    sqlx::query(
        "UPDATE planner_gpus SET node = $2, gpu_index = $3, memory_gb = $4, role = $5::planner_gpu_role, in_service = $6, updated_at = $7 WHERE id = $1",
    )
    .bind(id)
    .bind(form.node.trim())
    .bind(signed(form.gpu_index))
    .bind(signed(form.memory_gb))
    .bind(role_text(form.role))
    .bind(form.in_service)
    .bind(now)
    .execute(&mut *transaction)
    .await?;
    let mut notes = Vec::new();
    if let Some(sizes) = &assigned {
        write_shares(&mut transaction, id, sizes).await?;
        notes.push(format!(
            "made {} shares on GPU {id} as the planning settings say",
            sizes.len()
        ));
    }
    if before.role != form.role {
        notes.push(format!(
            "changed GPU {id} role: {} became {}",
            role_text(before.role),
            role_text(form.role)
        ));
    }
    if memory_changed {
        notes.push(format!(
            "changed GPU {id} memory: {} GB became {} GB",
            before.memory_gb, form.memory_gb
        ));
    }
    if out_of_service {
        notes.push(format!("took GPU {id} out of service"));
    }
    if notes.is_empty() {
        notes.push(format!("edited GPU {id}"));
    }
    if leaving
        && booked > 0
        && let Some(reason) = form.reason()
    {
        notes.push(format!(
            "override on GPU {id} over {booked} confirmed turns: {}",
            clip(reason)
        ));
    }
    let path = format!("/api/planner/gpus/{id}");
    for note in notes {
        service::audit(&mut transaction, actor.id, &path, &note, now).await?;
    }
    let gpu = gpu_on(&mut transaction, id, now).await?;
    transaction.commit().await?;
    Ok(Changed { gpu, stranded })
}

pub async fn regenerate(
    ctx: Ctx<'_>,
    actor: Actor,
    id: &str,
    change: &ShareChange,
    now: OffsetDateTime,
) -> Result<Changed, PlannerError> {
    let mut transaction = service::locked_transaction(ctx.pool).await?;
    let settings = settings_under_lock(ctx).await?;
    let gpu = gpu_on(&mut transaction, id, now).await?;
    let sizes = planned_shares(gpu.role, gpu.memory_gb, &settings)?;
    let changing: Vec<&Share> = gpu
        .shares
        .iter()
        .filter(|share| {
            let index = usize::try_from(share.share_index).unwrap_or(usize::MAX);
            sizes.get(index).is_none_or(|size| *size != share.memory_gb)
        })
        .collect();
    let disturbed: u32 = changing.iter().map(|share| share.booked_turns).sum();
    if disturbed > 0 && change.reason().is_none() {
        return Err(refuse_booked(
            disturbed,
            "A share that would change or be removed",
        ));
    }
    let stranded = if disturbed > 0 {
        let shares: Vec<String> = changing.iter().map(|share| share.id.clone()).collect();
        stranded_on(&mut transaction, &shares, now).await?
    } else {
        Vec::new()
    };
    write_shares(&mut transaction, id, &sizes).await?;
    let note = match change.reason() {
        Some(reason) if disturbed > 0 => format!(
            "regenerated {} shares on GPU {id} over {disturbed} confirmed turns: {}",
            sizes.len(),
            clip(reason)
        ),
        _ => format!("regenerated {} shares on GPU {id}", sizes.len()),
    };
    service::audit(
        &mut transaction,
        actor.id,
        &format!("/api/planner/gpus/{id}/shares"),
        &note,
        now,
    )
    .await?;
    let gpu = gpu_on(&mut transaction, id, now).await?;
    transaction.commit().await?;
    Ok(Changed { gpu, stranded })
}

pub async fn change_share(
    ctx: Ctx<'_>,
    actor: Actor,
    share: &str,
    change: &ShareChange,
    now: OffsetDateTime,
) -> Result<Changed, PlannerError> {
    let mut transaction = service::locked_transaction(ctx.pool).await?;
    let gpu: Option<String> = sqlx::query_scalar("SELECT gpu_id FROM planner_shares WHERE id = $1")
        .bind(share)
        .fetch_optional(&mut *transaction)
        .await?;
    let gpu = gpu.ok_or_else(|| PlannerError::NotFound("There is no such share.".to_owned()))?;
    let current = gpu_on(&mut transaction, &gpu, now).await?;
    let Some(before) = current.shares.iter().find(|item| item.id == share) else {
        return Err(PlannerError::NotFound("There is no such share.".to_owned()));
    };
    let wanted = change.in_service.unwrap_or(before.in_service);
    let leaving = before.in_service && !wanted;
    if leaving && before.booked_turns > 0 && change.reason().is_none() {
        return Err(refuse_booked(before.booked_turns, "This share"));
    }
    let stranded = if leaving && before.booked_turns > 0 {
        stranded_on(&mut transaction, &[share.to_owned()], now).await?
    } else {
        Vec::new()
    };
    sqlx::query("UPDATE planner_shares SET in_service = $2 WHERE id = $1")
        .bind(share)
        .bind(wanted)
        .execute(&mut *transaction)
        .await?;
    let note = match (leaving, change.reason()) {
        (true, Some(reason)) if before.booked_turns > 0 => format!(
            "took share {share} out of service over {} confirmed turns: {}",
            before.booked_turns,
            clip(reason)
        ),
        (true, _) => format!("took share {share} out of service"),
        (false, _) if wanted => format!("put share {share} in service"),
        _ => format!("left share {share} unchanged"),
    };
    service::audit(
        &mut transaction,
        actor.id,
        &format!("/api/planner/shares/{share}"),
        &note,
        now,
    )
    .await?;
    let gpu = gpu_on(&mut transaction, &gpu, now).await?;
    transaction.commit().await?;
    Ok(Changed { gpu, stranded })
}
