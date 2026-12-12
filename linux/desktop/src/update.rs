//! One-click, authenticated GitHub release updates for the installed AppImage.
use anyhow::{bail, Context, Result};
use serde_json::Value;
use std::{
    env, fs,
    io::Write,
    os::unix::fs::PermissionsExt,
    path::{Path, PathBuf},
    process::{Command, Stdio},
};
use remotepc_host::linux;

const API: &str = "https://api.github.com/repos/jakubzapasowe564-stack/RemotePC";
pub const VERSION: &str = include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/../../release/version.txt"));
const LIMIT: u64 = 300 * 1024 * 1024;

fn valid_token(token: &str) -> bool {
    !token.is_empty() && token.len() <= 256 && token.bytes().all(|c| c.is_ascii_alphanumeric() || c == b'_')
}

fn token() -> Result<String> {
    let file = linux::xdg("XDG_CONFIG_HOME", ".config")?.join("remotepc/github-token");
    if let Ok(value) = fs::read_to_string(&file) {
        let value = value.trim();
        if valid_token(value) { return Ok(value.into()); }
    }
    // Reuse the user's existing GitHub CLI login without printing or passing the token in argv.
    if let Ok(result) = Command::new("gh").args(["auth", "token", "--hostname", "github.com"])
        .stderr(Stdio::null()).output() {
        if result.status.success() {
            let value = String::from_utf8_lossy(&result.stdout);
            if valid_token(value.trim()) { return Ok(value.trim().into()); }
        }
    }
    Ok(String::new())
}

fn request(path: &str, token: &str, binary: bool, target: &Path, limit: u64) -> Result<()> {
    // curl follows only HTTPS redirects; Authorization is not forwarded to another host.
    // Never use --location-trusted or put credentials on the command line.
    let mut cmd = Command::new("curl");
    cmd.args(["--disable", "--silent", "--show-error", "--fail", "--location", "--max-redirs", "4",
        "--proto", "=https", "--proto-redir", "=https", "--connect-timeout", "10",
        "--max-time", "240", "--max-filesize", &limit.to_string(), "--config", "-",
        "--output"]).arg(target).arg(format!("{API}{path}"))
        .stdin(Stdio::piped()).stdout(Stdio::null()).stderr(Stdio::null());
    let mut child = cmd.spawn().context("Brakuje programu curl.")?;
    {
        let mut input = child.stdin.take().context("Brak wejścia curl.")?;
        if !token.is_empty() {
            if !valid_token(token) { bail!("Nieprawidłowy token GitHub."); }
            writeln!(input, "header = \"Authorization: Bearer {token}\"")?;
        }
        writeln!(input, "header = \"Accept: {}\"", if binary { "application/octet-stream" } else { "application/vnd.github+json" })?;
        writeln!(input, "header = \"Cache-Control: no-cache\"")?;
    }
    if !child.wait()?.success() {
        bail!("Nie można pobrać wydania. Sprawdź internet i dostęp do repozytorium GitHub.");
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

fn asset<'a>(row: &'a Value, name: &str) -> Result<&'a Value> {
    let entries = row["assets"].as_array().context("Brak plików wydania.")?;
    let candidate = entries.iter().find(|a| a["name"].as_str() == Some(name) && a["state"] == "uploaded")
        .context("Brak wymaganego pliku w wydaniu.")?;
    if candidate["id"].as_u64().filter(|i| *i > 0).is_none() { bail!("Nieprawidłowy plik wydania."); }
    Ok(candidate)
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

pub fn save_access(token: &str) -> Result<()> {
    let config = linux::xdg("XDG_CONFIG_HOME", ".config")?.join("remotepc");
    linux::private_dir(&config)?;
    if !valid_token(token) { bail!("Podaj prawidłowy token odczytu GitHub."); }
    linux::atomic_write(&config.join("github-token"), token.as_bytes())?;
    Ok(())
}

pub fn check(mut progress: impl FnMut(&str)) -> Result<Option<PathBuf>> {
    let installed = linux::xdg("XDG_DATA_HOME", ".local/share")?.join("remotepc/RemotePC.AppImage");
    // The developer binary is deliberately unable to alter installations.
    let current = PathBuf::from(env::var_os("APPIMAGE").context("Zainstaluj RemotePC z pliku AppImage.")?);
    if current.canonicalize()? != installed.canonicalize()? { bail!("Uruchom zainstalowane RemotePC z menu aplikacji."); }
    if fs::symlink_metadata(&installed)?.file_type().is_symlink() { bail!("Nieprawidłowa ścieżka instalacji."); }

    let temp = tempfile::tempdir_in(installed.parent().context("Brak katalogu instalacji.")?)?;
    let metadata = temp.path().join("release.json");
    let mut access = token()?;
    progress("Sprawdzam najnowsze wydanie…");
    if let Err(error) = request("/releases/latest", &access, false, &metadata, 512 * 1024) {
        if !access.is_empty() { return Err(error); }
        // Private repository: one read-only token is needed, once, on this computer.
        let result = linux::command("kdialog", &["--title", "RemotePC · GitHub",
            "--password", "Repozytorium jest prywatne. Wprowadź token Contents: Read-only dla RemotePC."],
            std::time::Duration::from_secs(180))?;
        if !result.success { return Ok(None); }
        access = result.text.trim().into();
        if !valid_token(&access) { bail!("Nieprawidłowy token GitHub."); }
        request("/releases/latest", &access, false, &metadata, 512 * 1024)?;
        save_access(&access)?;
    }
    let release: Value = serde_json::from_slice(&fs::read(metadata)?)?;
    if release["draft"] != false || release["prerelease"] != false { bail!("To nie jest stabilne wydanie."); }
    let tag = release["tag_name"].as_str().context("Brak wersji.")?;
    let name = tag.strip_prefix('v').context("Nieprawidłowa wersja.")?;
    if version(name)? <= version(VERSION.trim())? { progress("Masz najnowszą wersję."); return Ok(None); }

    let manifest = asset(&release, "remotepc-release.json")?;
    let manifest_id = manifest["id"].as_u64().unwrap();
    let manifest_path = temp.path().join("manifest.json");
    request(&format!("/releases/assets/{manifest_id}"), &access, true, &manifest_path, 16 * 1024)?;
    let row: Value = serde_json::from_slice(&fs::read(manifest_path)?)?;
    let filename = format!("RemotePC-{name}-x86_64.AppImage");
    if row["tag"] != tag || row["version_name"] != name || row["linux_path"] != filename { bail!("Niespójne wydanie GitHub."); }
    let image = asset(&release, &filename)?;
    let size = row["linux_size_bytes"].as_u64().context("Brak rozmiaru aktualizacji.")?;
    let hash = row["linux_sha256"].as_str().context("Brak sumy aktualizacji.")?;
    if size == 0 || size > LIMIT || image["size"].as_u64() != Some(size) ||
        image["digest"].as_str() != Some(format!("sha256:{hash}").as_str()) {
        bail!("Niespójny rozmiar lub skrót AppImage w GitHub."); 
    }
    progress(&format!("Pobieram RemotePC {name}…"));
    let incoming = temp.path().join("RemotePC.AppImage");
    request(&format!("/releases/assets/{}", image["id"].as_u64().unwrap()), &access, true, &incoming, size)?;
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
    fn credentials_cannot_inject_curl_config() {
        assert!(valid_token("github_pat_example_123"));
        assert!(!valid_token("bad\nheader = \"evil\""));
    }
}
