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
async fn the_inference_only_role_mentions_access_keys_and_the_wording_undoes_cleanly()
-> Result<(), Box<dyn Error>> {
    let test_db = TestDb::new().await?;
    let pool = test_db.db().pool();
    let described = "SELECT description FROM roles WHERE key = 'inference_only'";

    let now: String = sqlx::query_scalar(described).fetch_one(pool).await?;
    MIGRATOR.undo(pool, 92).await?;
    let before: String = sqlx::query_scalar(described).fetch_one(pool).await?;
    test_db.db().migrate().await?;
    let again: String = sqlx::query_scalar(described).fetch_one(pool).await?;

    assert_eq!(
        now,
        "Uses AI chat with the class model and personal access keys for coding tools: no labs, notebooks, datasets or GPU time."
    );
    assert_eq!(
        before,
        "Uses AI chat with the class model and nothing else: no labs, notebooks, datasets or GPU time."
    );
    assert_eq!(again, now);
    Ok(())
}

#[tokio::test]
async fn an_inference_only_description_an_administrator_changed_is_kept()
-> Result<(), Box<dyn Error>> {
    let test_db = TestDb::new().await?;
    let pool = test_db.db().pool();
    MIGRATOR.undo(pool, 92).await?;
    sqlx::query("UPDATE roles SET description = 'Chat only, set by the AI Lab.' WHERE key = 'inference_only'")
        .execute(pool)
        .await?;

    test_db.db().migrate().await?;
    let kept: String =
        sqlx::query_scalar("SELECT description FROM roles WHERE key = 'inference_only'")
            .fetch_one(pool)
            .await?;

    assert_eq!(kept, "Chat only, set by the AI Lab.");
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
            "gateway.use",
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

#[tokio::test]
async fn the_developer_access_migration_keeps_every_key_and_counts_its_past_usage()
-> Result<(), Box<dyn Error>> {
    let test_db = TestDb::new().await?;
    let pool = test_db.db().pool();
    let key = uuid::Uuid::now_v7();
    let owner = uuid::Uuid::now_v7();
    let grants = "SELECT roles.key FROM role_permissions \
                  JOIN roles ON roles.id = role_permissions.role_id \
                  WHERE role_permissions.permission = 'gateway.use' \
                    AND roles.key IN ('management', 'inference_only') ORDER BY roles.key";
    let keys = "SELECT count(*) FROM gateway_access_keys WHERE revoked_at IS NULL";
    let requests = "SELECT count(*) FROM gateway_usage WHERE access_key_id IS NOT NULL";

    MIGRATOR.undo(pool, 91).await?;
    let grants_before: Vec<String> = sqlx::query_scalar(grants).fetch_all(pool).await?;
    sqlx::query(
        "INSERT INTO gateway_access_keys (id, token_hash, user_id, name, expires_at) \
         VALUES ($1, sha256('an old key'::bytea), $2, 'Old key', now() + interval '30 days')",
    )
    .bind(key)
    .bind(owner)
    .execute(pool)
    .await?;
    for (outcome, prompt, completion) in [
        ("completed", 10, 5),
        ("cut_short", 10, 5),
        ("refused", 7, 0),
    ] {
        sqlx::query(
            "INSERT INTO gateway_usage (id, user_id, priority, model, outcome, granted_completion_tokens, \
                 prompt_tokens, completion_tokens, queue_wait_ms, duration_ms, source, access_key_id, created_at) \
             VALUES (gen_random_uuid(), $1, 'playground', 'class-model', $2::gateway_outcome, 64, $3, $4, 0, 10, \
                 'api_key', $5, '2026-12-01T06:00:00Z')",
        )
        .bind(owner)
        .bind(outcome)
        .bind(prompt)
        .bind(completion)
        .bind(key)
        .execute(pool)
        .await?;
    }
    test_db.db().migrate().await?;
    let grants_after: Vec<String> = sqlx::query_scalar(grants).fetch_all(pool).await?;
    let counted: (time::Date, i64, i64, i64, i64) = sqlx::query_as(
        "SELECT day, requests, refused, input_tokens, output_tokens \
         FROM gateway_key_usage_daily WHERE access_key_id = $1",
    )
    .bind(key)
    .fetch_one(pool)
    .await?;
    let rules: (i32, i32, i32, i32, bool, bool) = sqlx::query_as(
        "SELECT default_lifetime_days, max_lifetime_days, keys_per_person, requests_per_minute, \
                lab_priority, pause_in_restricted_labs FROM gateway_key_settings",
    )
    .fetch_one(pool)
    .await?;
    let kept: i64 = sqlx::query_scalar(keys).fetch_one(pool).await?;
    MIGRATOR.undo(pool, 91).await?;
    let kept_after_undo: i64 = sqlx::query_scalar(keys).fetch_one(pool).await?;
    let requests_after_undo: i64 = sqlx::query_scalar(requests).fetch_one(pool).await?;
    let grants_undone: Vec<String> = sqlx::query_scalar(grants).fetch_all(pool).await?;
    test_db.db().migrate().await?;

    assert_eq!(grants_before, Vec::<String>::new());
    assert_eq!(grants_after, ["inference_only", "management"]);
    assert_eq!(counted, (time::macros::date!(2026 - 12 - 01), 3, 1, 20, 10));
    assert_eq!(rules, (90, 180, 5, 60, true, true));
    assert_eq!(kept, 1);
    assert_eq!(kept_after_undo, 1);
    assert_eq!(requests_after_undo, 3);
    assert_eq!(grants_undone, Vec::<String>::new());
    Ok(())
}
