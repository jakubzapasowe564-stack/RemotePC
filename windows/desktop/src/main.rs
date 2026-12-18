#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod commands;
use std::{env, fs, net::{Ipv4Addr, SocketAddrV4, UdpSocket}, path::PathBuf, process::Command, sync::{Arc, atomic::Ordering}, time::Duration};
use anyhow::{Context, Result};
use remotepc_host::transport::{Host, Role, Folder};
use remotepc_wire::PC_PORT;
use slint::{ComponentHandle, Timer, TimerMode};

slint::slint! {
    import { Button, ScrollView } from "std-widgets.slint";
    export component ControlWindow inherits Window {
        title: "RemotePC";
        preferred-width: 470px;
        preferred-height: 530px;
        background: #18181b;
        in property <string> connection;
        in property <string> code;
        in property <string> address;
        in property <string> input_state;
        in property <string> power_state;
        in property <string> message;
        callback action(string);
        ScrollView {
            VerticalLayout {
                padding: 24px;
                spacing: 12px;
                Text { text: "RemotePC"; color: #ff9862; font-size: 30px; font-weight: 650; }
                Text { text: root.connection; color: #f5f2ee; wrap: word-wrap; }
                Rectangle {
                    min-height: 52px;
                    border-radius: 8px;
                    background: #2a2527;
                    TextInput {
                        text: root.code;
                        read-only: true;
                        horizontal-alignment: center;
                        vertical-alignment: center;
                        font-size: 21px;
                        font-weight: 650;
                        color: #ffb18e;
                    }
                }
                Text { text: root.address; color: #d7ceca; wrap: word-wrap; }
                Button { text: "Pokaż nowy kod"; clicked => { root.action("pair"); } }
                Button { text: root.input_state; clicked => { root.action("input"); } }
                Button { text: root.power_state; clicked => { root.action("power"); } }
                Button { text: "Otwórz folder plików"; clicked => { root.action("open"); } }
                Button { text: "Odłącz telefon"; clicked => { root.action("revoke"); } }
                Text { text: root.message; color: #ffb18e; wrap: word-wrap; }
                Text { text: "RemotePC dla Windows · zamknięcie okna kończy połączenie."; color: #d7ceca; wrap: word-wrap; }
            }
        }
    }
}

fn main() {
    if let Err(error) = run() {
        let message = format!("{error:#}");
        eprintln!("{message}");
        if let Some(dir) = env::var_os("LOCALAPPDATA") {
            let path = PathBuf::from(dir).join("RemotePC");
            let _ = fs::create_dir_all(&path);
            let _ = fs::write(path.join("last-error.txt"), &message);
        }
        // Display startup errors even when started from the Start menu.
        show_error(&message);
        std::process::exit(1);
    }
}

fn show_error(message: &str) {
    // MessageBoxW uses UTF-16 and does not invoke a shell.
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
    let shared = home.join("Downloads/RemotePC");
    let desktop = commands::Desktop::new(home);
    let host = Arc::new(Host::new(state, shared, Role::Pc, desktop)?);
    let address = host.listen(SocketAddrV4::new(Ipv4Addr::UNSPECIFIED, PC_PORT))
        .context("Nie można otworzyć portu 47441. Sprawdź, czy RemotePC już działa.")?;
    if host.pairing_details().phone.is_none() { host.new_code()?; }
    let window = ControlWindow::new()?;
    let ip = UdpSocket::bind("0.0.0.0:0").and_then(|s| {
        s.connect("192.0.2.1:9")?;
        s.local_addr()
    }).map(|a| a.ip().to_string()).unwrap_or_else(|_| "Sprawdź adres przez ipconfig".into());
    window.set_address(format!("{ip} · port {} · zezwól tylko na sieć prywatną w Zapora Windows", address.port()).into());
    let actions = host.clone();
    let weak = window.as_weak();
    window.on_action(move |action| {
        let result = match action.as_str() {
            "pair" => actions.new_code().map(|_| ()),
            "revoke" => actions.revoke(),
            "input" => { actions.commands().input_enabled.fetch_xor(true, Ordering::AcqRel); Ok(()) },
            "power" => { actions.commands().power_enabled.fetch_xor(true, Ordering::AcqRel); Ok(()) },
            "open" => {
                let folder = actions.folder(Folder::Receive);
                let root = env::var_os("SystemRoot").map(PathBuf::from);
                root.context("Brak SystemRoot.").and_then(|root| {
                    Command::new(root.join("explorer.exe")).arg(folder).spawn()?;
                    Ok(())
                })
            },
            _ => Ok(()),
        };
        if let Some(window) = weak.upgrade() {
            window.set_message(result.err().map(|e| e.to_string()).unwrap_or_default().into());
            render(&window, &actions);
        }
    });
    let timer = Timer::default();
    let weak = window.as_weak();
    let refresh = host.clone();
    timer.start(TimerMode::Repeated, Duration::from_secs(1), move || {
        if let Some(window) = weak.upgrade() { render(&window, &refresh); }
    });
    render(&window, &host);
    window.run()?;
    Ok(())
}

fn render(window: &ControlWindow, host: &Host<commands::Desktop>) {
    let info = host.pairing_details();
    let connected = info.connected;
    window.set_connection(info.phone.map(|phone| format!("{} · {phone}", if connected { "Połączono" } else { "Sparowano" })).unwrap_or_else(|| "Oczekiwanie na pierwsze parowanie".into()).into());
    window.set_code(info.code.map(|(code, _)| code).unwrap_or_else(|| "—".into()).into());
    window.set_input_state(if host.commands().input_enabled.load(Ordering::Acquire) {"Wyłącz mysz i klawiaturę"} else {"Włącz mysz i klawiaturę"}.into());
    window.set_power_state(if host.commands().power_enabled.load(Ordering::Acquire) {"Wyłącz zdalne zasilanie"} else {"Włącz zdalne zasilanie"}.into());
}
