use sqlx::postgres::PgArguments;
use sqlx::query::QueryAs;
use sqlx::{PgPool, Postgres};
use time::Date;
use uuid::Uuid;

use super::{Bucket, ExportRow, Filter, Point, Request, Slice, Totals, Visible};
use crate::domain::Source;
use crate::error::GatewayError;

const TOP_PEOPLE: i64 = 20;
const RECENT_REQUESTS: i64 = 100;
const MAX_EXPORT_ROWS: i64 = 200_000;

const FILTERED: &str = "FROM gateway_usage_daily d
    WHERE d.day BETWEEN $1 AND $2
      AND ($3::text IS NULL OR d.source::text = $3)
      AND ($4::text IS NULL OR d.model = $4)
      AND ($5::text IS NULL OR d.lab_id = $5)
      AND ($6::text IS NULL OR EXISTS (SELECT 1 FROM gateway_people gp WHERE gp.user_id = d.user_id AND gp.role = $6))
      AND ($7::uuid IS NULL OR EXISTS (SELECT 1 FROM gateway_people_batches gb WHERE gb.user_id = d.user_id AND gb.batch_id = $7))
      AND ($8::uuid IS NULL OR d.user_id = $8)
      AND ($9::uuid[] IS NULL OR (EXISTS (SELECT 1 FROM gateway_people_batches vb WHERE vb.user_id = d.user_id AND vb.batch_id = ANY($9))
           AND EXISTS (SELECT 1 FROM gateway_people sp WHERE sp.user_id = d.user_id AND sp.role = 'student')))
      AND ($10::uuid IS NULL OR d.user_id = $10)";

const SUMS: &str = "coalesce(sum(d.requests), 0)::bigint AS requests,
    coalesce(sum(d.refused), 0)::bigint AS refused,
    coalesce(sum(d.input_tokens), 0)::bigint AS input_tokens,
    coalesce(sum(d.output_tokens), 0)::bigint AS output_tokens";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Grouping {
    Source,
    Model,
    Lab,
    Role,
    Batch,
    Person,
}

pub struct Bound {
    pub from: Date,
    pub to: Date,
    pub filter: Filter,
    pub visible: Visible,
}

impl Bound {
    fn bind<'q, O>(
        &self,
        query: QueryAs<'q, Postgres, O, PgArguments>,
    ) -> QueryAs<'q, Postgres, O, PgArguments> {
        let (batches, person) = match &self.visible {
            Visible::All => (None, None),
            Visible::Batches(batches) => (Some(batches.clone()), None),
            Visible::Person(person) => (None, Some(*person)),
        };
        query
            .bind(self.from)
            .bind(self.to)
            .bind(self.filter.source.map(Source::key))
            .bind(self.filter.model.clone())
            .bind(self.filter.lab.clone())
            .bind(self.filter.role.clone())
            .bind(self.filter.batch)
            .bind(self.filter.user)
            .bind(batches)
            .bind(person)
    }
}

fn grouped_sql(grouping: Grouping) -> String {
    match grouping {
        Grouping::Source => format!(
            "SELECT d.source::text AS key, d.source::text AS label, {SUMS} {FILTERED}
             GROUP BY d.source ORDER BY d.source"
        ),
        Grouping::Model => format!(
            "SELECT d.model AS key, d.model AS label, {SUMS} {FILTERED}
             GROUP BY d.model ORDER BY sum(d.input_tokens + d.output_tokens) DESC, d.model"
        ),
        Grouping::Lab => format!(
            "SELECT d.lab_id AS key,
                    CASE WHEN d.lab_id = '' THEN 'Not in a lab' ELSE d.lab_id END AS label,
                    {SUMS} {FILTERED}
             GROUP BY d.lab_id ORDER BY sum(d.input_tokens + d.output_tokens) DESC, d.lab_id"
        ),
        Grouping::Role => format!(
            "SELECT coalesce(p.role, 'unknown') AS key, coalesce(p.role, 'unknown') AS label, {SUMS}
             FROM (SELECT d.* {FILTERED}) d
             LEFT JOIN gateway_people p ON p.user_id = d.user_id
             GROUP BY 1 ORDER BY 1"
        ),
        Grouping::Batch => format!(
            "SELECT pb.batch_id::text AS key, min(pb.batch_name) AS label, {SUMS}
             FROM (SELECT d.* {FILTERED}) d
             JOIN gateway_people_batches pb ON pb.user_id = d.user_id
             WHERE $9::uuid[] IS NULL OR pb.batch_id = ANY($9)
             GROUP BY pb.batch_id ORDER BY 2"
        ),
        Grouping::Person => format!(
            "SELECT t.user_id::text AS key, coalesce(p.display_name, t.user_id::text) AS label,
                    t.requests, t.refused, t.input_tokens, t.output_tokens
             FROM (SELECT d.user_id, {SUMS} {FILTERED} GROUP BY d.user_id) t
             LEFT JOIN gateway_people p ON p.user_id = t.user_id
             ORDER BY t.input_tokens + t.output_tokens DESC, t.user_id
             LIMIT {TOP_PEOPLE}"
        ),
    }
}

pub async fn slices(
    pool: &PgPool,
    bound: &Bound,
    grouping: Grouping,
) -> Result<Vec<Slice>, GatewayError> {
    let sql = grouped_sql(grouping);
    Ok(bound
        .bind(sqlx::query_as::<_, Slice>(&sql))
        .fetch_all(pool)
        .await?)
}

pub async fn totals(pool: &PgPool, bound: &Bound) -> Result<Totals, GatewayError> {
    let sql = format!("SELECT {SUMS} {FILTERED}");
    Ok(bound
        .bind(sqlx::query_as::<_, Totals>(&sql))
        .fetch_one(pool)
        .await?)
}

pub async fn series(
    pool: &PgPool,
    bound: &Bound,
    bucket: Bucket,
) -> Result<Vec<Point>, GatewayError> {
    let sql = format!(
        "SELECT to_char(date_trunc('{}', d.day), 'YYYY-MM-DD') AS start,
                coalesce(sum(d.requests), 0)::bigint AS requests,
                coalesce(sum(d.input_tokens), 0)::bigint AS input_tokens,
                coalesce(sum(d.output_tokens), 0)::bigint AS output_tokens
         {FILTERED}
         GROUP BY 1 ORDER BY 1",
        bucket.name()
    );
    Ok(bound
        .bind(sqlx::query_as::<_, Point>(&sql))
        .fetch_all(pool)
        .await?)
}

pub async fn export(pool: &PgPool, bound: &Bound) -> Result<Vec<ExportRow>, GatewayError> {
    let sql = format!(
        "SELECT d.day, d.user_id, p.display_name AS name, p.role, d.source::text AS source, d.model,
                d.lab_id, d.requests, d.refused, d.input_tokens, d.output_tokens
         FROM (SELECT d.* {FILTERED}) d
         LEFT JOIN gateway_people p ON p.user_id = d.user_id
         ORDER BY d.day, p.display_name, d.user_id, d.source, d.model, d.lab_id
         LIMIT {MAX_EXPORT_ROWS}"
    );
    Ok(bound
        .bind(sqlx::query_as::<_, ExportRow>(&sql))
        .fetch_all(pool)
        .await?)
}

pub async fn recent_requests(
    pool: &PgPool,
    user: Uuid,
    from: Date,
    to: Date,
) -> Result<Vec<Request>, GatewayError> {
    Ok(sqlx::query_as::<_, Request>(concat!(
        "SELECT created_at AS at, source::text AS source, model, lab_id, outcome::text AS outcome,
                prompt_tokens AS input_tokens, completion_tokens AS output_tokens, duration_ms
         FROM gateway_usage
         WHERE user_id = $1
           AND (created_at AT TIME ZONE '",
        studio_plugin::studio_time_zone!(),
        "')::date BETWEEN $2 AND $3
         ORDER BY created_at DESC, id DESC
         LIMIT $4"
    ))
    .bind(user)
    .bind(from)
    .bind(to)
    .bind(RECENT_REQUESTS)
    .fetch_all(pool)
    .await?)
}

pub async fn in_batches(pool: &PgPool, user: Uuid, batches: &[Uuid]) -> Result<bool, GatewayError> {
    Ok(sqlx::query_scalar::<_, bool>(
        "SELECT EXISTS (SELECT 1 FROM gateway_people_batches WHERE user_id = $1 AND batch_id = ANY($2))",
    )
    .bind(user)
    .bind(batches)
    .fetch_one(pool)
    .await?)
}
