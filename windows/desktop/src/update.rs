use anyhow::{bail, Context, Result};
use openssl::sha::Sha256;
use serde_json::Value;
use std::{fs, io::{Read, Write}, path::{Path, PathBuf}, process::Stdio};
use crate::platform;

pub const VERSION: &str = include_str!("../../version.txt");
const REPO: &str = "jakubzapasowe564-stack/RemotePC";
const LIMIT: u64 = 150 * 1024 * 1024;
const MANIFEST: &str = "remotepc-windows.json";

#[derive(Clone)]
pub struct Package {
    pub version: String,
    path: PathBuf,
    size: u64,
    hash: String,
}

fn version(text: &str) -> Option<[u32;3]> {
    let fields = text.split('.').collect::<Vec<_>>();
    if fields.len() != 3 || fields.iter().any(|v| v.is_empty() || !v.bytes().all(|b| b.is_ascii_digit())) { return None; }
    Some([fields[0].parse().ok()?,fields[1].parse().ok()?,fields[2].parse().ok()?])
}

fn request(url: &str, output: &Path, limit: u64) -> Result<()> {
    let status = platform::hidden(&platform::root()?.join("System32/curl.exe"))
        .args(["--disable","--silent","--show-error","--fail","--location","--max-redirs","5",
               "--proto","=https","--proto-redir","=https","--connect-timeout","10","--max-time","240",
               "--max-filesize",&limit.to_string(),"--header","Cache-Control: no-cache","--output"])
        .arg(output).arg(url).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).status()?;
    if !status.success() || fs::metadata(output)?.len() > limit { bail!("Nie udało się pobrać aktualizacji z GitHuba."); }
    Ok(())
}

fn valid_hash(value: &str) -> bool {
    value.len() == 64 && value.bytes().all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}

fn verify(path: &Path, size: u64, hash: &str) -> Result<()> {
    if size == 0 || size > LIMIT || !valid_hash(hash) || fs::metadata(path)?.len() != size {
        bail!("Nieprawidłowy rozmiar aktualizacji.");
    }
    let mut input = fs::File::open(path)?;
    let mut digest = Sha256::new();
    let mut block = [0; 65536];
    loop {
        let count = input.read(&mut block)?;
        if count == 0 { break; }
        digest.update(&block[..count]);
    }
    let actual = digest.finish().iter().map(|b| format!("{b:02x}")).collect::<String>();
    if actual != hash { bail!("Nieprawidłowa suma kontrolna aktualizacji."); }
    let mut header = [0;2];
    fs::File::open(path)?.read_exact(&mut header)?;
    if &header != b"MZ" { bail!("Pobrany plik nie jest instalatorem Windows."); }
    Ok(())
}

pub fn check(state: &Path) -> Result<Option<Package>> {
    let pending = state.join("updates");
    fs::create_dir_all(&pending)?;
    let temp = tempfile::tempdir_in(&pending)?;
    let list = temp.path().join("list.json");
    request(&format!("https://api.github.com/repos/{REPO}/releases?per_page=100"), &list, 4*1024*1024)?;
    let data: Value = serde_json::from_slice(&fs::read(list)?)?;
    let current = version(VERSION.trim()).context("Nieprawidłowa wersja programu.")?;
    let Some((next, name, tag)) = data.as_array().context("Nieprawidłowa odpowiedź GitHub.")?.iter()
        .filter(|row| row["draft"] == false && row["prerelease"] == false)
        .filter_map(|row| {
            let tag = row["tag_name"].as_str()?;
            let name = tag.strip_prefix("v").or_else(|| tag.strip_prefix("windows-v"))?;
            let assets = row["assets"].as_array()?;
            if !["RemotePC.exe", MANIFEST].iter().all(|asset| assets.iter().any(|entry| entry["name"].as_str() == Some(*asset))) { return None; }
            Some((version(name)?,name.to_owned(),tag.to_owned()))
        }).max_by_key(|(v,_,_)| *v) else { return Ok(None); };
    if next <= current { return Ok(None); }
    let base = format!("https://github.com/{REPO}/releases/download/{tag}");
    let path = temp.path().join(MANIFEST);
    request(&format!("{base}/{MANIFEST}"), &path, 16*1024)?;
    let row: Value = serde_json::from_slice(&fs::read(path)?)?;
    if row["tag"] != tag || row["version"] != name || row["windows_path"] != "RemotePC.exe" {
        bail!("Niespójny manifest aktualizacji Windows.");
    }
    let size = row["size_bytes"].as_u64().filter(|x| *x > 0 && *x <= LIMIT).context("Nieprawidłowy rozmiar.")?;
    let hash = row["sha256"].as_str().filter(|x| valid_hash(x)).context("Nieprawidłowa suma.")?.to_owned();
    let incoming = temp.path().join("RemotePC.exe");
    request(&format!("{base}/RemotePC.exe"), &incoming, size)?;
    verify(&incoming, size, &hash)?;
    let mut local = tempfile::Builder::new().prefix("RemotePC-").suffix(".exe").tempfile_in(&pending)?;
    std::io::copy(&mut fs::File::open(incoming)?, &mut local)?;
    local.flush()?;
    let (_, path) = local.keep()?;
    Ok(Some(Package { version: name, path, size, hash }))
}

pub fn install(package: &Package) -> Result<()> {
    verify(&package.path, package.size, &package.hash)?;
    std::process::Command::new(&package.path).spawn()?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test] fn versions() {
        assert!(version("2.10.0") > version("2.9.9"));
        for invalid in ["2.0","v2.0.0","../2.0.0","2.0.0-rc"] { assert!(version(invalid).is_none()); }
    }
    #[test] fn update_digest() {
        let tmp = tempfile::tempdir().unwrap();
        let file = tmp.path().join("test.exe");
        fs::write(&file,b"MZtest").unwrap();
        let hash = openssl::sha::sha256(b"MZtest").iter().map(|b| format!("{b:02x}")).collect::<String>();
        assert!(verify(&file,6,&hash).is_ok());
        assert!(verify(&file,5,&hash).is_err());
        assert!(verify(&file,6,&"0".repeat(64)).is_err());
    }
}
