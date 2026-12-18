use std::{
    fs::{self, File, OpenOptions},
    io::{self, Read, Write},
    net::{SocketAddr, SocketAddrV4, TcpListener, TcpStream, UdpSocket},
    path::{Path, PathBuf},
    sync::{
        atomic::{AtomicUsize, Ordering},
        Arc, Mutex,
    },
    thread,
    time::{Duration, Instant},
};

#[cfg(unix)]
use std::os::unix::fs::OpenOptionsExt;
#[cfg(windows)]
use std::os::windows::fs::{MetadataExt, OpenOptionsExt};

use anyhow::{anyhow, bail, Context, Result};
use openssl::{
    asn1::{Asn1Integer, Asn1Time},
    bn::{BigNum, MsbOption},
    ec::{EcGroup, EcKey},
    hash::MessageDigest,
    memcmp,
    nid::Nid,
    pkey::PKey,
    rand::rand_bytes,
    sha::sha256,
    sign::Signer,
    ssl::{SslAcceptor, SslMethod, SslVersion},
    x509::{X509NameBuilder, X509},
};
use remotepc_wire::{
    copy_chunked, copy_file, discovery_nonce, permitted, read_frame, write_frame, MAX_FILE,
};
use serde::{Deserialize, Serialize};
use serde_json::{json, Map, Value};
use socket2::{Domain, Protocol, Socket, Type};
use tempfile::NamedTempFile;

use crate::linux;

const ALPHABET: &[u8] = b"ABCDEFGHJKLMNPQRSTUVWXYZ23456789";
const MAX_SESSIONS: usize = 20;
const AUTH_ERROR: &str = "Brak zgody na połączenie. Sprawdź parowanie.";

pub trait Commands: Send + Sync + 'static {
    fn command(&self, op: &str, request: &Value) -> Result<Value>;
}

#[derive(Default, Deserialize, Serialize)]
struct Phone {
    #[serde(default, skip_serializing_if = "String::is_empty")]
    hash: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    name: String,
}

struct Credentials {
    phone: Phone,
    code: Option<Code>,
    last_seen: Option<Instant>,
}

struct Code {
    value: String,
    expires: Instant,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Role {
    Pc,
    Server,
}

impl Role {
    fn name(self) -> &'static str {
        match self {
            Self::Pc => "pc",
            Self::Server => "server",
        }
    }

    fn features(self) -> u8 {
        match self {
            Self::Pc => 7,
            Self::Server => 8,
        }
    }
}

#[derive(Clone, Copy)]
pub enum Folder {
    Receive,
    Offer,
}

#[derive(Default, Deserialize, Serialize)]
struct Folders {
    #[serde(skip_serializing_if = "Option::is_none")]
    receive: Option<PathBuf>,
    #[serde(skip_serializing_if = "Option::is_none")]
    offer: Option<PathBuf>,
}

impl Folders {
    fn select(&mut self, kind: Folder) -> &mut Option<PathBuf> {
        match kind {
            Folder::Receive => &mut self.receive,
            Folder::Offer => &mut self.offer,
        }
    }
}

pub struct PairingDetails {
    pub phone: Option<String>,
    pub connected: bool,
    pub code: Option<(String, Duration)>,
}

pub struct Host<C> {
    credentials: Mutex<Credentials>,
    state: PathBuf,
    shared: PathBuf,
    role: Role,
    folders: Mutex<Folders>,
    wake: Mutex<Value>,
    name: String,
    pin: String,
    tls: SslAcceptor,
    commands: C,
}

impl<C: Commands> Host<C> {
    pub fn new(state: PathBuf, shared: PathBuf, role: Role, commands: C) -> Result<Self> {
        linux::private_dir(&state)?;
        fs::create_dir_all(&shared)?;
        let phone = match fs::read(state.join("phone.json")) {
            Ok(bytes) => {
                serde_json::from_slice::<Phone>(&bytes).context("Nieprawidłowy plik phone.json.")?
            }
            Err(err) if err.kind() == io::ErrorKind::NotFound => Phone::default(),
            Err(err) => return Err(err.into()),
        };
        let crt = state.join("host.crt");
        let key = state.join("host.key");
        if !crt.is_file() || !key.is_file() {
            if !phone.hash.is_empty() {
                bail!("Brak certyfikatu zapamiętanego urządzenia.");
            }
            create_identity(&crt, &key)?;
        }
        let cert = X509::from_pem(&fs::read(&crt)?)?;
        let pin = hex(&sha256(&cert.to_der()?));
        let mut tls = SslAcceptor::mozilla_intermediate_v5(SslMethod::tls_server())?;
        tls.set_min_proto_version(Some(SslVersion::TLS1_2))?;
        tls.set_certificate(&cert)?;
        let private_key = PKey::private_key_from_pem(&fs::read(&key)?)?;
        tls.set_private_key(&private_key)?;
        tls.check_private_key()?;
        let folders = if role == Role::Pc {
            match fs::read(state.join("folders.json")) {
                Ok(bytes) => {
                    serde_json::from_slice(&bytes).context("Nieprawidłowy plik folders.json.")?
                }
                Err(error) if error.kind() == io::ErrorKind::NotFound => Folders::default(),
                Err(error) => return Err(error.into()),
            }
        } else {
            Folders::default()
        };
        Ok(Self {
            credentials: Mutex::new(Credentials {
                phone,
                code: None,
                last_seen: None,
            }),
            state,
            shared,
            role,
            folders: Mutex::new(folders),
            wake: Mutex::new(json!({})),
            name: linux::hostname(),
            pin,
            tls: tls.build(),
            commands,
        })
    }

    pub fn new_code(&self) -> Result<String> {
        let mut entropy = [0; 16];
        rand_bytes(&mut entropy)?;
        let value: String = entropy
            .iter()
            .map(|byte| ALPHABET[usize::from(byte & 31)] as char)
            .collect();
        let expires = Instant::now() + Duration::from_secs(600);
        self.credentials.lock().unwrap().code = Some(Code {
            value: value.clone(),
            expires,
        });
        Ok(value)
    }

    pub fn revoke(&self) -> Result<()> {
        let mut credentials = self.credentials.lock().unwrap();
        linux::atomic_write(&self.state.join("phone.json"), b"{}")?;
        credentials.phone = Phone::default();
        credentials.code = None;
        credentials.last_seen = None;
        Ok(())
    }

    pub fn pairing_details(&self) -> PairingDetails {
        let credentials = self.credentials.lock().unwrap();
        let code = credentials.code.as_ref().and_then(|code| {
            code.expires
                .checked_duration_since(Instant::now())
                .map(|remaining| (code.value.clone(), remaining))
        });
        PairingDetails {
            phone: (!credentials.phone.hash.is_empty()).then(|| credentials.phone.name.clone()),
            connected: credentials
                .last_seen
                .is_some_and(|seen| seen.elapsed() < Duration::from_secs(15)),
            code,
        }
    }

    pub fn folder(&self, kind: Folder) -> PathBuf {
        let folders = self.folders.lock().unwrap();
        let selected = match kind {
            Folder::Receive => folders.receive.as_ref(),
            Folder::Offer => folders.offer.as_ref(),
        };
        selected.unwrap_or(&self.shared).clone()
    }

    pub fn set_folder(&self, kind: Folder, path: &Path) -> Result<()> {
        let path = path.canonicalize()?;
        if !path.is_dir() || path.starts_with(&self.state) {
            bail!("Wybierz zwykły folder plików.");
        }
        let mut folders = self.folders.lock().unwrap();
        let old = folders.select(kind).replace(path);
        let result = serde_json::to_vec(&*folders)
            .map_err(anyhow::Error::from)
            .and_then(|bytes| linux::atomic_write(&self.state.join("folders.json"), &bytes));
        if result.is_err() {
            *folders.select(kind) = old;
        }
        result
    }

    pub fn set_wake(&self, target: Option<(&str, &str)>) {
        *self.wake.lock().unwrap() = target.map_or_else(
            || json!({}),
            |(mac, address)| json!({"mac": mac, "broadcast": address}),
        );
    }

    pub fn commands(&self) -> &C {
        &self.commands
    }

    fn discovery(&self, packet: &[u8]) -> Option<String> {
        let nonce = discovery_nonce(packet)?;
        let credentials = self.credentials.lock().ok()?;
        let proof = match credentials
            .code
            .as_ref()
            .filter(|code| Instant::now() < code.expires)
        {
            Some(code) => {
                let key = PKey::hmac(code.value.as_bytes()).ok()?;
                let mut hmac = Signer::new(MessageDigest::sha256(), &key).ok()?;
                hmac.update(nonce.as_bytes()).ok()?;
                hmac.update(self.pin.as_bytes()).ok()?;
                hex(&hmac.sign_to_vec().ok()?)
            }
            None => String::new(),
        };
        Some(format!("RPC2 {nonce} {} {proof}", self.pin))
    }

    fn authorize(&self, op: &str, req: &Value) -> Result<()> {
        let token = req["token"]
            .as_str()
            .filter(|token| {
                token.len() == 64
                    && token
                        .bytes()
                        .all(|byte| matches!(byte, b'0'..=b'9' | b'a'..=b'f'))
            })
            .context(AUTH_ERROR)?;
        let hash = hex(&sha256(token.as_bytes()));
        let mut credentials = self.credentials.lock().unwrap();
        if constant_eq(&credentials.phone.hash, &hash) {
            credentials.last_seen = Some(Instant::now());
            return Ok(());
        }
        if op != "pair" {
            bail!(AUTH_ERROR);
        }
        let valid_code = credentials.code.as_ref().is_some_and(|code| {
            Instant::now() < code.expires
                && req["code"]
                    .as_str()
                    .is_some_and(|supplied| constant_eq(&code.value, supplied))
        });
        if !valid_code {
            bail!(AUTH_ERROR);
        }
        let phone = Phone {
            hash,
            name: req["device"]
                .as_str()
                .unwrap_or("Android")
                .chars()
                .take(64)
                .collect(),
        };
        linux::atomic_write(&self.state.join("phone.json"), &serde_json::to_vec(&phone)?)
            .context("Nie można zapisać parowania.")?;
        credentials.phone = phone;
        credentials.code = None;
        credentials.last_seen = Some(Instant::now());
        Ok(())
    }

    fn request(&self, req: Value, conn: &mut (impl Read + Write)) -> Result<()> {
        let op = req["op"].as_str().context("Nieprawidłowe żądanie.")?;
        if op == "pair" && req.get("role").is_some_and(|role| role != self.role.name()) {
            bail!("Odpowiedziało urządzenie innego typu. Sprawdź adres i port.");
        }
        self.authorize(op, &req)?;
        let response = match op {
            "pair" | "status" => {
                let wake = self.wake.lock().unwrap();
                json!({
                    "name": self.name, "features": self.role.features(), "limit": MAX_FILE,
                    "wake": *wake, "role": self.role.name(),
                })
            }
            "files" => self.files()?,
            "get" => return self.get(&req, conn),
            "put" | "putStream" => self.put(op, &req, conn)?,
            _ => self.commands.command(op, &req)?,
        };
        send(conn, with_success(response)?)
    }

    fn files(&self) -> Result<Value> {
        let folder = self.folder(Folder::Offer);
        let mut names: Vec<_> = fs::read_dir(&folder)?
            .filter_map(std::result::Result::ok)
            .filter_map(|entry| {
                let name = entry.file_name().into_string().ok()?;
                valid_filename(&name).ok()?;
                let metadata = fs::symlink_metadata(entry.path()).ok()?;
                #[cfg(windows)]
                if metadata.file_attributes() & 0x400 != 0 { return None; }
                (metadata.is_file() && metadata.len() <= MAX_FILE).then_some(name)
            })
            .collect();
        names.sort_by_cached_key(|name| name.to_lowercase());
        names.truncate(250);
        Ok(
            json!({"names": names, "folder": folder.file_name().and_then(|n| n.to_str()).unwrap_or("")}),
        )
    }

    fn get(&self, req: &Value, conn: &mut impl Write) -> Result<()> {
        let name = requested_name(req)?;
        let mut options = OpenOptions::new();
        options.read(true);
        #[cfg(unix)]
        options.custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK);
        #[cfg(windows)]
        options.custom_flags(0x00200000); // FILE_FLAG_OPEN_REPARSE_POINT
        let mut file = options.open(self.folder(Folder::Offer).join(name))
            .context("Plik jest niedostępny.")?;
        let metadata = file.metadata()?;
        #[cfg(windows)]
        if metadata.file_attributes() & 0x400 != 0 { bail!("Punkt ponownej analizy jest niedostępny."); }
        if !metadata.is_file() || metadata.len() > MAX_FILE {
            bail!("Plik przekracza limit 5 GB lub jest niedostępny.");
        }
        send(
            conn,
            json!({"ok": true, "name": name, "size": metadata.len()}),
        )?;
        copy_file(&mut file, conn, metadata.len())?;
        conn.flush()?;
        Ok(())
    }

    fn put(&self, op: &str, req: &Value, conn: &mut impl Read) -> Result<Value> {
        let name = requested_name(req)?;
        let folder = self.folder(Folder::Receive);
        let mut temporary = tempfile::Builder::new()
            .prefix(".odbior-")
            .tempfile_in(&folder)?;
        if op == "putStream" {
            copy_chunked(conn, &mut temporary)?;
        } else {
            let size = req["size"].as_u64().context("Limit transferu to 5 GB.")?;
            copy_file(conn, &mut temporary, size)?;
        }
        temporary.as_file().sync_all()?;
        let target = publish_file(&folder, temporary, name)?;
        Ok(json!({"name": target}))
    }

    pub fn listen(self: &Arc<Self>, address: SocketAddrV4) -> Result<SocketAddrV4> {
        let socket = Socket::new(Domain::IPV4, Type::STREAM, Some(Protocol::TCP))?;
        #[cfg(unix)]
        socket.set_reuse_address(true)?;
        socket.bind(&address.into())?;
        socket.listen(64)?;
        let tcp: TcpListener = socket.into();
        let SocketAddr::V4(address) = tcp.local_addr()? else {
            unreachable!()
        };
        let udp = UdpSocket::bind(address)?;
        let host = Arc::clone(self);
        thread::Builder::new()
            .name("rpc-discovery".into())
            .spawn(move || {
                let mut packet = [0; 128];
                while let Ok((bytes, SocketAddr::V4(peer))) = udp.recv_from(&mut packet) {
                    if permitted(*peer.ip()) {
                        if let Some(reply) = host.discovery(&packet[..bytes]) {
                            let _ = udp.send_to(reply.as_bytes(), peer);
                        }
                    }
                }
            })?;
        let host = Arc::clone(self);
        thread::Builder::new().name("rpc-listener".into()).spawn(move || {
            let active = Arc::new(AtomicUsize::new(0));
            for conn in tcp.incoming().flatten() {
                let allowed = matches!(conn.peer_addr(), Ok(SocketAddr::V4(addr)) if permitted(*addr.ip()));
                if !allowed || active.load(Ordering::Acquire) >= MAX_SESSIONS {
                    continue;
                }
                active.fetch_add(1, Ordering::AcqRel);
                let slot = Slot(Arc::clone(&active));
                let host = Arc::clone(&host);
                let _ = thread::Builder::new().name("rpc-client".into()).spawn(move || {
                    let _slot = slot;
                    let _ = host.handle(conn);
                });
            }
        })?;
        Ok(address)
    }

    fn handle(&self, conn: TcpStream) -> Result<()> {
        conn.set_read_timeout(Some(Duration::from_secs(8)))?;
        conn.set_write_timeout(Some(Duration::from_secs(8)))?;
        let mut conn = self.tls.accept(conn).map_err(|error| anyhow!("{error}"))?;
        conn.get_ref()
            .set_read_timeout(Some(Duration::from_secs(25)))?;
        conn.get_ref()
            .set_write_timeout(Some(Duration::from_secs(25)))?;
        loop {
            let result = match read_frame(&mut conn) {
                Ok(frame) => serde_json::from_slice::<Map<String, Value>>(&frame)
                    .context("Nieprawidłowe żądanie.")
                    .and_then(|request| self.request(Value::Object(request), &mut conn)),
                Err(error) if error.kind() == io::ErrorKind::InvalidData => Err(error.into()),
                Err(error) => return Err(error.into()),
            };
            if let Err(error) = result {
                let message: String = error.to_string().chars().take(180).collect();
                return send(&mut conn, json!({"ok": false, "error": message}));
            }
        }
    }
}

struct Slot(Arc<AtomicUsize>);

impl Drop for Slot {
    fn drop(&mut self) {
        self.0.fetch_sub(1, Ordering::AcqRel);
    }
}

fn send(output: &mut impl Write, response: Value) -> Result<()> {
    write_frame(output, &serde_json::to_vec(&response)?)?;
    Ok(())
}

fn with_success(response: Value) -> Result<Value> {
    let Value::Object(mut fields) = response else {
        bail!("Nieprawidłowa odpowiedź.")
    };
    fields.insert("ok".into(), Value::Bool(true));
    Ok(Value::Object(fields))
}

fn requested_name(req: &Value) -> Result<&str> {
    valid_filename(req["name"].as_str().context("Nieprawidłowa nazwa pliku.")?)
}

fn valid_filename(name: &str) -> Result<&str> {
    if name.is_empty()
        || name.starts_with('.')
        || name.len() > 220
        || name
            .chars()
            .any(|character| character < ' ' || matches!(character, '/' | '\\'))
    {
        bail!("Nieprawidłowa nazwa pliku.");
    }
    #[cfg(windows)]
    {
        let stem = name.split('.').next().unwrap_or("").trim_end_matches(' ').to_ascii_uppercase();
        let reserved = ["CON", "PRN", "AUX", "NUL", "CONIN$", "CONOUT$"].contains(&stem.as_str())
            || ["COM", "LPT"].iter().any(|prefix| stem.strip_prefix(*prefix).is_some_and(|suffix| matches!(suffix, "0"|"1"|"2"|"3"|"4"|"5"|"6"|"7"|"8"|"9"|"¹"|"²"|"³")));
        if reserved || name.ends_with([' ', '.']) || name.contains([':', '<', '>', '"', '|', '?', '*']) {
            bail!("Nieprawidłowa nazwa pliku Windows.");
        }
    }
    Ok(name)
}

fn publish_file(folder: &Path, mut temporary: NamedTempFile, name: &str) -> Result<String> {
    let (stem, extension) = name.rsplit_once('.').map_or((name, ""), |(stem, ext)| {
        if ext.is_empty() {
            (name, "")
        } else {
            (stem, &name[stem.len()..])
        }
    });
    for index in 0..1000 {
        let candidate = if index == 0 {
            name.into()
        } else {
            format!("{stem} ({index}){extension}")
        };
        let destination = folder.join(&candidate);
        match temporary.persist_noclobber(&destination) {
            Ok(_) => return Ok(candidate),
            Err(error) if error.error.kind() == io::ErrorKind::AlreadyExists => {
                temporary = error.file
            }
            #[cfg(unix)]
            Err(error)
                if matches!(
                    error.error.raw_os_error(),
                    Some(libc::EOPNOTSUPP | libc::ENOSYS | libc::EPERM | libc::EMLINK)
                ) =>
            {
                temporary = error.file;
                match File::create_new(&destination) {
                    Ok(_) => {
                        if let Err(error) = temporary.persist(&destination) {
                            let _ = fs::remove_file(destination);
                            return Err(error.into());
                        }
                        return Ok(candidate);
                    }
                    Err(error) if error.kind() == io::ErrorKind::AlreadyExists => continue,
                    Err(error) => return Err(error.into()),
                }
            }
            Err(error) => return Err(error.into()),
        }
    }
    bail!("Za dużo plików o tej nazwie.")
}

fn constant_eq(a: &str, b: &str) -> bool {
    a.len() == b.len() && memcmp::eq(a.as_bytes(), b.as_bytes())
}

fn hex(bytes: &[u8]) -> String {
    use std::fmt::Write as _;
    let mut out = String::with_capacity(bytes.len() * 2);
    for byte in bytes {
        let _ = write!(out, "{byte:02x}");
    }
    out
}

fn create_identity(crt: &Path, key_file: &Path) -> Result<()> {
    let group = EcGroup::from_curve_name(Nid::X9_62_PRIME256V1)?;
    let key = PKey::from_ec_key(EcKey::generate(&group)?)?;
    let mut name = X509NameBuilder::new()?;
    name.append_entry_by_nid(Nid::COMMONNAME, "RemotePC")?;
    let name = name.build();
    let mut serial = BigNum::new()?;
    serial.rand(128, MsbOption::ONE, false)?;
    let serial = Asn1Integer::from_bn(&serial)?;
    let now = Asn1Time::days_from_now(0)?;
    let expiry = Asn1Time::days_from_now(3650)?;
    let mut builder = X509::builder()?;
    builder.set_version(2)?;
    builder.set_serial_number(&serial)?;
    builder.set_subject_name(&name)?;
    builder.set_issuer_name(&name)?;
    builder.set_not_before(&now)?;
    builder.set_not_after(&expiry)?;
    builder.set_pubkey(&key)?;
    builder.sign(&key, MessageDigest::sha256())?;
    linux::atomic_write(key_file, &key.private_key_to_pem_pkcs8()?)?;
    linux::atomic_write(crt, &builder.build().to_pem()?)
}
