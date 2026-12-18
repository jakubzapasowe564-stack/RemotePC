#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod commands;
mod platform;
mod update;
mod selftest;

use std::{env, fs, net::{Ipv4Addr, SocketAddrV4, UdpSocket}, path::PathBuf, sync::{Arc, Mutex, atomic::{AtomicBool, Ordering}}, time::Duration};
use anyhow::{Context, Result};
use fs2::FileExt;
use remotepc_host::transport::{Host, Role, Folder};
use remotepc_wire::PC_PORT;
use slint::{ComponentHandle, Timer, TimerMode, CloseRequestResponse};
use tray_icon::{Icon, TrayIconBuilder, menu::{Menu, MenuItem, MenuEvent}};

slint::slint! {
    #[edition = "1.19"]
    import { Button, ScrollView } from "std-widgets.slint";
    export component ControlWindow inherits Window {
        title: "RemotePC";
        preferred-width: 486px;
        preferred-height: 690px;
        min-width: 410px;
        min-height: 460px;
        background: #18181b;
        in property <string> connection;
        in property <string> code;
        in property <string> address;
        in property <string> input_state;
        in property <string> power_state;
        in property <string> folders;
        in property <string> wake;
        in property <string> message;
        in property <string> version;
        in property <string> update_label;
        in property <bool> updating;
        callback action(string);
        ScrollView {
            VerticalLayout {
                padding: 24px;
                spacing: 10px;
                Text { text: "RemotePC"; color: #ff9862; font-size: 30px; font-weight: 650; }
                Text { text: root.connection; color: #f5f2ee; wrap: word-wrap; }
                Rectangle {
                    min-height: 46px; border-radius: 8px; background: #2a2527;
                    TextInput {
                        text: root.code; read-only: true;
                        horizontal-alignment: center; vertical-alignment: center;
                        font-size: 21px; font-weight: 650; color: #ffb18e;
                    }
                }
                Text { text: root.address; color: #d7ceca; wrap: word-wrap; }
                Text { text: root.folders; color: #d7ceca; wrap: word-wrap; }
                Text { text: root.wake; color: #d7ceca; wrap: word-wrap; }
                Text { text: root.message; visible: root.message != ""; color: #ffb18e; wrap: word-wrap; }
                Button { text: "Pokaż nowy kod"; clicked => { root.action("pair"); } }
                Button { text: root.input_state; clicked => { root.action("input"); } }
                Button { text: root.power_state; clicked => { root.action("power"); } }
                Button { text: "Otwórz folder odbioru"; clicked => { root.action("open"); } }
                Button { text: "Zmień folder odbioru"; clicked => { root.action("receive"); } }
                Button { text: "Zmień folder plików dla telefonu"; clicked => { root.action("offer"); } }
                Button { text: "Skonfiguruj Wake-on-LAN"; clicked => { root.action("wake"); } }
                Button { text: "Zapora Windows"; clicked => { root.action("firewall"); } }
                Button { text: "Odłącz telefon"; clicked => { root.action("revoke"); } }
                Button { text: root.update_label; enabled: !root.updating; clicked => { root.action("update"); } }
                Text { text: "Windows · " + root.version + " · Program działa w zasobniku"; color: #b6b0ad; wrap: word-wrap; }
            }
        }
    }
}

fn main() {
    let self_test = env::args_os().any(|a| a == "--self-test");
    let result = if self_test { selftest::run() } else { run() };
    if let Err(error) = result {
        let message = format!("{error:#}");
        eprintln!("{message}");
        if !self_test {
            if let Some(dir) = env::var_os("LOCALAPPDATA") {
                let path = PathBuf::from(dir).join("RemotePC");
                let _ = fs::create_dir_all(&path);
                let _ = fs::write(path.join("last-error.txt"), &message);
            }
            show_error(&message);
        }
        std::process::exit(1);
    }
}

fn show_error(message: &str) {
    #[link(name = "user32")]
    extern "system" { fn MessageBoxW(hwnd: isize, text: *const u16, caption: *const u16, kind: u32) -> i32; }
    let text: Vec<u16> = message.encode_utf16().chain(Some(0)).collect();
    let title: Vec<u16> = "RemotePC".encode_utf16().chain(Some(0)).collect();
    unsafe { MessageBoxW(0, text.as_ptr(), title.as_ptr(), 0x10); }
}

fn run() -> Result<()> {
    let local = PathBuf::from(env::var_os("LOCALAPPDATA").context("Brak LocalAppData.")?);
    let home = PathBuf::from(env::var_os("USERPROFILE").context("Brak profilu użytkownika.")?);
    let state = local.join("RemotePC/state");
    fs::create_dir_all(&state)?;
    let marker = state.join("show-window");
    let lock = fs::OpenOptions::new().create(true).truncate(false).read(true).write(true).open(state.join("instance.lock"))?;
    if FileExt::try_lock_exclusive(&lock).is_err() { fs::write(marker,b"")?; return Ok(()); }
    let _ = fs::remove_file(&marker);
    let shared = platform::downloads(&home);
    let desktop = commands::Desktop::new(state.clone());
    let host = Arc::new(Host::new(state.clone(), shared, Role::Pc, desktop)?);
    let address = host.listen(SocketAddrV4::new(Ipv4Addr::UNSPECIFIED, PC_PORT))
        .context("Nie można otworzyć portu 47441. Sprawdź, czy RemotePC już działa.")?;
    if host.pairing_details().phone.is_none() {
        host.commands().set_controls(false,false)?;
        host.new_code()?;
    }
    let window = ControlWindow::new()?;
    window.set_version(update::VERSION.trim().into());
    window.set_update_label("Sprawdź aktualizację".into());
    let ip = UdpSocket::bind("0.0.0.0:0").and_then(|s| {
        s.connect("192.0.2.1:9")?;
        s.local_addr()
    }).map(|a| a.ip().to_string()).unwrap_or_else(|_| "Sprawdź IPv4 przez ipconfig".into());
    window.set_address(format!("{ip} · port {} · Zapora: sieć prywatna", address.port()).into());
    let menu = Menu::new();
    let show = MenuItem::new("Pokaż RemotePC",true,None);
    let exit = MenuItem::new("Zakończ RemotePC",true,None);
    menu.append(&show)?;
    menu.append(&exit)?;
    let tray = TrayIconBuilder::new().with_menu(Box::new(menu)).with_tooltip("RemotePC")
        .with_icon(tray_icon()?).build().ok();
    let has_tray = tray.is_some();
    if has_tray {
        window.window().on_close_requested(|| CloseRequestResponse::HideWindow);
    }

    let actions = host.clone();
    let weak = window.as_weak();
    let pending = Arc::new(Mutex::new(None::<update::Package>));
    let packages = pending.clone();
    let update_state = state.clone();
    window.on_action(move |action| {
        let Some(window) = weak.upgrade() else { return; };
        let result = match action.as_str() {
            "pair" => actions.new_code().map(|_| ()),
            "revoke" => actions.revoke().and_then(|_| actions.commands().set_controls(false,false)),
            "input" => actions.commands().set_controls(!actions.commands().input_enabled.load(Ordering::Acquire),actions.commands().power_enabled.load(Ordering::Acquire)),
            "power" => actions.commands().set_controls(actions.commands().input_enabled.load(Ordering::Acquire),!actions.commands().power_enabled.load(Ordering::Acquire)),
            "open" => platform::open_path(&actions.folder(Folder::Receive)),
            "receive" | "offer" => {
                let folder = if action == "receive" { Folder::Receive } else { Folder::Offer };
                match rfd::FileDialog::new().set_directory(actions.folder(folder)).pick_folder() {
                    Some(path) => actions.set_folder(folder,&path),
                    None => Ok(()),
                }
            },
            "wake" => {
                window.set_message("Włącz Wake on Magic Packet w właściwościach adaptera Ethernet oraz WOL w UEFI. RemotePC automatycznie wykrywa adres MAC.".into());
                return;
            },
            "firewall" => platform::root().and_then(|root| {
                std::process::Command::new(root.join("System32/control.exe")).args(["/name","Microsoft.WindowsFirewall"]).spawn()?;
                Ok(())
            }),
            "update" => {
                let package = packages.lock().unwrap().take();
                if let Some(package) = package {
                    match update::install(&package) {
                        Ok(()) => { let _ = slint::quit_event_loop(); return; },
                        Err(e) => { window.set_update_label("Sprawdź aktualizację".into()); Err(e) },
                    }
                } else {
                    window.set_updating(true);
                    window.set_message("Sprawdzam aktualizacje Windows…".into());
                    let weak = window.as_weak();
                    let packages = packages.clone();
                    let local = update_state.clone();
                    std::thread::spawn(move || {
                        let checked = update::check(&local);
                        let _ = weak.upgrade_in_event_loop(move |window| {
                            window.set_updating(false);
                            match checked {
                                Ok(Some(package)) => {
                                    window.set_message(format!("Pobrano i sprawdzono RemotePC {}. Potwierdź instalację.",package.version).into());
                                    window.set_update_label("Zainstaluj aktualizację".into());
                                    *packages.lock().unwrap() = Some(package);
                                }
                                Ok(None) => window.set_message("Masz najnowszą wersję Windows.".into()),
                                Err(e) => window.set_message(format!("{e:#}").into()),
                            }
                        });
                    });
                    return;
                }
            }
            _ => Ok(()),
        };
        window.set_message(result.err().map(|e| e.to_string()).unwrap_or_default().into());
        render(&window, &actions);
    });
    let wake_state = Arc::new(Mutex::new("Wake-on-LAN: sprawdzanie…".to_owned()));
    let waking = Arc::new(AtomicBool::new(false));
    refresh_wake(&host,&wake_state,&waking);
    let wake_timer = Timer::default();
    let wake_host = host.clone();
    let wake_output = wake_state.clone();
    let wake_guard = waking.clone();
    wake_timer.start(TimerMode::Repeated,Duration::from_secs(30),move || refresh_wake(&wake_host,&wake_output,&wake_guard));
    let timer = Timer::default();
    let weak = window.as_weak();
    let refresh = host.clone();
    let show_id = show.id().clone();
    let exit_id = exit.id().clone();
    timer.start(TimerMode::Repeated, Duration::from_millis(250), move || {
        while let Ok(event) = MenuEvent::receiver().try_recv() {
            if event.id == exit_id { let _ = slint::quit_event_loop(); }
            if event.id == show_id { if let Some(window) = weak.upgrade() { let _ = window.show(); } }
        }
        if let Some(window) = weak.upgrade() {
            if fs::remove_file(&marker).is_ok() { let _ = window.show(); }
            if window.window().is_visible() {
                render(&window, &refresh);
                window.set_wake(wake_state.lock().unwrap().clone().into());
            }
        }
    });
    render(&window, &host);
    let autostart = env::args_os().any(|arg| arg == "--autostart");
    if !has_tray || !autostart || host.pairing_details().phone.is_none() { window.show()?; }
    if has_tray { slint::run_event_loop_until_quit()?; } else { slint::run_event_loop()?; }
    drop(tray);
    drop(lock);
    Ok(())
}

fn refresh_wake(host: &Arc<Host<commands::Desktop>>, output: &Arc<Mutex<String>>, guard: &Arc<AtomicBool>) {
    if guard.swap(true,Ordering::AcqRel) { return; }
    let host = host.clone();
    let output = output.clone();
    let guard = guard.clone();
    std::thread::spawn(move || {
        let status = match platform::wake_target() {
            Ok(Some((mac,broadcast))) => {
                host.set_wake(Some((&mac,&broadcast.to_string())));
                format!("Wake-on-LAN · {mac} · {broadcast}")
            },
            _ => { host.set_wake(None); "Wake-on-LAN: podłącz Ethernet".into() }
        };
        *output.lock().unwrap() = status;
        guard.store(false,Ordering::Release);
    });
}

fn tray_icon() -> Result<Icon> {
    // Rasterization of the project's original simple orange logo.
    let mut pixels = Vec::with_capacity(40*40*4);
    for y in 0..40 {
        for x in 0..40 {
            let orange = ((12..17).contains(&y) && x >= 7 && x < 21-(y-12))
                || ((21..26).contains(&y) && x >= 7 && x < 15-(y-21))
                || ((12..28).contains(&y) && x >= 23-(y-12)*11/16 && x < 33-(y-12)*12/16);
            pixels.extend_from_slice(if orange { &[255,152,98,255] } else { &[32,27,25,255] });
        }
    }
    Ok(Icon::from_rgba(pixels,40,40)?)
}

fn render(window: &ControlWindow, host: &Host<commands::Desktop>) {
    let info = host.pairing_details();
    let connected = info.connected;
    window.set_connection(info.phone.map(|phone| format!("{} · {phone}", if connected { "Połączono" } else { "Sparowano" })).unwrap_or_else(|| "Oczekiwanie na pierwsze parowanie".into()).into());
    window.set_code(info.code.map(|(code, time)| format!("{code} · {} min",time.as_secs().div_ceil(60))).unwrap_or_else(|| "—".into()).into());
    window.set_input_state(if host.commands().input_enabled.load(Ordering::Acquire) {"Wyłącz mysz i klawiaturę"} else {"Włącz mysz i klawiaturę"}.into());
    window.set_power_state(if host.commands().power_enabled.load(Ordering::Acquire) {"Wyłącz zdalne zasilanie"} else {"Włącz zdalne zasilanie"}.into());
    window.set_folders(format!("Odbiór: {}\nUdostępnianie: {}",host.folder(Folder::Receive).display(),host.folder(Folder::Offer).display()).into());
}
