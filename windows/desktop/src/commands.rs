use std::{path::PathBuf, process::Command, sync::{Mutex, atomic::{AtomicBool, Ordering}}};
use anyhow::{anyhow, bail, Context, Result};
use arboard::Clipboard;
use enigo::{Button, Coordinate, Direction, Enigo, Key, Keyboard, Mouse, Settings};
use remotepc_host::transport::Commands;
use serde_json::{json, Value};
use sysinfo::{Disks, System, Pid};

const APPS: &[(&str, &str, &str)] = &[
    ("notepad", "Notatnik", "notepad.exe"),
    ("calc", "Kalkulator", "calc.exe"),
    ("explorer", "Eksplorator plików", "explorer.exe"),
];
const CLIPBOARD_LIMIT: usize = 48_000;

pub struct Desktop {
    pub input_enabled: AtomicBool,
    pub power_enabled: AtomicBool,
    system: Mutex<System>,
    input_lock: Mutex<()>,
    profile: PathBuf,
}

impl Desktop {
    pub fn new(profile: PathBuf) -> Self {
        Self {
            input_enabled: AtomicBool::new(false),
            power_enabled: AtomicBool::new(false),
            system: Mutex::new(System::new_all()),
            input_lock: Mutex::new(()),
            profile,
        }
    }

    fn stoppable(&self, pid: Pid, process: &sysinfo::Process) -> bool {
        pid.as_u32() != std::process::id()
            && process.exe().is_some_and(|exe| exe.starts_with(&self.profile)
                && !exe.file_name().is_some_and(|n| n.to_string_lossy().to_ascii_lowercase().contains("remotepc")))
    }

    fn apps(system: &System) -> Vec<Value> {
        APPS.iter().map(|(id, name, exe)| {
            let running = system.processes().values().any(|p| p.name().eq_ignore_ascii_case(exe));
            json!({"id": id, "name": name, "running": running})
        }).collect()
    }

    fn input(&self, op: &str, req: &Value) -> Result<()> {
        if !self.input_enabled.load(Ordering::Acquire) { bail!("Włącz sterowanie w oknie RemotePC na PC."); }
        let _guard = self.input_lock.lock().map_err(|_| anyhow!("Sterowanie niedostępne."))?;
        let mut enigo = Enigo::new(&Settings::default()).map_err(|e| anyhow!("{e:?}"))?;
        let coord = |axis: &str| req[axis].as_f64().unwrap_or_default().clamp(-500.,500.) as i32;
        match op {
            "move" => enigo.move_mouse(coord("dx"), coord("dy"), Coordinate::Rel),
            "click" => enigo.button(match req["button"].as_str() {
                Some("left") => Button::Left, Some("right") => Button::Right,
                _ => bail!("Nieznany przycisk."),
            }, Direction::Click),
            "paste" => {
                enigo.key(Key::Control, Direction::Press).map_err(|e| anyhow!("{e:?}"))?;
                let result = enigo.key(Key::Unicode('v'), Direction::Click);
                let release = enigo.key(Key::Control, Direction::Release);
                result.and(release)
            }
            _ => bail!("Nieznana akcja."),
        }.map_err(|e| anyhow!("{e:?}"))
    }

    fn clipboard(&self, op: &str, req: &Value) -> Result<Value> {
        let mut clipboard = Clipboard::new().map_err(|e| anyhow!("{e}"))?;
        if op == "clipSet" || op == "paste" {
            if op == "paste" && !self.input_enabled.load(Ordering::Acquire) {
                bail!("Włącz sterowanie na PC.");
            }
            let text = req["text"].as_str().filter(|s| s.len() <= CLIPBOARD_LIMIT).context("Limit tekstu to 48 kB.")?;
            clipboard.set_text(text).map_err(|e| anyhow!("{e}"))?;
            if op == "paste" { self.input(op, req)?; }
        } else {
            match clipboard.get_text() {
                Ok(text) if text.len() <= CLIPBOARD_LIMIT => {
                    if op != "clipWatch" || req["previous"] != text { return Ok(json!({"text": text})); }
                },
                _ if op == "clipWatch" => {},
                _ => bail!("Brak tekstu lub przekroczony limit schowka."),
            }
        }
        Ok(json!({}))
    }
}

impl Commands for Desktop {
    fn command(&self, op: &str, req: &Value) -> Result<Value> {
        match op {
            "move" | "click" => self.input(op, req)?,
            "clipGet" | "clipWatch" | "clipSet" | "paste" => return self.clipboard(op, req),
            "deviceInfo" => {
                let mut system = self.system.lock().unwrap();
                system.refresh_cpu();
                system.refresh_memory();
                let cpu = system.cpus().first().map(|c| c.brand()).unwrap_or("Brak danych").to_owned();
                let ram = format!("{:.0} GB", (system.total_memory() as f64 / 1073741824.).ceil());
                let disks = Disks::new_with_refreshed_list();
                let disk = disks.iter().map(|d| format!("{} · {:.0} GB", d.mount_point().display(), d.total_space() as f64 / 1e9)).collect::<Vec<_>>().join("\n");
                let os = System::long_os_version().unwrap_or_else(|| "Windows".into());
                let items = [("Procesor", cpu), ("Karta graficzna", "Brak danych".into()), ("RAM", ram), ("Dysk", disk), ("System", os)];
                return Ok(json!({"normal": items, "models": items}));
            }
            "tasks" | "apps" => {
                let mut system = self.system.lock().unwrap();
                system.refresh_processes();
                let apps = Self::apps(&system);
                if op == "apps" { return Ok(json!({"apps": apps})); }
                let mut rows: Vec<_> = system.processes().iter().collect();
                rows.sort_by(|(_,a),(_,b)| b.cpu_usage().total_cmp(&a.cpu_usage()).then_with(|| b.memory().cmp(&a.memory())));
                let total = rows.len();
                let processes: Vec<_> = rows.into_iter().take(200).map(|(&pid,p)| json!({
                    "pid":pid.as_u32(), "name":p.name(), "start":p.start_time(), "rss":p.memory(),
                    "cpu":p.cpu_usage(), "stoppable":self.stoppable(pid,p)
                })).collect();
                return Ok(json!({"processes":processes,"total":total,"apps":apps}));
            }
            "launch" | "launchEntry" => {
                let (_, _, exe) = APPS.iter().find(|(id,_,_)| req["id"] == *id).context("Nieznana aplikacja.")?;
                // Only fixed installed system executables are accepted, never a remote path.
                let root = std::env::var_os("SystemRoot").context("Brak SystemRoot.")?;
                let path = PathBuf::from(root).join("System32").join(exe);
                let path = if *exe == "explorer.exe" { path.parent().unwrap().parent().unwrap().join(exe) } else { path };
                Command::new(path).spawn()?;
            }
            "terminate" => {
                let pid = req["pid"].as_u64().and_then(|n| u32::try_from(n).ok()).map(Pid::from_u32).context("Nieprawidłowy PID.")?;
                let mut system = self.system.lock().unwrap();
                system.refresh_processes();
                let p = system.process(pid).context("Proces już nie istnieje.")?;
                if req["start"].as_u64() != Some(p.start_time()) || !self.stoppable(pid,p) { bail!("Proces chroniony lub zmienił tożsamość."); }
                if !p.kill() { bail!("Nie udało się zakończyć procesu."); }
            }
            "power" => {
                if !self.power_enabled.load(Ordering::Acquire) { bail!("Włącz zdalne zasilanie na PC."); }
                let arg = match req["mode"].as_str() {
                    Some("shutdown") => "/s", Some("restart") => "/r",
                    _ => bail!("Ta akcja zasilania nie jest dostępna."),
                };
                let root = std::env::var_os("SystemRoot").context("Brak SystemRoot.")?;
                Command::new(PathBuf::from(root).join("System32/shutdown.exe")).args([arg,"/t","0"]).spawn()?;
            }
            _ => bail!("Operacja niedostępna na Windows."),
        }
        Ok(json!({}))
    }
}
