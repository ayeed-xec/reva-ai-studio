use sqlx::PgExecutor;
use uuid::Uuid;

pub struct StudentRow {
    pub student: Uuid,
    pub expected: i64,
    pub graded: i64,
    pub stuck: bool,
}

pub async fn latest_standings(
    executor: impl PgExecutor<'_>,
    students: &[Uuid],
    assignments: &[Uuid],
) -> Result<Vec<StudentRow>, sqlx::Error> {
    Ok(sqlx::query!(
        r#"WITH known AS (
               SELECT assignment_id FROM grading_assignments WHERE assignment_id = ANY($2)
           ),
           latest AS (
               SELECT DISTINCT ON (s.assignment_id, s.student_id) s.student_id, s.state, s.points_earned
               FROM grading_submissions s
               JOIN known k ON k.assignment_id = s.assignment_id
               WHERE s.student_id = ANY($1)
               ORDER BY s.assignment_id, s.student_id, s.created_at DESC
           )
           SELECT p.student_id AS "student_id!",
                  (SELECT count(*) FROM known) AS "expected!",
                  count(l.student_id) FILTER (WHERE l.state = 'graded') AS "graded!",
                  coalesce(bool_or(l.state IN ('timed_out', 'stopped')
                                   OR (l.state = 'graded' AND l.points_earned = 0)), false) AS "stuck!"
           FROM unnest($1::uuid[]) AS p(student_id)
           LEFT JOIN latest l ON l.student_id = p.student_id
           GROUP BY p.student_id"#,
        students,
        assignments,
    )
    .fetch_all(executor)
    .await?
    .into_iter()
    .map(|row| StudentRow {
        student: row.student_id,
        expected: row.expected,
        graded: row.graded,
        stuck: row.stuck,
    })
    .collect())
}
