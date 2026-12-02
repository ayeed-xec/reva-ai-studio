use studio_ports::blobs::{BlobError, BlobKey, BlobStore};

use crate::domain::{FileName, LabId, VersionNumber};
use crate::error::LabError;

fn folder(lab: LabId, version: VersionNumber) -> Result<BlobKey, LabError> {
    Ok(BlobKey::new(format!("labs/{lab}/v{version}"))?)
}

pub fn file_key(lab: LabId, version: VersionNumber, name: &FileName) -> Result<BlobKey, LabError> {
    Ok(folder(lab, version)?.join(name.as_str())?)
}

pub async fn files(
    blobs: &dyn BlobStore,
    lab: LabId,
    version: VersionNumber,
) -> Result<Vec<FileName>, LabError> {
    let folder = folder(lab, version)?;
    blobs
        .list(&folder)
        .await?
        .iter()
        .filter_map(|key| {
            key.as_str()
                .strip_prefix(folder.as_str())?
                .strip_prefix('/')
        })
        .map(|name| FileName::parse(name).map_err(|_| LabError::StoredValue("file name")))
        .collect()
}

pub async fn read(
    blobs: &dyn BlobStore,
    lab: LabId,
    version: VersionNumber,
    name: &FileName,
) -> Result<Vec<u8>, LabError> {
    match blobs.get(&file_key(lab, version, name)?).await {
        Err(BlobError::NotFound(_)) => Err(LabError::FileNotFound(name.to_string())),
        read => Ok(read?),
    }
}

pub async fn replace(
    blobs: &dyn BlobStore,
    lab: LabId,
    version: VersionNumber,
    name: &FileName,
    bytes: Vec<u8>,
) -> Result<(), LabError> {
    let key = file_key(lab, version, name)?;
    blobs.delete(&key).await?;
    Ok(blobs.put(&key, bytes).await?)
}

pub async fn copy(
    blobs: &dyn BlobStore,
    lab: LabId,
    from: VersionNumber,
    to: VersionNumber,
) -> Result<(), LabError> {
    for name in files(blobs, lab, from).await? {
        let bytes = blobs.get(&file_key(lab, from, &name)?).await?;
        replace(blobs, lab, to, &name, bytes).await?;
    }
    Ok(())
}
