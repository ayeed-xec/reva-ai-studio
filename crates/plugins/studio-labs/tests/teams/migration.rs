use sqlx::PgPool;
use studio_db::{MIGRATOR, TestDb};
use uuid::Uuid;

use crate::support::TestResult;

const BEFORE_LAB_TEAMS: i64 = 18;

async fn lab_leads(pool: &PgPool) -> Result<Vec<(Uuid, Uuid, String)>, sqlx::Error> {
    sqlx::query_as(
        "SELECT role_assignments.user_id, role_assignments.scope_id, role_assignments.source::text
         FROM role_assignments
         JOIN roles ON roles.id = role_assignments.role_id
         WHERE roles.key = 'lab_lead' AND role_assignments.scope = 'lab'",
    )
    .fetch_all(pool)
    .await
}

async fn lab_rights_of(pool: &PgPool, role: &str) -> Result<Vec<String>, sqlx::Error> {
    sqlx::query_scalar(
        "SELECT permission FROM role_permissions
         JOIN roles ON roles.id = role_permissions.role_id
         WHERE roles.key = $1 AND permission LIKE 'labs.%'
         ORDER BY permission",
    )
    .bind(role)
    .fetch_all(pool)
    .await
}

#[tokio::test]
async fn lab_owners_become_lab_leads_and_back() -> TestResult {
    let database = TestDb::new().await?;
    let pool = database.db().pool();
    MIGRATOR.undo(pool, BEFORE_LAB_TEAMS).await?;
    let (owner, lab) = (Uuid::now_v7(), Uuid::now_v7());
    sqlx::query("INSERT INTO users (id, display_name) VALUES ($1, 'Asha Rao')")
        .bind(owner)
        .execute(pool)
        .await?;
    sqlx::query(
        "INSERT INTO labs_labs (id, slug, title, summary, owner_id) VALUES ($1, 'G21', 'Kannada news', '', $2)",
    )
    .bind(lab)
    .bind(owner)
    .execute(pool)
    .await?;

    MIGRATOR.run(pool).await?;
    let leads = lab_leads(pool).await?;
    let created_by: Uuid = sqlx::query_scalar("SELECT created_by FROM labs_labs")
        .fetch_one(pool)
        .await?;
    let faculty = lab_rights_of(pool, "faculty").await?;
    let admin = lab_rights_of(pool, "admin").await?;
    MIGRATOR.undo(pool, BEFORE_LAB_TEAMS).await?;
    let restored: Uuid = sqlx::query_scalar("SELECT owner_id FROM labs_labs")
        .fetch_one(pool)
        .await?;

    assert_eq!(leads, [(owner, lab, "system".to_owned())]);
    assert_eq!(created_by, owner);
    assert_eq!(
        faculty,
        ["labs.browse_library", "labs.create", "labs.edit_library"]
    );
    assert_eq!(
        admin,
        [
            "labs.author",
            "labs.browse_library",
            "labs.create",
            "labs.edit_library",
            "labs.manage_library",
            "labs.manage_team",
            "labs.publish"
        ]
    );
    assert_eq!(restored, owner);
    assert_eq!(lab_leads(pool).await?, []);
    assert_eq!(
        lab_rights_of(pool, "faculty").await?,
        ["labs.author", "labs.create", "labs.publish"]
    );
    Ok(())
}
