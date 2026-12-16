use std::collections::HashMap;

use async_trait::async_trait;
use sqlx::{PgPool, Row};
use studio_ports::class_records::{
    BatchName, ClassRecords, ClassRecordsError, LabSession, Mark, StudentMark, StudentWork,
};
use time::OffsetDateTime;
use uuid::Uuid;

pub struct HostClassRecords {
    pool: PgPool,
}

impl HostClassRecords {
    pub fn new(pool: PgPool) -> Self {
        Self { pool }
    }
}

fn failed(error: impl std::fmt::Display) -> ClassRecordsError {
    ClassRecordsError(error.to_string())
}

fn unsigned(value: i32) -> u32 {
    u32::try_from(value).unwrap_or(0)
}

fn mark_of(joined: bool, present: bool, completed: bool) -> Mark {
    if completed {
        Mark::Completed
    } else if present {
        Mark::Present
    } else if joined {
        Mark::Joined
    } else {
        Mark::Absent
    }
}

#[async_trait]
impl ClassRecords for HostClassRecords {
    async fn batches(&self, mentor: Option<Uuid>) -> Result<Vec<BatchName>, ClassRecordsError> {
        let rows = sqlx::query(
            "SELECT c.id, c.name FROM people_cohorts c
             WHERE $1::uuid IS NULL OR EXISTS (
                 SELECT 1 FROM role_assignments a WHERE a.user_id = $1 AND a.scope = 'batch' AND a.scope_id = c.id
                   AND (a.expires_at IS NULL OR a.expires_at > now()))
             ORDER BY c.name, c.id",
        )
        .bind(mentor)
        .fetch_all(&self.pool)
        .await
        .map_err(failed)?;
        rows.iter()
            .map(|row| {
                Ok(BatchName {
                    id: row.try_get("id").map_err(failed)?,
                    name: row.try_get("name").map_err(failed)?,
                })
            })
            .collect()
    }

    async fn sessions(
        &self,
        batches: Option<&[Uuid]>,
        from: OffsetDateTime,
        to: OffsetDateTime,
    ) -> Result<Vec<LabSession>, ClassRecordsError> {
        let rows = sqlx::query(
            "SELECT r.id, r.cohort_id, c.name AS batch_name, r.lab_id, r.title, r.starts_at, r.ends_at,
                (SELECT COALESCE(SUM(EXTRACT(EPOCH FROM (t.ends_at - t.starts_at)) / 60), 0)
                 FROM planner_turns t WHERE t.reservation_id = r.id AND t.user_id IS NOT NULL)::integer AS planned,
                EXISTS (SELECT 1 FROM planner_attendance_runs a
                        WHERE a.reservation_id = r.id AND a.finalised_at IS NOT NULL) AS finalised
             FROM planner_reservations r JOIN people_cohorts c ON c.id = r.cohort_id
             WHERE r.kind = 'lab' AND r.state = 'confirmed' AND r.starts_at >= $2 AND r.starts_at < $3
               AND ($1::uuid[] IS NULL OR r.cohort_id = ANY($1))
             ORDER BY r.starts_at, r.id",
        )
        .bind(batches)
        .bind(from)
        .bind(to)
        .fetch_all(&self.pool)
        .await
        .map_err(failed)?;
        let mut sessions = Vec::with_capacity(rows.len());
        for row in &rows {
            sessions.push(LabSession {
                reservation_id: row.try_get("id").map_err(failed)?,
                batch_id: row.try_get("cohort_id").map_err(failed)?,
                batch_name: row.try_get("batch_name").map_err(failed)?,
                lab_id: row.try_get("lab_id").map_err(failed)?,
                title: row.try_get("title").map_err(failed)?,
                starts_at: row.try_get("starts_at").map_err(failed)?,
                ends_at: row.try_get("ends_at").map_err(failed)?,
                planned_gpu_minutes: unsigned(row.try_get("planned").map_err(failed)?),
                finalised: row.try_get("finalised").map_err(failed)?,
                students: Vec::new(),
            });
        }
        let ids: Vec<Uuid> = sessions
            .iter()
            .map(|session| session.reservation_id)
            .collect();
        let marks = sqlx::query(
            "SELECT a.reservation_id, a.user_id, COALESCE(enrolled.display_name, u.display_name) AS name,
                    enrolled.roll_number, a.auto_joined, a.present, a.completed,
                    a.corrected_by IS NOT NULL AS corrected, a.gpu_minutes
             FROM planner_attendance a
             JOIN planner_reservations r ON r.id = a.reservation_id
             JOIN users u ON u.id = a.user_id
             LEFT JOIN LATERAL (
                 SELECT e.display_name, e.roll_number FROM people_enrolments e
                 WHERE e.cohort_id = r.cohort_id AND lower(e.email) = lower(u.email) LIMIT 1
             ) enrolled ON true
             WHERE a.reservation_id = ANY($1)
             ORDER BY enrolled.roll_number NULLS LAST, name, a.user_id",
        )
        .bind(&ids)
        .fetch_all(&self.pool)
        .await
        .map_err(failed)?;
        let mut by_session: HashMap<Uuid, Vec<StudentMark>> = HashMap::new();
        for row in &marks {
            let joined: bool = row.try_get("auto_joined").map_err(failed)?;
            let present: bool = row.try_get("present").map_err(failed)?;
            let completed: bool = row.try_get("completed").map_err(failed)?;
            by_session
                .entry(row.try_get("reservation_id").map_err(failed)?)
                .or_default()
                .push(StudentMark {
                    user_id: row.try_get("user_id").map_err(failed)?,
                    name: row.try_get("name").map_err(failed)?,
                    roll_number: row.try_get("roll_number").map_err(failed)?,
                    mark: mark_of(joined, present, completed),
                    corrected: row.try_get("corrected").map_err(failed)?,
                    gpu_minutes: unsigned(row.try_get("gpu_minutes").map_err(failed)?),
                });
        }
        for session in &mut sessions {
            session.students = by_session
                .remove(&session.reservation_id)
                .unwrap_or_default();
        }
        Ok(sessions)
    }

    async fn work(
        &self,
        students: &[Uuid],
        labs: &[Uuid],
    ) -> Result<Vec<StudentWork>, ClassRecordsError> {
        let rows = sqlx::query(
            "SELECT person.id AS user_id, lab.id AS lab_id,
                COALESCE(best.points_earned, 0) AS points_earned, COALESCE(best.points_possible, 0) AS points_possible,
                (SELECT COUNT(*) FROM grading_submissions s JOIN grading_assignments a ON a.assignment_id = s.assignment_id
                 WHERE s.student_id = person.id AND a.lab_id = lab.id
                   AND (s.state IN ('timed_out', 'stopped')
                        OR EXISTS (SELECT 1 FROM grading_checks c WHERE c.submission_id = s.id AND NOT c.passed)))::integer AS failed_checks,
                (SELECT COALESCE(SUM(c.ai_written), 0) FROM chat_notebook_ai_cells c JOIN labs_experiments x ON x.id = c.experiment_id
                 WHERE c.student_id = person.id AND x.lab_id = lab.id)::integer AS ai_written,
                (SELECT COALESCE(SUM(c.total), 0) FROM chat_notebook_ai_cells c JOIN labs_experiments x ON x.id = c.experiment_id
                 WHERE c.student_id = person.id AND x.lab_id = lab.id)::integer AS total_cells
             FROM unnest($1::uuid[]) AS person(id) CROSS JOIN unnest($2::uuid[]) AS lab(id)
             LEFT JOIN LATERAL (
                 SELECT s.points_earned, s.points_possible FROM grading_submissions s
                 JOIN grading_assignments a ON a.assignment_id = s.assignment_id
                 WHERE s.student_id = person.id AND a.lab_id = lab.id
                   AND s.points_earned IS NOT NULL AND s.points_possible IS NOT NULL
                 ORDER BY s.points_earned::float8 / s.points_possible DESC, s.created_at DESC LIMIT 1
             ) best ON true",
        )
        .bind(students)
        .bind(labs)
        .fetch_all(&self.pool)
        .await
        .map_err(failed)?;
        rows.iter()
            .map(|row| {
                Ok(StudentWork {
                    user_id: row.try_get("user_id").map_err(failed)?,
                    lab_id: row.try_get("lab_id").map_err(failed)?,
                    points_earned: unsigned(row.try_get("points_earned").map_err(failed)?),
                    points_possible: unsigned(row.try_get("points_possible").map_err(failed)?),
                    failed_checks: unsigned(row.try_get("failed_checks").map_err(failed)?),
                    ai_written_cells: unsigned(row.try_get("ai_written").map_err(failed)?),
                    total_cells: unsigned(row.try_get("total_cells").map_err(failed)?),
                })
            })
            .collect()
    }
}
