use std::{
    env, fs,
    io::{self, Read, Write},
    net::Shutdown,
    os::unix::{
        fs::PermissionsExt,
        net::{UnixDatagram, UnixStream},
    },
    path::{Path, PathBuf},
    process::{Command, Stdio},
    time::Duration,
};

use anyhow::{bail, Context, Result};
use tempfile::NamedTempFile;
use wait_timeout::ChildExt;

pub fn uid() -> u32 {
    // getuid has no arguments and returns a process property.
    unsafe { libc::getuid() }
}

pub fn username() -> String {
    command("id", &["-un"], Duration::from_secs(2))
        .ok()
        .filter(|output| output.success)
        .map_or_else(|| uid().to_string(), |output| output.text.trim().to_owned())
}

pub fn hostname() -> String {
    fs::read_to_string("/proc/sys/kernel/hostname")
        .map(|name| name.trim().chars().take(64).collect())
        .unwrap_or_else(|_| "RemotePC".into())
}

pub fn home() -> Result<PathBuf> {
    env::var_os("HOME")
        .map(PathBuf::from)
        .context("Brakuje katalogu HOME.")
}

pub fn xdg(variable: &str, fallback: &str) -> Result<PathBuf> {
    if let Some(path) = env::var_os(variable).filter(|path| !path.is_empty()) {
        return Ok(PathBuf::from(path));
    }
    Ok(home()?.join(fallback))
}

pub fn atomic_write(path: &Path, bytes: &[u8]) -> Result<()> {
    let parent = path.parent().context("Brakuje katalogu zapisu.")?;
    let mut temporary = NamedTempFile::new_in(parent)?;
    temporary.write_all(bytes)?;
    temporary.as_file().sync_all()?;
    temporary.persist(path)?;
    Ok(())
}

pub fn private_dir(path: &Path) -> Result<()> {
    fs::create_dir_all(path)?;
    fs::set_permissions(path, fs::Permissions::from_mode(0o700))?;
    Ok(())
}

pub struct Output {
    pub success: bool,
    pub text: String,
}

pub fn command(program: &str, args: &[&str], timeout: Duration) -> Result<Output> {
    let mut output = tempfile::tempfile()?;
    let mut child = Command::new(program)
        .args(args)
        .env("LC_ALL", "C")
        .stdin(Stdio::null())
        .stdout(Stdio::from(output.try_clone()?))
        .stderr(Stdio::null())
        .spawn()?;
    let Some(status) = child.wait_timeout(timeout)? else {
        let _ = child.kill();
        child.wait()?;
        bail!("Przekroczono czas wykonania {program}.");
    };
    use std::io::{Seek, SeekFrom};
    output.seek(SeekFrom::Start(0))?;
    let mut bytes = Vec::new();
    output.take(2 * 1024 * 1024).read_to_end(&mut bytes)?;
    Ok(Output {
        success: status.success(),
        text: String::from_utf8_lossy(&bytes).into_owned(),
    })
}

pub fn read_text(path: impl AsRef<Path>) -> String {
    fs::read(path)
        .map(|bytes| String::from_utf8_lossy(&bytes).into_owned())
        .unwrap_or_default()
}

pub fn notify_ready() -> io::Result<()> {
    use std::os::linux::net::SocketAddrExt;
    use std::os::unix::ffi::OsStrExt;

    let Some(path) = env::var_os("NOTIFY_SOCKET") else {
        return Ok(());
    };
    let socket = UnixDatagram::unbound()?;
    match path.as_bytes().strip_prefix(b"@") {
        Some(name) => socket.send_to_addr(
            b"READY=1",
            &std::os::unix::net::SocketAddr::from_abstract_name(name)?,
        )?,
        None => socket.send_to(b"READY=1", Path::new(&path))?,
    };
    Ok(())
}

pub fn local_request(path: &Path, message: &str) -> Result<String> {
    let mut socket = UnixStream::connect(path)
        .context("Agent nie działa. Uruchom go przez systemctl --user start remotepc-server.")?;
    socket.set_read_timeout(Some(Duration::from_secs(3)))?;
    socket.set_write_timeout(Some(Duration::from_secs(3)))?;
    writeln!(socket, "{message}")?;
    socket.shutdown(Shutdown::Write)?;
    let mut response = String::new();
    socket.take(64).read_to_string(&mut response)?;
    Ok(response.trim().to_owned())
}
