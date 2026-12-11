use std::{
    io::{Read, Seek, Write},
    path::PathBuf,
    process::{Command, Stdio},
    sync::Mutex,
    time::Duration,
};

use anyhow::{bail, Context, Result};
use remotepc_host::{hardware::Inventory, linux, transport::Commands};
use serde_json::{json, Value};
use wait_timeout::ChildExt;

use crate::{
    input::Portal,
    tasks::{self, TaskManager},
};

const APPS: &[(&str, &str, &str)] = &[
    ("dolphin", "Pliki · Dolphin", "org.kde.dolphin"),
    ("kcalc", "Kalkulator", "org.kde.kcalc"),
    ("kwrite", "Edytor tekstu", "org.kde.kwrite"),
    ("kate", "Kate", "org.kde.kate"),
    ("okular", "Czytnik dokumentów", "org.kde.okular"),
    ("systemsettings", "Ustawienia systemu", "systemsettings"),
];
const CLIPBOARD_LIMIT: usize = 48_000;

pub struct Desktop {
    pub portal: Portal,
    pub ram_inventory: PathBuf,
    inventory: Inventory,
    tasks: Mutex<TaskManager>,
}

impl Desktop {
    pub fn new(state: PathBuf) -> Result<Self> {
        Ok(Self {
            portal: Portal::new(state.join("portal-token"))?,
            ram_inventory: state.join("ram-inventory.json"),
            inventory: Inventory::default(),
            tasks: Mutex::new(TaskManager::default()),
        })
    }

    pub fn refresh_ram(&self) -> Result<()> {
        let output = linux::command(
            "pkexec",
            &["/usr/sbin/dmidecode", "--type", "17"],
            Duration::from_secs(120),
        )?;
        let rows = remotepc_host::hardware::ram_modules(&output.text);
        if !output.success || rows.is_empty() {
            bail!("Nie udało się odczytać modeli pamięci RAM.");
        }
        linux::atomic_write(&self.ram_inventory, &serde_json::to_vec(&rows)?)
    }
}

impl Commands for Desktop {
    fn command(&self, op: &str, req: &Value) -> Result<Value> {
        match op {
            "deviceInfo" => return Ok(self.inventory.device_info(&self.ram_inventory)),
            "tasks" => return self.tasks.lock().unwrap().snapshot(),
            "launchEntry" => tasks::launch_entry(&req["id"])?,
            "terminate" => tasks::terminate(req)?,
            "apps" => {
                let apps: Vec<_> = APPS
                    .iter()
                    .filter_map(|(id, name, _)| {
                        let executable = tasks::executable(id)?;
                        Some(
                            json!({"id": id, "name": name, "running": tasks::running(&executable)}),
                        )
                    })
                    .collect();
                return Ok(json!({"apps": apps}));
            }
            "launch" | "stop" => {
                let (id, _, entry) = APPS
                    .iter()
                    .find(|(id, _, _)| req["id"] == *id)
                    .context("Aplikacja niedostępna.")?;
                let executable = tasks::executable(id).context("Aplikacja niedostępna.")?;
                if op == "stop" {
                    tasks::stop(&executable)?;
                } else {
                    require_success("gtk-launch", &[entry], 5)?;
                }
            }
            "move" | "click" => self.portal.send(op, req)?,
            "clipSet" | "paste" => {
                let text = req["text"]
                    .as_str()
                    .filter(|text| text.len() <= CLIPBOARD_LIMIT)
                    .context("Limit tekstu to 48 kB.")?;
                write_clipboard(text)?;
                if op == "paste" {
                    self.portal.send(op, req)?;
                }
            }
            "clipGet" | "clipWatch" => match read_clipboard() {
                Ok(text) if op != "clipWatch" || req["previous"] != text => {
                    return Ok(json!({"text": text}))
                }
                Ok(_) => {}
                Err(error) if op != "clipWatch" => return Err(error),
                Err(_) => {}
            },
            "power" => {
                let action = match req["mode"].as_str() {
                    Some("shutdown") => "poweroff",
                    Some("sleep") => "suspend",
                    Some("restart") => "reboot",
                    _ => bail!("Nieznana akcja zasilania."),
                };
                require_success("systemctl", &["--no-ask-password", action], 6)?;
            }
            _ => bail!("Nieznana operacja."),
        }
        Ok(json!({}))
    }
}

pub fn require_success(program: &str, arguments: &[&str], seconds: u64) -> Result<()> {
    if !linux::command(program, arguments, Duration::from_secs(seconds))?.success {
        bail!("Polecenie {program} zakończyło się błędem.");
    }
    Ok(())
}

fn write_clipboard(text: &str) -> Result<()> {
    let mut input = tempfile::tempfile()?;
    input.write_all(text.as_bytes())?;
    input.rewind()?;
    let mut child = Command::new("wl-copy")
        .args(["--type", "text/plain;charset=utf-8"])
        .stdin(Stdio::from(input))
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()?;
    match child.wait_timeout(Duration::from_secs(3))? {
        Some(status) if status.success() => Ok(()),
        Some(_) => bail!("Nie udało się zapisać schowka PC."),
        None => {
            let _ = child.kill();
            let _ = child.wait();
            bail!("Przekroczono czas zapisu schowka PC.");
        }
    }
}

fn read_clipboard() -> Result<String> {
    let mut child = Command::new("wl-paste")
        .args(["--no-newline", "--type", "text"])
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()?;
    let output = child.stdout.take().context("Brak tekstu w schowku PC.")?;
    let reader = std::thread::spawn(move || {
        let mut contents = Vec::new();
        output
            .take((CLIPBOARD_LIMIT + 1) as u64)
            .read_to_end(&mut contents)?;
        Ok::<_, std::io::Error>(contents)
    });
    let successful = match child.wait_timeout(Duration::from_secs(3))? {
        Some(status) => status.success(),
        None => {
            let _ = child.kill();
            let _ = child.wait();
            false
        }
    };
    let contents = reader
        .join()
        .map_err(|_| anyhow::anyhow!("Odczyt schowka przerwany."))??;
    if !successful || contents.len() > CLIPBOARD_LIMIT {
        bail!("Brak tekstu w schowku PC lub przekroczono limit 48 kB.");
    }
    Ok(String::from_utf8(contents)?)
}
