use async_trait::async_trait;
use serde_json::Value;
use sqlx::{PgPool, Row};
use studio_planner::directory::{
    Activity, Batch, Directory, GpuExperiment, LabFacts, Person, Window,
};
use time::OffsetDateTime;
use uuid::Uuid;

pub struct PlannerDirectory;

fn unsigned(value: i32) -> u32 {
    u32::try_from(value).unwrap_or(0)
}

#[async_trait]
impl Directory for PlannerDirectory {
    async fn lab(
        &self,
        pool: &PgPool,
        lab: Uuid,
        version: i32,
    ) -> Result<Option<LabFacts>, sqlx::Error> {
        let Some(row) = sqlx::query(
            "SELECT labs_labs.title, labs_versions.published_at FROM labs_versions
             JOIN labs_labs ON labs_labs.id = labs_versions.lab_id
             WHERE labs_versions.lab_id = $1 AND labs_versions.number = $2",
        )
        .bind(lab)
        .bind(version)
        .fetch_optional(pool)
        .await?
        else {
            return Ok(None);
        };
        let published: Option<OffsetDateTime> = row.try_get("published_at")?;
        let experiments = sqlx::query(
            "SELECT id, minutes, measured_memory_mb FROM labs_experiments
             WHERE lab_id = $1 AND lab_version = $2 AND device = 'gpu' ORDER BY position",
        )
        .bind(lab)
        .bind(version)
        .fetch_all(pool)
        .await?;
        let gpu_experiments = experiments
            .iter()
            .map(|row| {
                let memory: Option<i32> = row.try_get("measured_memory_mb")?;
                Ok(GpuExperiment {
                    id: row.try_get("id")?,
                    minutes: unsigned(row.try_get("minutes")?),
                    memory_mb: memory.map(unsigned),
                })
            })
            .collect::<Result<Vec<_>, sqlx::Error>>()?;
        Ok(Some(LabFacts {
            title: row.try_get("title")?,
            published: published.is_some(),
            gpu_experiments,
        }))
    }

    async fn batch(&self, pool: &PgPool, cohort: Uuid) -> Result<Batch, sqlx::Error> {
        let students: Vec<Uuid> = sqlx::query_scalar(
            "SELECT users.id FROM people_enrolments
             JOIN users ON lower(users.email) = lower(people_enrolments.email)
             WHERE people_enrolments.cohort_id = $1 AND users.disabled_at IS NULL
             ORDER BY people_enrolments.roll_number, users.id",
        )
        .bind(cohort)
        .fetch_all(pool)
        .await?;
        let enrolled: i64 =
            sqlx::query_scalar("SELECT count(*) FROM people_enrolments WHERE cohort_id = $1")
                .bind(cohort)
                .fetch_one(pool)
                .await?;
        Ok(Batch {
            students,
            enrolled: u32::try_from(enrolled).unwrap_or(u32::MAX),
        })
    }

    async fn role_keys(
        &self,
        pool: &PgPool,
        user: Uuid,
        now: OffsetDateTime,
    ) -> Result<Vec<String>, sqlx::Error> {
        sqlx::query_scalar(
            "SELECT DISTINCT roles.key FROM role_assignments
             JOIN roles ON roles.id = role_assignments.role_id
             WHERE role_assignments.user_id = $1
               AND (role_assignments.expires_at IS NULL OR role_assignments.expires_at > $2)",
        )
        .bind(user)
        .bind(now)
        .fetch_all(pool)
        .await
    }

    async fn teaches(&self, pool: &PgPool, user: Uuid, cohort: Uuid) -> Result<bool, sqlx::Error> {
        sqlx::query_scalar(
            "SELECT EXISTS (SELECT 1 FROM role_assignments WHERE user_id = $1 AND scope = 'batch' AND scope_id = $2
                            AND (expires_at IS NULL OR expires_at > now()))",
        )
        .bind(user)
        .bind(cohort)
        .fetch_one(pool)
        .await
    }

    async fn assignment_cohort(
        &self,
        pool: &PgPool,
        assignment: Uuid,
    ) -> Result<Option<Uuid>, sqlx::Error> {
        sqlx::query_scalar("SELECT cohort_id FROM labs_assignments WHERE id = $1")
            .bind(assignment)
            .fetch_optional(pool)
            .await
    }

    async fn emails(&self, pool: &PgPool, users: &[Uuid]) -> Result<Vec<String>, sqlx::Error> {
        sqlx::query_scalar(
            "SELECT DISTINCT email FROM users WHERE email IS NOT NULL AND id = ANY($1) ORDER BY email",
        )
        .bind(users)
        .fetch_all(pool)
        .await
    }

    async fn names(
        &self,
        pool: &PgPool,
        users: &[Uuid],
    ) -> Result<Vec<(Uuid, String)>, sqlx::Error> {
        sqlx::query_as("SELECT id, display_name FROM users WHERE id = ANY($1)")
            .bind(users)
            .fetch_all(pool)
            .await
    }

    async fn setting(&self, pool: &PgPool, name: &str) -> Result<Option<Value>, sqlx::Error> {
        sqlx::query_scalar("SELECT value FROM studio_settings WHERE name = $1")
            .bind(name)
            .fetch_optional(pool)
            .await
    }

    async fn save_setting(
        &self,
        pool: &PgPool,
        name: &str,
        value: Value,
        actor: Uuid,
        now: OffsetDateTime,
    ) -> Result<(), sqlx::Error> {
        sqlx::query(
            "INSERT INTO studio_settings (name, value, saved_at, saved_by) VALUES ($1, $2, $3, $4)
             ON CONFLICT (name) DO UPDATE SET value = EXCLUDED.value, saved_at = EXCLUDED.saved_at, saved_by = EXCLUDED.saved_by",
        )
        .bind(name)
        .bind(value)
        .bind(now)
        .bind(actor)
        .execute(pool)
        .await?;
        Ok(())
    }

    async fn people(
        &self,
        pool: &PgPool,
        cohort: Uuid,
        users: &[Uuid],
    ) -> Result<Vec<Person>, sqlx::Error> {
        let rows = sqlx::query(
            "SELECT users.id, COALESCE(enrolled.display_name, users.display_name) AS name, enrolled.roll_number
             FROM users
             LEFT JOIN LATERAL (
                 SELECT people_enrolments.display_name, people_enrolments.roll_number FROM people_enrolments
                 WHERE people_enrolments.cohort_id = $1 AND lower(people_enrolments.email) = lower(users.email)
                 LIMIT 1
             ) enrolled ON true
             WHERE users.id = ANY($2)
             ORDER BY enrolled.roll_number NULLS LAST, name, users.id",
        )
        .bind(cohort)
        .bind(users)
        .fetch_all(pool)
        .await?;
        rows.iter()
            .map(|row| {
                Ok(Person {
                    id: row.try_get("id")?,
                    name: row.try_get("name")?,
                    roll_number: row.try_get("roll_number")?,
                })
            })
            .collect()
    }

    async fn activity(
        &self,
        pool: &PgPool,
        lab: Uuid,
        users: &[Uuid],
        window: Window,
    ) -> Result<Vec<Activity>, sqlx::Error> {
        let rows = sqlx::query(
            "SELECT person.id,
                (SELECT MAX(v.created_at) FROM notebooks_versions v
                 WHERE v.student_id = person.id AND v.lab_id = $1 AND v.created_at >= $3 AND v.created_at < $4) AS last_saved_at,
                (SELECT EXISTS (SELECT 1 FROM notebooks_versions v
                 WHERE v.student_id = person.id AND v.lab_id = $1 AND v.kind = 'submitted' AND v.created_at >= $3 AND v.created_at < $4)) AS submitted,
                (SELECT COUNT(*) FROM grading_submissions s JOIN grading_assignments a ON a.assignment_id = s.assignment_id
                 WHERE s.student_id = person.id AND a.lab_id = $1 AND s.created_at >= $3 AND s.created_at < $4)::integer AS checks_run,
                (SELECT MAX(s.created_at) FROM grading_submissions s JOIN grading_assignments a ON a.assignment_id = s.assignment_id
                 WHERE s.student_id = person.id AND a.lab_id = $1 AND s.created_at >= $3 AND s.created_at < $4) AS last_check_at,
                (SELECT COUNT(*) FROM grading_submissions s JOIN grading_assignments a ON a.assignment_id = s.assignment_id
                 WHERE s.student_id = person.id AND a.lab_id = $1 AND s.created_at >= $5 AND s.created_at < $4
                   AND (s.state IN ('timed_out', 'stopped')
                        OR EXISTS (SELECT 1 FROM grading_checks c WHERE c.submission_id = s.id AND NOT c.passed)))::integer AS failed_recently,
                (SELECT COALESCE(SUM(EXTRACT(EPOCH FROM (LEAST(COALESCE(g.stopped_at, $4), $4) - GREATEST(g.started_at, $3))) / 60), 0)
                 FROM notebooks_gpu_sessions g
                 WHERE g.user_id = person.id AND g.lab_id = $1 AND g.started_at < $4 AND COALESCE(g.stopped_at, $4) > $3)::integer AS gpu_minutes
             FROM unnest($2::uuid[]) AS person(id)",
        )
        .bind(lab)
        .bind(users)
        .bind(window.since)
        .bind(window.until)
        .bind(window.recent_since)
        .fetch_all(pool)
        .await?;
        rows.iter()
            .map(|row| {
                Ok(Activity {
                    user: row.try_get("id")?,
                    last_saved_at: row.try_get("last_saved_at")?,
                    checks_run: unsigned(row.try_get("checks_run")?),
                    failed_recently: unsigned(row.try_get("failed_recently")?),
                    last_check_at: row.try_get("last_check_at")?,
                    submitted: row.try_get("submitted")?,
                    gpu_minutes: unsigned(row.try_get("gpu_minutes")?),
                })
            })
            .collect()
    }
}
