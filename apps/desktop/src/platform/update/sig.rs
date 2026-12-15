//! The update's signature (decision K35): every installer the app runs is
//! signed with Zrzur's own Ed25519 key, in the minisign format, and the app
//! refuses any installer whose signature does not check out.
//!
//! - The trusted keys are built in (`apps/desktop/keys/*.pub`, [`TRUSTED_KEYS`]);
//!   more than one may be listed while a key is being replaced.
//! - Only prehashed signatures (`ED`: Ed25519 over the file's BLAKE2b-512, the
//!   minisign default) are accepted, so the file is hashed while it downloads.
//! - The trusted comment (itself signed) must name the version the feed
//!   announced (`version=<v>`), so an older signed installer cannot be passed
//!   off as a newer one.
//!
//! Signing: `tools/zrzur-sign` (or `minisign -S -t "zrzur-update version=<v> file=<name>"`).
//! No GPUI here: the tests run without the app.

/// The public keys an installer may be signed with (minisign `.pub` files).
/// To replace the key: add the new one here, ship a release signed with the
/// old one, then sign with the new one and drop the old one later.
pub const TRUSTED_KEYS: &[&str] = &[include_str!("../../../keys/update.pub")];

/// Why an update was refused
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SigError {
    /// The feed gave no signature
    Missing,
    /// Not a minisign signature (or not a prehashed Ed25519 one)
    Malformed,
    /// Signed with a key the app does not trust
    UnknownKey,
    /// The signature does not match the file, or the comment was changed
    Bad,
    /// Good signature, but for another version
    WrongVersion,
}

impl std::fmt::Display for SigError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            SigError::Missing => "no signature",
            SigError::Malformed => "signature unreadable",
            SigError::UnknownKey => "signed with an unknown key",
            SigError::Bad => "signature does not match",
            SigError::WrongVersion => "signature is for another version",
        })
    }
}

impl std::error::Error for SigError {}

/// The file's BLAKE2b-512, fed while it downloads
#[derive(Clone)]
pub struct Prehash(Blake2b);

impl Prehash {
    pub fn new() -> Self {
        Prehash(Blake2b::new())
    }
    pub fn update(&mut self, data: &[u8]) {
        self.0.update(data);
    }
    pub fn finish(self) -> [u8; 64] {
        self.0.finalize()
    }
}

impl Default for Prehash {
    fn default() -> Self {
        Self::new()
    }
}

/// Checks a signature (the `.minisig` text, or that text in base64 as the
/// Tauri feed carries it) against the file's prehash, the given keys and the
/// announced version.
pub fn verify(prehash: &[u8; 64], signature: Option<&str>, keys: &[&str], version: &str) -> Result<(), SigError> {
    let signature = signature.map(str::trim).filter(|s| !s.is_empty()).ok_or(SigError::Missing)?;
    let text = if signature.contains('\n') {
        signature.to_owned()
    } else {
        String::from_utf8(b64(signature).ok_or(SigError::Malformed)?).map_err(|_| SigError::Malformed)?
    };
    let sig = parse_signature(&text)?;
    let key = keys
        .iter()
        .filter_map(|k| parse_public_key(k))
        .find(|(id, _)| *id == sig.key_id)
        .map(|(_, pk)| pk)
        .ok_or(SigError::UnknownKey)?;
    if !ed25519_ok(&key, prehash, &sig.sig) {
        return Err(SigError::Bad);
    }
    let mut global = sig.sig.to_vec();
    global.extend_from_slice(sig.trusted_comment.as_bytes());
    if !ed25519_ok(&key, &global, &sig.global) {
        return Err(SigError::Bad);
    }
    let want = format!("version={}", version.trim().trim_start_matches('v'));
    if !sig.trusted_comment.split(' ').any(|t| t == want) {
        return Err(SigError::WrongVersion);
    }
    Ok(())
}

struct Signature {
    key_id: [u8; 8],
    sig: [u8; 64],
    trusted_comment: String,
    global: [u8; 64],
}

/// untrusted comment, `base64(ED || key id || sig)`, trusted comment,
/// `base64(global sig)`
fn parse_signature(text: &str) -> Result<Signature, SigError> {
    let mut lines = text.lines().map(|l| l.trim_end_matches('\r'));
    let first = lines.next().ok_or(SigError::Malformed)?;
    if !first.starts_with("untrusted comment:") {
        return Err(SigError::Malformed);
    }
    let raw = b64(lines.next().ok_or(SigError::Malformed)?.trim()).ok_or(SigError::Malformed)?;
    // only "ED" (prehashed); legacy "Ed" and other algorithms are refused
    if raw.len() != 74 || &raw[..2] != b"ED" {
        return Err(SigError::Malformed);
    }
    let trusted_comment = lines
        .next()
        .and_then(|l| l.strip_prefix("trusted comment: "))
        .ok_or(SigError::Malformed)?
        .to_owned();
    let global = b64(lines.next().ok_or(SigError::Malformed)?.trim()).ok_or(SigError::Malformed)?;
    let global: [u8; 64] = global.try_into().map_err(|_| SigError::Malformed)?;
    Ok(Signature {
        key_id: raw[2..10].try_into().map_err(|_| SigError::Malformed)?,
        sig: raw[10..74].try_into().map_err(|_| SigError::Malformed)?,
        trusted_comment,
        global,
    })
}

/// A minisign public key file: `(key id, Ed25519 key)`
fn parse_public_key(text: &str) -> Option<([u8; 8], [u8; 32])> {
    let line = text.lines().map(str::trim).find(|l| !l.is_empty() && !l.starts_with("untrusted comment:"))?;
    let raw = b64(line)?;
    if raw.len() != 42 || &raw[..2] != b"Ed" {
        return None;
    }
    Some((raw[2..10].try_into().ok()?, raw[10..42].try_into().ok()?))
}

/// Ed25519 by the TLS library the app already carries (aws-lc, via rustls)
fn ed25519_ok(key: &[u8; 32], message: &[u8], sig: &[u8; 64]) -> bool {
    let provider = rustls::crypto::aws_lc_rs::default_provider();
    provider
        .signature_verification_algorithms
        .mapping
        .iter()
        .find(|(scheme, _)| *scheme == rustls::SignatureScheme::ED25519)
        .and_then(|(_, algs)| algs.first())
        .is_some_and(|alg| alg.verify_signature(key, message, sig).is_ok())
}

/// Standard base64 (with padding)
fn b64(s: &str) -> Option<Vec<u8>> {
    fn val(c: u8) -> Option<u32> {
        Some(match c {
            b'A'..=b'Z' => c - b'A',
            b'a'..=b'z' => c - b'a' + 26,
            b'0'..=b'9' => c - b'0' + 52,
            b'+' => 62,
            b'/' => 63,
            _ => return None,
        } as u32)
    }
    let s = s.as_bytes();
    if s.is_empty() || s.len() % 4 != 0 {
        return None;
    }
    let mut out = Vec::with_capacity(s.len() / 4 * 3);
    for (i, quad) in s.chunks(4).enumerate() {
        let last = i == s.len() / 4 - 1;
        let pad = quad.iter().rev().take_while(|&&c| c == b'=').count();
        if pad > 2 || (pad > 0 && !last) {
            return None;
        }
        let mut n = 0u32;
        for &c in &quad[..4 - pad] {
            n = (n << 6) | val(c)?;
        }
        n <<= 6 * pad as u32;
        let bytes = [(n >> 16) as u8, (n >> 8) as u8, n as u8];
        out.extend_from_slice(&bytes[..3 - pad]);
    }
    Some(out)
}

/// BLAKE2b-512, unkeyed (RFC 7693)
#[derive(Clone)]
struct Blake2b {
    h: [u64; 8],
    t: u128,
    buf: [u8; 128],
    len: usize,
}

const IV: [u64; 8] = [
    0x6a09e667f3bcc908,
    0xbb67ae8584caa73b,
    0x3c6ef372fe94f82b,
    0xa54ff53a5f1d36f1,
    0x510e527fade682d1,
    0x9b05688c2b3e6c1f,
    0x1f83d9abfb41bd6b,
    0x5be0cd19137e2179,
];

const SIGMA: [[usize; 16]; 10] = [
    [0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15],
    [14, 10, 4, 8, 9, 15, 13, 6, 1, 12, 0, 2, 11, 7, 5, 3],
    [11, 8, 12, 0, 5, 2, 15, 13, 10, 14, 3, 6, 7, 1, 9, 4],
    [7, 9, 3, 1, 13, 12, 11, 14, 2, 6, 5, 10, 4, 0, 15, 8],
    [9, 0, 5, 7, 2, 4, 10, 15, 14, 1, 11, 12, 6, 8, 3, 13],
    [2, 12, 6, 10, 0, 11, 8, 3, 4, 13, 7, 5, 15, 14, 1, 9],
    [12, 5, 1, 15, 14, 13, 4, 10, 0, 7, 6, 3, 9, 2, 8, 11],
    [13, 11, 7, 14, 12, 1, 3, 9, 5, 0, 15, 4, 8, 6, 2, 10],
    [6, 15, 14, 9, 11, 3, 0, 8, 12, 2, 13, 7, 1, 4, 10, 5],
    [10, 2, 8, 4, 7, 6, 1, 5, 15, 11, 9, 14, 3, 12, 13, 0],
];

impl Blake2b {
    fn new() -> Self {
        let mut h = IV;
        h[0] ^= 0x0101_0000 ^ 64;
        Blake2b { h, t: 0, buf: [0; 128], len: 0 }
    }

    fn compress(&mut self, last: bool) {
        let mut m = [0u64; 16];
        for (i, w) in m.iter_mut().enumerate() {
            *w = u64::from_le_bytes(self.buf[i * 8..i * 8 + 8].try_into().unwrap_or([0; 8]));
        }
        let mut v = [0u64; 16];
        v[..8].copy_from_slice(&self.h);
        v[8..].copy_from_slice(&IV);
        v[12] ^= self.t as u64;
        v[13] ^= (self.t >> 64) as u64;
        if last {
            v[14] = !v[14];
        }
        fn g(v: &mut [u64; 16], a: usize, b: usize, c: usize, d: usize, x: u64, y: u64) {
            v[a] = v[a].wrapping_add(v[b]).wrapping_add(x);
            v[d] = (v[d] ^ v[a]).rotate_right(32);
            v[c] = v[c].wrapping_add(v[d]);
            v[b] = (v[b] ^ v[c]).rotate_right(24);
            v[a] = v[a].wrapping_add(v[b]).wrapping_add(y);
            v[d] = (v[d] ^ v[a]).rotate_right(16);
            v[c] = v[c].wrapping_add(v[d]);
            v[b] = (v[b] ^ v[c]).rotate_right(63);
        }
        for r in 0..12 {
            let s = &SIGMA[r % 10];
            g(&mut v, 0, 4, 8, 12, m[s[0]], m[s[1]]);
            g(&mut v, 1, 5, 9, 13, m[s[2]], m[s[3]]);
            g(&mut v, 2, 6, 10, 14, m[s[4]], m[s[5]]);
            g(&mut v, 3, 7, 11, 15, m[s[6]], m[s[7]]);
            g(&mut v, 0, 5, 10, 15, m[s[8]], m[s[9]]);
            g(&mut v, 1, 6, 11, 12, m[s[10]], m[s[11]]);
            g(&mut v, 2, 7, 8, 13, m[s[12]], m[s[13]]);
            g(&mut v, 3, 4, 9, 14, m[s[14]], m[s[15]]);
        }
        for i in 0..8 {
            self.h[i] ^= v[i] ^ v[i + 8];
        }
    }

    fn update(&mut self, mut data: &[u8]) {
        while !data.is_empty() {
            // a full buffer is compressed only once more data follows (the
            // last block is compressed in finalize)
            if self.len == 128 {
                self.t += 128;
                self.compress(false);
                self.len = 0;
            }
            let n = (128 - self.len).min(data.len());
            self.buf[self.len..self.len + n].copy_from_slice(&data[..n]);
            self.len += n;
            data = &data[n..];
        }
    }

    fn finalize(mut self) -> [u8; 64] {
        self.t += self.len as u128;
        self.buf[self.len..].fill(0);
        self.compress(true);
        let mut out = [0u8; 64];
        for (i, w) in self.h.iter().enumerate() {
            out[i * 8..i * 8 + 8].copy_from_slice(&w.to_le_bytes());
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // Throwaway test keys (made with tools/zrzur-sign keygen, never used to
    // sign anything real); the file is "Zrzur update test installer\n".
    const DATA: &[u8] = b"Zrzur update test installer\n";
    const KEY_A: &str = "untrusted comment: Zrzur desktop update key 0633D7CABEAC094B\nRWRLCay+ytczBkAxjH8l2lPFzutNKmpUAqeSOMeYk/iZ8HgcSo4xPdnw\n";
    const KEY_B: &str = "untrusted comment: Zrzur desktop update key F6E9966BFD5396DB\nRWTbllP9a5bp9lonwrtFWfpdulr722Qjs+yRIpeQfog7qA/nvtp5lhIj\n";
    const SIG_A_266: &str = "untrusted comment: signature from Zrzur update key 0633D7CABEAC094B\nRURLCay+ytczBs0bC+JuQrPYXVxyLg6u+ybYbBcMyLUaJFGvuqPjL/N3aqHh4CGoHccmnnjFj4so1xrQ53QU85q3tDFvuP28dwE=\ntrusted comment: zrzur-update version=26.6.0 file=setup.exe\n+Fzwp0a9gedC9iBDCex6p1+lM8bKvEPhAoo9m/M9/suk0l8pk2RttAzdx59vxmQLMWg9OkcP3iOAipi6/P/HDQ==\n";
    const SIG_A_265: &str = "untrusted comment: signature from Zrzur update key 0633D7CABEAC094B\nRURLCay+ytczBm10gEwHhXRzjA4sYz94MHHcvk7yVTvCaspjixacmaYZ/VuIoHqgTe7QKZb8/dxMa8klIwwizs3PI9B4KGEWFgs=\ntrusted comment: zrzur-update version=26.5.0 file=setup.exe\n9muHK9xdwCSuzVXDaA5Mk07aJm0voAcK8htGcENL3o9ZeGqxSGZG5NLOGooJ7UI4OLBlnBtP2fPlcK7peIgnAw==\n";
    const SIG_B_266: &str = "untrusted comment: signature from Zrzur update key F6E9966BFD5396DB\nRUTbllP9a5bp9v2azHEUAGbkPCGGP9PooxDoeFfWGcfykewCXDfCIat6vJe2kvNwLocFaHQJe5jwse7mUqRIw5YMVAwkQItjUw4=\ntrusted comment: zrzur-update version=26.6.0 file=setup.exe\nvUzwosv8tHQbcSJhjljprBKaqYDXx4WhvGf8nEoSrKUEtCqfIP9GPT8eJ9z/e3ukXUt2ZuhPzRCAlOtGNXL7CQ==\n";

    fn hash(data: &[u8]) -> [u8; 64] {
        let mut p = Prehash::new();
        p.update(data);
        p.finish()
    }

    fn hex(b: &[u8]) -> String {
        b.iter().map(|x| format!("{x:02x}")).collect()
    }

    fn b64enc(data: &[u8]) -> String {
        const A: &[u8] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
        let mut s = String::new();
        for c in data.chunks(3) {
            let n = (c[0] as u32) << 16 | (*c.get(1).unwrap_or(&0) as u32) << 8 | *c.get(2).unwrap_or(&0) as u32;
            for i in 0..4 {
                s.push(if i <= c.len() { A[(n >> (18 - 6 * i) & 63) as usize] as char } else { '=' });
            }
        }
        s
    }

    #[test]
    fn blake2b_vectors() {
        // RFC 7693 appendix A
        assert_eq!(
            hex(&hash(b"abc")),
            "ba80a53f981c4d0d6a2797b69f12f6e94c212f14685ac4b74b12bb6fdbffa2d17d87c5392aab792dc252d5de4533cc9518d38aa8dbf1925ab92386edd4009923"
        );
        assert_eq!(
            hex(&hash(b"")),
            "786a02f742015903c6c6fd852552d272912f4740e15847618a86e217f71f5419d25e1031afee585313896444934eb04b903a685b1448b755d56f701afe9be2ce"
        );
        // chunking does not change the hash (block edges: 128, 129, 256)
        let big: Vec<u8> = (0..1000u32).map(|i| (i * 7) as u8).collect();
        for cut in [0, 1, 127, 128, 129, 256, 999] {
            let mut p = Prehash::new();
            p.update(&big[..cut]);
            p.update(&big[cut..]);
            assert_eq!(p.finish(), hash(&big), "cut {cut}");
        }
    }

    #[test]
    fn base64() {
        assert_eq!(b64("aGVsbG8=").unwrap(), b"hello");
        assert_eq!(b64("aGk=").unwrap(), b"hi");
        assert_eq!(b64("YWJj").unwrap(), b"abc");
        assert!(b64("a=bc").is_none());
        assert!(b64("abc").is_none());
        assert_eq!(b64(&b64enc(b"\x00\xffzr")).unwrap(), b"\x00\xffzr");
    }

    #[test]
    fn good_signature() {
        assert_eq!(verify(&hash(DATA), Some(SIG_A_266), &[KEY_A], "26.6.0"), Ok(()));
        assert_eq!(verify(&hash(DATA), Some(SIG_A_266), &[KEY_A], "v26.6.0"), Ok(()));
        // as the feed carries it: the signature file in base64
        assert_eq!(verify(&hash(DATA), Some(&b64enc(SIG_A_266.as_bytes())), &[KEY_A], "26.6.0"), Ok(()));
        // key rotation: either trusted key
        assert_eq!(verify(&hash(DATA), Some(SIG_B_266), &[KEY_A, KEY_B], "26.6.0"), Ok(()));
        assert_eq!(verify(&hash(DATA), Some(SIG_A_266), &[KEY_B, KEY_A], "26.6.0"), Ok(()));
    }

    #[test]
    fn wrong_key() {
        assert_eq!(verify(&hash(DATA), Some(SIG_B_266), &[KEY_A], "26.6.0"), Err(SigError::UnknownKey));
        assert_eq!(verify(&hash(DATA), Some(SIG_A_266), &[], "26.6.0"), Err(SigError::UnknownKey));
        // B's key under A's key id: the id matches, the key does not
        let (_, b) = parse_public_key(KEY_B).unwrap();
        let mut forged = b"Ed".to_vec();
        forged.extend_from_slice(&parse_public_key(KEY_A).unwrap().0);
        forged.extend_from_slice(&b);
        let forged = format!("untrusted comment: x\n{}\n", b64enc(&forged));
        assert_eq!(verify(&hash(DATA), Some(SIG_A_266), &[&forged], "26.6.0"), Err(SigError::Bad));
        // the shipped key does not accept the test signature
        assert_eq!(verify(&hash(DATA), Some(SIG_A_266), TRUSTED_KEYS, "26.6.0"), Err(SigError::UnknownKey));
        assert!(TRUSTED_KEYS.iter().all(|k| parse_public_key(k).is_some()));
    }

    #[test]
    fn tampered() {
        let mut data = DATA.to_vec();
        data[0] ^= 1;
        assert_eq!(verify(&hash(&data), Some(SIG_A_266), &[KEY_A], "26.6.0"), Err(SigError::Bad));
        let mut longer = DATA.to_vec();
        longer.push(0);
        assert_eq!(verify(&hash(&longer), Some(SIG_A_266), &[KEY_A], "26.6.0"), Err(SigError::Bad));
        // the trusted comment is signed too: changing it breaks the global signature
        let edited = SIG_A_265.replace("version=26.5.0", "version=26.6.0");
        assert_eq!(verify(&hash(DATA), Some(&edited), &[KEY_A], "26.6.0"), Err(SigError::Bad));
        // a good signature for an older version is not one for this version
        assert_eq!(verify(&hash(DATA), Some(SIG_A_265), &[KEY_A], "26.6.0"), Err(SigError::WrongVersion));
        assert_eq!(verify(&hash(DATA), Some(SIG_A_266), &[KEY_A], "26.6"), Err(SigError::WrongVersion));
    }

    #[test]
    fn missing_or_malformed() {
        assert_eq!(verify(&hash(DATA), None, &[KEY_A], "26.6.0"), Err(SigError::Missing));
        assert_eq!(verify(&hash(DATA), Some("  "), &[KEY_A], "26.6.0"), Err(SigError::Missing));
        assert_eq!(verify(&hash(DATA), Some("not a signature"), &[KEY_A], "26.6.0"), Err(SigError::Malformed));
        // legacy (not prehashed) signatures are refused
        let legacy = SIG_A_266.replace("RURL", "RWRL");
        assert_eq!(verify(&hash(DATA), Some(&legacy), &[KEY_A], "26.6.0"), Err(SigError::Malformed));
        let cut: String = SIG_A_266.lines().take(3).collect::<Vec<_>>().join("\n");
        assert_eq!(verify(&hash(DATA), Some(&cut), &[KEY_A], "26.6.0"), Err(SigError::Malformed));
    }
}
