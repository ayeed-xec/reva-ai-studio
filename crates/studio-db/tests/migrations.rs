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
