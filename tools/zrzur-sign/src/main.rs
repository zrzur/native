//! zrzur-sign: the release side of the desktop app's signed updates
//! (decision K35). The app embeds `apps/desktop/keys/update.pub` and runs an
//! installer only when its minisign signature (Ed25519, prehashed) checks out
//! and its trusted comment names the version the feed announced.
//!
//! ```text
//! zrzur-sign keygen --out <dir>          new key pair (refuses to overwrite)
//! zrzur-sign sign --file <installer> --version <v> [--key <file>]
//!                 [--feed latest.json --platform windows-x86_64 --url <https url>]
//! zrzur-sign verify --file <installer> --version <v> --pub <file> [--sig <file>]
//! ```
//!
//! The secret key comes from `--key <file>` or the `ZRZUR_UPDATE_KEY`
//! variable (the key file's text, for CI). An encrypted key's password comes
//! from `--password-file <file>` or `ZRZUR_UPDATE_KEY_PASSWORD`. Nothing
//! secret is ever printed.

use std::collections::HashMap;
use std::fs;
use std::io::Cursor;
use std::path::{Path, PathBuf};
use std::process::ExitCode;

use base64::Engine as _;
use minisign::{KeyAlgorithm, KeyPair, PublicKey, PublicKeyBox, SecretKey, SecretKeyBox, SignatureBox};
use sha2::Digest as _;

type Res<T> = Result<T, String>;

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let Some(cmd) = args.first().cloned() else {
        eprintln!("usage: zrzur-sign keygen|sign|verify … (see the top of src/main.rs)");
        return ExitCode::from(2);
    };
    let opts = match options(&args[1..]) {
        Ok(o) => o,
        Err(e) => {
            eprintln!("error: {e}");
            return ExitCode::from(2);
        }
    };
    let run = match cmd.as_str() {
        "keygen" => keygen(&opts),
        "sign" => sign(&opts),
        "verify" => verify(&opts),
        _ => Err(format!("unknown command {cmd}")),
    };
    match run {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("error: {e}");
            ExitCode::FAILURE
        }
    }
}

fn options(args: &[String]) -> Res<HashMap<String, String>> {
    let mut out = HashMap::new();
    let mut it = args.iter();
    while let Some(k) = it.next() {
        let key = k.strip_prefix("--").ok_or_else(|| format!("unexpected {k}"))?;
        let value = it.next().ok_or_else(|| format!("--{key} needs a value"))?;
        out.insert(key.to_owned(), value.clone());
    }
    Ok(out)
}

fn need<'a>(o: &'a HashMap<String, String>, k: &str) -> Res<&'a str> {
    o.get(k).map(String::as_str).ok_or_else(|| format!("--{k} is required"))
}

fn write_new(path: &Path, text: &str) -> Res<()> {
    use std::io::Write as _;
    let mut f = fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(path)
        .map_err(|e| format!("{}: {e}", path.display()))?;
    f.write_all(text.as_bytes()).map_err(|e| e.to_string())
}

/// A random password: 32 characters from a 62-letter alphabet (~190 bits)
fn random_password() -> Res<String> {
    const ABC: &[u8] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789";
    let mut out = String::new();
    while out.len() < 32 {
        let mut b = [0u8; 64];
        getrandom::fill(&mut b).map_err(|e| e.to_string())?;
        // 248 = 4 * 62: no bias
        out.extend(b.iter().filter(|&&x| x < 248).map(|&x| ABC[(x % 62) as usize] as char));
    }
    out.truncate(32);
    Ok(out)
}

fn keygen(o: &HashMap<String, String>) -> Res<()> {
    let dir = PathBuf::from(need(o, "out")?);
    let name = o.get("name").map(String::as_str).unwrap_or("zrzur-update");
    fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let plain = dir.join(format!("{name}.key"));
    let enc = dir.join(format!("{name}.encrypted.key"));
    let pw_file = dir.join(format!("{name}.encrypted.key.password.txt"));
    let pubf = dir.join(format!("{name}.pub"));
    for p in [&plain, &enc, &pw_file, &pubf] {
        if p.exists() {
            return Err(format!("{} exists: never overwrite a signing key", p.display()));
        }
    }
    let password = random_password()?;
    let kp = KeyPair::generate_encrypted_keypair(KeyAlgorithm::Ed25519, Some(password.clone())).map_err(|e| e.to_string())?;
    let enc_box = kp.sk.to_box(Some("Zrzur desktop update key (encrypted)")).map_err(|e| e.to_string())?;
    // the same key without the password: the scrypt tag cleared, the rest
    // (key id, key, checksum) is the decrypted key itself
    let decrypted = SecretKey::from_box(SecretKeyBox::from_string(&enc_box.to_string()).map_err(|e| e.to_string())?, Some(password.clone()))
        .map_err(|e| e.to_string())?;
    let mut bytes = decrypted.to_bytes();
    bytes[2] = 0;
    bytes[3] = 0;
    let plain_sk = SecretKey::from_bytes(&bytes).map_err(|e| e.to_string())?;
    bytes.iter_mut().for_each(|b| *b = 0);
    let plain_box = plain_sk.to_box(Some("Zrzur desktop update key")).map_err(|e| e.to_string())?;
    // both copies must sign as the public key says
    let pk = kp.pk.clone();
    for sk in [&plain_sk, &decrypted] {
        let s = minisign::sign(Some(&pk), sk, Cursor::new(b"check"), None, None).map_err(|e| e.to_string())?;
        minisign::verify(&pk, &s, Cursor::new(b"check"), true, false, false).map_err(|e| e.to_string())?;
    }
    SecretKey::from_unencrypted_box(SecretKeyBox::from_string(&plain_box.to_string()).map_err(|e| e.to_string())?)
        .map_err(|e| format!("plain key does not read back: {e}"))?;
    let keyid = keyid_hex(pk.keynum());
    let pub_text = pk.to_box().map_err(|e| e.to_string())?.to_string();
    let pub_text = pub_text.replacen(
        pub_text.lines().next().unwrap_or_default(),
        &format!("untrusted comment: Zrzur desktop update key {keyid}"),
        1,
    );
    write_new(&plain, &plain_box.to_string())?;
    write_new(&enc, &enc_box.to_string())?;
    write_new(&pw_file, &format!("{password}\n"))?;
    write_new(&pubf, &pub_text)?;
    println!("key id {keyid}");
    for p in [&plain, &enc, &pw_file, &pubf] {
        println!("wrote {}", p.display());
    }
    Ok(())
}

fn keyid_hex(keynum: &[u8]) -> String {
    // minisign prints the key id as a little-endian u64
    keynum.iter().rev().map(|b| format!("{b:02X}")).collect()
}

fn load_secret(o: &HashMap<String, String>) -> Res<SecretKey> {
    let text = match o.get("key") {
        Some(p) => fs::read_to_string(p).map_err(|e| format!("{p}: {e}"))?,
        None => std::env::var("ZRZUR_UPDATE_KEY").map_err(|_| "--key or ZRZUR_UPDATE_KEY is required".to_owned())?,
    };
    let sk_box = || SecretKeyBox::from_string(&text).map_err(|e| e.to_string());
    if let Ok(sk) = SecretKey::from_unencrypted_box(sk_box()?) {
        return Ok(sk);
    }
    let password = match o.get("password-file") {
        Some(p) => fs::read_to_string(p).map_err(|e| format!("{p}: {e}"))?.trim().to_owned(),
        None => std::env::var("ZRZUR_UPDATE_KEY_PASSWORD")
            .map_err(|_| "the key is encrypted: give --password-file or ZRZUR_UPDATE_KEY_PASSWORD".to_owned())?,
    };
    SecretKey::from_box(sk_box()?, Some(password)).map_err(|e| e.to_string())
}

/// The trusted comment the app requires: it names the version, so an older
/// signed installer cannot be served as a newer one
fn trusted_comment(version: &str, file: &Path) -> Res<String> {
    let v = version.trim().trim_start_matches('v');
    if v.is_empty() || !v.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '+')) {
        return Err(format!("bad version {version}"));
    }
    let name = file.file_name().and_then(|n| n.to_str()).unwrap_or("installer");
    let name: String = name.chars().filter(|c| !c.is_whitespace() && !c.is_control()).collect();
    Ok(format!("zrzur-update version={v} file={name}"))
}

fn sign(o: &HashMap<String, String>) -> Res<()> {
    let file = PathBuf::from(need(o, "file")?);
    let version = need(o, "version")?;
    let sk = load_secret(o)?;
    let pk = PublicKey::from_secret_key(&sk).map_err(|e| e.to_string())?;
    let data = fs::read(&file).map_err(|e| format!("{}: {e}", file.display()))?;
    let tc = trusted_comment(version, &file)?;
    let untrusted = format!("signature from Zrzur update key {}", keyid_hex(pk.keynum()));
    let sig = minisign::sign(Some(&pk), &sk, Cursor::new(&data), Some(&tc), Some(&untrusted)).map_err(|e| e.to_string())?;
    minisign::verify(&pk, &sig, Cursor::new(&data), true, false, false).map_err(|e| e.to_string())?;
    let sig_text = sig.to_string();
    let sig_path = PathBuf::from(format!("{}.minisig", file.display()));
    fs::write(&sig_path, &sig_text).map_err(|e| e.to_string())?;
    let sha = sha2::Sha256::digest(&data).iter().map(|b| format!("{b:02x}")).collect::<String>();
    println!("wrote {}", sig_path.display());
    println!("sha256 {sha}");
    if let Some(feed) = o.get("feed") {
        let platform = need(o, "platform")?;
        let url = need(o, "url")?;
        if !url.starts_with("https://") {
            return Err("--url must be https".into());
        }
        let mut body: serde_json::Value = match fs::read_to_string(feed) {
            Ok(t) => serde_json::from_str(&t).map_err(|e| format!("{feed}: {e}"))?,
            Err(_) => serde_json::json!({}),
        };
        let obj = body.as_object_mut().ok_or("the feed is not a JSON object")?;
        obj.insert("version".into(), version.trim().trim_start_matches('v').into());
        let platforms = obj.entry("platforms").or_insert_with(|| serde_json::json!({}));
        let platforms = platforms.as_object_mut().ok_or("platforms is not an object")?;
        platforms.insert(
            platform.into(),
            serde_json::json!({
                "url": url,
                "sha256": sha,
                // as the Tauri updater: the signature file, base64
                "signature": base64::engine::general_purpose::STANDARD.encode(sig_text.as_bytes()),
            }),
        );
        fs::write(feed, serde_json::to_string_pretty(&body).map_err(|e| e.to_string())? + "\n").map_err(|e| e.to_string())?;
        println!("updated {feed} ({platform})");
    }
    Ok(())
}

fn verify(o: &HashMap<String, String>) -> Res<()> {
    let file = PathBuf::from(need(o, "file")?);
    let version = need(o, "version")?;
    let pk_text = fs::read_to_string(need(o, "pub")?).map_err(|e| e.to_string())?;
    let pk = PublicKeyBox::from_string(&pk_text).and_then(|b| b.into_public_key()).map_err(|e| e.to_string())?;
    let sig_path = o.get("sig").cloned().unwrap_or_else(|| format!("{}.minisig", file.display()));
    let sig = SignatureBox::from_file(&sig_path).map_err(|e| format!("{sig_path}: {e}"))?;
    let data = fs::read(&file).map_err(|e| e.to_string())?;
    minisign::verify(&pk, &sig, Cursor::new(&data), true, false, false).map_err(|e| e.to_string())?;
    let tc = sig.trusted_comment().map_err(|e| e.to_string())?;
    let want = format!("version={}", version.trim().trim_start_matches('v'));
    if !tc.split(' ').any(|t| t == want) {
        return Err(format!("signature is good but names another version ({tc})"));
    }
    println!("OK {}", file.display());
    Ok(())
}
