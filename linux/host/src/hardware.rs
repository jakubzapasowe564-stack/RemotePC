use std::{
    collections::BTreeMap,
    fs,
    path::Path,
    sync::{LazyLock, Mutex},
    time::{Duration, Instant},
};

use regex::Regex;
use serde_json::{json, Value};

use crate::linux;

const NA: &str = "Brak danych z systemu";
const ITEM_NAMES: [&str; 5] = ["Procesor", "Karta graficzna", "RAM", "Dysk", "System"];
const CACHE_AGE: Duration = Duration::from_secs(300);

static CPU_PROCESSOR_SUFFIX: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?i)\s+(?:\d+-Core )?Processor$").unwrap());
static TRADEMARK: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?i)\((?:R|TM)\)").unwrap());
static PCI_CODE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?i) \[(?:[0-9a-f]{4}:)?[0-9a-f]{4}\]$").unwrap());
static GPU_CLASS: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"\[(?:0300|0302|0380)\]$").unwrap());
static GPU_MODEL: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?i)(?:GTX|RTX|RX|Arc)\s*[A-Z]?\d+(?:\s*Ti)?").unwrap());
static GENERIC_BOARD: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?i)^(?:Device|Subsystem|Unknown)(?: [0-9a-f]+)?$").unwrap());
static SUBSYSTEM_ID: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?i)\[([0-9a-f]{4})\]").unwrap());

#[derive(Default)]
pub struct Inventory {
    cache: Mutex<Option<(Instant, Specification)>>,
}

#[derive(Clone)]
struct Specification {
    normal: [String; 5],
    models: [String; 5],
}

impl Inventory {
    pub fn device_info(&self, inventory_path: &Path) -> Value {
        let specification = {
            let mut cached = self.cache.lock().unwrap();
            let now = Instant::now();
            let entry = cached.get_or_insert_with(|| (now, collect()));
            if now.duration_since(entry.0) >= CACHE_AGE {
                *entry = (now, collect());
            }
            entry.1.clone()
        };
        let mut models = specification.models;
        let stored = linux::read_text(inventory_path);
        let mut memory = serde_json::from_str::<Vec<(String, String)>>(&stored).unwrap_or_default();
        if memory.is_empty() {
            memory = ram_modules(&query("dmidecode", &["--type", "17"]));
        }
        if memory.is_empty() {
            memory.push((
                "Moduły RAM".into(),
                "Numery części niedostępne dla bieżącego użytkownika".into(),
            ));
        }
        for (locator, model) in memory.iter().take(24) {
            models[2].push_str(&format!("\n{locator}: {model}"));
        }
        json!({
            "normal": ITEM_NAMES.into_iter().zip(specification.normal).collect::<Vec<_>>(),
            "models": ITEM_NAMES.into_iter().zip(models).collect::<Vec<_>>(),
        })
    }
}

fn collect() -> Specification {
    let release = linux::read_text("/etc/os-release");
    let system = property(&release, "NAME", '=')
        .unwrap_or("Linux")
        .trim_matches('"');
    let system_details = property(&release, "PRETTY_NAME", '=')
        .unwrap_or(system)
        .trim_matches('"');
    let machine = query("uname", &["-m"]);
    let cpu_file = linux::read_text("/proc/cpuinfo");
    let cpu = property(&cpu_file, "model name", ':').unwrap_or(NA);
    let concise_cpu = TRADEMARK
        .replace_all(&CPU_PROCESSOR_SUFFIX.replace(cpu, ""), "")
        .into_owned();
    let concise_cpu = concise_cpu
        .strip_prefix("AMD ")
        .filter(|name| {
            ["Ryzen", "EPYC", "Athlon"]
                .iter()
                .any(|family| name.starts_with(family))
        })
        .unwrap_or(&concise_cpu);
    let memory = linux::read_text("/proc/meminfo");
    let gib = property(&memory, "MemTotal", ':')
        .and_then(|value| value.split_whitespace().next()?.parse::<u64>().ok())
        .map(|kib| kib as f64 / 1024.0_f64.powi(2));
    let ram = gib.map_or_else(|| NA.to_owned(), ram_capacity);
    let ram_details = match gib {
        Some(gib) if ram.ends_with(" GB") => format!("{ram} · {gib:.2} GiB dostępne"),
        _ => ram.clone(),
    };
    let graphics = graphics_cards();
    let (short_gpu, full_gpu): (Vec<_>, Vec<_>) = graphics.into_iter().unzip();
    let disk_info = disks();
    let concise_disks = disk_info
        .iter()
        .map(|(size, _)| size.clone())
        .collect::<Vec<_>>();
    let full_disks = disk_info
        .into_iter()
        .map(|(size, model)| format!("{model} · {size}"))
        .collect::<Vec<_>>();

    Specification {
        normal: [
            concise_cpu.into(),
            join_or_na(&short_gpu, "\n"),
            ram,
            join_or_na(&concise_disks, " + "),
            system.into(),
        ],
        models: [
            cpu.into(),
            join_or_na(&full_gpu, "\n"),
            ram_details,
            join_or_na(&full_disks, "\n"),
            format!("{system_details} · {}", machine.trim()),
        ],
    }
}

fn property<'a>(content: &'a str, name: &str, sep: char) -> Option<&'a str> {
    content
        .lines()
        .filter_map(|line| line.split_once(sep))
        .find_map(|(key, value)| (key.trim() == name).then_some(value.trim()))
}

fn ram_capacity(gib: f64) -> String {
    const SIZES: [u16; 33] = [
        1, 2, 3, 4, 6, 8, 12, 16, 20, 24, 28, 32, 36, 40, 48, 56, 64, 72, 80, 96, 112, 128, 160,
        192, 224, 256, 320, 384, 512, 768, 1024, 1536, 2048,
    ];
    for size in SIZES.map(f64::from) {
        if gib <= size && size - gib <= 0.65_f64.max(size * 0.075) {
            return format!("{size:.0} GB");
        }
    }
    format!("{gib:.2} GiB")
}

pub fn ram_modules(data: &str) -> Vec<(String, String)> {
    data.split("Memory Device")
        .skip(1)
        .filter_map(|record| {
            let field = |key| property(record, key, ':').unwrap_or("");
            let size = field("Size");
            let model = field("Part Number");
            if size.is_empty()
                || size.contains("No Module")
                || model.is_empty()
                || matches!(model.to_lowercase().as_str(), "unknown" | "not specified")
            {
                return None;
            }
            let locator = property(record, "Locator", ':').unwrap_or("RAM");
            let speed =
                property(record, "Configured Memory Speed", ':').unwrap_or_else(|| field("Speed"));
            let details = [field("Manufacturer"), model, size, speed]
                .into_iter()
                .filter(|value| !value.is_empty())
                .collect::<Vec<_>>()
                .join(" · ");
            Some((locator.into(), details))
        })
        .collect()
}

fn disks() -> Vec<(String, String)> {
    let raw = query("lsblk", &["-bdJ", "-o", "NAME,MODEL,SIZE,TRAN,TYPE"]);
    let Ok(data) = serde_json::from_str::<Value>(&raw) else {
        return Vec::new();
    };
    let Some(devices) = data["blockdevices"].as_array() else {
        return Vec::new();
    };
    devices
        .iter()
        .take(40)
        .filter_map(|device| {
            if device["type"] != "disk" {
                return None;
            }
            let size = device["size"]
                .as_u64()
                .or_else(|| device["size"].as_str()?.parse().ok())
                .unwrap_or_default();
            let model = device["model"]
                .as_str()
                .map(str::trim)
                .filter(|value| !value.is_empty())
                .unwrap_or(NA);
            let display = decimal(size as f64 / 1e9, 3);
            Some((format!("{display} GB"), model.into()))
        })
        .collect()
}

fn graphics_cards() -> Vec<(String, String)> {
    let raw = query("lspci", &["-Dnnvmm"]);
    let rows: Vec<_> = raw
        .split("\n\n")
        .map(|block| {
            block
                .lines()
                .filter_map(|line| line.split_once(":\t"))
                .collect::<BTreeMap<_, _>>()
        })
        .filter(|fields| {
            fields
                .get("Class")
                .is_some_and(|class| GPU_CLASS.is_match(class))
                && fields.contains_key("Slot")
                && fields.contains_key("Device")
        })
        .take(12)
        .collect();
    if rows.is_empty() {
        return drm_cards();
    }
    let nvidia = if rows.iter().any(|row| {
        row.get("Vendor")
            .is_some_and(|vendor| vendor.contains("NVIDIA"))
    }) {
        nvidia_vram()
    } else {
        BTreeMap::new()
    };
    rows.iter()
        .map(|fields| {
            let slot = fields["Slot"];
            let vendor = model_name(fields.get("Vendor").copied().unwrap_or(""));
            let device = model_name(fields["Device"]);
            let marketing = device
                .split_once('[')
                .and_then(|(_, text)| text.split_once(']'))
                .map_or(device.as_str(), |(name, _)| name);
            let simple = if vendor.contains("NVIDIA") {
                format!(
                    "NVIDIA {}",
                    marketing.strip_prefix("GeForce ").unwrap_or(marketing)
                )
            } else if vendor.contains("Advanced Micro Devices") || vendor.starts_with("AMD") {
                format!("AMD {marketing}")
            } else if vendor.starts_with("Intel") && !marketing.starts_with("Intel") {
                format!("Intel {marketing}")
            } else {
                marketing.to_owned()
            };
            let subvendor = fields.get("SVendor").copied().unwrap_or("");
            let subdevice = fields.get("SDevice").copied().unwrap_or("");
            let partner = model_name(subvendor);
            let board = model_name(subdevice);
            let generic = board.is_empty() || GENERIC_BOARD.is_match(&board);
            let same_vendor = partner == vendor
                || (partner.contains("NVIDIA") && vendor.contains("NVIDIA"))
                || (partner.contains("Micro Devices") && vendor.contains("Micro Devices"));
            let badge = if same_vendor || GENERIC_BOARD.is_match(&partner) {
                ""
            } else if partner.contains("ASUSTeK") {
                "ASUS"
            } else {
                partner.as_str()
            };
            let mut detailed = if badge.is_empty() {
                simple.clone()
            } else if generic {
                format!("{badge} {simple}")
            } else {
                let mut name = if board.to_lowercase().contains(&badge.to_lowercase()) {
                    board
                } else {
                    format!("{badge} {board}")
                };
                if GPU_MODEL
                    .find(&simple)
                    .is_some_and(|model| !normalized(&name).contains(&normalized(model.as_str())))
                {
                    name.push_str(" · ");
                    name.push_str(&simple);
                }
                name
            };
            if generic {
                let subsystem = format!("{subvendor} {subdevice}");
                let ids: Vec<_> = SUBSYSTEM_ID
                    .captures_iter(&subsystem)
                    .map(|cap| cap.get(1).unwrap().as_str())
                    .collect();
                if ids.len() == 2 {
                    detailed.push_str(&format!(" · podsystem {}", ids.join(":")));
                }
            }
            let vram = nvidia
                .get(&slot.to_lowercase())
                .copied()
                .or_else(|| {
                    linux::read_text(
                        Path::new("/sys/bus/pci/devices")
                            .join(slot)
                            .join("mem_info_vram_total"),
                    )
                    .trim()
                    .parse::<u64>()
                    .ok()
                })
                .unwrap_or_default();
            if vram > 0 {
                detailed.push_str(&format!(
                    " · {} GB VRAM",
                    decimal(vram as f64 / 1024.0_f64.powi(3), 1)
                ));
            } else if vendor.starts_with("NVIDIA") && fields["Device"].ends_with("[2182]") {
                detailed.push_str(" · 6 GB GDDR6 (spec. NVIDIA)");
            }
            (
                simple.chars().take(140).collect(),
                detailed.chars().take(280).collect(),
            )
        })
        .collect()
}

fn drm_cards() -> Vec<(String, String)> {
    let Ok(cards) = fs::read_dir("/sys/class/drm") else {
        return Vec::new();
    };
    let mut paths: Vec<_> = cards
        .filter_map(std::result::Result::ok)
        .map(|entry| entry.path())
        .collect();
    paths.sort_unstable();
    paths
        .into_iter()
        .filter_map(|path| {
            let name = path.file_name()?.to_str()?.strip_prefix("card")?;
            if name.is_empty() || !name.bytes().all(|byte| byte.is_ascii_digit()) {
                return None;
            }
            let vendor = linux::read_text(path.join("device/vendor"));
            let device = linux::read_text(path.join("device/device"));
            if vendor.trim().is_empty() || device.trim().is_empty() {
                return None;
            }
            let identifier = format!("PCI {}:{}", vendor.trim(), device.trim());
            Some((identifier.clone(), identifier))
        })
        .take(12)
        .collect()
}

fn nvidia_vram() -> BTreeMap<String, u64> {
    query(
        "nvidia-smi",
        &[
            "--query-gpu=pci.bus_id,memory.total",
            "--format=csv,noheader,nounits",
        ],
    )
    .lines()
    .filter_map(|line| {
        let (slot, size) = line.split_once(',')?;
        let (domain, location) = slot.trim().split_once(':')?;
        let domain = u32::from_str_radix(domain, 16).ok()?;
        let slot = format!("{domain:04x}:{}", location.to_lowercase());
        let bytes = size.trim().parse::<u64>().ok()?.saturating_mul(1024 * 1024);
        Some((slot, bytes))
    })
    .collect()
}

fn normalized(input: &str) -> String {
    input
        .chars()
        .filter(|character| !character.is_whitespace())
        .flat_map(char::to_lowercase)
        .collect()
}

fn model_name(input: &str) -> String {
    PCI_CODE.replace(input, "").trim().to_owned()
}

fn query(program: &str, args: &[&str]) -> String {
    linux::command(program, args, Duration::from_secs(2))
        .ok()
        .filter(|output| output.success)
        .map_or_else(String::new, |output| output.text)
}

fn decimal(number: f64, precision: usize) -> String {
    format!("{number:.precision$}")
        .trim_end_matches('0')
        .trim_end_matches('.')
        .into()
}

fn join_or_na(values: &[String], separator: &str) -> String {
    if values.is_empty() {
        NA.to_owned()
    } else {
        values.join(separator)
    }
}
