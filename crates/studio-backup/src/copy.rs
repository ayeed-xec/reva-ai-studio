use std::fs::{File, OpenOptions};
use std::os::unix::fs::OpenOptionsExt;
use std::path::Path;

use crate::error::BackupError;
use crate::manifest::sha256_file;

pub fn copy(archive: &Path, sha256: &str, directory: &Path) -> Result<(), BackupError> {
    let name = archive
        .file_name()
        .ok_or_else(|| BackupError::Task(format!("{} has no file name", archive.display())))?
        .to_string_lossy();
    if !directory.is_dir() {
        return Err(BackupError::Config {
            path: directory.to_owned(),
            message: "is not a directory; create it or mount the second destination there"
                .to_owned(),
        });
    }
    let partial = directory.join(format!(".{name}.partial"));
    let written = write(archive, &partial).and_then(|()| check(&partial, sha256));
    if let Err(error) = written {
        let _ = std::fs::remove_file(&partial);
        return Err(error);
    }
    let target = directory.join(name.as_ref());
    std::fs::rename(&partial, &target).map_err(|source| BackupError::io(&target, source))
}

fn write(archive: &Path, target: &Path) -> Result<(), BackupError> {
    let mut from = File::open(archive).map_err(|source| BackupError::io(archive, source))?;
    let mut to = OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(0o600)
        .open(target)
        .map_err(|source| BackupError::io(target, source))?;
    std::io::copy(&mut from, &mut to).map_err(|source| BackupError::io(target, source))?;
    to.sync_all()
        .map_err(|source| BackupError::io(target, source))
}

fn check(copied: &Path, sha256: &str) -> Result<(), BackupError> {
    let found = sha256_file(copied)?;
    if found == sha256 {
        return Ok(());
    }
    Err(BackupError::CopyMismatch {
        expected: sha256.to_owned(),
        found,
    })
}

#[cfg(test)]
mod tests {
    use std::error::Error;
    use std::path::PathBuf;

    use uuid::Uuid;

    use super::*;

    fn scratch() -> Result<(PathBuf, PathBuf, PathBuf), Box<dyn Error>> {
        let work = std::env::temp_dir().join(format!("studio-copy-{}", Uuid::new_v4().simple()));
        let offsite = work.join("offsite");
        std::fs::create_dir_all(&offsite)?;
        let archive = work.join("studio-backup-20261216T210000Z.tar");
        std::fs::write(&archive, "archive bytes")?;
        Ok((work, archive, offsite))
    }

    #[test]
    fn a_copy_with_the_same_checksum_is_kept() -> Result<(), Box<dyn Error>> {
        let (work, archive, offsite) = scratch()?;

        copy(&archive, &sha256_file(&archive)?, &offsite)?;

        let copied = offsite.join("studio-backup-20261216T210000Z.tar");
        assert_eq!(std::fs::read_to_string(copied)?, "archive bytes");
        assert_eq!(std::fs::read_dir(&offsite)?.count(), 1);
        std::fs::remove_dir_all(work)?;
        Ok(())
    }

    #[test]
    fn a_corrupted_copy_is_reported() -> Result<(), Box<dyn Error>> {
        let (work, archive, offsite) = scratch()?;
        let sha256 = sha256_file(&archive)?;
        let copied = offsite.join("copied.tar");
        std::fs::write(&copied, "archive bytez")?;
        let corrupted = sha256_file(&copied)?;

        let refused = check(&copied, &sha256);

        assert!(matches!(
            refused,
            Err(BackupError::CopyMismatch { ref expected, ref found })
                if *expected == sha256 && *found == corrupted
        ));
        std::fs::remove_dir_all(work)?;
        Ok(())
    }

    #[test]
    fn a_copy_that_does_not_match_is_removed_and_refused() -> Result<(), Box<dyn Error>> {
        let (work, archive, offsite) = scratch()?;

        let refused = copy(&archive, &"0".repeat(64), &offsite);

        assert!(matches!(refused, Err(BackupError::CopyMismatch { .. })));
        assert_eq!(std::fs::read_dir(&offsite)?.count(), 0);
        std::fs::remove_dir_all(work)?;
        Ok(())
    }

    #[test]
    fn refuses_a_destination_that_is_not_there() -> Result<(), Box<dyn Error>> {
        let (work, archive, offsite) = scratch()?;

        let refused = copy(&archive, &sha256_file(&archive)?, &offsite.join("missing"));

        assert!(matches!(refused, Err(BackupError::Config { .. })));
        std::fs::remove_dir_all(work)?;
        Ok(())
    }
}
