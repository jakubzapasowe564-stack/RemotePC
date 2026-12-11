use std::{net::Ipv4Addr, path::Path, time::Duration};

use anyhow::{bail, Context, Result};
use remotepc_host::linux;
use remotepc_wire::{permitted, PC_PORT};
use serde_json::Value;

use crate::commands::require_success;

pub struct Network {
    pub device: String,
    pub ip: Ipv4Addr,
    pub subnet: String,
}

pub struct WakeTarget {
    pub device: String,
    pub profile: String,
    pub mac: String,
    pub broadcast: Ipv4Addr,
}

pub fn active_network() -> Result<Network> {
    let output = read("ip", &["-j", "-4", "route", "show", "default"])?;
    let mut routes: Vec<Value> = serde_json::from_str(&output)?;
    routes.sort_by_key(|row| row["metric"].as_u64().unwrap_or_default());
    for route in routes {
        let Some(device) = route["dev"].as_str().filter(|name| valid_interface(name)) else {
            continue;
        };
        for location in addresses(device)? {
            let Some(ip) = ipv4(&location, "local").filter(|ip| permitted(*ip)) else {
                continue;
            };
            let Some(prefix) = location["prefixlen"].as_u64().filter(|value| *value <= 32) else {
                continue;
            };
            let mask = u32::MAX.checked_shl(32 - prefix as u32).unwrap_or_default();
            let subnet = format!("{}/{}", Ipv4Addr::from(u32::from(ip) & mask), prefix);
            return Ok(Network {
                device: device.into(),
                ip,
                subnet,
            });
        }
    }
    bail!("Połącz komputer z siecią lokalną.")
}

pub fn wake_target() -> Result<Option<WakeTarget>> {
    let output = read(
        "nmcli",
        &[
            "-t",
            "-f",
            "UUID,TYPE,DEVICE",
            "connection",
            "show",
            "--active",
        ],
    )?;
    for line in output.lines() {
        let mut fields = line.splitn(3, ':');
        let (Some(profile), Some(kind), Some(device)) =
            (fields.next(), fields.next(), fields.next())
        else {
            continue;
        };
        if !matches!(kind, "802-3-ethernet" | "ethernet") || !valid_interface(device) {
            continue;
        }
        let locations = addresses(device)?;
        let broadcast = locations.iter().find_map(|location| {
            (location["scope"] == "global")
                .then(|| ipv4(location, "broadcast"))
                .flatten()
        });
        let Some(broadcast) = broadcast else { continue };
        let mac = linux::read_text(Path::new("/sys/class/net").join(device).join("address"));
        let mac = mac.trim();
        if mac.len() == 17
            && mac
                .split(':')
                .all(|bytes| bytes.len() == 2 && u8::from_str_radix(bytes, 16).is_ok())
        {
            return Ok(Some(WakeTarget {
                device: device.into(),
                profile: profile.into(),
                mac: mac.into(),
                broadcast,
            }));
        }
    }
    Ok(None)
}

pub fn configure_wake(target: &WakeTarget) -> Result<()> {
    require_success(
        "pkexec",
        &[
            "/usr/bin/nmcli",
            "connection",
            "modify",
            &target.profile,
            "802-3-ethernet.wake-on-lan",
            "magic",
        ],
        120,
    )
}

pub fn configure_firewall(network: &Network) -> Result<()> {
    let zone = read(
        "firewall-cmd",
        &["--get-zone-of-interface", &network.device],
    )
    .unwrap_or_default();
    let zone = if zone.trim().is_empty() || zone.trim() == "no zone" {
        read("firewall-cmd", &["--get-default-zone"])?
    } else {
        zone
    };
    let zone = format!("--zone={}", zone.trim());
    let rule = |protocol| {
        format!(
        "--add-rich-rule=rule family=\"ipv4\" source address=\"{}\" port port=\"{PC_PORT}\" protocol=\"{protocol}\" accept",
        network.subnet,
    )
    };
    let tcp = rule("tcp");
    let udp = rule("udp");
    require_success("pkexec", &["/usr/bin/firewall-cmd", &zone, &tcp, &udp], 120)?;
    require_success(
        "pkexec",
        &["/usr/bin/firewall-cmd", "--permanent", &zone, &tcp, &udp],
        120,
    )
}

fn addresses(device: &str) -> Result<Vec<Value>> {
    let output = read("ip", &["-j", "-4", "addr", "show", "dev", device])?;
    let entries: Vec<Value> = serde_json::from_str(&output)?;
    Ok(entries
        .into_iter()
        .filter_map(|mut row| row["addr_info"].take().as_array().cloned())
        .flatten()
        .collect())
}

fn valid_interface(name: &str) -> bool {
    !name.is_empty()
        && name
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'.' | b'_' | b'-'))
}

fn ipv4(row: &Value, key: &str) -> Option<Ipv4Addr> {
    row[key].as_str()?.parse().ok()
}

fn read(program: &str, args: &[&str]) -> Result<String> {
    let output = linux::command(program, args, Duration::from_secs(4))?;
    output
        .success
        .then_some(output.text)
        .with_context(|| format!("Nie udało się odczytać danych z {program}."))
}
