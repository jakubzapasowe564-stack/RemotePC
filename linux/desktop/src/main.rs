mod commands;
mod input;
mod network;
mod tasks;
mod update;

use std::{
    env, fs,
    net::{Ipv4Addr, SocketAddrV4},
    os::fd::AsRawFd,
    path::{Path, PathBuf},
    process::{Command, Stdio},
    sync::Arc,
    thread,
    time::Duration,
};

use anyhow::{anyhow, Context, Result};
use ksni::blocking::TrayMethods;
use remotepc_host::{
    linux,
    transport::{Folder, Host, Role},
};
use remotepc_wire::PC_PORT;
use slint::{ComponentHandle, SharedString, Timer, TimerMode, Weak};

use commands::Desktop;

slint::slint! {
    #[edition = "1.19"]
    import { AboutSlint, Button, ScrollView } from "std-widgets.slint";

    export component AboutWindow inherits Window {
        title: "O RemotePC";
        preferred-width: 370px;
        callback dismiss();

        VerticalLayout {
            padding: 22px;
            spacing: 12px;
            Text { text: "RemotePC dla Linuksa"; font-size: 22px; font-weight: 650; }
            AboutSlint {}
            Button { text: "Zamknij"; clicked => { root.dismiss(); } }
        }
    }

    export component ControlWindow inherits Window {
        title: "RemotePC";
        preferred-width: 490px;
        preferred-height: 625px;
        min-width: 400px;
        min-height: 430px;
        background: #18181b;
        in property <string> connection;
        in property <string> code;
        in property <string> address;
        in property <string> details;
        in property <string> input_state;
        in property <string> folders;
        in property <string> message;
        in property <string> version;
        callback action(string);

        ScrollView {
            VerticalLayout {
                padding: 24px;
                spacing: 9px;
                Text { text: "RemotePC"; color: #ff9862; font-size: 30px; font-weight: 650; }
                Text { text: root.connection; color: #f5f2ee; wrap: word-wrap; }
                Rectangle {
                    min-height: 45px;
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
                Text { text: root.address + " · " + root.details; color: #d7ceca; wrap: word-wrap; }
                Text { text: root.input_state; color: #d7ceca; wrap: word-wrap; }
                Text { text: root.folders; color: #d7ceca; wrap: word-wrap; }
                Text {
                    text: root.message;
                    visible: root.message != "";
                    color: #ffb18e;
                    wrap: word-wrap;
                }
                Button { text: "Pokaż nowy kod"; clicked => { root.action("pair"); } }
                Button { text: "Włącz mysz i klawiaturę"; clicked => { root.action("input"); } }
                Button { text: "Udostępnij port w sieci lokalnej"; clicked => { root.action("firewall"); } }
                Button { text: "Otwórz folder odbioru"; clicked => { root.action("open"); } }
                Button { text: "Zmień folder odbioru na PC"; clicked => { root.action("receive"); } }
                Button { text: "Zmień folder plików dla telefonu"; clicked => { root.action("offer"); } }
                Button { text: "Skonfiguruj Wake-on-LAN"; clicked => { root.action("wake"); } }
                Button { text: "Odczytaj modele pamięci RAM"; clicked => { root.action("ram"); } }
                Button { text: "Odłącz zapamiętany telefon"; clicked => { root.action("revoke"); } }
                Button { text: "Sprawdź aktualizację · " + root.version; clicked => { root.action("update"); } }
                Button { text: "Dostęp do GitHub"; clicked => { root.action("github"); } }
                Button { text: "O programie"; clicked => { root.action("about"); } }
            }
        }
    }
}

struct Tray {
    window: Weak<ControlWindow>,
}

impl ksni::Tray for Tray {
    fn id(&self) -> String {
        "RemotePC".into()
    }
    fn title(&self) -> String {
        "RemotePC".into()
    }
    fn icon_name(&self) -> String {
        "pl.remotepc.Host".into()
    }

    fn activate(&mut self, _: i32, _: i32) {
        show(&self.window);
    }

    fn menu(&self) -> Vec<ksni::MenuItem<Self>> {
        vec![
            ksni::menu::StandardItem {
                label: "Pokaż RemotePC".into(),
                activate: Box::new(|tray: &mut Tray| show(&tray.window)),
                ..Default::default()
            }
            .into(),
            ksni::menu::StandardItem {
                label: "Zakończ RemotePC".into(),
                activate: Box::new(|_| {
                    let _ = slint::quit_event_loop();
                }),
                ..Default::default()
            }
            .into(),
        ]
    }
}

fn show(window: &Weak<ControlWindow>) {
    let _ = window.upgrade_in_event_loop(|window| {
        let _ = window.show();
    });
}

fn main() {
    if let Err(error) = run() {
        eprintln!("{error:#}");
        std::process::exit(1);
    }
}

fn run() -> Result<()> {
    // Limit local pairing state to the logged-in user.
    unsafe { libc::umask(0o077) };
    let mut arguments = env::args_os().skip(1);
    let mode = arguments.next();
    if mode
        .as_deref()
        .is_some_and(|argument| argument == "--help" || argument == "-h")
    {
        println!("Użycie: remotepc-desktop [--autostart]");
        return Ok(());
    }
    if mode
        .as_deref()
        .is_some_and(|argument| argument == "--stop-installed")
    {
        let directory = PathBuf::from(arguments.next().context("Brakuje katalogu instalacji.")?);
        return tasks::stop_installed(&directory);
    }
    if mode
        .as_deref()
        .is_some_and(|argument| argument == "--install-shortcuts")
    {
        let directory = PathBuf::from(arguments.next().context("Brakuje katalogu instalacji.")?);
        let image = arguments.next().map(PathBuf::from);
        return install_shortcuts(&directory, image.as_deref());
    }
    if mode.as_deref().is_some_and(|argument| argument == "--after-update") {
        let pid: i32 = arguments.next().context("Brakuje PID aktualizacji.")?.to_string_lossy().parse()?;
        if pid <= 1 { return Err(anyhow!("Nieprawidłowy PID.")); }
        for _ in 0..150 {
            if unsafe { libc::kill(pid, 0) } != 0 { break; }
            thread::sleep(Duration::from_millis(100));
        }
    }
    let after_update = mode.as_deref().is_some_and(|argument| argument == "--after-update");
    let autostart = mode
        .as_deref()
        .is_some_and(|argument| argument == "--autostart");
    if mode.is_some() && !autostart && !after_update {
        return Err(anyhow!("Użycie: remotepc-desktop [--autostart]"));
    }

    let state = linux::xdg("XDG_STATE_HOME", ".local/state")?.join("remotepc");
    linux::private_dir(&state)?;
    let state = state.canonicalize()?;
    let guard = fs::OpenOptions::new()
        .create(true)
        .truncate(false)
        .write(true)
        .open(state.join("instance.lock"))?;
    let marker = state.join("show-window");
    // Match the prior PC agent's lock and window marker so native and Python agents cannot share a port.
    if unsafe { libc::flock(guard.as_raw_fd(), libc::LOCK_EX | libc::LOCK_NB) } != 0 {
        fs::write(&marker, b"")?;
        return Ok(());
    }

    let shared = linux::command("xdg-user-dir", &["DOWNLOAD"], Duration::from_secs(2))
        .ok()
        .filter(|result| result.success && result.text.trim().starts_with('/'))
        .map_or_else(
            || linux::home().map(|home| home.join("Downloads")),
            |result| Ok(PathBuf::from(result.text.trim())),
        )?
        .join("RemotePC");
    let desktop = Desktop::new(state.clone())?;
    let host = Arc::new(Host::new(state, shared, Role::Pc, desktop)?);
    let listen = host.listen(SocketAddrV4::new(Ipv4Addr::UNSPECIFIED, PC_PORT))?;
    if host.pairing_details().phone.is_none() {
        host.new_code()?;
    }

    let window = ControlWindow::new()?;
    window.set_version(update::VERSION.trim().into());
    slint::set_xdg_app_id("pl.remotepc.Host")?;
    window.set_address(
        network::active_network()
            .map_or_else(
                |_| format!("Port {}", listen.port()),
                |network| format!("{} · port {}", network.ip, listen.port()),
            )
            .into(),
    );
    let tray = Tray {
        window: window.as_weak(),
    }
    .spawn()
    .ok();
    ctrlc::set_handler(|| {
        let _ = slint::quit_event_loop();
    })?;
    if tray.is_none() || !autostart || host.pairing_details().phone.is_none() {
        window.show()?;
    }
    if host.commands().portal.has_restore_token() {
        host.commands().portal.start();
    }

    let actions = host.clone();
    let message_window = window.as_weak();
    let about = AboutWindow::new()?;
    let close_about = about.as_weak();
    about.on_dismiss(move || {
        if let Some(window) = close_about.upgrade() {
            let _ = window.hide();
        }
    });
    window.on_action(move |action| {
        if action == "about" {
            let _ = about.show();
        } else {
            handle_action(action, &actions, &message_window);
        }
    });
    let refresh_window = window.as_weak();
    let refresh_host = host.clone();
    let refresh = Timer::default();
    refresh.start(TimerMode::Repeated, Duration::from_millis(900), move || {
        if let Some(window) = refresh_window.upgrade() {
            if fs::remove_file(&marker).is_ok() {
                let _ = window.show();
            }
            render(&window, &refresh_host);
        }
    });
    let wake = host.clone();
    let waking = Arc::new(std::sync::atomic::AtomicBool::new(false));
    refresh_wake(&wake, &waking);
    let wake_timer = Timer::default();
    wake_timer.start(TimerMode::Repeated, Duration::from_secs(30), move || {
        refresh_wake(&wake, &waking)
    });
    render(&window, &host);
    if tray.is_some() {
        slint::run_event_loop_until_quit()?;
    } else {
        slint::run_event_loop()?;
    }
    Ok(())
}

fn install_shortcuts(directory: &Path, image: Option<&Path>) -> Result<()> {
    let applications = linux::xdg("XDG_DATA_HOME", ".local/share")?.join("applications");
    let autostart = linux::xdg("XDG_CONFIG_HOME", ".config")?.join("autostart");
    let binary = image.map(Path::to_path_buf).unwrap_or_else(|| directory.join("remotepc-desktop"));
    let path = binary
        .to_str()
        .context("Nieprawidłowa ścieżka instalacji.")?;
    let mut command = String::new();
    for character in path.chars() {
        match character {
            '%' => command.push('%'),
            '\\' => command.push_str("\\\\\\"),
            '"' | '$' | '`' => command.push_str("\\\\"),
            _ => {}
        }
        command.push(character);
    }
    let runtime = if image.is_some() { " --appimage-extract-and-run" } else { "" };
    for (folder, options) in [(applications, ""), (autostart, " --autostart")] {
        fs::create_dir_all(&folder)?;
        let entry = format!(
            "[Desktop Entry]\nType=Application\nName=RemotePC\nComment=Sterowanie komputerem z telefonu\nExec=\"{command}\"{runtime}{options}\nIcon=pl.remotepc.Host\nTerminal=false\nCategories=Network;Utility;\n"
        );
        linux::atomic_write(&folder.join("pl.remotepc.Host.desktop"), entry.as_bytes())?;
    }
    Ok(())
}

fn render(window: &ControlWindow, host: &Host<Desktop>) {
    let info = host.pairing_details();
    let status = info.phone.map_or_else(
        || "Oczekiwanie na pierwsze parowanie".into(),
        |phone| {
            let state = if info.connected {
                "Połączony"
            } else {
                "Zapamiętany"
            };
            format!("{state} telefon · {phone}")
        },
    );
    window.set_connection(status.into());
    if let Some((code, remaining)) = info.code {
        let parts: Vec<_> = code
            .as_bytes()
            .chunks(4)
            .filter_map(|group| std::str::from_utf8(group).ok())
            .collect();
        window.set_code(parts.join(" ").into());
        window.set_details(
            format!(
                "Ważny przez {} min",
                remaining.as_secs().div_ceil(60).max(1)
            )
            .into(),
        );
    } else {
        window.set_code("Kod ukryty".into());
        window.set_details("Telefon po sparowaniu łączy się automatycznie".into());
    }
    window.set_input_state(host.commands().portal.state().into());
    window.set_folders(
        format!(
            "Odbiór: {}\nDla telefonu: {}",
            host.folder(Folder::Receive).display(),
            host.folder(Folder::Offer).display()
        )
        .into(),
    );
}

fn refresh_wake(host: &Arc<Host<Desktop>>, running: &Arc<std::sync::atomic::AtomicBool>) {
    use std::sync::atomic::Ordering;
    if running.swap(true, Ordering::AcqRel) {
        return;
    }
    let (host, running) = (host.clone(), running.clone());
    thread::spawn(move || {
        let target = network::wake_target().ok().flatten();
        let broadcast = target.as_ref().map(|target| target.broadcast.to_string());
        host.set_wake(
            target
                .as_ref()
                .zip(broadcast.as_deref())
                .map(|(target, broadcast)| (target.mac.as_str(), broadcast)),
        );
        running.store(false, Ordering::Release);
    });
}

fn handle_action(action: SharedString, host: &Arc<Host<Desktop>>, window: &Weak<ControlWindow>) {
    match action.as_str() {
        "pair" => {
            if let Err(error) = host.new_code() {
                message(window, error.to_string());
            }
        }
        "input" => host.commands().portal.start(),
        "update" => {
            use std::sync::atomic::{AtomicBool, Ordering};
            static RUNNING: AtomicBool = AtomicBool::new(false);
            if RUNNING.swap(true, Ordering::AcqRel) { return; }
            let window = window.clone();
            thread::spawn(move || {
                match update::check(|status| message(&window, status.into())) {
                    Ok(Some(image)) => {
                        let start = Command::new(image).args(["--appimage-extract-and-run", "--after-update", &std::process::id().to_string()])
                            .stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).spawn();
                        match start {
                            Ok(_) => { let _ = slint::quit_event_loop(); }
                            Err(_) => message(&window, "Aktualizacja zapisana. Uruchom RemotePC ponownie.".into()),
                        }
                    }
                    Ok(None) => {}
                    Err(error) => message(&window, error.to_string()),
                }
                RUNNING.store(false, Ordering::Release);
            });
        }
        "github" => {
            let window = window.clone();
            thread::spawn(move || {
                let result = linux::command("kdialog", &["--title", "RemotePC · GitHub", "--password",
                    "Wprowadź token tylko do odczytu repozytorium RemotePC (Contents: Read-only)."], Duration::from_secs(180));
                match result {
                    Ok(result) if result.success => match update::save_access(result.text.trim()) {
                        Ok(()) => message(&window, "Zapisano dostęp do GitHub.".into()),
                        Err(error) => message(&window, error.to_string()),
                    },
                    Ok(_) => {}
                    Err(error) => message(&window, error.to_string()),
                }
            });
        }
        "open" => {
            let _ = Command::new("xdg-open")
                .arg(host.folder(Folder::Receive))
                .stdin(Stdio::null())
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .spawn();
        }
        _ => {
            let (host, window) = (host.clone(), window.clone());
            thread::spawn(move || match local_action(action.as_str(), &host) {
                Ok(Some(result)) => message(&window, result),
                Ok(None) => {}
                Err(error) => message(&window, error.to_string()),
            });
        }
    }
}

fn local_action(action: &str, host: &Host<Desktop>) -> Result<Option<String>> {
    match action {
        "receive" | "offer" => {
            let kind = if action == "receive" {
                Folder::Receive
            } else {
                Folder::Offer
            };
            let current = host.folder(kind);
            if let Some(folder) = choose_directory(&current)? {
                host.set_folder(kind, &folder)?;
            }
        }
        "revoke" => {
            if confirm("Odłącz telefon", "Usunąć dostęp zapamiętanego telefonu?")? {
                host.revoke()?;
                host.new_code()?;
            }
        }
        "firewall" => {
            let network = network::active_network()?;
            if !confirm(
                "Zapora Fedory",
                &format!(
                    "Zezwolić sieci {} na port {PC_PORT} TCP i UDP?",
                    network.subnet
                ),
            )? {
                return Ok(None);
            }
            network::configure_firewall(&network)?;
            return Ok(Some(format!("Port otwarty dla {}", network.subnet)));
        }
        "wake" => {
            let target = network::wake_target()?.context("Podłącz komputer kablem Ethernet.")?;
            if !confirm("Wake-on-LAN", &format!("Włączyć wybudzanie pakietem magicznym dla {}? WoL musi być włączone w BIOS/UEFI.", target.device))? {
                return Ok(None);
            }
            network::configure_wake(&target)?;
            return Ok(Some(
                "Wake-on-LAN zapisany. Połącz ponownie Ethernet lub uruchom komputer ponownie."
                    .into(),
            ));
        }
        "ram" => {
            host.commands().refresh_ram()?;
            return Ok(Some("Odczytano modele pamięci RAM.".into()));
        }
        _ => {}
    }
    Ok(None)
}

fn choose_directory(current: &Path) -> Result<Option<PathBuf>> {
    let current = current.to_str().context("Nieprawidłowa ścieżka folderu.")?;
    let result = linux::command(
        "kdialog",
        &[
            "--title",
            "Wybierz folder",
            "--getexistingdirectory",
            current,
        ],
        Duration::from_secs(180),
    )?;
    Ok(result
        .success
        .then(|| PathBuf::from(result.text.trim_end_matches('\n'))))
}

fn confirm(title: &str, text: &str) -> Result<bool> {
    linux::command(
        "kdialog",
        &["--title", title, "--yesno", text],
        Duration::from_secs(180),
    )
    .map(|result| result.success)
}

fn message(window: &Weak<ControlWindow>, text: String) {
    let _ = window.upgrade_in_event_loop(move |window| window.set_message(text.into()));
}
