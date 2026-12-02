//! The contract of [`BlobStore`].

use super::{Checked, ContractViolation, ensure, expect_failure};
use crate::blobs::{BlobError, BlobKey, BlobStore};

/// Runs every file-store check against `store`, writing only under the
/// folder `root`, which must be empty, and removing what it wrote.
///
/// ```
/// use studio_ports::blobs::BlobKey;
/// use studio_ports::contract::blobs::run;
/// use studio_ports::fakes::InMemoryBlobStore;
///
/// # #[tokio::main(flavor = "current_thread")]
/// # async fn main() -> Result<(), Box<dyn std::error::Error>> {
/// run(&InMemoryBlobStore::new(), &BlobKey::new("contract")?).await?;
/// # Ok(())
/// # }
/// ```
///
/// # Errors
///
/// Returns the first check the store fails.
pub async fn run(store: &dyn BlobStore, root: &BlobKey) -> Result<(), ContractViolation> {
    let file = key(root, "bundle.zip")?;
    stored_bytes_read_back(store, &file).await?;
    stored_file_is_never_overwritten(store, &file).await?;
    missing_file_is_reported(store, root).await?;
    listing_respects_folder_boundaries(store, root).await?;
    deleting_twice_is_accepted(store, root).await
}

async fn stored_bytes_read_back(
    store: &dyn BlobStore,
    file: &BlobKey,
) -> Result<(), ContractViolation> {
    const CHECK: &str = "stored_bytes_read_back";
    let bytes = vec![0, 1, 2, 254, 255];
    store.put(file, bytes.clone()).await.during(CHECK)?;
    let read = store.get(file).await.during(CHECK)?;
    ensure(read == bytes, CHECK, || {
        format!("stored {bytes:?}, read back {read:?}")
    })
}

async fn stored_file_is_never_overwritten(
    store: &dyn BlobStore,
    file: &BlobKey,
) -> Result<(), ContractViolation> {
    const CHECK: &str = "stored_file_is_never_overwritten";
    let before = store.get(file).await.during(CHECK)?;
    expect_failure(
        CHECK,
        store.put(file, b"replacement".to_vec()).await,
        "AlreadyExists",
        |error| matches!(error, BlobError::AlreadyExists(existing) if existing == file),
    )?;
    let after = store.get(file).await.during(CHECK)?;
    ensure(after == before, CHECK, || {
        "a refused write changed the stored file".to_owned()
    })
}

async fn missing_file_is_reported(
    store: &dyn BlobStore,
    root: &BlobKey,
) -> Result<(), ContractViolation> {
    const CHECK: &str = "missing_file_is_reported";
    let missing = key(root, "never-written.txt")?;
    expect_failure(
        CHECK,
        store.get(&missing).await,
        "NotFound",
        |error| matches!(error, BlobError::NotFound(absent) if *absent == missing),
    )
}

async fn listing_respects_folder_boundaries(
    store: &dyn BlobStore,
    root: &BlobKey,
) -> Result<(), ContractViolation> {
    const CHECK: &str = "listing_respects_folder_boundaries";
    let inside = key(&key(root, "v1")?, "notebook.ipynb")?;
    let beside = key(&key(root, "v1-draft")?, "notebook.ipynb")?;
    store.put(&inside, b"{}".to_vec()).await.during(CHECK)?;
    store.put(&beside, b"{}".to_vec()).await.during(CHECK)?;
    let listed = store.list(&key(root, "v1")?).await.during(CHECK)?;
    ensure(listed == [inside.clone()], CHECK, || {
        format!("listing {root}/v1 returned {listed:?}")
    })?;
    store.delete(&inside).await.during(CHECK)?;
    store.delete(&beside).await.during(CHECK)
}

async fn deleting_twice_is_accepted(
    store: &dyn BlobStore,
    root: &BlobKey,
) -> Result<(), ContractViolation> {
    const CHECK: &str = "deleting_twice_is_accepted";
    let file = key(root, "bundle.zip")?;
    store.delete(&file).await.during(CHECK)?;
    store.delete(&file).await.during(CHECK)?;
    expect_failure(CHECK, store.get(&file).await, "NotFound", |error| {
        matches!(error, BlobError::NotFound(_))
    })?;
    let left = store.list(root).await.during(CHECK)?;
    ensure(left.is_empty(), CHECK, || {
        format!("files remain under {root} after deleting: {left:?}")
    })
}

fn key(folder: &BlobKey, segment: &str) -> Result<BlobKey, ContractViolation> {
    folder.join(segment).during("fixture_keys_are_valid")
}
