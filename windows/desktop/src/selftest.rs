use anyhow::{bail, Context, Result};
use openssl::ssl::{SslConnector, SslMethod, SslStream, SslVerifyMode};
use openssl::x509::X509;
use remotepc_host::transport::{Commands, Host, Role};
use remotepc_wire::{read_frame, write_frame};
use serde_json::{json, Value};
use std::{io::{Read, Write}, net::{Ipv4Addr, SocketAddrV4, TcpStream, UdpSocket}, sync::Arc, time::Duration};

struct Dummy;
impl Commands for Dummy {
    fn command(&self, _: &str, _: &Value) -> Result<Value> { Ok(json!({})) }
}

fn connect(addr: SocketAddrV4, certificate: &X509) -> Result<SslStream<TcpStream>> {
    let stream = TcpStream::connect_timeout(&addr.into(), Duration::from_secs(3))?;
    stream.set_read_timeout(Some(Duration::from_secs(3)))?;
    stream.set_write_timeout(Some(Duration::from_secs(3)))?;
    let mut tls = SslConnector::builder(SslMethod::tls_client())?;
    tls.set_verify(SslVerifyMode::PEER);
    tls.cert_store_mut().add_cert(certificate.clone())?;
    tls.build().connect("RemotePC",stream).map_err(|e| anyhow::anyhow!("{e}"))
}

fn request(conn: &mut SslStream<TcpStream>, row: Value) -> Result<Value> {
    write_frame(conn,&serde_json::to_vec(&row)?)?;
    Ok(serde_json::from_slice(&read_frame(conn)?)?)
}

pub fn run() -> Result<()> {
    let root = tempfile::tempdir()?;
    let shared = root.path().join("shared");
    let host = Arc::new(Host::new(root.path().join("state"),shared.clone(),Role::Pc,Dummy)?);
    let cert = X509::from_pem(&std::fs::read(root.path().join("state/host.crt"))?)?;
    let code = host.new_code()?;
    let addr = host.listen(SocketAddrV4::new(Ipv4Addr::LOCALHOST,0))?;
    let token = "ab".repeat(32);
    let udp = UdpSocket::bind("127.0.0.1:0")?;
    udp.set_read_timeout(Some(Duration::from_secs(3)))?;
    let nonce = "0123456789abcdef0123456789abcdef";
    udp.send_to(format!("RPC2 {nonce}").as_bytes(),addr)?;
    let mut data = [0;256];
    let (n,_) = udp.recv_from(&mut data)?;
    let proof = std::str::from_utf8(&data[..n])?;
    if !proof.starts_with(&format!("RPC2 {nonce} ")) { bail!("Discovery failed"); }
    let mut rejected = connect(addr, &cert)?;
    if request(&mut rejected,json!({"op":"status","token":token}))?["ok"] != false { bail!("Unauthenticated status accepted"); }
    let mut conn = connect(addr, &cert)?;
    let pair = request(&mut conn,json!({"op":"pair","role":"pc","token":token,"code":code,"device":"CI"}))?;
    if pair["ok"] != true || pair["features"] != 7 { bail!("Pairing failed"); }
    write_frame(&mut conn,&serde_json::to_vec(&json!({"op":"put","token":token,"name":"test.txt","size":5}))?)?;
    conn.write_all(b"hello")?;
    conn.flush()?;
    let put: Value = serde_json::from_slice(&read_frame(&mut conn)?)?;
    if put["ok"] != true || std::fs::read(shared.join("test.txt"))?.as_slice() != b"hello" { bail!("Upload failed"); }
    let result = request(&mut conn,json!({"op":"get","token":token,"name":"test.txt"}))?;
    if result["ok"] != true || result["size"] != 5 { bail!("Download failed"); }
    let mut body = [0;5]; conn.read_exact(&mut body)?;
    if &body != b"hello" { bail!("Incorrect file"); }
    for name in ["../secret","CON.txt","file.txt:stream","COM¹.txt","test."] {
        let mut attempt = connect(addr, &cert)?;
        if request(&mut attempt,json!({"op":"get","token":token,"name":name}))?["ok"] != false { bail!("Unsafe filename accepted: {name}"); }
    }
    host.revoke().context("Revocation")?;
    if request(&mut conn,json!({"op":"status","token":token}))?["ok"] != false { bail!("Revoked token still accepted"); }
    Ok(())
}

#[cfg(test)]
mod tests {
    #[test] fn tls_pair_files_revoke() { super::run().unwrap(); }
}
