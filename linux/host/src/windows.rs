//! Windows support for the shared authenticated transport.
use std::{env, fs, io::Write, path::Path};
use anyhow::{Context, Result};
use tempfile::NamedTempFile;

pub fn hostname() -> String {
    env::var("COMPUTERNAME").unwrap_or_else(|_| "RemotePC Windows".into())
        .chars().take(64).collect()
}

pub fn private_dir(path: &Path) -> Result<()> {
    // The host stores its state under the current user's LocalAppData, not a shared directory.
    fs::create_dir_all(path)?;
    Ok(())
}

pub fn atomic_write(path: &Path, bytes: &[u8]) -> Result<()> {
    let mut temporary = NamedTempFile::new_in(path.parent().context("Brak katalogu zapisu.")?)?;
    temporary.write_all(bytes)?;
    temporary.as_file().sync_all()?;
    temporary.persist(path)?;
    Ok(())
}
