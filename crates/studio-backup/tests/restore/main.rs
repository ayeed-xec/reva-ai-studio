mod store;

use std::error::Error;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

use studio_auth::local::NewLocalAccount;
use studio_auth::persona::Persona;
use studio_auth::sealed::{SealedSecrets, SealingKey};
use studio_auth::secret::{SecretSource, SecretString};
use studio_auth::service;
use studio_db::TestDb;
use time::OffsetDateTime;
use url::Url;
use uuid::Uuid;

type TestResult = Result<(), Box<dyn Error>>;

struct Scene {
    _test_db: TestDb,
    admin_url: String,
    source_url: String,
    work: PathBuf,
    config: PathBuf,
    secrets: PathBuf,
    key: PathBuf,
}

impl Scene {
    async fn new() -> Result<Self, Box<dyn Error>> {
        let admin_url = std::env::var("DATABASE_URL")?;
        let test_db = TestDb::new().await?;
        let name = test_db
            .db()
            .pool()
            .connect_options()
            .get_database()
            .map(str::to_owned)
            .ok_or("the test database has no name")?;
        let source_url = url_for(&admin_url, &name)?;

        let work = std::env::temp_dir().join(format!("studio-backup-{}", Uuid::new_v4().simple()));
        let blobs = work.join("blobs");
        std::fs::create_dir_all(blobs.join("labs/contract"))?;
        std::fs::write(blobs.join("labs/contract/bundle.zip"), "alpha-blob-content")?;
        std::fs::write(blobs.join("submissions.txt"), "beta-blob-content")?;
        let secrets = work.join("secrets");
        std::fs::create_dir_all(secrets.join("extensions"))?;
        std::fs::write(secrets.join("router_token"), "gamma-secret-content")?;
        std::fs::write(
            secrets.join("extensions/labfeedback.env"),
            "delta-secret-content",
        )?;
        let url_file = work.join("database_url");
        std::fs::write(&url_file, format!("{source_url}\n"))?;
        let config = work.join("studio.toml");
        std::fs::write(
            &config,
            format!(
                "[database]\nurl_file = \"{}\"\n\n[blobs]\nadapter = \"directory\"\nroot = \"{}\"\n",
                url_file.display(),
                blobs.display()
            ),
        )?;
        store::seed(&source_url, 7, 3).await?;
        let key = work.join("secret_store.key");
        seal_a_secret(&test_db, &key).await?;
        Ok(Self {
            key,
            _test_db: test_db,
            admin_url,
            source_url,
            work,
            config,
            secrets,
        })
    }

    fn backup(&self) -> Result<PathBuf, Box<dyn Error>> {
        let out = self.work.join("backups");
        let output = run(&[
            "backup",
            "--config",
            path(&self.config),
            "--out",
            path(&out),
            "--secrets",
            path(&self.secrets),
            "--keep",
            "2",
        ])?;
        assert!(output.status.success(), "{}", text(&output.stderr));
        Ok(PathBuf::from(text(&output.stdout).trim()))
    }

    async fn empty_target(&self, label: &str) -> Result<(String, String), Box<dyn Error>> {
        let name = format!("studio_restore_{}_{label}", Uuid::new_v4().simple());
        store::create_database(&self.admin_url, &name).await?;
        Ok((url_for(&self.admin_url, &name)?, name))
    }

    fn restore(&self, archive: &Path, url: &str, blobs: &Path) -> Result<Output, Box<dyn Error>> {
        run(&[
            "restore",
            "--archive",
            path(archive),
            "--database-url",
            url,
            "--blobs",
            path(blobs),
            "--config-dir",
            path(&self.work.join("restored-config")),
            "--secrets-dir",
            path(&self.work.join("restored-secrets")),
        ])
    }
}

impl Drop for Scene {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.work);
    }
}

async fn seal_a_secret(test_db: &TestDb, key: &Path) -> TestResult {
    let pool = test_db.db().pool();
    let now = OffsetDateTime::now_utc();
    let owner = service::create_local_account(
        pool,
        NewLocalAccount {
            username: "fixture.admin".to_owned(),
            password: SecretString::new("fixture password for backups"),
            display_name: "Fixture Admin".to_owned(),
            persona: Persona::Admin,
        },
        now,
    )
    .await?;
    SealedSecrets::open(pool.clone(), key)
        .await?
        .write(
            "cluster.token",
            &SecretString::new("epsilon-secret-content"),
            owner,
            now,
        )
        .await?;
    Ok(())
}

fn url_for(admin_url: &str, database: &str) -> Result<String, Box<dyn Error>> {
    let mut url = Url::parse(admin_url)?;
    url.set_path(database);
    Ok(url.into())
}

fn path(value: &Path) -> &str {
    value.to_str().unwrap_or_default()
}

fn text(bytes: &[u8]) -> String {
    String::from_utf8_lossy(bytes).into_owned()
}

fn run(args: &[&str]) -> Result<Output, Box<dyn Error>> {
    Ok(Command::new(env!("CARGO_BIN_EXE_studio-backup"))
        .args(args)
        .output()?)
}

#[tokio::test]
async fn restores_a_backup_into_a_second_database_with_identical_row_counts() -> TestResult {
    let scene = Scene::new().await?;
    let archive = scene.backup()?;
    let (target_url, target_name) = scene.empty_target("copy").await?;
    let target_blobs = scene.work.join("restored-blobs");

    let output = scene.restore(&archive, &target_url, &target_blobs)?;

    assert!(output.status.success(), "{}", text(&output.stderr));
    let original = store::counts(&scene.source_url).await?;
    let restored = store::counts(&target_url).await?;
    assert_eq!(restored, original);
    assert_eq!(restored.get("audit_events"), Some(&7));
    assert_eq!(restored.get("jobs"), Some(&3));
    assert_eq!(
        std::fs::read_to_string(target_blobs.join("labs/contract/bundle.zip"))?,
        "alpha-blob-content"
    );
    assert!(target_blobs.join("submissions.txt").is_file());
    let secret = scene
        .work
        .join("restored-secrets/extensions/labfeedback.env");
    assert_eq!(std::fs::read_to_string(&secret)?, "delta-secret-content");
    assert_eq!(
        std::fs::metadata(&secret)?.permissions().mode() & 0o777,
        0o600
    );
    let key = scene.work.join("restored-config/secret_store.key");
    assert_eq!(std::fs::read(&key)?, std::fs::read(&scene.key)?);
    assert_eq!(std::fs::metadata(&key)?.permissions().mode() & 0o777, 0o600);
    let config = scene.work.join("restored-config/studio.toml");
    assert_eq!(std::fs::read(&config)?, std::fs::read(&scene.config)?);
    assert_eq!(
        std::fs::metadata(&config)?.permissions().mode() & 0o777,
        0o600
    );
    assert_eq!(
        std::fs::metadata(&archive)?.permissions().mode() & 0o777,
        0o600
    );
    store::drop_database(&scene.admin_url, &target_name).await?;
    Ok(())
}

#[tokio::test]
async fn refuses_to_restore_into_a_database_that_already_has_tables() -> TestResult {
    let scene = Scene::new().await?;
    let archive = scene.backup()?;

    let output = scene.restore(&archive, &scene.source_url, &scene.work.join("elsewhere"))?;

    assert!(!output.status.success());
    assert!(text(&output.stderr).contains("already holds tables"));
    Ok(())
}

#[tokio::test]
async fn reports_a_changed_file_and_leaves_the_database_empty() -> TestResult {
    let scene = Scene::new().await?;
    let archive = scene.backup()?;
    let mut bytes = std::fs::read(&archive)?;
    let marker = b"alpha-blob-content";
    let at = bytes
        .windows(marker.len())
        .position(|window| window == marker)
        .ok_or("the blob is not in the archive")?;
    bytes[at] = b'X';
    std::fs::write(&archive, bytes)?;
    let (target_url, target_name) = scene.empty_target("tampered").await?;

    let output = scene.restore(&archive, &target_url, &scene.work.join("tampered-blobs"))?;

    assert!(!output.status.success());
    assert!(
        text(&output.stderr).contains("blobs/labs/contract/bundle.zip has a different checksum")
    );
    assert_eq!(store::counts(&target_url).await?.len(), 0);
    store::drop_database(&scene.admin_url, &target_name).await?;
    Ok(())
}

#[tokio::test]
async fn refuses_to_back_up_with_a_key_that_does_not_open_the_secrets() -> TestResult {
    let scene = Scene::new().await?;
    std::fs::remove_file(&scene.key)?;
    SealingKey::create(&scene.key)?;

    let output = run(&[
        "backup",
        "--config",
        path(&scene.config),
        "--out",
        path(&scene.work.join("backups")),
    ])?;

    assert!(!output.status.success());
    let stderr = text(&output.stderr);
    assert!(
        stderr.contains("does not open the secrets in the database"),
        "{stderr}"
    );
    assert!(!stderr.contains("epsilon-secret-content"));
    Ok(())
}

#[tokio::test]
async fn keeps_only_the_newest_archives() -> TestResult {
    let scene = Scene::new().await?;
    let out = scene.work.join("backups");
    std::fs::create_dir_all(&out)?;
    for stale in ["20200101T000000Z", "20200102T000000Z", "20200103T000000Z"] {
        std::fs::write(out.join(format!("studio-backup-{stale}.tar")), "old")?;
    }

    let newest = scene.backup()?;

    let mut names: Vec<String> = std::fs::read_dir(&out)?
        .map(|entry| entry.map(|entry| entry.file_name().to_string_lossy().into_owned()))
        .collect::<Result<_, _>>()?;
    names.sort();
    assert_eq!(names.len(), 2);
    assert_eq!(
        names.last().map(String::as_str),
        newest.file_name().and_then(|name| name.to_str())
    );
    Ok(())
}
