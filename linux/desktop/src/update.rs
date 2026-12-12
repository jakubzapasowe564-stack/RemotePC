//! One-click, public GitHub release updates for the installed AppImage.
use anyhow::{bail, Context, Result};
use serde_json::Value;
use std::{
    env, fs,
    os::unix::fs::PermissionsExt,
    path::{Path, PathBuf},
    process::{Command, Stdio},
};
use remotepc_host::linux;

const RELEASES: &str = "https://github.com/jakubzapasowe564-stack/RemotePC-Releases/releases";
pub const VERSION: &str = include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/../../release/version.txt"));
const LIMIT: u64 = 300 * 1024 * 1024;

fn request(path: &str, target: &Path, limit: u64) -> Result<()> {
    // A public browser-download URL works without GitHub account or API quota.
    // Disable curl configuration files so old local auth settings are not inherited.
    let status = Command::new("curl").args(["--disable", "--silent", "--show-error", "--fail",
        "--location", "--max-redirs", "5", "--proto", "=https", "--proto-redir", "=https",
        "--connect-timeout", "10", "--max-time", "240", "--max-filesize", &limit.to_string(),
        "--header", "Cache-Control: no-cache", "--output"])
        .arg(target).arg(format!("{RELEASES}{path}"))
        .stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null())
        .status().context("Brakuje programu curl.")?;
    if !status.success() {
        bail!("Nie można pobrać wydania. Sprawdź połączenie internetowe.");
    }
    if fs::metadata(target)?.len() > limit { bail!("Plik aktualizacji jest zbyt duży."); }
    Ok(())
}

fn version(value: &str) -> Result<[u32; 3]> {
    let parts: Vec<_> = value.split('.').collect();
    if parts.len() != 3 || parts.iter().any(|n| n.is_empty() || !n.bytes().all(|c| c.is_ascii_digit())) {
        bail!("Nieprawidłowy numer wersji.");
    }
    Ok([parts[0].parse()?, parts[1].parse()?, parts[2].parse()?])
}

fn sha256(path: &Path) -> Result<String> {
    let out = Command::new("sha256sum").arg("--").arg(path).output()?;
    if !out.status.success() { bail!("Nie udało się obliczyć sumy SHA-256."); }
    Ok(String::from_utf8_lossy(&out.stdout).split_whitespace().next().unwrap_or("").into())
}

fn verify(path: &Path, size: u64, hash: &str) -> Result<()> {
    if size == 0 || size > LIMIT || hash.len() != 64 ||
        !hash.bytes().all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b)) ||
        fs::metadata(path)?.len() != size || sha256(path)? != hash {
        bail!("Plik aktualizacji nie przeszedł weryfikacji SHA-256.");
    }
    Ok(())
}

pub fn check(mut progress: impl FnMut(&str)) -> Result<Option<PathBuf>> {
    let installed = linux::xdg("XDG_DATA_HOME", ".local/share")?.join("remotepc/RemotePC.AppImage");
    // The developer binary is deliberately unable to alter installations.
    let current = PathBuf::from(env::var_os("APPIMAGE").context("Zainstaluj RemotePC z pliku AppImage.")?);
    if current.canonicalize()? != installed.canonicalize()? { bail!("Uruchom zainstalowane RemotePC z menu aplikacji."); }
    if fs::symlink_metadata(&installed)?.file_type().is_symlink() { bail!("Nieprawidłowa ścieżka instalacji."); }

    let temp = tempfile::tempdir_in(installed.parent().context("Brak katalogu instalacji.")?)?;
    // Discard only the obsolete credential owned by RemotePC itself.
    if let Ok(config) = linux::xdg("XDG_CONFIG_HOME", ".config") {
        let _ = fs::remove_file(config.join("remotepc/github-token"));
    }
    progress("Sprawdzam najnowsze wydanie…");
    let manifest_path = temp.path().join("manifest.json");
    request("/latest/download/remotepc-release.json", &manifest_path, 16 * 1024)?;
    let row: Value = serde_json::from_slice(&fs::read(manifest_path)?)?;
    let name = row["version_name"].as_str().context("Brak wersji.")?;
    let tag = row["tag"].as_str().context("Brak tagu wydania.")?;
    let next = version(name)?;
    if tag != format!("v{name}") { bail!("Niespójny numer wersji."); }
    if next <= version(VERSION.trim())? { progress("Masz najnowszą wersję."); return Ok(None); }

    let filename = format!("RemotePC-{name}-x86_64.AppImage");
    if row["linux_path"] != filename { bail!("Niespójne wydanie GitHub."); }
    let size = row["linux_size_bytes"].as_u64().context("Brak rozmiaru aktualizacji.")?;
    let hash = row["linux_sha256"].as_str().context("Brak sumy aktualizacji.")?;
    if size == 0 || size > LIMIT || hash.len() != 64 ||
        !hash.bytes().all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b)) {
        bail!("Nieprawidłowy rozmiar lub skrót AppImage.");
    }
    progress(&format!("Pobieram RemotePC {name}…"));
    let incoming = temp.path().join("RemotePC.AppImage");
    request(&format!("/download/{tag}/{filename}"), &incoming, size)?;
    verify(&incoming, size, hash)?;
    // Validate actual type-2 AppImage header before making the package executable.
    use std::io::Read;
    let mut header = [0u8; 11];
    fs::File::open(&incoming)?.read_exact(&mut header)?;
    if &header[..4] != b"\x7fELF" || &header[8..11] != b"AI\x02" { bail!("Pobrany plik nie jest AppImage."); }
    fs::set_permissions(&incoming, fs::Permissions::from_mode(0o755))?;
    fs::File::open(&incoming)?.sync_all()?;
    // Rename is atomic on the same filesystem. The running image stays mapped until exit.
    fs::rename(&incoming, &installed)?;
    progress("Aktualizacja zainstalowana, ponownie uruchamiam RemotePC…");
    Ok(Some(installed))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn strict_version_and_order() {
        assert!(version("2.10.0").unwrap() > version("2.9.9").unwrap());
        for v in ["v2.1.0", "2.1", "2.0.0-rc1", "../2.0.0", "2.x.0"] {
            assert!(version(v).is_err());
        }
    }
    #[test]
    fn checks_package_digest() {
        let tmp = tempfile::tempdir().unwrap();
        let file = tmp.path().join("sample");
        fs::write(&file, b"abc").unwrap();
        let hash = "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad";
        assert!(verify(&file, 3, hash).is_ok());
        assert!(verify(&file, 4, hash).is_err());
        assert!(verify(&file, 3, &"0".repeat(64)).is_err());
    }
}
