use std::error::Error;

use studio_db::{MIGRATOR, TestDb, store};

#[tokio::test]
async fn every_migration_can_be_undone_and_applied_again() -> Result<(), Box<dyn Error>> {
    let test_db = TestDb::new().await?;
    let pool = test_db.db().pool();

    MIGRATOR.undo(pool, 0).await?;
    let queue_after_undo = store::queued_jobs(pool).await;
    test_db.db().migrate().await?;

    assert!(queue_after_undo.is_err());
    assert_eq!(store::queued_jobs(pool).await?, 0);
    Ok(())
}

#[tokio::test]
async fn the_student_role_no_longer_says_students_book_gpu_time() -> Result<(), Box<dyn Error>> {
    let test_db = TestDb::new().await?;

    let description: String =
        sqlx::query_scalar("SELECT description FROM roles WHERE key = 'student'")
            .fetch_one(test_db.db().pool())
            .await?;

    assert_eq!(
        description,
        "Learns: opens labs, submits work and fine-tunes models in the class pool during lab windows."
    );
    Ok(())
}

#[tokio::test]
async fn the_sign_in_rules_migration_adds_inference_only_and_undoes_cleanly()
-> Result<(), Box<dyn Error>> {
    let test_db = TestDb::new().await?;
    let pool = test_db.db().pool();
    let granted = "SELECT permission FROM role_permissions \
                   JOIN roles ON roles.id = role_permissions.role_id \
                   WHERE roles.key = 'inference_only' AND roles.builtin AND roles.scope = 'global' \
                   ORDER BY permission";
    let table = "SELECT to_regclass('sign_in_groups') IS NOT NULL";

    let permissions: Vec<String> = sqlx::query_scalar(granted).fetch_all(pool).await?;
    let table_up: bool = sqlx::query_scalar(table).fetch_one(pool).await?;
    MIGRATOR.undo(pool, 84).await?;
    let after_undo: Vec<String> = sqlx::query_scalar(granted).fetch_all(pool).await?;
    let roles_after_undo: i64 =
        sqlx::query_scalar("SELECT count(*) FROM roles WHERE key = 'inference_only'")
            .fetch_one(pool)
            .await?;
    let table_down: bool = sqlx::query_scalar(table).fetch_one(pool).await?;
    test_db.db().migrate().await?;
    let again: Vec<String> = sqlx::query_scalar(granted).fetch_all(pool).await?;

    assert_eq!(
        permissions,
        [
            "chat.use",
            "gateway.view_own_usage",
            "notifications.set_preferences",
            "releases.view",
            "shell.navigate",
        ]
    );
    assert!(table_up);
    assert_eq!(after_undo, Vec::<String>::new());
    assert_eq!(roles_after_undo, 0);
    assert!(!table_down);
    assert_eq!(again, permissions);
    Ok(())
}
