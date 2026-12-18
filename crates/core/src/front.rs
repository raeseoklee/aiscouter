//! What `aiscouter-front` tells the hub at the start of every connection: the
//! PROXY protocol, version 2, with the address of the real client and a shared
//! secret in a field of its own. The sender's address proves nothing (with
//! Docker Desktop all clients share one), the secret does.

use std::net::{IpAddr, Ipv6Addr, SocketAddr};

const SIGNATURE: [u8; 12] = *b"\r\n\r\n\0\r\nQUIT\n";
/// No HTTP request and no TLS handshake begins with it.
pub const FIRST_BYTE: u8 = SIGNATURE[0];
/// Signature, version and command, family, length of the rest.
pub const HEAD: usize = 16;
/// Type of the field with the secret, from the range for own use.
const SECRET: u8 = 0xE0;
const MAX_REST: usize = 1024;
pub const MAX_SECRET: usize = 512;

fn v6(ip: IpAddr) -> Ipv6Addr {
    match ip {
        IpAddr::V4(a) => a.to_ipv6_mapped(),
        IpAddr::V6(a) => a,
    }
}

/// An IPv4 address that was written as an IPv6 one is an IPv4 address.
pub fn plain(ip: IpAddr) -> IpAddr {
    match ip {
        IpAddr::V6(a) => a.to_ipv4_mapped().map_or(ip, IpAddr::V4),
        v4 => v4,
    }
}

/// `secret` has at most [`MAX_SECRET`] bytes.
pub fn header(client: SocketAddr, to: SocketAddr, secret: &str) -> Vec<u8> {
    let secret = &secret.as_bytes()[..secret.len().min(MAX_SECRET)];
    let mut rest = Vec::with_capacity(64 + secret.len());
    let family = match (plain(client.ip()), plain(to.ip())) {
        (IpAddr::V4(a), IpAddr::V4(b)) => {
            rest.extend(a.octets());
            rest.extend(b.octets());
            0x11
        }
        (a, b) => {
            rest.extend(v6(a).octets());
            rest.extend(v6(b).octets());
            0x21
        }
    };
    rest.extend(client.port().to_be_bytes());
    rest.extend(to.port().to_be_bytes());
    rest.push(SECRET);
    rest.extend((secret.len() as u16).to_be_bytes());
    rest.extend(secret);
    let mut out = SIGNATURE.to_vec();
    out.extend([0x21, family]);
    out.extend((rest.len() as u16).to_be_bytes());
    out.extend(rest);
    out
}

/// Length of what follows the first [`HEAD`] bytes.
pub fn rest_len(head: &[u8; HEAD]) -> Option<usize> {
    let n = u16::from_be_bytes([head[14], head[15]]) as usize;
    (head[..12] == SIGNATURE && head[12] == 0x21 && n <= MAX_REST).then_some(n)
}

fn same(a: &[u8], b: &[u8]) -> bool {
    a.len() == b.len() && a.iter().zip(b).fold(0, |d, (x, y)| d | (x ^ y)) == 0
}

/// The client, if the header is whole and carries `secret`.
pub fn client(head: &[u8; HEAD], rest: &[u8], secret: &str) -> Option<SocketAddr> {
    if rest_len(head) != Some(rest.len()) || secret.is_empty() {
        return None;
    }
    let (n, ip): (usize, IpAddr) = match head[13] {
        0x11 => (4, <[u8; 4]>::try_from(rest.get(..4)?).ok()?.into()),
        0x21 => (16, <[u8; 16]>::try_from(rest.get(..16)?).ok()?.into()),
        _ => return None,
    };
    let port = u16::from_be_bytes(rest.get(2 * n..2 * n + 2)?.try_into().ok()?);
    let mut fields = rest.get(2 * n + 4..)?;
    let mut known = false;
    while !fields.is_empty() {
        let len = u16::from_be_bytes(fields.get(1..3)?.try_into().ok()?) as usize;
        let v = fields.get(3..3 + len)?;
        known |= fields[0] == SECRET && same(v, secret.as_bytes());
        fields = &fields[3 + len..];
    }
    known.then(|| SocketAddr::new(plain(ip), port))
}

#[cfg(test)]
mod tests {
    use super::*;

    const KEY: &str = "0123456789abcdef";

    fn read(b: &[u8], secret: &str) -> Option<SocketAddr> {
        let head: &[u8; HEAD] = b.get(..HEAD)?.try_into().unwrap();
        client(head, &b[HEAD..], secret)
    }

    #[test]
    fn there_and_back() {
        let a = |s: &str| s.parse::<SocketAddr>().unwrap();
        for (from, to, want) in [
            ("192.0.2.7:5000", "192.0.2.2:8080", "192.0.2.7:5000"),
            ("[2001:db8::7]:5000", "[2001:db8::2]:8080", "[2001:db8::7]:5000"),
            ("[::ffff:192.0.2.7]:5000", "[::ffff:192.0.2.2]:8080", "192.0.2.7:5000"),
            ("192.0.2.7:5000", "[2001:db8::2]:8080", "192.0.2.7:5000"),
        ] {
            let b = header(a(from), a(to), KEY);
            assert_eq!(read(&b, KEY), Some(a(want)), "{from}");
            assert_eq!(b[0], FIRST_BYTE);
            for other in ["", "0123456789abcdeF", "0123456789abcde", "0123456789abcdef0"] {
                assert_eq!(read(&b, other), None, "{other}");
            }
            // Cut off anywhere, or changed in the fixed part: nothing.
            for n in 0..b.len() {
                assert_eq!(read(&b[..n], KEY), None);
            }
            for i in 0..HEAD {
                let mut c = b.clone();
                c[i] ^= 0x40;
                assert_eq!(read(&c, KEY), None, "byte {i}");
            }
        }
    }

    #[test]
    fn a_header_without_the_secret_says_nothing() {
        // What any other PROXY protocol sender would write.
        let mut b = header("192.0.2.1:1".parse().unwrap(), "192.0.2.2:2".parse().unwrap(), "");
        assert_eq!(read(&b, ""), None);
        b.truncate(HEAD + 12);
        b[15] = 12;
        assert_eq!(read(&b, KEY), None);
        // "Local" connections carry no client.
        b[12] = 0x20;
        assert_eq!(read(&b, KEY), None);
    }
}
