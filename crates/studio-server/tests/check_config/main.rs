use std::error::Error;
use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

use uuid::Uuid;

type TestResult = Result<(), Box<dyn Error>>;

fn workdir() -> Result<PathBuf, Box<dyn Error>> {
    let dir = std::env::temp_dir().join(format!("studio-check-config-{}", Uuid::new_v4()));
    fs::create_dir(&dir)?;
    Ok(dir)
}

fn write(path: &Path, text: &str, mode: u32) -> TestResult {
    fs::write(path, text)?;
    fs::set_permissions(path, fs::Permissions::from_mode(mode))?;
    Ok(())
}

fn config_text(dir: &Path, extra: &str) -> String {
    format!(
        r#"
[server]
listen = "127.0.0.1:8080"
metrics_listen = "127.0.0.1:9464"
public_url = "https://studio.example.org"

[database]
url_file = "{dir}/database_url"

[identity]
adapter = "local"

[[identity.accounts]]
username = "lab.admin"
display_name = "Lab Admin"
persona = "admin"
password_file = "{dir}/admin_password"

[inference]
adapter = "fake"

[metrics]
adapter = "fake"

[blobs]
adapter = "fake"
{extra}
"#,
        dir = dir.display()
    )
}

fn check(dir: &Path, extra: &str) -> Result<Output, Box<dyn Error>> {
    let path = dir.join("studio.toml");
    write(&path, &config_text(dir, extra), 0o600)?;
    Ok(Command::new(env!("CARGO_BIN_EXE_studio-server"))
        .arg("--check-config")
        .arg(&path)
        .output()?)
}

fn healthy_dir() -> Result<PathBuf, Box<dyn Error>> {
    let dir = workdir()?;
    write(
        &dir.join("database_url"),
        "postgres://localhost/studio\n",
        0o600,
    )?;
    write(
        &dir.join("admin_password"),
        "a long first password\n",
        0o600,
    )?;
    Ok(dir)
}

#[test]
fn accepts_a_complete_config_and_says_so() -> TestResult {
    let output = check(&healthy_dir()?, "")?;
    assert!(output.status.success());
    assert_eq!(String::from_utf8(output.stdout)?, "config OK\n");
    Ok(())
}

#[test]
fn rejects_a_missing_secret_file_with_its_path() -> TestResult {
    let dir = healthy_dir()?;
    fs::remove_file(dir.join("admin_password"))?;
    let output = check(&dir, "")?;
    assert!(!output.status.success());
    let stderr = String::from_utf8(output.stderr)?;
    assert!(stderr.contains("admin_password"), "{stderr}");
    Ok(())
}

#[test]
fn rejects_a_missing_database_url_file() -> TestResult {
    let dir = healthy_dir()?;
    fs::remove_file(dir.join("database_url"))?;
    let output = check(&dir, "")?;
    assert!(!output.status.success());
    let stderr = String::from_utf8(output.stderr)?;
    assert!(stderr.contains("database_url"), "{stderr}");
    Ok(())
}

#[test]
fn rejects_an_unknown_enabled_plugin() -> TestResult {
    let output = check(&healthy_dir()?, "[plugins]\nenabled = [\"nonesuch\"]\n")?;
    assert!(!output.status.success());
    let stderr = String::from_utf8(output.stderr)?;
    assert!(stderr.contains("nonesuch"), "{stderr}");
    Ok(())
}

#[test]
fn rejects_booking_without_a_compute_section_like_startup() -> TestResult {
    let output = check(&healthy_dir()?, "[plugins]\nenabled = [\"booking\"]\n")?;
    assert!(!output.status.success());
    let stderr = String::from_utf8(output.stderr)?;
    assert!(
        stderr.contains("enables plugin booking, which needs a [compute] section"),
        "{stderr}"
    );
    Ok(())
}

#[test]
fn rejects_a_config_that_is_not_toml() -> TestResult {
    let dir = workdir()?;
    let path = dir.join("studio.toml");
    write(&path, "not = [valid", 0o600)?;
    let output = Command::new(env!("CARGO_BIN_EXE_studio-server"))
        .arg("--check-config")
        .arg(&path)
        .output()?;
    assert!(!output.status.success());
    Ok(())
}

#[test]
fn checks_the_extension_signing_key_and_secret_files() -> TestResult {
    let dir = healthy_dir()?;
    let seed = "9d61b19deffd5a60ba844af492ec2cc44449c5697b326919703bac031cae7f60\n";
    write(&dir.join("signing-2026-12"), seed, 0o600)?;
    write(&dir.join("extension-secret"), "not hexadecimal\n", 0o600)?;
    let section = format!(
        "[extensions]\nsecret_file = \"{dir}/extension-secret\"\nsigning_keys = [{{ kid = \"2026-12\", seed_file = \"{dir}/signing-2026-12\" }}]\n",
        dir = dir.display()
    );

    let refused = check(&dir, &section)?;
    write(&dir.join("extension-secret"), seed, 0o600)?;
    let accepted = check(&dir, &section)?;

    assert!(!refused.status.success());
    assert!(String::from_utf8(refused.stderr)?.contains("extensions.secret_file"));
    assert!(accepted.status.success());
    Ok(())
}

fn models_extra(dir: &Path) -> String {
    format!(
        r#"
[secret_store]
key_file = "{dir}/secret_store.key"

[plugins]
enabled = ["models"]

[compute]
adapter = "fake"
namespaces = ["reva-finetune"]

[models]
root = "{dir}"
claim = "researcher-models"
namespace = "reva-finetune"
engine_image = "vllm/vllm-openai:v0.10.1"
copy_image = "ghcr.io/ayeed-xec/reva-helper:0.2.0"
"#,
        dir = dir.display()
    )
}

#[test]
fn accepts_the_models_plugin_with_the_secret_store_key() -> TestResult {
    let dir = healthy_dir()?;
    write(
        &dir.join("secret_store.key"),
        "AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA=\n",
        0o600,
    )?;
    let output = check(&dir, &models_extra(&dir))?;
    let stderr = String::from_utf8(output.stderr)?;
    assert!(output.status.success(), "{stderr}");
    assert_eq!(String::from_utf8(output.stdout)?, "config OK\n");
    Ok(())
}

#[test]
fn rejects_a_malformed_secret_store_key_with_its_setting() -> TestResult {
    let dir = healthy_dir()?;
    write(&dir.join("secret_store.key"), "not a key\n", 0o600)?;
    let output = check(&dir, &models_extra(&dir))?;
    assert!(!output.status.success());
    let stderr = String::from_utf8(output.stderr)?;
    assert!(stderr.contains("secret_store.key_file"), "{stderr}");
    Ok(())
}
