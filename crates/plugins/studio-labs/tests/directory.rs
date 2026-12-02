use std::error::Error;
use std::path::PathBuf;

use studio_labs::DirectoryBlobStore;
use studio_ports::blobs::{BlobKey, BlobStore};
use studio_ports::contract;
use uuid::Uuid;

struct Scratch(PathBuf);

impl Scratch {
    fn new() -> Self {
        Self(std::env::temp_dir().join(format!("studio-labs-{}", Uuid::new_v4().simple())))
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        if let Err(error) = std::fs::remove_dir_all(&self.0) {
            eprintln!("could not remove {}: {error}", self.0.display());
        }
    }
}

#[tokio::test]
async fn the_directory_store_passes_the_file_store_contract() -> Result<(), Box<dyn Error>> {
    let scratch = Scratch::new();
    let store = DirectoryBlobStore::new(&scratch.0);

    contract::blobs::run(&store, &BlobKey::new("contract")?).await?;
    Ok(())
}

#[tokio::test]
async fn stored_files_survive_a_new_store_on_the_same_directory() -> Result<(), Box<dyn Error>> {
    let scratch = Scratch::new();
    let key = BlobKey::new("labs/g21/v1/notebook.ipynb")?;
    DirectoryBlobStore::new(&scratch.0)
        .put(&key, b"{\"cells\": []}".to_vec())
        .await?;

    let reopened = DirectoryBlobStore::new(&scratch.0);

    assert_eq!(reopened.get(&key).await?, b"{\"cells\": []}");
    assert_eq!(reopened.list(&BlobKey::new("labs")?).await?, [key]);
    Ok(())
}
