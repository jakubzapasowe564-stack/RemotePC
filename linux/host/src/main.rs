use std::{
    env, fs,
    io::{BufRead, BufReader, Read, Write},
    net::SocketAddrV4,
    os::{
        fd::AsRawFd,
        unix::net::{UnixListener, UnixStream},
    },
    path::PathBuf,
    sync::{mpsc, Arc},
    thread,
    time::Duration,
};

use anyhow::{bail, Context, Result};
use remotepc_host::{
    linux,
    server::{Config, Server},
    transport::{Commands, Host, Role},
};

const HELP: &str = "Użycie: remotepc-server [run|pair|revoke] [--config ŚCIEŻKA]";

fn main() {
    if let Err(error) = run() {
        eprintln!("{error:#}");
        std::process::exit(1);
    }
}

fn run() -> Result<()> {
    let mut action = None;
    let mut config = None;
    let mut args = env::args_os().skip(1);
    while let Some(arg) = args.next() {
        match arg.to_str() {
            Some("-h" | "--help") => {
                println!("{HELP}");
                return Ok(());
            }
            Some("run" | "pair" | "revoke") if action.is_none() => action = arg.into_string().ok(),
            Some("--config") if config.is_none() => {
                config = Some(PathBuf::from(args.next().context(HELP)?));
            }
            _ => bail!(HELP),
        }
    }
    // Limit permissions of files and sockets for the whole agent before it starts threads.
    unsafe { libc::umask(0o077) };
    if unsafe { libc::geteuid() } == 0 {
        bail!("Uruchom agenta z osobnego zwykłego konta Linux.");
    }
    let action = action.as_deref().unwrap_or("run");
    let state = linux::xdg("XDG_STATE_HOME", ".local/state")?.join("remotepc-server");
    let control = state.join("control.sock");
    if action != "run" {
        let response = linux::local_request(&control, action)?;
        match action {
            "pair"
                if response.len() == 16
                    && response
                        .bytes()
                        .all(|c| b"ABCDEFGHJKLMNPQRSTUVWXYZ23456789".contains(&c)) =>
            {
                let blocks: Vec<_> = response
                    .as_bytes()
                    .chunks(4)
                    .map(|part| std::str::from_utf8(part).unwrap())
                    .collect();
                println!("Kod parowania: {}", blocks.join(" "));
            }
            "revoke" if response == "ok" => println!("Dostęp telefonu cofnięty."),
            _ => bail!("Nieprawidłowa odpowiedź agenta."),
        }
        return Ok(());
    }

    let config_file = match config {
        Some(path) => path,
        None => linux::xdg("XDG_CONFIG_HOME", ".config")?.join("remotepc-server.json"),
    };
    let config = Config::load(&config_file)?;
    linux::private_dir(&state)?;
    let guard = fs::OpenOptions::new()
        .create(true)
        .truncate(false)
        .write(true)
        .open(state.join("instance.lock"))?;
    // The guard remains open until the agent stops.
    if unsafe { libc::flock(guard.as_raw_fd(), libc::LOCK_EX | libc::LOCK_NB) } != 0 {
        bail!("Agent RemotePC już działa dla tego konta.");
    }
    let state = fs::canonicalize(state)?;
    let shared = config.shared_dir(&state)?;
    let bind = SocketAddrV4::new(config.listen, config.port);
    let server = Server::new(shared.clone(), state.clone(), config);
    let host = Arc::new(Host::new(state, shared, Role::Server, server)?);
    let (stopped, shutdown) = mpsc::channel();
    ctrlc::set_handler(move || {
        let _ = stopped.send(());
    })?;

    let address = host.listen(bind)?;
    match fs::remove_file(&control) {
        Ok(()) => {}
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
        Err(error) => return Err(error.into()),
    }
    let listener = UnixListener::bind(&control)?;
    let _socket = ControlSocket(control);
    thread::Builder::new()
        .name("rpc-control".into())
        .spawn(move || {
            for socket in listener.incoming().flatten() {
                let _ = control_request(socket, &host);
            }
        })?;
    println!("RemotePC Server · {address}");
    linux::notify_ready()?;
    shutdown.recv()?;
    Ok(())
}

struct ControlSocket(PathBuf);
impl Drop for ControlSocket {
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.0);
    }
}

fn control_request<C: Commands>(mut socket: UnixStream, host: &Host<C>) -> Result<()> {
    socket.set_read_timeout(Some(Duration::from_secs(2)))?;
    socket.set_write_timeout(Some(Duration::from_secs(2)))?;
    let mut message = String::new();
    BufReader::new((&socket).take(24)).read_line(&mut message)?;
    match message.as_str() {
        "pair\n" => writeln!(socket, "{}", host.new_code()?)?,
        "revoke\n" => {
            host.revoke()?;
            writeln!(socket, "ok")?;
        }
        _ => {}
    }
    Ok(())
}
