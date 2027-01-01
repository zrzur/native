//! Saving a file under a name the server (another person) chose: only a
//! name, never a folder; nothing a file system reserves; no invisible
//! characters that change how the name reads ("exe.pdf" shown for
//! "fdp.exe"); never a Windows device name; never over a file already
//! there.

use std::fs::{File, OpenOptions};
use std::io;
use std::path::{Path, PathBuf};

/// Unicode format characters (category Cf): bidi overrides and isolates,
/// zero-width characters, the byte-order mark, tags. Dropped from names.
fn is_format_char(c: char) -> bool {
    matches!(c as u32,
        0x00AD
        | 0x0600..=0x0605
        | 0x061C
        | 0x06DD
        | 0x070F
        | 0x0890..=0x0891
        | 0x08E2
        | 0x180E
        | 0x200B..=0x200F
        | 0x202A..=0x202E
        | 0x2060..=0x2064
        | 0x2066..=0x206F
        | 0xFEFF
        | 0xFFF9..=0xFFFB
        | 0x110BD
        | 0x110CD
        | 0x13430..=0x1343F
        | 0x1BCA0..=0x1BCA3
        | 0x1D173..=0x1D17A
        | 0xE0001
        | 0xE0020..=0xE007F)
}

/// Names Windows keeps for devices, with or without an extension
/// (`CON`, `nul.txt`, `COM1.tar.gz`, `LPT9`, `COM¹`).
pub fn is_device_name(name: &str) -> bool {
    let stem = name.split('.').next().unwrap_or("").trim_end_matches(' ');
    let upper = stem.to_uppercase();
    if matches!(
        upper.as_str(),
        "CON" | "PRN" | "AUX" | "NUL" | "CONIN$" | "CONOUT$"
    ) {
        return true;
    }
    let mut chars = upper.chars();
    let head: String = chars.by_ref().take(3).collect();
    let rest: Vec<char> = chars.collect();
    (head == "COM" || head == "LPT")
        && rest.len() == 1
        && matches!(rest[0], '0'..='9' | '¹' | '²' | '³')
}

/// A name safe to save under on every system: reserved characters and
/// control characters become `_`, format characters are dropped, spaces and
/// dots at either end go, a device name gets a `_` in front; `fallback`
/// when nothing is left.
pub fn safe_file_name(name: &str, fallback: &str) -> String {
    let name: String = name
        .chars()
        .filter(|&c| !is_format_char(c))
        .map(|c| {
            if matches!(c, '/' | '\\' | ':' | '*' | '?' | '"' | '<' | '>' | '|') || c.is_control() {
                '_'
            } else {
                c
            }
        })
        .collect();
    let name = name.trim().trim_matches('.').trim();
    let name = if name.is_empty() { fallback } else { name };
    if is_device_name(name) {
        format!("_{name}")
    } else {
        name.to_owned()
    }
}

/// `name` numbered: `clip.mp4`, 2 → `clip (2).mp4`
pub fn numbered(name: &str, n: u32) -> String {
    let path = Path::new(name);
    let stem = path
        .file_stem()
        .map(|s| s.to_string_lossy().to_string())
        .unwrap_or_else(|| name.to_owned());
    let ext = path
        .extension()
        .map(|e| format!(".{}", e.to_string_lossy()))
        .unwrap_or_default();
    format!("{stem} ({n}){ext}")
}

/// Creates a new file in `dir` under `name` (made safe), or `name (1)`,
/// `name (2)` … when taken. Never opens a file that is already there, even
/// one made a moment ago by someone else (`create_new`).
pub fn create_unique(dir: &Path, name: &str, fallback: &str) -> io::Result<(PathBuf, File)> {
    let name = safe_file_name(name, fallback);
    let mut tries = (0u32..1000)
        .map(|n| {
            if n == 0 {
                name.clone()
            } else {
                numbered(&name, n)
            }
        })
        .chain(
            // past 999 copies: a number from the clock, still never over a file
            (0u32..100).map(|i| {
                let t = std::time::SystemTime::now()
                    .duration_since(std::time::UNIX_EPOCH)
                    .map(|d| d.as_nanos())
                    .unwrap_or(0);
                numbered(&name, (t as u32).wrapping_add(i) | 1)
            }),
        );
    loop {
        let Some(candidate) = tries.next() else {
            return Err(io::Error::new(
                io::ErrorKind::AlreadyExists,
                "no free file name",
            ));
        };
        let path = dir.join(&candidate);
        match OpenOptions::new().write(true).create_new(true).open(&path) {
            Ok(file) => return Ok((path, file)),
            Err(e) if e.kind() == io::ErrorKind::AlreadyExists => continue,
            Err(e) => return Err(e),
        }
    }
}

/// Marks a downloaded file as coming from the internet (Windows' "Mark of
/// the Web", the `Zone.Identifier` stream browsers write), so Windows asks
/// before running it. Elsewhere: nothing.
pub fn mark_from_internet(path: &Path) -> io::Result<()> {
    #[cfg(windows)]
    {
        let mut stream = path.as_os_str().to_owned();
        stream.push(":Zone.Identifier");
        std::fs::write(PathBuf::from(stream), b"[ZoneTransfer]\r\nZoneId=3\r\n")
    }
    #[cfg(not(windows))]
    {
        let _ = path;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[cfg(windows)]
    #[test]
    fn mark_of_the_web() {
        let dir = std::env::temp_dir().join(format!("zrzur-logic-motw-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("a.exe");
        std::fs::write(&file, b"x").unwrap();
        mark_from_internet(&file).unwrap();
        let mark = std::fs::read_to_string(dir.join("a.exe:Zone.Identifier")).unwrap();
        assert!(mark.contains("ZoneId=3"));
        assert_eq!(std::fs::read(&file).unwrap(), b"x");
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn device_names() {
        for d in [
            "CON",
            "con",
            "nul.txt",
            "COM1",
            "com9.tar.gz",
            "LPT1",
            "lpt9.log",
            "AUX",
            "PRN.x",
            "COM¹",
            "CONIN$",
            "NUL ",
        ] {
            assert!(is_device_name(d), "{d}");
            assert!(!is_device_name(&safe_file_name(d, "x")), "{d}");
            assert!(safe_file_name(d, "x").starts_with('_'), "{d}");
        }
        for ok in [
            "CONSOLE",
            "com10",
            "COM",
            "nul_",
            "con-fig.txt",
            "lpt",
            "report.pdf",
        ] {
            assert!(!is_device_name(ok), "{ok}");
        }
        assert_eq!(safe_file_name("report.pdf", "x"), "report.pdf");
    }

    #[test]
    fn reserved_and_invisible() {
        assert_eq!(safe_file_name("../../etc/passwd", "x"), "_.._etc_passwd");
        assert_eq!(safe_file_name("a:b*c?.txt", "x"), "a_b_c_.txt");
        // right-to-left override: "invoice\u{202E}fdp.exe" reads "invoiceexe.pdf"
        assert_eq!(
            safe_file_name("invoice\u{202E}fdp.exe", "x"),
            "invoicefdp.exe"
        );
        assert_eq!(
            safe_file_name("a\u{200B}b\u{2066}c\u{FEFF}.png", "x"),
            "abc.png"
        );
        assert_eq!(safe_file_name("  ...  ", "download"), "download");
        assert_eq!(safe_file_name("\u{202E}", "download"), "download");
        // Arabic and emoji stay
        assert_eq!(safe_file_name("تقرير 🎉.pdf", "x"), "تقرير 🎉.pdf");
    }

    #[test]
    fn unique_never_overwrites() {
        let dir =
            std::env::temp_dir().join(format!("zrzur-logic-file-name-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("clip.mp4"), b"keep").unwrap();
        let (a, _) = create_unique(&dir, "clip.mp4", "x").unwrap();
        assert_eq!(a.file_name().unwrap(), "clip (1).mp4");
        let (b, _) = create_unique(&dir, "clip.mp4", "x").unwrap();
        assert_eq!(b.file_name().unwrap(), "clip (2).mp4");
        assert_eq!(std::fs::read(dir.join("clip.mp4")).unwrap(), b"keep");
        // past 999 copies: still a new file, never one of them
        for n in 3..1000 {
            std::fs::write(dir.join(numbered("clip.mp4", n)), b"keep").unwrap();
        }
        let (c, _) = create_unique(&dir, "clip.mp4", "x").unwrap();
        assert_eq!(std::fs::metadata(&c).unwrap().len(), 0, "a fresh file");
        assert_eq!(std::fs::read(dir.join("clip (999).mp4")).unwrap(), b"keep");
        let (d, _) = create_unique(&dir, "CON", "x").unwrap();
        assert_eq!(d.file_name().unwrap(), "_CON");
        let _ = std::fs::remove_dir_all(dir);
    }
}
