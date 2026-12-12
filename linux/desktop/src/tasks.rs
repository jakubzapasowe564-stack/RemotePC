use std::{
    collections::{HashMap, HashSet},
    env, fs, io,
    os::{
        fd::{AsRawFd, FromRawFd, OwnedFd},
        unix::{
            ffi::OsStrExt,
            fs::{MetadataExt, PermissionsExt},
        },
    },
    path::{Path, PathBuf},
    time::{Duration, Instant},
};

use anyhow::{bail, Context, Result};
use freedesktop_desktop_entry::{
    current_desktop, desktop_entries, get_languages_from_env, DesktopEntry,
};
use remotepc_host::linux;
use serde_json::{json, Value};

const PROTECTED: &[&str] = &[
    "bash",
    "sh",
    "zsh",
    "fish",
    "systemd",
    "konsole",
    "kgx",
    "kitty",
    "alacritty",
    "sudo",
    "pkexec",
    "dbus-daemon",
    "dbus-broker",
    "plasmashell",
    "kwin_wayland",
    "kwin_x11",
    "Xwayland",
];
const PROTECTED_PREFIXES: &[&str] = &[
    "xdg-desktop-portal",
    "flatpak",
    "bwrap",
    "systemd-",
    "kwin_",
    "dbus-",
];

#[derive(Default)]
pub struct TaskManager {
    catalog: Option<(Instant, Vec<Application>)>,
    previous: HashMap<(i32, u64), (u64, Instant)>,
}

struct Application {
    id: String,
    name: String,
    executable: Option<PathBuf>,
}

fn installed_apps() -> Vec<Application> {
    let locales = get_languages_from_env();
    let mut apps: Vec<_> = catalog(&locales)
        .into_iter()
        .filter_map(|entry| {
            let name: String = entry.name(&locales)?.chars().take(100).collect();
            Some(Application {
                id: app_id(&entry),
                name,
                executable: app_executable(&entry),
            })
        })
        .collect();
    apps.sort_by_cached_key(|app| app.name.to_lowercase());
    apps.truncate(200);
    apps
}

struct Process {
    pid: i32,
    start: u64,
    name: String,
    ticks: u64,
    rss: u64,
    exe: PathBuf,
}

impl TaskManager {
    pub fn snapshot(&mut self) -> Result<Value> {
        let mut current = HashMap::new();
        let mut rows = Vec::new();
        let mut running = HashSet::new();
        let now = Instant::now();
        // sysconf returns the unit used for the CPU counters in /proc.
        let ticks_per_second = unsafe { libc::sysconf(libc::_SC_CLK_TCK) }.max(1) as f64;
        for process in processes()? {
            let key = (process.pid, process.start);
            let cpu = self.previous.get(&key).map(|(ticks, then)| {
                let elapsed = now.duration_since(*then).as_secs_f64().max(0.001);
                (process.ticks.saturating_sub(*ticks) as f64 / ticks_per_second / elapsed * 1000.0)
                    .round()
                    / 10.0
            });
            current.insert(key, (process.ticks, now));
            running.insert(process.exe.clone());
            rows.push((cpu, process));
        }
        self.previous = current;
        rows.sort_by(|(cpu_a, a), (cpu_b, b)| {
            cpu_b
                .unwrap_or_default()
                .total_cmp(&cpu_a.unwrap_or_default())
                .then_with(|| b.rss.cmp(&a.rss))
                .then_with(|| a.pid.cmp(&b.pid))
        });
        let total = rows.len();
        let processes: Vec<_> = rows
            .into_iter()
            .take(200)
            .map(|(cpu, process)| {
                json!({
                    "pid": process.pid, "name": process.name, "start": process.start,
                    "rss": process.rss, "cpu": cpu, "stoppable": can_stop(&process),
                })
            })
            .collect();

        if self
            .catalog
            .as_ref()
            .is_some_and(|(loaded, _)| loaded.elapsed() >= Duration::from_secs(60))
        {
            self.catalog = None;
        }
        let (_, catalog) = self
            .catalog
            .get_or_insert_with(|| (Instant::now(), installed_apps()));
        let apps: Vec<_> = catalog
            .iter()
            .map(|app| {
                let active = app
                    .executable
                    .as_ref()
                    .is_some_and(|path| running.contains(path));
                json!({"id": app.id, "name": app.name, "running": active})
            })
            .collect();
        Ok(json!({"processes": processes, "total": total, "apps": apps}))
    }
}

pub fn launch_entry(identifier: &Value) -> Result<()> {
    let identifier = identifier
        .as_str()
        .context("Nieprawidłowy identyfikator aplikacji.")?;
    let locales = get_languages_from_env();
    let entry = catalog(&locales)
        .into_iter()
        .find(|entry| app_id(entry) == identifier)
        .context("Nie można uruchomić tej aplikacji.")?;
    let path = entry
        .path
        .to_str()
        .context("Nieprawidłowa ścieżka aplikacji.")?;
    let result = linux::command("gio", &["launch", path], Duration::from_secs(5))?;
    if !result.success {
        bail!("Nie można uruchomić tej aplikacji.");
    }
    Ok(())
}

pub fn terminate(request: &Value) -> Result<()> {
    let pid = request["pid"]
        .as_i64()
        .and_then(|value| i32::try_from(value).ok())
        .filter(|pid| *pid >= 2)
        .context("Nieprawidłowy identyfikator procesu.")?;
    let start = request["start"]
        .as_u64()
        .context("Nieprawidłowy identyfikator procesu.")?;
    let force = match request.get("force") {
        Some(value) => value
            .as_bool()
            .context("Nieprawidłowy identyfikator procesu.")?,
        None => false,
    };
    let pidfd = pidfd(pid).context("Proces został już zamknięty lub jest niedostępny.")?;
    let process =
        process(pid).context("Proces jest chroniony, zakończony lub zmienił tożsamość.")?;
    if process.start != start || !can_stop(&process) {
        bail!("Proces jest chroniony, zakończony lub zmienił tożsamość.");
    }
    signal(&pidfd, if force { libc::SIGKILL } else { libc::SIGTERM })?;
    Ok(())
}

pub fn running(executable: &Path) -> bool {
    processes().is_ok_and(|processes| {
        processes
            .into_iter()
            .any(|process| process.exe == executable)
    })
}

pub fn stop(executable: &Path) -> Result<()> {
    for entry in processes()?.filter(|process| process.exe == executable) {
        match pidfd(entry.pid) {
            Ok(pidfd) => {
                if process(entry.pid).is_some_and(|current| {
                    current.start == entry.start && current.exe == executable
                }) {
                    if let Err(error) = signal(&pidfd, libc::SIGTERM) {
                        if error.raw_os_error() != Some(libc::ESRCH) {
                            return Err(error.into());
                        }
                    }
                }
            }
            Err(error) if error.raw_os_error() == Some(libc::ESRCH) => {}
            Err(error) => return Err(error.into()),
        }
    }
    Ok(())
}

pub fn stop_installed(directory: &Path) -> Result<()> {
    let legacy = directory.join("remotepc.py");
    let native = directory.join("remotepc-desktop");
    for process in processes()? {
        let matches_installed = || {
            let Ok(command) = fs::read(format!("/proc/{}/cmdline", process.pid)) else {
                return false;
            };
            let mut args = command.split(|byte| *byte == 0);
            match args.next() {
                Some(b"/usr/bin/python3") => args.next() == Some(legacy.as_os_str().as_bytes()),
                Some(program) => program == native.as_os_str().as_bytes(),
                None => false,
            }
        };
        if !matches_installed() {
            continue;
        }
        let pidfd = match pidfd(process.pid) {
            Ok(pidfd) => pidfd,
            Err(error) if error.raw_os_error() == Some(libc::ESRCH) => continue,
            Err(error) => return Err(error.into()),
        };
        if !matches_installed() {
            continue;
        }
        match signal(&pidfd, libc::SIGTERM) {
            Ok(()) => {}
            Err(error) if error.raw_os_error() == Some(libc::ESRCH) => continue,
            Err(error) => return Err(error.into()),
        }
        let mut watcher = libc::pollfd {
            fd: pidfd.as_raw_fd(),
            events: libc::POLLIN,
            revents: 0,
        };
        // A pidfd becomes readable when the original process exits.
        if unsafe { libc::poll(&mut watcher, 1, 4500) } <= 0 {
            bail!("Zakończ poprzednie RemotePC z zasobnika i uruchom instalator ponownie.");
        }
    }
    Ok(())
}

pub fn executable(name: impl AsRef<Path>) -> Option<PathBuf> {
    let name = name.as_ref();
    let paths = env::var_os("PATH")?;
    let binary = |path: &Path| {
        fs::metadata(path)
            .is_ok_and(|metadata| metadata.is_file() && metadata.permissions().mode() & 0o111 != 0)
    };
    if name.components().count() > 1 {
        return binary(name).then(|| name.canonicalize().ok()).flatten();
    }
    env::split_paths(&paths)
        .map(|directory| directory.join(name))
        .find(|path| binary(path))?
        .canonicalize()
        .ok()
}

fn app_id(entry: &DesktopEntry) -> String {
    format!("{}.desktop", entry.appid)
}

fn app_executable(entry: &DesktopEntry) -> Option<PathBuf> {
    let argv = shlex::split(entry.exec()?)?;
    executable(argv.first()?)
}

fn catalog(locales: &[String]) -> Vec<DesktopEntry> {
    let desktops = current_desktop().unwrap_or_default();
    let mut ids = HashSet::new();
    desktop_entries(locales)
        .into_iter()
        .filter(|entry| {
            let id = app_id(entry);
            if id.len() > 180
                || !ids.insert(id)
                || entry.hidden()
                || entry.no_display()
                || entry.type_() != Some("Application")
            {
                return false;
            }
            if entry
                .try_exec()
                .is_some_and(|name| executable(name).is_none())
            {
                return false;
            }
            let visible = entry.only_show_in().is_none_or(|names| {
                names
                    .iter()
                    .any(|name| desktops.iter().any(|desktop| desktop == name))
            });
            let excluded = entry.not_show_in().is_some_and(|names| {
                names
                    .iter()
                    .any(|name| desktops.iter().any(|desktop| desktop == name))
            });
            visible && !excluded
        })
        .collect()
}

fn processes() -> io::Result<impl Iterator<Item = Process>> {
    Ok(fs::read_dir("/proc")?
        .filter_map(Result::ok)
        .filter_map(|entry| {
            let pid = entry.file_name().to_str()?.parse().ok()?;
            process(pid)
        }))
}

fn process(pid: i32) -> Option<Process> {
    let folder = PathBuf::from(format!("/proc/{pid}"));
    if folder.metadata().ok()?.uid() != linux::uid() {
        return None;
    }
    let record = linux::read_text(folder.join("stat"));
    let (_, named) = record.split_once('(')?;
    let (name, rest) = named.rsplit_once(')')?;
    let fields = rest.split_whitespace().collect::<Vec<_>>();
    if fields.len() < 22 || matches!(fields[0], "Z" | "X") {
        return None;
    }
    let exe = fs::read_link(folder.join("exe")).unwrap_or_default();
    let user = fields[11].parse::<u64>().ok()?;
    let system = fields[12].parse::<u64>().ok()?;
    // /proc reports residency in pages.
    let page = unsafe { libc::sysconf(libc::_SC_PAGESIZE) }.max(0) as u64;
    let rss = (fields[21].parse::<i64>().ok()?.max(0) as u64).saturating_mul(page);
    Some(Process {
        pid,
        start: fields[19].parse().ok()?,
        name: name.chars().take(100).collect(),
        ticks: user.saturating_add(system),
        rss,
        exe,
    })
}

fn can_stop(process: &Process) -> bool {
    let Some(executable) = process.exe.file_name().and_then(|name| name.to_str()) else {
        return false;
    };
    // getppid returns the current process parent's ID.
    process.pid != std::process::id() as i32
        && process.pid != unsafe { libc::getppid() }
        && !PROTECTED.contains(&executable)
        && !PROTECTED_PREFIXES
            .iter()
            .any(|prefix| executable.starts_with(prefix))
}

fn pidfd(pid: i32) -> io::Result<OwnedFd> {
    // The syscall returns a new file descriptor belonging to this process.
    let fd = unsafe { libc::syscall(libc::SYS_pidfd_open, pid, 0) };
    if fd < 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(unsafe { OwnedFd::from_raw_fd(fd as i32) })
}

fn signal(fd: &OwnedFd, signal: i32) -> io::Result<()> {
    // A pidfd targets the original process even if the numeric PID is reused.
    let result = unsafe {
        libc::syscall(
            libc::SYS_pidfd_send_signal,
            fd.as_raw_fd(),
            signal,
            std::ptr::null::<libc::siginfo_t>(),
            0,
        )
    };
    if result < 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(())
}
