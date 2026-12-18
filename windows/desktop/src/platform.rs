use anyhow::{bail, Context, Result};
use serde_json::Value;
use std::{env, fs, io::{Read, Seek}, net::Ipv4Addr, os::windows::process::CommandExt,
    path::{Path, PathBuf}, process::{Command, Stdio}, time::Duration};
use wait_timeout::ChildExt;

pub fn root() -> Result<PathBuf> {
    env::var_os("SystemRoot").map(PathBuf::from).context("Brak SystemRoot.")
}

pub fn hidden(path: &Path) -> Command {
    let mut command = Command::new(path);
    command.creation_flags(0x08000000); // CREATE_NO_WINDOW
    command
}

// Fixed scripts only; no network request or remote value is interpolated.
pub fn query(script: &str, seconds: u64) -> Result<Value> {
    let mut output = tempfile::tempfile()?;
    let error = tempfile::tempfile()?;
    let mut child = hidden(&root()?.join("System32/WindowsPowerShell/v1.0/powershell.exe"))
        .args(["-NoProfile", "-NonInteractive", "-Command"])
        .arg(format!("[Console]::OutputEncoding = [System.Text.Encoding]::UTF8; $ErrorActionPreference = 'Stop'; {script}"))
        .stdin(Stdio::null()).stdout(Stdio::from(output.try_clone()?)).stderr(Stdio::from(error)).spawn()?;
    match child.wait_timeout(Duration::from_secs(seconds))? {
        Some(status) if status.success() => {},
        Some(_) => bail!("Nie udało się odczytać danych Windows."),
        None => { let _ = child.kill(); let _ = child.wait(); bail!("Przekroczono czas odczytu danych Windows."); }
    }
    output.rewind()?;
    let mut bytes = Vec::new();
    output.take(512 * 1024 + 1).read_to_end(&mut bytes)?;
    if bytes.len() > 512 * 1024 { bail!("Zbyt duża odpowiedź Windows."); }
    Ok(serde_json::from_slice(&bytes)?)
}

pub fn records(value: &Value) -> Vec<&Value> {
    match value {
        Value::Array(values) => values.iter().collect(),
        Value::Object(_) => vec![value],
        _ => vec![],
    }
}

pub fn wake_target() -> Result<Option<(String, Ipv4Addr)>> {
    let rows = query(r#"@(Get-NetAdapter -Physical | Where-Object { $_.Status -eq 'Up' -and $_.ifType -eq 6 } | ForEach-Object {
        $a = $_; Get-NetIPAddress -InterfaceIndex $a.ifIndex -AddressFamily IPv4 -ErrorAction SilentlyContinue |
        ForEach-Object { [pscustomobject]@{ mac = $a.MacAddress; ip = $_.IPAddress; prefix = $_.PrefixLength } }
    }) | ConvertTo-Json -Compress"#, 8)?;
    for row in records(&rows) {
        let Some(mac) = row["mac"].as_str().map(|s| s.replace('-', ":").to_ascii_lowercase()) else { continue };
        if mac.len() != 17 || !mac.split(':').all(|x| x.len() == 2 && u8::from_str_radix(x, 16).is_ok()) { continue; }
        let Some(ip) = row["ip"].as_str().and_then(|s| s.parse::<Ipv4Addr>().ok()).filter(|ip| remotepc_wire::permitted(*ip) && !ip.is_loopback() && !ip.is_link_local()) else { continue; };
        let Some(prefix) = row["prefix"].as_u64().filter(|x| (1..=30).contains(x)) else { continue; };
        let mask = u32::MAX << (32 - prefix as u32);
        return Ok(Some((mac, Ipv4Addr::from(u32::from(ip) | !mask))));
    }
    Ok(None)
}

pub fn inventory() -> Result<Value> {
    query(r#"[pscustomobject]@{
        gpu = @(Get-CimInstance Win32_VideoController | Select-Object Name, DriverVersion)
        ram = @(Get-CimInstance Win32_PhysicalMemory | Select-Object BankLabel, Manufacturer, PartNumber, Capacity, Speed)
        disks = @(Get-CimInstance Win32_DiskDrive | Select-Object Model, Size)
        cpu = @(Get-CimInstance Win32_Processor | Select-Object Name, NumberOfCores, NumberOfLogicalProcessors)
        os = @(Get-CimInstance Win32_OperatingSystem | Select-Object Caption, Version, BuildNumber, OSArchitecture)
    } | ConvertTo-Json -Compress -Depth 4"#, 12)
}

pub fn open_path(path: &Path) -> Result<()> {
    use std::os::windows::ffi::OsStrExt;
    #[link(name = "shell32")]
    extern "system" {
        fn ShellExecuteW(hwnd: isize, operation: *const u16, file: *const u16,
                         params: *const u16, directory: *const u16, show: i32) -> isize;
    }
    let file: Vec<u16> = path.as_os_str().encode_wide().chain(Some(0)).collect();
    let action: Vec<u16> = "open".encode_utf16().chain(Some(0)).collect();
    if unsafe { ShellExecuteW(0, action.as_ptr(), file.as_ptr(), std::ptr::null(), std::ptr::null(), 1) } <= 32 {
        bail!("Nie można otworzyć pliku lub folderu.");
    }
    Ok(())
}

pub fn sleep_pc() -> Result<()> {
    #[link(name = "PowrProf")]
    extern "system" { fn SetSuspendState(hibernate: u8, force: u8, disable_wake: u8) -> u8; }
    if unsafe { SetSuspendState(0, 0, 0) } == 0 { bail!("Windows odrzucił uśpienie."); }
    Ok(())
}

// The state and file roots remain within the current user's profile.
pub fn downloads(home: &Path) -> PathBuf {
    home.join("Downloads").join("RemotePC")
}

pub fn shortcut_catalog() -> Vec<(String, String, PathBuf)> {
    let mut roots = vec![];
    if let Some(appdata) = env::var_os("APPDATA") { roots.push(PathBuf::from(appdata).join("Microsoft/Windows/Start Menu/Programs")); }
    if let Some(data) = env::var_os("ProgramData") { roots.push(PathBuf::from(data).join("Microsoft/Windows/Start Menu/Programs")); }
    let mut entries = vec![];
    let mut seen = std::collections::HashSet::new();
    for root in roots {
        let mut pending = vec![(root, 0)];
        while let Some((folder, depth)) = pending.pop() {
            if depth > 7 || entries.len() >= 180 { continue; }
            let Ok(children) = fs::read_dir(folder) else { continue; };
            for entry in children.flatten() {
                let Ok(meta) = entry.file_type() else { continue };
                if meta.is_symlink() { continue; }
                let path = entry.path();
                if meta.is_dir() { pending.push((path, depth + 1)); continue; }
                if !meta.is_file() || !path.extension().is_some_and(|x| x.to_string_lossy().eq_ignore_ascii_case("lnk")) { continue; }
                let Some(name) = path.file_stem().and_then(|x| x.to_str()) else { continue };
                if !seen.insert(name.to_lowercase()) { continue; }
                let digest = openssl::sha::sha256(path.to_string_lossy().as_bytes());
                let id = format!("win{}", digest[..12].iter().map(|b| format!("{b:02x}")).collect::<String>());
                entries.push((id, name.chars().take(100).collect::<String>(), path));
                if entries.len() >= 180 { break; }
            }
        }
    }
    entries.sort_by_cached_key(|(_,name,_)| name.to_lowercase());
    entries
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test] fn records_handles_object_and_list() {
        let rows = serde_json::json!([{"x":1},{"x":2}]);
        assert_eq!(records(&rows).len(), 2);
        let row = serde_json::json!({"x":1});
        assert_eq!(records(&row).len(), 1);
    }
}
