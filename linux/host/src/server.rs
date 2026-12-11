use std::{
    collections::{BTreeMap, HashSet},
    ffi::CString,
    fs::{self, File, OpenOptions},
    os::{
        fd::AsRawFd,
        unix::{ffi::OsStrExt, fs::OpenOptionsExt},
    },
    path::{Path, PathBuf},
    sync::LazyLock,
    time::Duration,
};

use anyhow::{bail, Context, Result};
use regex::Regex;
use remotepc_wire::{permitted, SERVER_PORT};
use serde::Deserialize;
use serde_json::{json, Value};

use crate::{
    hardware::Inventory,
    linux::{self, Output},
    transport::Commands,
};

const PAGE_SIZE: usize = 80;
const ROOTS: &[&str] = &[
    "boot", "etc", "home", "media", "mnt", "opt", "root", "srv", "tmp", "usr", "var",
];
static UNIT: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"^(?:[A-Za-z0-9_.:@-]|\\x[0-9a-fA-F]{2}){1,160}\.service$").unwrap()
});

#[derive(Deserialize)]
#[serde(default)]
pub struct Config {
    pub listen: std::net::Ipv4Addr,
    pub port: u16,
    ssh_port: u16,
    pub files: PathBuf,
    services: Vec<Service>,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            listen: std::net::Ipv4Addr::UNSPECIFIED,
            port: SERVER_PORT,
            ssh_port: 22,
            files: "~/RemotePC-Server".into(),
            services: Vec::new(),
        }
    }
}

impl Config {
    pub fn load(path: &Path) -> Result<Self> {
        let config: Self = match fs::read(path) {
            Ok(raw) => serde_json::from_slice(&raw)
                .with_context(|| format!("Nieprawidłowa konfiguracja w {}.", path.display()))?,
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => Self::default(),
            Err(err) => return Err(err.into()),
        };
        if !(config.listen.is_unspecified() || permitted(config.listen)) || config.port < 1024 {
            bail!("Ustaw prywatny adres IPv4 i port z zakresu 1024–65535.");
        }
        if config.ssh_port == 0 {
            bail!("Port SSH musi być liczbą z zakresu 1–65535.");
        }
        let mut unique = HashSet::new();
        if config.services.len() > 32 {
            bail!("Lista usług może zawierać do 32 wpisów.");
        }
        for service in &config.services {
            if !UNIT.is_match(&service.unit) || !matches!(service.scope.as_str(), "system" | "user")
            {
                bail!("Nieprawidłowa usługa w konfiguracji.");
            }
            if !unique.insert((&service.unit, &service.scope)) {
                bail!("Lista usług zawiera powtórzone wpisy.");
            }
        }
        Ok(config)
    }

    pub fn shared_dir(&self, state: &Path) -> Result<PathBuf> {
        let requested = match self.files.to_str() {
            Some("~") => linux::home()?,
            Some(path) if path.starts_with("~/") => linux::home()?.join(&path[2..]),
            _ => std::path::absolute(&self.files)?,
        };
        let shared = resolve_missing(&requested)?;
        if shared.starts_with(state) || state.starts_with(&shared) {
            bail!("Folder plików musi być oddzielony od kluczy agenta.");
        }
        fs::create_dir_all(&shared)?;
        let shared = fs::canonicalize(shared)?;
        if shared.starts_with(state) || state.starts_with(&shared) {
            bail!("Folder plików musi być oddzielony od kluczy agenta.");
        }
        Ok(shared)
    }
}

fn resolve_missing(path: &Path) -> Result<PathBuf> {
    match fs::canonicalize(path) {
        Ok(path) => Ok(path),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
            if fs::symlink_metadata(path).is_ok() {
                bail!("Ścieżka folderu plików jest niedostępna.");
            }
            let parent = path.parent().context("Nieprawidłowy folder plików.")?;
            let component = path
                .components()
                .next_back()
                .context("Nieprawidłowy folder plików.")?;
            let mut resolved = resolve_missing(parent)?;
            if matches!(component, std::path::Component::ParentDir) {
                resolved.pop();
            } else {
                resolved.push(component.as_os_str());
            }
            Ok(resolved)
        }
        Err(error) => Err(error.into()),
    }
}

#[derive(Deserialize)]
struct Service {
    unit: String,
    #[serde(default = "system_scope")]
    scope: String,
    #[serde(default)]
    control: bool,
}

fn system_scope() -> String {
    "system".to_owned()
}

pub struct Server {
    shared: PathBuf,
    state: PathBuf,
    config: Config,
    inventory: Inventory,
    ssh_user: String,
}

impl Server {
    pub fn new(shared: PathBuf, state: PathBuf, config: Config) -> Self {
        Self {
            shared,
            state,
            config,
            inventory: Inventory::default(),
            ssh_user: linux::username(),
        }
    }

    fn metrics(&self) -> Result<Value> {
        let memory = linux::read_text("/proc/meminfo");
        let total = memory_value(&memory, "MemTotal:");
        let available = memory_value(&memory, "MemAvailable:");
        let uptime = linux::read_text("/proc/uptime")
            .split_whitespace()
            .next()
            .and_then(|value| value.parse::<f64>().ok())
            .unwrap_or_default() as u64;
        let load: Vec<_> = linux::read_text("/proc/loadavg")
            .split_whitespace()
            .take(3)
            .filter_map(|value| value.parse::<f64>().ok())
            .collect();
        // sysconf reports the number of online logical processors.
        let threads = unsafe { libc::sysconf(libc::_SC_NPROCESSORS_ONLN) }.max(0);
        let (disk_total, disk_used) = disk_usage(&self.shared)?;
        Ok(json!({
            "hostname": linux::hostname(), "sshUser": self.ssh_user, "sshPort": self.config.ssh_port,
            "uptime": uptime, "load": load, "threads": threads, "memoryTotal": total,
            "memoryUsed": total.saturating_sub(available), "diskTotal": disk_total, "diskUsed": disk_used,
        }))
    }

    fn service_command(&self, op: &str, req: &Value) -> Result<Value> {
        let service = self
            .config
            .services
            .iter()
            .find(|entry| {
                req["unit"] == entry.unit.as_str() && req["scope"] == entry.scope.as_str()
            })
            .context("Usługa nie jest udostępniona na serwerze.")?;
        if op == "serverLogs" {
            let mut args = vec!["--no-pager", "-n", "65", "-o", "short-iso"];
            if service.scope == "user" {
                args.extend(["--user", "--user-unit"]);
            } else {
                args.push("--unit");
            }
            args.push(&service.unit);
            let result = linux::command("journalctl", &args, Duration::from_secs(5))?;
            if !result.success {
                bail!("Konto agenta nie ma dostępu do dziennika tej usługi.");
            }
            let logs = if result.text.is_empty() {
                "Brak wpisów w dzienniku."
            } else {
                tail_chars(&result.text, 24_000)
            };
            return Ok(json!({"logs": logs, "unit": service.unit}));
        }
        let action = req["action"]
            .as_str()
            .filter(|action| service.control && matches!(*action, "start" | "stop" | "restart"))
            .context("Ta akcja nie jest dozwolona dla tej usługi.")?;
        let result = systemctl(&service.scope, &[action, "--", &service.unit], 5000)?;
        if !result.success {
            bail!("systemd odrzucił polecenie. Sprawdź uprawnienia konta na serwerze.");
        }
        Ok(json!({"unit": service.unit, "action": action}))
    }

    fn services(&self, req: &Value) -> Result<Value> {
        let mut rows = Vec::new();
        let mut warnings = Vec::new();
        for scope in ["system", "user"] {
            let configured: Vec<_> = self
                .config
                .services
                .iter()
                .filter(|entry| entry.scope == scope)
                .collect();
            let args = [
                "list-units",
                "--all",
                "--type=service",
                "--no-legend",
                "--plain",
                "--full",
            ];
            let mut units = BTreeMap::new();
            if let Ok(result) = systemctl(scope, &args, 1500).and_then(check_success) {
                for line in result.text.lines() {
                    let mut fields = line.split_whitespace();
                    if let (Some(unit), Some(load), Some(status), Some(substatus)) =
                        (fields.next(), fields.next(), fields.next(), fields.next())
                    {
                        if UNIT.is_match(unit) {
                            units.insert(
                                unit.to_owned(),
                                ServiceState::new(load, status, substatus),
                            );
                        }
                    }
                }
            } else {
                warnings.push(scope);
            }
            let missing: Vec<_> = configured
                .iter()
                .copied()
                .filter(|entry| !units.contains_key(&entry.unit))
                .collect();
            if !missing.is_empty() {
                let mut args = vec![
                    "show",
                    "--property=Id,Names,ActiveState,SubState,LoadState",
                    "--",
                ];
                args.extend(missing.iter().map(|entry| entry.unit.as_str()));
                if let Ok(result) = systemctl(scope, &args, 1500) {
                    for block in result.text.trim().split("\n\n") {
                        let props: BTreeMap<_, _> = block
                            .lines()
                            .filter_map(|line| line.split_once('='))
                            .collect();
                        let aliases = props.get("Names").copied().unwrap_or("").split_whitespace();
                        let id = props.get("Id").copied().unwrap_or("");
                        for name in aliases.chain(std::iter::once(id)) {
                            if missing.iter().any(|entry| entry.unit == name) {
                                units.insert(
                                    name.to_owned(),
                                    ServiceState::new(
                                        props.get("LoadState").copied().unwrap_or(""),
                                        props.get("ActiveState").copied().unwrap_or("unknown"),
                                        props.get("SubState").copied().unwrap_or(""),
                                    ),
                                );
                            }
                        }
                    }
                }
            }
            for entry in configured {
                let state = units
                    .entry(entry.unit.clone())
                    .or_insert_with(|| ServiceState::new("", "unknown", ""));
                state.logs = true;
                state.control = entry.control && state.load == "loaded";
            }
            rows.extend(units.into_iter().map(|(unit, state)| {
                let order = match state.status.as_str() { "failed" => 0, "active" => 1, _ => 2 };
                let order = (!state.logs, order, unit.to_lowercase(), scope);
                (order, json!({
                    "unit": unit, "scope": scope, "status": state.status, "substatus": state.substatus,
                    "load": state.load, "logs": state.logs, "control": state.control,
                }))
            }));
        }
        rows.sort_by(|(left, _), (right, _)| left.cmp(right));
        let mut value = page(
            rows.into_iter().map(|(_, row)| row).collect(),
            req,
            "services",
        )?;
        value["warnings"] = json!(warnings);
        Ok(value)
    }

    fn folders(&self, req: &Value) -> Result<Value> {
        let path = match req.get("path") {
            Some(value) => value.as_str().context("Nieprawidłowa ścieżka katalogu.")?,
            None => "/",
        };
        if !path.starts_with('/') || path.chars().count() > 2048 || path.contains('\0') {
            bail!("Nieprawidłowa ścieżka katalogu.");
        }
        let parts: Vec<_> = if path == "/" {
            Vec::new()
        } else {
            path[1..].split('/').collect()
        };
        if parts.len() > 64
            || parts.first().is_some_and(|part| !ROOTS.contains(part))
            || parts
                .iter()
                .any(|part| part.is_empty() || part.starts_with('.'))
            || Path::new(path).starts_with(&self.state)
        {
            bail!("Ten katalog jest poza widokiem folderów systemowych.");
        }
        let mut directory = open_dir(Path::new("/"))?;
        for part in &parts {
            // Access each component from the open directory and reject symlinks.
            let child =
                PathBuf::from(format!("/proc/self/fd/{}", directory.as_raw_fd())).join(part);
            directory = open_dir(&child)?;
        }
        let mut folders: Vec<_> = fs::read_dir(format!("/proc/self/fd/{}", directory.as_raw_fd()))?
            .filter_map(std::result::Result::ok)
            .filter_map(|entry| {
                let name = entry.file_name().into_string().ok()?;
                if name.starts_with('.')
                    || (parts.is_empty() && !ROOTS.contains(&name.as_str()))
                    || Path::new(path).join(&name) == self.state
                    || !entry.file_type().ok()?.is_dir()
                {
                    return None;
                }
                Some(name)
            })
            .collect();
        folders.sort_by_cached_key(|name| (name.to_lowercase(), name.clone()));
        let mut value = page(
            folders.into_iter().map(Value::String).collect(),
            req,
            "folders",
        )?;
        value["path"] = json!(path);
        Ok(value)
    }
}

impl Commands for Server {
    fn command(&self, op: &str, req: &Value) -> Result<Value> {
        match op {
            "deviceInfo" => Ok(self
                .inventory
                .device_info(&self.state.join("ram-inventory.json"))),
            "serverMetrics" => self.metrics(),
            "serverServices" => self.services(req),
            "serverFolders" => self.folders(req),
            "serverLogs" | "serverControl" => self.service_command(op, req),
            _ => bail!("Ta funkcja nie jest dostępna w trybie serwera."),
        }
    }
}

struct ServiceState {
    load: String,
    status: String,
    substatus: String,
    logs: bool,
    control: bool,
}

impl ServiceState {
    fn new(load: &str, status: &str, substatus: &str) -> Self {
        Self {
            load: load.into(),
            status: status.into(),
            substatus: substatus.into(),
            logs: false,
            control: false,
        }
    }
}

fn open_dir(path: &Path) -> Result<File> {
    OpenOptions::new()
        .read(true)
        .custom_flags(libc::O_DIRECTORY | libc::O_NOFOLLOW)
        .open(path)
        .with_context(|| format!("Katalog jest niedostępny: {}.", path.display()))
}

fn page(rows: Vec<Value>, req: &Value, key: &str) -> Result<Value> {
    let requested = match req.get("page") {
        Some(number) => number
            .as_u64()
            .filter(|number| *number <= 10_000)
            .context("Nieprawidłowy numer strony.")?,
        None => 0,
    };
    let total = rows.len();
    let page = (requested as usize).min(total.saturating_sub(1) / PAGE_SIZE);
    let offset = page * PAGE_SIZE;
    let visible: Vec<_> = rows.into_iter().skip(offset).take(PAGE_SIZE).collect();
    Ok(json!({(key): visible, "page": page, "more": offset + PAGE_SIZE < total, "total": total}))
}

fn memory_value(memory: &str, key: &str) -> u64 {
    memory
        .lines()
        .find_map(|line| line.strip_prefix(key))
        .and_then(|value| value.split_whitespace().next())
        .and_then(|value| value.parse::<u64>().ok())
        .unwrap_or_default()
        .saturating_mul(1024)
}

fn disk_usage(path: &Path) -> Result<(u64, u64)> {
    let path = CString::new(path.as_os_str().as_bytes())?;
    let mut buffer = std::mem::MaybeUninit::<libc::statvfs>::uninit();
    // statvfs writes the result at the supplied pointer on success.
    if unsafe { libc::statvfs(path.as_ptr(), buffer.as_mut_ptr()) } != 0 {
        return Err(std::io::Error::last_os_error().into());
    }
    let stats = unsafe { buffer.assume_init() };
    let total = stats.f_blocks.saturating_mul(stats.f_frsize);
    let used = stats
        .f_blocks
        .saturating_sub(stats.f_bfree)
        .saturating_mul(stats.f_frsize);
    Ok((total, used))
}

fn tail_chars(text: &str, max_chars: usize) -> &str {
    let start = text
        .char_indices()
        .rev()
        .nth(max_chars)
        .map_or(0, |(index, char)| index + char.len_utf8());
    &text[start..]
}

fn systemctl(scope: &str, args: &[&str], timeout_ms: u64) -> Result<Output> {
    let mut options = vec!["--no-pager", "--no-ask-password"];
    if scope == "user" {
        options.push("--user");
    }
    options.extend_from_slice(args);
    linux::command("systemctl", &options, Duration::from_millis(timeout_ms))
}

fn check_success(output: Output) -> Result<Output> {
    if !output.success {
        bail!("systemd odrzucił polecenie.");
    }
    Ok(output)
}
