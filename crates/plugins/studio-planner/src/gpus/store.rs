use sqlx::{PgConnection, Row};
use time::OffsetDateTime;

use crate::error::PlannerError;
use crate::gpus::{Gpu, GpuForm, GpuRole, Share, ShareChange, planned_shares, share_id};
use crate::service::{self, Actor, Ctx};

const BOOKED: &str = "state IN ('planned', 'notified', 'active') AND ends_at > $2";

fn unsigned(value: i32) -> u32 {
    u32::try_from(value).unwrap_or(0)
}

fn signed(value: u32) -> i32 {
    i32::try_from(value).unwrap_or(i32::MAX)
}

fn role_text(role: GpuRole) -> &'static str {
    match role {
        GpuRole::StudentLab => "student_lab",
        GpuRole::Research => "research",
        GpuRole::AiAnswers => "ai_answers",
    }
}

fn role_of(text: &str) -> Result<GpuRole, PlannerError> {
    match text {
        "student_lab" => Ok(GpuRole::StudentLab),
        "research" => Ok(GpuRole::Research),
        "ai_answers" => Ok(GpuRole::AiAnswers),
        other => Err(PlannerError::Invalid(format!("unknown GPU role {other}"))),
    }
}

fn clip(text: &str) -> String {
    text.chars().take(300).collect()
}

pub async fn list(ctx: Ctx<'_>, now: OffsetDateTime) -> Result<Vec<Gpu>, PlannerError> {
    let mut connection = ctx.pool.acquire().await?;
    let rows = sqlx::query(
        "SELECT id, node, gpu_index, memory_gb, role::text AS role, in_service FROM planner_gpus ORDER BY node, gpu_index",
    )
    .fetch_all(&mut *connection)
    .await?;
    let mut gpus = Vec::with_capacity(rows.len());
    for row in rows {
        let id: String = row.try_get("id")?;
        let role: String = row.try_get("role")?;
        let shares = shares_of(&mut connection, &id, now).await?;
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
    list(ctx, now)
        .await?
        .into_iter()
        .find(|gpu| gpu.id == id)
        .ok_or_else(|| PlannerError::NotFound("There is no such GPU.".to_owned()))
}

fn refuse_booked(booked: u32, what: &str) -> PlannerError {
    PlannerError::Conflict(format!(
        "{what} has {booked} confirmed turns now or later. Move or cancel them first, or give a reason to override; the turns are kept and the override is recorded."
    ))
}

pub async fn add(
    ctx: Ctx<'_>,
    actor: Actor,
    form: &GpuForm,
    now: OffsetDateTime,
) -> Result<Gpu, PlannerError> {
    form.check()?;
    let settings = service::settings(ctx).await?;
    let sizes = planned_shares(form.role, form.memory_gb, &settings)?;
    let mut transaction = service::locked_transaction(ctx.pool).await?;
    let taken: bool =
        sqlx::query_scalar("SELECT EXISTS (SELECT 1 FROM planner_gpus WHERE id = $1 OR (node = $2 AND gpu_index = $3))")
            .bind(&form.id)
            .bind(form.node.trim())
            .bind(signed(form.gpu_index))
            .fetch_one(&mut *transaction)
            .await?;
    if taken {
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
    transaction.commit().await?;
    one(ctx, &form.id, now).await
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
             ON CONFLICT (gpu_id, share_index) DO UPDATE SET memory_gb = EXCLUDED.memory_gb, in_service = true",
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

pub async fn edit(
    ctx: Ctx<'_>,
    actor: Actor,
    id: &str,
    form: &GpuForm,
    now: OffsetDateTime,
) -> Result<Gpu, PlannerError> {
    form.check()?;
    if form.id != id {
        return Err(PlannerError::Invalid("A GPU cannot be renamed.".to_owned()));
    }
    let before = one(ctx, id, now).await?;
    let booked: u32 = before.shares.iter().map(|share| share.booked_turns).sum();
    let leaving = before.in_service && !form.in_service;
    if leaving && booked > 0 && form.reason().is_none() {
        return Err(refuse_booked(booked, "This GPU"));
    }
    let mut transaction = service::locked_transaction(ctx.pool).await?;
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
    let path = format!("/api/planner/gpus/{id}");
    let mut notes = Vec::new();
    if before.role != form.role {
        notes.push(format!(
            "changed GPU {id} role from {} to {}",
            role_text(before.role),
            role_text(form.role)
        ));
    }
    if leaving {
        notes.push(match form.reason() {
            Some(reason) if booked > 0 => format!(
                "took GPU {id} out of service over {booked} confirmed turns: {}",
                clip(reason)
            ),
            _ => format!("took GPU {id} out of service"),
        });
    }
    if notes.is_empty() {
        notes.push(format!("edited GPU {id}"));
    }
    for note in notes {
        service::audit(&mut transaction, actor.id, &path, &note, now).await?;
    }
    transaction.commit().await?;
    one(ctx, id, now).await
}

pub async fn regenerate(
    ctx: Ctx<'_>,
    actor: Actor,
    id: &str,
    change: &ShareChange,
    now: OffsetDateTime,
) -> Result<Gpu, PlannerError> {
    let gpu = one(ctx, id, now).await?;
    let settings = service::settings(ctx).await?;
    let sizes = planned_shares(gpu.role, gpu.memory_gb, &settings)?;
    let disturbed: u32 = gpu
        .shares
        .iter()
        .filter(|share| {
            let index = usize::try_from(share.share_index).unwrap_or(usize::MAX);
            share.in_service && sizes.get(index).is_none_or(|size| *size != share.memory_gb)
        })
        .map(|share| share.booked_turns)
        .sum();
    if disturbed > 0 && change.reason().is_none() {
        return Err(refuse_booked(
            disturbed,
            "A share that would change or be removed",
        ));
    }
    let mut transaction = service::locked_transaction(ctx.pool).await?;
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
    transaction.commit().await?;
    one(ctx, id, now).await
}

pub async fn change_share(
    ctx: Ctx<'_>,
    actor: Actor,
    share: &str,
    change: &ShareChange,
    now: OffsetDateTime,
) -> Result<Gpu, PlannerError> {
    let gpu: Option<String> = sqlx::query_scalar("SELECT gpu_id FROM planner_shares WHERE id = $1")
        .bind(share)
        .fetch_optional(ctx.pool)
        .await?;
    let gpu = gpu.ok_or_else(|| PlannerError::NotFound("There is no such share.".to_owned()))?;
    let current = one(ctx, &gpu, now).await?;
    let Some(before) = current.shares.iter().find(|item| item.id == share) else {
        return Err(PlannerError::NotFound("There is no such share.".to_owned()));
    };
    let wanted = change.in_service.unwrap_or(before.in_service);
    let leaving = before.in_service && !wanted;
    if leaving && before.booked_turns > 0 && change.reason().is_none() {
        return Err(refuse_booked(before.booked_turns, "This share"));
    }
    let mut transaction = service::locked_transaction(ctx.pool).await?;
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
    transaction.commit().await?;
    one(ctx, &gpu, now).await
}
