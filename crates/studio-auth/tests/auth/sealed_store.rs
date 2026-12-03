use sqlx::PgPool;
use studio_auth::local::NewLocalAccount;
use studio_auth::persona::Persona;
use studio_auth::sealed::{SealedSecrets, SealingKey, SecretStoreError};
use studio_auth::secret::{SecretSource, SecretString};
use studio_auth::service;
use studio_auth::user::UserId;
use time::OffsetDateTime;
use uuid::Uuid;

use crate::support::TestResult;

const VALUE: &str = "fixture-sealed-value-do-not-show";

async fn owner(pool: &PgPool) -> TestResult<UserId> {
    Ok(service::create_local_account(
        pool,
        NewLocalAccount {
            username: "fixture.admin".to_owned(),
            password: SecretString::new("fixture password for sealing"),
            display_name: "Fixture Admin".to_owned(),
            persona: Persona::Admin,
        },
        OffsetDateTime::now_utc(),
    )
    .await?)
}

fn key_path() -> std::path::PathBuf {
    std::env::temp_dir().join(format!("studio-key-{}", Uuid::new_v4()))
}

async fn sealed_with_a_new_key(pool: &PgPool) -> TestResult<std::path::PathBuf> {
    let key = key_path();
    let store = SealedSecrets::open(pool.clone(), &key).await?;
    store
        .write(
            "cluster.token",
            &SecretString::new(VALUE),
            owner(pool).await?,
            OffsetDateTime::now_utc(),
        )
        .await?;
    Ok(key)
}

#[sqlx::test(migrations = "../studio-db/migrations")]
async fn a_saved_secret_reads_back_and_carries_who_set_it(pool: PgPool) -> TestResult {
    let key = sealed_with_a_new_key(&pool).await?;

    let reopened = SealedSecrets::open(pool.clone(), &key).await?;
    let value = reopened.read("cluster.token").await?;
    let stamp = reopened.stamp("cluster.token").await?;
    let missing = reopened.read("prometheus.token").await?;

    assert_eq!(value.as_ref().map(SecretString::expose), Some(VALUE));
    assert_eq!(
        stamp.map(|stamp| stamp.set_by).as_deref(),
        Some("Fixture Admin")
    );
    assert!(missing.is_none());
    assert!(!format!("{value:?}").contains(VALUE));
    std::fs::remove_file(key)?;
    Ok(())
}

#[sqlx::test(migrations = "../studio-db/migrations")]
async fn another_key_is_refused_before_anything_is_read(pool: PgPool) -> TestResult {
    let key = sealed_with_a_new_key(&pool).await?;
    let other = key_path();
    SealingKey::create(&other)?;

    let refused = SealedSecrets::open(pool.clone(), &other).await.err();

    let message = refused
        .as_ref()
        .map(ToString::to_string)
        .unwrap_or_default();
    assert!(matches!(refused, Some(SecretStoreError::WrongKey { .. })));
    assert!(message.contains("does not open the secrets"), "{message}");
    assert!(!message.contains(VALUE));
    std::fs::remove_file(key)?;
    std::fs::remove_file(other)?;
    Ok(())
}

#[sqlx::test(migrations = "../studio-db/migrations")]
async fn a_missing_key_is_not_replaced_while_secrets_are_sealed(pool: PgPool) -> TestResult {
    let key = sealed_with_a_new_key(&pool).await?;
    std::fs::remove_file(&key)?;

    let refused = SealedSecrets::open(pool.clone(), &key).await.err();

    assert!(matches!(refused, Some(SecretStoreError::KeyMissing { .. })));
    assert!(!key.exists());
    Ok(())
}
