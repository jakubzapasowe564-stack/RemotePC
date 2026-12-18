use std::{path::{Path, PathBuf}, process::Command, sync::{Mutex, atomic::{AtomicBool, Ordering}}, time::{Duration, Instant}};
use anyhow::{anyhow, bail, Context, Result};
use arboard::Clipboard;
use enigo::{Button, Coordinate, Direction, Enigo, Key, Keyboard, Mouse, Settings};
use remotepc_host::{linux, transport::Commands};
use serde_json::{json, Value};
use sysinfo::{Disks, System, Pid};
use crate::platform;

const APPS: &[(&str, &str, &str)] = &[
    ("notepad", "Notatnik", "notepad.exe"),
    ("calc", "Kalkulator", "calc.exe"),
    ("explorer", "Eksplorator plików", "explorer.exe"),
    ("mspaint", "Paint", "mspaint.exe"),
];
const CLIPBOARD_LIMIT: usize = 48_000;
const UNKNOWN: &str = "Brak danych z systemu";

pub struct Desktop {
    pub input_enabled: AtomicBool,
    pub power_enabled: AtomicBool,
    system: Mutex<System>,
    input_lock: Mutex<()>,
    clipboard_lock: Mutex<()>,
    state: PathBuf,
    inventory: Mutex<Option<(Instant, Value)>>,
    catalog: Mutex<Option<(Instant, Vec<(String, String, PathBuf)>)>>,
}

impl Desktop {
    pub fn new(state: PathBuf) -> Self {
        let options: Value = std::fs::read(state.join("controls.json")).ok()
            .and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default();
        Self {
            input_enabled: AtomicBool::new(options["input"] == true),
            power_enabled: AtomicBool::new(options["power"] == true),
            system: Mutex::new(System::new_all()),
            input_lock: Mutex::new(()),
            clipboard_lock: Mutex::new(()),
            state,
            inventory: Mutex::new(None),
            catalog: Mutex::new(None),
        }
    }

    pub fn set_controls(&self, input: bool, power: bool) -> Result<()> {
        linux::atomic_write(&self.state.join("controls.json"), &serde_json::to_vec(&json!({"input":input,"power":power}))?)?;
        self.input_enabled.store(input, Ordering::Release);
        self.power_enabled.store(power, Ordering::Release);
        Ok(())
    }

    fn stoppable(&self, system: &System, pid: Pid, process: &sysinfo::Process) -> bool {
        if pid.as_u32() <= 4 || pid.as_u32() == std::process::id() { return false; }
        let own = system.process(Pid::from_u32(std::process::id())).and_then(|p| p.user_id());
        if !own.zip(process.user_id()).is_some_and(|(a,b)| a == b) { return false; }
        let Some(exe) = process.exe() else { return false };
        let name = process.name().to_ascii_lowercase();
        if ["explorer.exe","taskhostw.exe","dwm.exe","winlogon.exe","csrss.exe","smss.exe","services.exe","lsass.exe","svchost.exe","wininit.exe","sihost.exe","conhost.exe","remotepc-windows.exe","remotePC.exe"].iter().any(|n| n.eq_ignore_ascii_case(&name)) { return false; }
        // Never offer termination of arbitrary Windows system binaries.
        let root = platform::root().ok();
        if root.as_ref().is_some_and(|root| inside(exe,root)) {
            return ["notepad.exe","calc.exe","mspaint.exe"].contains(&name.as_str());
        }
        true
    }

    fn apps(system: &System) -> Vec<Value> {
        APPS.iter().map(|(id, name, exe)| {
            let running = system.processes().values().any(|p| p.name().eq_ignore_ascii_case(exe));
            json!({"id": id, "name": name, "running": running})
        }).collect()
    }

    fn catalog(&self) -> Vec<(String,String,PathBuf)> {
        let mut catalog = self.catalog.lock().unwrap();
        let now = Instant::now();
        let entry = catalog.get_or_insert_with(|| (now, platform::shortcut_catalog()));
        if now.duration_since(entry.0) > Duration::from_secs(60) { *entry = (now, platform::shortcut_catalog()); }
        entry.1.clone()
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
                let result = enigo.key(Key::Other(0x56), Direction::Click);
                let release = enigo.key(Key::Control, Direction::Release);
                result.and(release)
            }
            _ => bail!("Nieznana akcja."),
        }.map_err(|e| anyhow!("{e:?}"))
    }

    fn clipboard(&self, op: &str, req: &Value) -> Result<Value> {
        let _guard = self.clipboard_lock.lock().unwrap();
        let mut clipboard = Clipboard::new().map_err(|e| anyhow!("{e}"))?;
        if op == "clipSet" || op == "paste" {
            if op == "paste" && !self.input_enabled.load(Ordering::Acquire) { bail!("Włącz sterowanie na PC."); }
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

    fn device_info(&self) -> Value {
        let info = {
            let mut cached = self.inventory.lock().unwrap();
            let now = Instant::now();
            let entry = cached.get_or_insert_with(|| (now, platform::inventory().unwrap_or_default()));
            if now.duration_since(entry.0) >= Duration::from_secs(300) { *entry = (now, platform::inventory().unwrap_or_default()); }
            entry.1.clone()
        };
        let mut system = self.system.lock().unwrap();
        system.refresh_memory();
        let cpu = system.cpus().first().map(|c| c.brand()).unwrap_or(UNKNOWN).to_owned();
        let cpu_detail = platform::records(&info["cpu"]).iter().map(|row| format!("{} · {} rdzeni / {} wątków", label(&row["Name"]),label(&row["NumberOfCores"]),label(&row["NumberOfLogicalProcessors"]))).collect::<Vec<_>>().join("\n");
        let gpu = platform::records(&info["gpu"]).iter().map(|row| label(&row["Name"])).collect::<Vec<_>>().join("\n");
        let gpu_detail = platform::records(&info["gpu"]).iter().map(|row| format!("{} · sterownik {}",label(&row["Name"]),label(&row["DriverVersion"]))).collect::<Vec<_>>().join("\n");
        let installed: u64 = platform::records(&info["ram"]).iter().filter_map(|row| row["Capacity"].as_u64()).sum();
        let ram = format!("{:.0} GB", (if installed == 0 { system.total_memory() } else { installed }) as f64 / 1073741824.);
        let ram_detail = platform::records(&info["ram"]).iter().map(|row| format!("{}: {} {} · {:.0} GB · {} MT/s",label(&row["BankLabel"]),label(&row["Manufacturer"]),label(&row["PartNumber"]),row["Capacity"].as_u64().unwrap_or(0) as f64/1073741824.,label(&row["Speed"]))).collect::<Vec<_>>().join("\n");
        let disks = Disks::new_with_refreshed_list();
        let disk = disks.iter().map(|d| format!("{} · {:.0} GB", d.mount_point().display(), d.total_space() as f64 / 1e9)).collect::<Vec<_>>().join("\n");
        let disk_detail = platform::records(&info["disks"]).iter().map(|row| format!("{} · {:.0} GB",label(&row["Model"]),row["Size"].as_u64().unwrap_or(0) as f64/1e9)).collect::<Vec<_>>().join("\n");
        let os = System::long_os_version().unwrap_or_else(|| "Windows".into());
        let os_detail = platform::records(&info["os"]).iter().map(|row| format!("{} · {} · kompilacja {} · {}",label(&row["Caption"]),label(&row["Version"]),label(&row["BuildNumber"]),label(&row["OSArchitecture"]))).collect::<Vec<_>>().join("\n");
        let normal = [("Procesor",cpu.clone()),("Karta graficzna",fallback(gpu,UNKNOWN)),("RAM",ram.clone()),("Dysk",disk.clone()),("System",os.clone())];
        let models = [("Procesor",fallback(cpu_detail,&cpu)),("Karta graficzna",fallback(gpu_detail,UNKNOWN)),("RAM",fallback(ram_detail,&ram)),("Dysk",fallback(disk_detail,&disk)),("System",fallback(os_detail,&os))];
        json!({"normal": normal, "models": models})
    }

    fn terminate(&self, req: &Value) -> Result<()> {
        let pid = req["pid"].as_u64().and_then(|n| u32::try_from(n).ok()).map(Pid::from_u32).context("Nieprawidłowy PID.")?;
        let mut system = self.system.lock().unwrap();
        system.refresh_processes();
        let p = system.process(pid).context("Proces już nie istnieje.")?;
        if req["start"].as_u64() != Some(p.start_time()) || !self.stoppable(&system,pid,p) { bail!("Proces chroniony lub zmienił tożsamość."); }
        if req["force"] == true {
            if !p.kill() { bail!("Nie udało się zakończyć procesu."); }
        } else {
            close_windows(pid.as_u32())?;
        }
        Ok(())
    }
}

impl Commands for Desktop {
    fn command(&self, op: &str, req: &Value) -> Result<Value> {
        match op {
            "move" | "click" => self.input(op, req)?,
            "clipGet" | "clipWatch" | "clipSet" | "paste" => return self.clipboard(op, req),
            "deviceInfo" => return Ok(self.device_info()),
            "tasks" | "apps" => {
                let mut system = self.system.lock().unwrap();
                system.refresh_processes();
                let mut apps = Self::apps(&system);
                if op == "apps" { return Ok(json!({"apps": apps})); }
                // Start menu shortcuts are local allow-listed entries, not remote commands.
                apps.extend(self.catalog().iter().map(|(id,name,_)| json!({"id":id,"name":name,"running":false})));
                let mut rows: Vec<_> = system.processes().iter().collect();
                rows.sort_by(|(_,a),(_,b)| b.cpu_usage().total_cmp(&a.cpu_usage()).then_with(|| b.memory().cmp(&a.memory())));
                let total = rows.len();
                let processes: Vec<_> = rows.into_iter().take(200).map(|(&pid,p)| json!({
                    "pid":pid.as_u32(), "name":p.name(), "start":p.start_time(), "rss":p.memory(),
                    "cpu":p.cpu_usage(), "stoppable":self.stoppable(&system,pid,p)
                })).collect();
                return Ok(json!({"processes":processes,"total":total,"apps":apps}));
            }
            "launch" | "launchEntry" => {
                if let Some((_,_,exe)) = APPS.iter().find(|(id,_,_)| req["id"] == *id) {
                    let root = platform::root()?;
                    let path = if *exe == "explorer.exe" { root.join(exe) } else { root.join("System32").join(exe) };
                    Command::new(path).spawn()?;
                } else {
                    if op != "launchEntry" { bail!("Nieznana aplikacja."); }
                    let catalog = self.catalog();
                    let (_,_,path) = catalog.iter().find(|(id,_,_)| req["id"].as_str() == Some(id.as_str())).context("Nieznana aplikacja.")?;
                    platform::open_path(path)?;
                }
            }
            "stop" => {
                let (_,_,exe) = APPS.iter().find(|(id,_,_)| req["id"] == *id).context("Nieznana aplikacja.")?;
                let mut system = self.system.lock().unwrap();
                system.refresh_processes();
                let mut closed = false;
                for (&pid,p) in system.processes() {
                    if p.name().eq_ignore_ascii_case(exe) && self.stoppable(&system,pid,p) {
                        closed |= close_windows(pid.as_u32()).is_ok();
                    }
                }
                if !closed { bail!("Nie znaleziono dostępnego okna aplikacji."); }
            }
            "terminate" => self.terminate(req)?,
            "power" => {
                if !self.power_enabled.load(Ordering::Acquire) { bail!("Włącz zdalne zasilanie na PC."); }
                let arg = match req["mode"].as_str() {
                    Some("shutdown") => "/s", Some("restart") => "/r",
                    Some("sleep") => { std::thread::spawn(|| { std::thread::sleep(Duration::from_millis(450)); let _ = platform::sleep_pc(); }); return Ok(json!({})); },
                    _ => bail!("Ta akcja zasilania nie jest dostępna."),
                };
                platform::hidden(&platform::root()?.join("System32/shutdown.exe")).args([arg,"/t","0"]).spawn()?;
            }
            _ => bail!("Operacja niedostępna na Windows."),
        }
        Ok(json!({}))
    }
}

fn inside(path: &Path, root: &Path) -> bool {
    let path = path.to_string_lossy().to_lowercase();
    let path = path.strip_prefix(r"\\?\").unwrap_or(&path);
    let root = root.to_string_lossy().trim_end_matches(['\\','/']).to_lowercase();
    path == root || path.starts_with(&format!("{root}\\"))
}

fn label(row: &Value) -> String {
    if let Some(value) = row.as_str() { value.trim().to_owned() } else if row.is_number() { row.to_string() } else { UNKNOWN.into() }
}

fn fallback(text: String, other: &str) -> String {
    if text.trim().is_empty() { other.into() } else { text }
}

// Normal terminate sends WM_CLOSE, and force terminate is a separate explicit request.
fn close_windows(pid: u32) -> Result<()> {
    #[link(name = "user32")]
    extern "system" {
        fn EnumWindows(callback: extern "system" fn(isize,isize)->i32, state: isize) -> i32;
        fn GetWindowThreadProcessId(hwnd: isize, pid: *mut u32) -> u32;
        fn PostMessageW(hwnd: isize, msg: u32, wparam: usize, lparam: isize) -> i32;
        fn IsWindowVisible(hwnd: isize) -> i32;
    }
    struct State { pid: u32, sent: bool }
    extern "system" fn callback(hwnd: isize, pointer: isize) -> i32 {
        let state = unsafe { &mut *(pointer as *mut State) };
        let mut owner = 0;
        unsafe {
            GetWindowThreadProcessId(hwnd,&mut owner);
            if owner == state.pid && IsWindowVisible(hwnd) != 0 { state.sent |= PostMessageW(hwnd,0x0010,0,0) != 0; }
        }
        1
    }
    let mut state = State { pid, sent:false };
    unsafe { EnumWindows(callback, &mut state as *mut State as isize); }
    if !state.sent { bail!("Proces nie posiada dostępnego okna; wybierz wymuś zakończenie."); }
    Ok(())
}
