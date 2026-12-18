//! Wire conventions shared by RemotePC Linux, Windows and Android peers.

use std::{
    io::{self, Read, Write},
    net::Ipv4Addr,
};

pub const PC_PORT: u16 = 47441;
pub const SERVER_PORT: u16 = 47442;
pub const MAX_HEADER: usize = 128 * 1024;
pub const MAX_BLOCK: u32 = 65_536;
pub const MAX_FILE: u64 = 5_000_000_000;

/// The transport accepts IPv4 LAN, loopback, link-local and shared VPN ranges.
pub fn permitted(address: Ipv4Addr) -> bool {
    let [first, second, ..] = address.octets();
    address.is_private()
        || address.is_link_local()
        || address.is_loopback()
        || (first == 100 && (64..=127).contains(&second))
}

/// Returns the ASCII nonce in an RPC2 discovery datagram.
pub fn discovery_nonce(packet: &[u8]) -> Option<&str> {
    let nonce = packet.strip_prefix(b"RPC2 ")?;
    if nonce.len() != 32
        || !nonce
            .iter()
            .all(|&byte| matches!(byte, b'0'..=b'9' | b'a'..=b'f'))
    {
        return None;
    }
    std::str::from_utf8(nonce).ok()
}

/// Reads a length-prefixed JSON payload. JSON decoding belongs to the caller.
pub fn read_frame(reader: &mut impl Read) -> io::Result<Vec<u8>> {
    let mut payload = Vec::new();
    read_frame_into(reader, &mut payload)?;
    Ok(payload)
}

/// Reuse the receive buffer across requests on a persistent connection.
pub fn read_frame_into(reader: &mut impl Read, payload: &mut Vec<u8>) -> io::Result<()> {
    let size = read_size(reader)? as usize;
    validate_frame_size(size)?;
    payload.resize(size, 0);
    reader.read_exact(payload)?;
    Ok(())
}

/// Writes and flushes a length-prefixed JSON payload.
pub fn write_frame(writer: &mut impl Write, payload: &[u8]) -> io::Result<()> {
    validate_frame_size(payload.len())?;
    let header = (payload.len() as u32).to_be_bytes();
    // Common input/status messages fit in a single TLS write; large frames do not need a copy.
    if payload.len() <= 4092 {
        let mut frame = [0u8; 4096];
        frame[..4].copy_from_slice(&header);
        frame[4..4 + payload.len()].copy_from_slice(payload);
        writer.write_all(&frame[..4 + payload.len()])?;
    } else {
        writer.write_all(&header)?;
        writer.write_all(payload)?;
    }
    writer.flush()
}

/// Copies a declared file body, leaving any subsequent frame in the reader.
pub fn copy_file(reader: &mut impl Read, writer: &mut impl Write, size: u64) -> io::Result<()> {
    if size > MAX_FILE {
        return Err(invalid_data("Limit transferu to 5 GB."));
    }
    let mut buffer = vec![0; MAX_BLOCK as usize];
    copy_exact(reader, writer, size, &mut buffer)
}

/// Copies a putStream body. Each chunk has a big-endian size and zero ends the file.
pub fn copy_chunked(reader: &mut impl Read, writer: &mut impl Write) -> io::Result<u64> {
    let mut total = 0;
    let mut buffer = vec![0; MAX_BLOCK as usize];
    loop {
        let size = read_size(reader)?;
        if size == 0 {
            return Ok(total);
        }
        total += u64::from(size);
        if size > MAX_BLOCK || total > MAX_FILE {
            return Err(invalid_data("Limit transferu to 5 GB."));
        }
        copy_exact(reader, writer, u64::from(size), &mut buffer)?;
    }
}

fn read_size(reader: &mut impl Read) -> io::Result<u32> {
    let mut bytes = [0; 4];
    reader.read_exact(&mut bytes)?;
    Ok(u32::from_be_bytes(bytes))
}

fn validate_frame_size(size: usize) -> io::Result<()> {
    if size == 0 || size > MAX_HEADER {
        return Err(invalid_data("Nieprawidłowy nagłówek."));
    }
    Ok(())
}

fn copy_exact(reader: &mut impl Read, writer: &mut impl Write, mut size: u64, buffer: &mut [u8]) -> io::Result<()> {
    while size > 0 {
        let wanted = size.min(buffer.len() as u64) as usize;
        let count = match reader.read(&mut buffer[..wanted]) {
            Err(error) if error.kind() == io::ErrorKind::Interrupted => continue,
            result => result?,
        };
        if count == 0 {
            return Err(io::Error::new(io::ErrorKind::UnexpectedEof, "Transfer przerwany."));
        }
        writer.write_all(&buffer[..count])?;
        size -= count as u64;
    }
    Ok(())
}

fn invalid_data(message: &'static str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, message)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn framing_matches_the_legacy_protocol() {
        let expected = b"\0\0\0\x0f{\"op\":\"status\"}";
        let mut frame = Vec::new();
        write_frame(&mut frame, br#"{"op":"status"}"#).unwrap();
        assert_eq!(frame.as_slice(), expected);
        let mut source = expected.as_slice();
        assert_eq!(read_frame(&mut source).unwrap(), br#"{"op":"status"}"#);
    }

    #[test]
    fn small_frame_is_one_write_and_buffers_are_reusable() {
        #[derive(Default)]
        struct Writer { bytes: Vec<u8>, writes: usize }
        impl Write for Writer {
            fn write(&mut self, data: &[u8]) -> io::Result<usize> {
                self.writes += 1;
                self.bytes.extend_from_slice(data);
                Ok(data.len())
            }
            fn flush(&mut self) -> io::Result<()> { Ok(()) }
        }
        let mut output = Writer::default();
        write_frame(&mut output, b"{\"op\":\"status\"}").unwrap();
        assert_eq!(output.writes, 1);
        write_frame(&mut output, b"{}").unwrap();
        let mut input = output.bytes.as_slice();
        let mut buffer = Vec::new();
        read_frame_into(&mut input, &mut buffer).unwrap();
        let capacity = buffer.capacity();
        read_frame_into(&mut input, &mut buffer).unwrap();
        assert_eq!(buffer, b"{}");
        assert_eq!(buffer.capacity(), capacity);
    }

    #[test]
    fn handles_a_frame_split_across_reads() {
        let mut wire = b"\0\0"
            .as_slice()
            .chain(b"\0\x02{".as_slice())
            .chain(b"}".as_slice());
        assert_eq!(read_frame(&mut wire).unwrap(), b"{}");
    }

    #[test]
    fn rejects_invalid_and_truncated_frames() {
        for size in [0, MAX_HEADER as u32 + 1] {
            let bytes = size.to_be_bytes();
            assert_eq!(
                read_frame(&mut bytes.as_slice()).unwrap_err().kind(),
                io::ErrorKind::InvalidData
            );
        }
        let mut truncated = b"\0\0\0\x02{".as_slice();
        assert_eq!(
            read_frame(&mut truncated).unwrap_err().kind(),
            io::ErrorKind::UnexpectedEof
        );
    }

    #[test]
    fn file_reads_stop_before_the_next_message() {
        let mut input = b"\0\0\0\x03abc\0\0\0\x02de\0\0\0\0next".as_slice();
        let mut output = Vec::new();
        assert_eq!(copy_chunked(&mut input, &mut output).unwrap(), 5);
        assert_eq!(output, b"abcde");
        let mut fixed = Vec::new();
        copy_file(&mut input, &mut fixed, 2).unwrap();
        assert_eq!(fixed, b"ne");
        assert_eq!(input, b"xt");
    }

    #[test]
    fn rejects_oversized_or_truncated_bodies() {
        let mut output = Vec::new();
        let bytes = (MAX_BLOCK + 1).to_be_bytes();
        assert_eq!(
            copy_chunked(&mut bytes.as_slice(), &mut output).unwrap_err().kind(),
            io::ErrorKind::InvalidData
        );
        let mut truncated = b"\0\0\0\x03ab".as_slice();
        assert_eq!(
            copy_chunked(&mut truncated, &mut output).unwrap_err().kind(),
            io::ErrorKind::UnexpectedEof
        );
        assert_eq!(
            copy_file(&mut truncated, &mut output, MAX_FILE + 1).unwrap_err().kind(),
            io::ErrorKind::InvalidData
        );
    }

    #[test]
    fn validates_discovery_format() {
        let nonce = "0123456789abcdef0123456789abcdef";
        assert_eq!(discovery_nonce(format!("RPC2 {nonce}").as_bytes()), Some(nonce));
        assert!(discovery_nonce(format!("RPC2 {nonce}\n").as_bytes()).is_none());
        assert!(discovery_nonce(format!("RPC2 {}", nonce.to_uppercase()).as_bytes()).is_none());
        assert!(discovery_nonce(format!("RPC1 {nonce}").as_bytes()).is_none());
    }

    #[test]
    fn matches_ipv4_network_boundaries() {
        for address in [
            "10.0.0.1",
            "172.16.0.0",
            "172.31.255.255",
            "192.168.1.1",
            "169.254.0.1",
            "127.0.0.1",
            "100.64.0.0",
            "100.127.255.255",
        ] {
            assert!(permitted(address.parse().unwrap()), "{address}");
        }
        for address in [
            "8.8.8.8",
            "172.15.255.255",
            "172.32.0.0",
            "100.63.255.255",
            "100.128.0.0",
            "255.255.255.255",
        ] {
            assert!(!permitted(address.parse().unwrap()), "{address}");
        }
    }
}
