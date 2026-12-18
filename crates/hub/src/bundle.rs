//! Backup bundle: one file with the account list, the database (history, people,
//! groups, settings) and, in a full export only, the logins and the secrets of
//! the database (password hashes, webhook addresses, the mail password).
//!
//! ```text
//! "aiscouter-backup" | version u8 | kind u8 | kind-specific header | body
//! kind 0 (no logins):  body = content | SHA-256 of everything before it
//! kind 1 (encrypted):  header = argon2 m,t,p (u32 BE) | salt 16 | nonce 19
//!                      body = content in 64 KiB chunks, each sealed
//! content = manifest length u32 BE | manifest JSON | database | credentials
//! ```
//!
//! Encryption uses only published constructions from the RustCrypto crates:
//! Argon2id for the key, XChaCha20-Poly1305 in the STREAM construction
//! (`aead-stream`, 32-bit counter and last-block flag) for the chunks. The
//! whole header is associated data of every chunk. A changed, reordered,
//! missing or added chunk fails authentication, and so does a cut-off file.

use aead_stream::{aead::Payload, DecryptorBE32, EncryptorBE32};
use argon2::{Algorithm, Argon2, Params, Version};
use chacha20poly1305::{KeyInit, XChaCha20Poly1305};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::BTreeMap;
use std::io::{self, Read, Write};
use zeroize::Zeroizing;

const MAGIC: &[u8; 16] = b"aiscouter-backup";
const VERSION: u8 = 1;
const KIND_PLAIN: u8 = 0;
const KIND_SEALED: u8 = 1;
/// Version of the content (manifest and what follows it). 2 = with people,
/// groups, settings and the audit log; 3 = with group managers and the groups
/// team accounts belong to. 1 and 2 are still read.
pub const FORMAT: u32 = 3;
const CHUNK: usize = 64 * 1024;
const TAG: usize = 16;
/// Argon2id cost: 64 MiB, 3 passes, 4 lanes (RFC 9106, second recommendation).
const COST: (u32, u32, u32) = (64 * 1024, 3, 4);
const MAX_MANIFEST: usize = 8 * 1024 * 1024;
pub const MIN_PASSPHRASE: usize = 12;

pub const WRONG_PASSPHRASE: &str = "wrong passphrase, or the file is damaged";
const DAMAGED: &str = "the backup is damaged, incomplete or was changed";

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Blob {
    pub len: u64,
    pub sha256: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Credential {
    #[serde(flatten)]
    pub blob: Blob,
    /// Modification time of the file (unix seconds).
    pub modified: i64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AccountEntry {
    pub account_id: String,
    pub provider: String,
    pub label: Option<String>,
    pub enabled: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub credential: Option<Credential>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Manifest {
    pub format: u32,
    pub app_version: String,
    pub created_at: String,
    /// Whether this is a full export (logins included).
    pub credentials: bool,
    /// Non-secret settings of the exporting installation, for information.
    #[serde(default)]
    pub settings: BTreeMap<String, String>,
    pub accounts: Vec<AccountEntry>,
    pub database: Blob,
}

fn bad(msg: impl Into<String>) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, msg.into())
}

pub fn hex_sha256(data: &[u8]) -> String {
    crate::hex(&crate::sha256(data))
}

/// Length and hash of everything `r` yields.
pub fn measure(r: &mut impl Read) -> io::Result<Blob> {
    let mut h = Sha256::new();
    let mut buf = vec![0u8; CHUNK];
    let mut len = 0u64;
    loop {
        let n = r.read(&mut buf)?;
        if n == 0 {
            return Ok(Blob { len, sha256: crate::hex(&h.finalize()) });
        }
        h.update(&buf[..n]);
        len += n as u64;
    }
}

fn derive_key(passphrase: &str, salt: &[u8], (m, t, p): (u32, u32, u32)) -> io::Result<Zeroizing<[u8; 32]>> {
    let params = Params::new(m, t, p, Some(32)).map_err(|_| bad(DAMAGED))?;
    let mut key = Zeroizing::new([0u8; 32]);
    Argon2::new(Algorithm::Argon2id, Version::V0x13, params)
        .hash_password_into(passphrase.as_bytes(), salt, key.as_mut())
        .map_err(|_| bad("cannot derive the key from the passphrase"))?;
    Ok(key)
}

fn os_random<const N: usize>() -> io::Result<[u8; N]> {
    let mut b = [0u8; N];
    std::fs::File::open("/dev/urandom")?.read_exact(&mut b)?;
    Ok(b)
}

// ---- writing ---------------------------------------------------------------

enum Seal {
    Plain(Sha256),
    Sealed { enc: EncryptorBE32<XChaCha20Poly1305>, aad: Vec<u8> },
}

/// Writes the container; [`finish`](Writer::finish) must be called, a file
/// without it does not open.
pub struct Writer<W: Write> {
    out: W,
    seal: Seal,
    buf: Zeroizing<Vec<u8>>,
}

impl<W: Write> Writer<W> {
    /// With a passphrase the content is encrypted.
    pub fn new(mut out: W, passphrase: Option<&str>) -> io::Result<Self> {
        let mut head = MAGIC.to_vec();
        head.push(VERSION);
        let seal = match passphrase {
            None => {
                head.push(KIND_PLAIN);
                Seal::Plain(Sha256::new_with_prefix(&head))
            }
            Some(p) => {
                head.push(KIND_SEALED);
                for v in [COST.0, COST.1, COST.2] {
                    head.extend_from_slice(&v.to_be_bytes());
                }
                let salt = os_random::<16>()?;
                let nonce = os_random::<19>()?;
                head.extend_from_slice(&salt);
                head.extend_from_slice(&nonce);
                let key = derive_key(p, &salt, COST)?;
                let aead = XChaCha20Poly1305::new((&*key).into());
                Seal::Sealed { enc: EncryptorBE32::from_aead(aead, (&nonce).into()), aad: head.clone() }
            }
        };
        out.write_all(&head)?;
        Ok(Writer { out, seal, buf: Zeroizing::new(Vec::with_capacity(CHUNK)) })
    }

    pub fn finish(mut self) -> io::Result<W> {
        match self.seal {
            Seal::Plain(h) => self.out.write_all(&h.finalize())?,
            Seal::Sealed { enc, aad } => {
                let c = enc.encrypt_last(Payload { msg: &self.buf, aad: &aad }).map_err(|_| bad("encryption failed"))?;
                self.out.write_all(&c)?;
            }
        }
        self.out.flush()?;
        Ok(self.out)
    }
}

impl<W: Write> Write for Writer<W> {
    fn write(&mut self, data: &[u8]) -> io::Result<usize> {
        match &mut self.seal {
            Seal::Plain(h) => {
                h.update(data);
                self.out.write_all(data)?;
                Ok(data.len())
            }
            Seal::Sealed { enc, aad } => {
                // A full buffer is sealed only when more data follows: the
                // final chunk goes out in `finish` with the last-block flag.
                if self.buf.len() == CHUNK {
                    let c = enc.encrypt_next(Payload { msg: &self.buf, aad }).map_err(|_| bad("the backup is too large"))?;
                    self.out.write_all(&c)?;
                    self.buf.clear();
                }
                let n = data.len().min(CHUNK - self.buf.len());
                self.buf.extend_from_slice(&data[..n]);
                Ok(n)
            }
        }
    }

    fn flush(&mut self) -> io::Result<()> {
        self.out.flush()
    }
}

/// Write the manifest, then the caller writes the blobs it lists, in order.
pub fn write_manifest(w: &mut impl Write, m: &Manifest) -> io::Result<()> {
    let j = serde_json::to_vec(m).map_err(io::Error::other)?;
    if j.len() > MAX_MANIFEST {
        return Err(bad("too many accounts for one backup"));
    }
    w.write_all(&(j.len() as u32).to_be_bytes())?;
    w.write_all(&j)
}

// ---- reading ---------------------------------------------------------------

/// Read up to `n` bytes (fewer only at the end of the input).
fn read_up_to(r: &mut impl Read, n: usize) -> io::Result<Vec<u8>> {
    let mut v = Vec::with_capacity(n);
    r.take(n as u64).read_to_end(&mut v)?;
    Ok(v)
}

struct Open {
    /// `None` after the last chunk.
    dec: Option<DecryptorBE32<XChaCha20Poly1305>>,
    aad: Vec<u8>,
    /// Ciphertext read ahead, to know which chunk is the last one.
    next: Vec<u8>,
    first: bool,
}

/// Plain content: everything but the trailing hash is passed on.
struct Check {
    hash: Option<Sha256>,
    tail: Vec<u8>,
}

enum Unseal {
    Plain(Check),
    Sealed(Open),
}

/// Yields the content. An end of file without error means every byte was
/// authenticated (or, for a plain file, matched its checksum).
pub struct Reader<R: Read> {
    input: R,
    unseal: Unseal,
    buf: Zeroizing<Vec<u8>>,
    pos: usize,
}

/// The fixed start of a file, read before asking for a passphrase.
pub struct Header {
    raw: Vec<u8>,
    pub encrypted: bool,
}

pub fn read_header(input: &mut impl Read) -> io::Result<Header> {
    let mut raw = read_up_to(input, 18)?;
    if raw.len() < 18 || &raw[..16] != MAGIC {
        return Err(bad("this is not an aiscouter backup"));
    }
    if raw[16] != VERSION {
        return Err(bad("the backup was made by a newer version of aiscouter; update this installation first"));
    }
    let encrypted = match raw[17] {
        KIND_PLAIN => false,
        KIND_SEALED => true,
        _ => return Err(bad(DAMAGED)),
    };
    if encrypted {
        raw.extend(read_up_to(input, 12 + 16 + 19)?);
        if raw.len() != 18 + 47 {
            return Err(bad(DAMAGED));
        }
    }
    Ok(Header { raw, encrypted })
}

impl<R: Read> Reader<R> {
    pub fn new(mut input: R, head: Header, passphrase: &str) -> io::Result<Self> {
        let unseal = if head.encrypted {
            let h = &head.raw[18..];
            let num = |i: usize| u32::from_be_bytes([h[i], h[i + 1], h[i + 2], h[i + 3]]);
            let cost = (num(0), num(4), num(8));
            // Bounds, so that a crafted file cannot exhaust memory or time.
            if !(8 * 1024..=256 * 1024).contains(&cost.0) || !(1..=10).contains(&cost.1) || !(1..=8).contains(&cost.2) {
                return Err(bad(DAMAGED));
            }
            let nonce: [u8; 19] = h[28..47].try_into().map_err(|_| bad(DAMAGED))?;
            let key = derive_key(passphrase, &h[12..28], cost)?;
            let aead = XChaCha20Poly1305::new((&*key).into());
            let next = read_up_to(&mut input, CHUNK + TAG)?;
            Unseal::Sealed(Open { dec: Some(DecryptorBE32::from_aead(aead, (&nonce).into())), aad: head.raw, next, first: true })
        } else {
            Unseal::Plain(Check { hash: Some(Sha256::new_with_prefix(&head.raw)), tail: Vec::new() })
        };
        Ok(Reader { input, unseal, buf: Zeroizing::new(Vec::new()), pos: 0 })
    }

    /// Whether the content was encrypted (and so is authenticated).
    pub fn encrypted(&self) -> bool {
        matches!(self.unseal, Unseal::Sealed(_))
    }

    /// Load the next piece of content; empty = the end, checked.
    fn fill(&mut self) -> io::Result<()> {
        self.pos = 0;
        self.buf.clear();
        match &mut self.unseal {
            Unseal::Plain(c) => {
                let Some(mut hash) = c.hash.take() else { return Ok(()) };
                let mut data = std::mem::take(&mut c.tail);
                data.extend(read_up_to(&mut self.input, CHUNK)?);
                let got = data.len();
                if got < 32 {
                    return Err(bad(DAMAGED));
                }
                c.tail = data.split_off(got - 32);
                hash.update(&data);
                if data.is_empty() {
                    if hash.finalize().as_slice() != c.tail {
                        return Err(bad(DAMAGED));
                    }
                } else {
                    c.hash = Some(hash);
                    self.buf = Zeroizing::new(data);
                }
            }
            Unseal::Sealed(o) => {
                let Some(mut dec) = o.dec.take() else { return Ok(()) };
                let cur = std::mem::take(&mut o.next);
                o.next = read_up_to(&mut self.input, CHUNK + TAG)?;
                let payload = Payload { msg: &cur, aad: &o.aad };
                let plain = if o.next.is_empty() {
                    dec.decrypt_last(payload)
                } else {
                    dec.decrypt_next(payload).inspect(|_| o.dec = Some(dec))
                };
                let first = std::mem::replace(&mut o.first, false);
                self.buf = Zeroizing::new(plain.map_err(|_| bad(if first { WRONG_PASSPHRASE } else { DAMAGED }))?);
            }
        }
        Ok(())
    }

    /// Read exactly one blob and check it against its manifest entry.
    pub fn blob(&mut self, b: &Blob, out: &mut impl Write) -> io::Result<()> {
        let mut h = Sha256::new();
        let mut left = b.len;
        let mut buf = Zeroizing::new(vec![0u8; CHUNK]);
        while left > 0 {
            let want = left.min(CHUNK as u64) as usize;
            let n = self.read(&mut buf[..want])?;
            if n == 0 {
                return Err(bad(DAMAGED));
            }
            h.update(&buf[..n]);
            out.write_all(&buf[..n])?;
            left -= n as u64;
        }
        if crate::hex(&h.finalize()) != b.sha256 {
            return Err(bad(DAMAGED));
        }
        Ok(())
    }

    pub fn manifest(&mut self) -> io::Result<Manifest> {
        let mut n = [0u8; 4];
        self.exact(&mut n)?;
        let n = u32::from_be_bytes(n) as usize;
        if n > MAX_MANIFEST {
            return Err(bad(DAMAGED));
        }
        let mut j = vec![0u8; n];
        self.exact(&mut j)?;
        #[derive(Deserialize)]
        struct Probe {
            format: u32,
        }
        let p: Probe = serde_json::from_slice(&j).map_err(|_| bad(DAMAGED))?;
        if !(1..=FORMAT).contains(&p.format) {
            return Err(bad("the backup was made by a newer version of aiscouter; update this installation first"));
        }
        serde_json::from_slice(&j).map_err(|_| bad(DAMAGED))
    }

    fn exact(&mut self, b: &mut [u8]) -> io::Result<()> {
        self.read_exact(b).map_err(|e| if e.kind() == io::ErrorKind::UnexpectedEof { bad(DAMAGED) } else { e })
    }

    /// Nothing may follow the last blob; this also checks the end of the file.
    pub fn end(mut self) -> io::Result<()> {
        match self.read(&mut [0u8; 1])? {
            0 => Ok(()),
            _ => Err(bad(DAMAGED)),
        }
    }
}

impl<R: Read> Read for Reader<R> {
    fn read(&mut self, out: &mut [u8]) -> io::Result<usize> {
        if out.is_empty() {
            return Ok(0);
        }
        if self.pos == self.buf.len() {
            self.fill()?;
        }
        let n = out.len().min(self.buf.len() - self.pos);
        out[..n].copy_from_slice(&self.buf[self.pos..self.pos + n]);
        self.pos += n;
        Ok(n)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const PW: &str = "correct horse battery";

    fn seal(data: &[u8], pw: Option<&str>) -> Vec<u8> {
        let mut w = Writer::new(Vec::new(), pw).unwrap();
        w.write_all(data).unwrap();
        w.finish().unwrap()
    }

    fn open(mut file: &[u8], pw: &str) -> io::Result<Vec<u8>> {
        let h = read_header(&mut file)?;
        let mut v = Vec::new();
        Reader::new(file, h, pw)?.read_to_end(&mut v)?;
        Ok(v)
    }

    fn sample(n: usize) -> Vec<u8> {
        (0..n).map(|i| (i * 7 % 251) as u8).collect()
    }

    #[test]
    fn round_trip_at_chunk_borders() {
        for n in [0, 1, CHUNK - 1, CHUNK, CHUNK + 1, 2 * CHUNK, 3 * CHUNK + 5] {
            let d = sample(n);
            assert!(open(&seal(&d, Some(PW)), PW).unwrap() == d, "sealed {n}");
            assert!(open(&seal(&d, None), "").unwrap() == d, "plain {n}");
        }
        assert_ne!(seal(b"x", Some(PW)), seal(b"x", Some(PW)), "fresh salt and nonce");
        assert!(!seal(b"needle-in-the-hay", Some(PW)).windows(6).any(|w| w == b"needle"));
    }

    #[test]
    fn wrong_passphrase_has_its_own_message() {
        let f = seal(&sample(10), Some(PW));
        assert_eq!(open(&f, "correct horse batterx").unwrap_err().to_string(), WRONG_PASSPHRASE);
        assert_eq!(open(&f, "").unwrap_err().to_string(), WRONG_PASSPHRASE);
    }

    #[test]
    fn tampered_truncated_reordered_and_extended_files_are_refused() {
        let d = sample(3 * CHUNK + 100);
        let f = seal(&d, Some(PW));
        let head = 18 + 47;
        let c = CHUNK + TAG;
        // One flipped bit anywhere: the (bounded) header, the first, a middle and the last chunk.
        for pos in [20, 33, 50, head, head + c + 10, f.len() - 1] {
            let mut t = f.clone();
            t[pos] ^= 1;
            assert!(open(&t, PW).is_err(), "bit at {pos}");
        }
        // Cut off: inside a chunk, exactly between chunks, after the header, within the header.
        for len in [f.len() - 1, head + 2 * c, head + c, head, head - 1, 18, 17, 0] {
            assert!(open(&f[..len], PW).is_err(), "cut at {len}");
        }
        let mut swapped = f[..head].to_vec();
        swapped.extend_from_slice(&f[head + c..head + 2 * c]);
        swapped.extend_from_slice(&f[head..head + c]);
        swapped.extend_from_slice(&f[head + 2 * c..]);
        assert!(open(&swapped, PW).is_err(), "chunks swapped");
        let mut longer = f.clone();
        longer.extend_from_slice(b"more");
        assert!(open(&longer, PW).is_err(), "data appended");
        // Plain files detect damage through their checksum.
        let p = seal(&d, None);
        for cut in [1, 32, 33, CHUNK] {
            assert!(open(&p[..p.len() - cut], "").is_err(), "plain cut by {cut}");
        }
        let mut t = p.clone();
        t[CHUNK] ^= 1;
        assert!(open(&t, "").is_err());
        // Claiming an encrypted file is plain (or the reverse) does not help.
        let mut t = f.clone();
        t[17] = KIND_PLAIN;
        assert!(open(&t, "").is_err());
        assert!(open(b"not a backup at all, sorry", PW).unwrap_err().to_string().contains("not an aiscouter backup"));
        let mut t = f;
        t[16] = 9;
        assert!(open(&t, PW).unwrap_err().to_string().contains("newer version"));
    }

    #[test]
    fn crafted_cost_parameters_are_bounded() {
        let mut f = seal(b"x", Some(PW));
        f[18..22].copy_from_slice(&u32::MAX.to_be_bytes());
        let t = std::time::Instant::now();
        assert!(open(&f, PW).is_err());
        assert!(t.elapsed().as_secs() < 2);
    }

    #[test]
    fn manifest_and_blobs() {
        let db = sample(CHUNK + 7);
        let m = Manifest {
            format: FORMAT,
            app_version: "x".into(),
            created_at: "now".into(),
            credentials: true,
            settings: BTreeMap::new(),
            accounts: vec![],
            database: measure(&mut &db[..]).unwrap(),
        };
        let mut w = Writer::new(Vec::new(), Some(PW)).unwrap();
        write_manifest(&mut w, &m).unwrap();
        w.write_all(&db).unwrap();
        let f = w.finish().unwrap();
        let open = || {
            let mut s = &f[..];
            let h = read_header(&mut s).unwrap();
            Reader::new(s, h, PW).unwrap()
        };
        let mut r = open();
        assert_eq!(r.manifest().unwrap(), m);
        let mut out = Vec::new();
        r.blob(&m.database, &mut out).unwrap();
        assert!(out == db);
        r.end().unwrap();
        // Content that does not match the manifest, or that is left over.
        let mut r = open();
        r.manifest().unwrap();
        let wrong = Blob { sha256: "0".repeat(64), ..m.database.clone() };
        assert!(r.blob(&wrong, &mut io::sink()).is_err());
        let mut r = open();
        r.manifest().unwrap();
        assert!(r.end().is_err());
    }
}
