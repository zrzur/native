//! Reading designs out of a ZIP (the web's `studio/zip.ts`): the central
//! directory, then one entry at a time, straight from the file. Nothing is
//! extracted to disk. Every size the archive claims is checked against the
//! file and against caps, and what a deflated entry unpacks to is limited
//! while it unpacks (a small archive can claim to hold gigabytes).

use std::io::{self, Read, Seek, SeekFrom};

/// Most bytes one entry may unpack to (designs are at most a few MB)
pub const ENTRY_MAX: u64 = 32 << 20;
/// Largest central directory read
const DIRECTORY_MAX: u64 = 64 << 20;

/// `ZipEntry`
#[derive(Clone, Debug, PartialEq)]
pub struct ZipEntry {
    pub path: String,
    pub method: u16,
    pub size: u64,
    pub packed: u64,
    /// where the local header starts
    pub at: u64,
    /// CRC-32 of the unpacked bytes
    pub crc: u32,
}

fn u16_at(b: &[u8], at: usize) -> Option<u16> {
    b.get(at..at.checked_add(2)?)
        .map(|x| u16::from_le_bytes([x[0], x[1]]))
}

fn u32_at(b: &[u8], at: usize) -> Option<u32> {
    b.get(at..at.checked_add(4)?)
        .map(|x| u32::from_le_bytes([x[0], x[1], x[2], x[3]]))
}

fn read_at<R: Read + Seek>(r: &mut R, at: u64, len: u64) -> io::Result<Vec<u8>> {
    r.seek(SeekFrom::Start(at))?;
    let mut out = Vec::new();
    r.by_ref().take(len).read_to_end(&mut out)?;
    if (out.len() as u64) < len {
        return Err(io::ErrorKind::UnexpectedEof.into());
    }
    Ok(out)
}

/// `listZip`: the files in the central directory (folders left out).
pub fn list_zip<R: Read + Seek>(r: &mut R) -> Option<Vec<ZipEntry>> {
    let len = r.seek(SeekFrom::End(0)).ok()?;
    // the end record: the last `PK\x05\x06` within the comment's reach
    let tail_len = len.min(22 + 0xFFFF);
    let tail = read_at(r, len - tail_len, tail_len).ok()?;
    let end = (0..tail.len().saturating_sub(21))
        .rev()
        .find(|&i| u32_at(&tail, i) == Some(0x0605_4b50))?;
    let count = u16_at(&tail, end + 10)? as usize;
    let dir_size = u32_at(&tail, end + 12)? as u64;
    let dir_at = u32_at(&tail, end + 16)? as u64;
    if dir_size > DIRECTORY_MAX || dir_at.checked_add(dir_size)? > len {
        return None;
    }
    let dir = read_at(r, dir_at, dir_size).ok()?;
    // each record is at least 46 bytes: the count cannot ask for more
    let mut out = Vec::with_capacity(count.min(dir.len() / 46));
    let mut at = 0usize;
    for _ in 0..count {
        if u32_at(&dir, at)? != 0x0201_4b50 {
            return None;
        }
        let method = u16_at(&dir, at + 10)?;
        let crc = u32_at(&dir, at + 16)?;
        let packed = u32_at(&dir, at + 20)? as u64;
        let size = u32_at(&dir, at + 24)? as u64;
        let name_len = u16_at(&dir, at + 28)? as usize;
        let extra = u16_at(&dir, at + 30)? as usize;
        let comment = u16_at(&dir, at + 32)? as usize;
        let local = u32_at(&dir, at + 42)? as u64;
        let name = dir.get(at + 46..at + 46 + name_len)?;
        let path = String::from_utf8_lossy(name).replace('\\', "/");
        if !path.ends_with('/') {
            out.push(ZipEntry {
                path,
                method,
                size,
                packed,
                at: local,
                crc,
            });
        }
        at += 46 + name_len + extra + comment;
    }
    Some(out)
}

/// `readZipEntry`: stored or deflated, at most `max` bytes unpacked (and
/// never more than [`ENTRY_MAX`]); `None` when larger, damaged, or its
/// CRC does not match.
pub fn read_entry<R: Read + Seek>(r: &mut R, e: &ZipEntry, max: u64) -> Option<Vec<u8>> {
    let max = max.min(ENTRY_MAX);
    if e.size > max {
        return None;
    }
    let len = r.seek(SeekFrom::End(0)).ok()?;
    let head = read_at(r, e.at, 30).ok()?;
    if u32_at(&head, 0)? != 0x0403_4b50 {
        return None;
    }
    let start = e.at + 30 + u16_at(&head, 26)? as u64 + u16_at(&head, 28)? as u64;
    if start.checked_add(e.packed)? > len {
        return None;
    }
    r.seek(SeekFrom::Start(start)).ok()?;
    let data = r.by_ref().take(e.packed);
    let mut out = Vec::new();
    match e.method {
        0 => {
            if e.packed > max {
                return None;
            }
            data.take(max + 1).read_to_end(&mut out).ok()?;
        }
        8 => {
            flate2::read::DeflateDecoder::new(data)
                .take(max + 1)
                .read_to_end(&mut out)
                .ok()?;
        }
        _ => return None,
    }
    if out.len() as u64 > max || out.len() as u64 != e.size {
        return None;
    }
    let mut crc = flate2::Crc::new();
    crc.update(&out);
    (crc.sum() == e.crc).then_some(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{Cursor, Write};

    /// A ZIP with one entry, as written by a zip tool
    fn zip_of(name: &str, method: u16, packed: &[u8], size: u32, crc: u32) -> Vec<u8> {
        let name = name.as_bytes();
        let mut z = Vec::new();
        z.extend(0x0403_4b50u32.to_le_bytes());
        z.extend([20, 0, 0, 0]);
        z.extend(method.to_le_bytes());
        z.extend([0, 0, 0, 0]);
        z.extend(crc.to_le_bytes());
        z.extend((packed.len() as u32).to_le_bytes());
        z.extend(size.to_le_bytes());
        z.extend((name.len() as u16).to_le_bytes());
        z.extend(0u16.to_le_bytes());
        z.extend(name);
        z.extend(packed);
        let cd = z.len() as u32;
        z.extend(0x0201_4b50u32.to_le_bytes());
        z.extend([20, 0, 20, 0, 0, 0]);
        z.extend(method.to_le_bytes());
        z.extend([0, 0, 0, 0]);
        z.extend(crc.to_le_bytes());
        z.extend((packed.len() as u32).to_le_bytes());
        z.extend(size.to_le_bytes());
        z.extend((name.len() as u16).to_le_bytes());
        z.extend([0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0]);
        z.extend(0u32.to_le_bytes());
        z.extend(name);
        let dir = z.len() as u32 - cd;
        z.extend(0x0605_4b50u32.to_le_bytes());
        z.extend([0, 0, 0, 0, 1, 0, 1, 0]);
        z.extend(dir.to_le_bytes());
        z.extend(cd.to_le_bytes());
        z.extend([0, 0]);
        z
    }

    fn crc_of(b: &[u8]) -> u32 {
        let mut c = flate2::Crc::new();
        c.update(b);
        c.sum()
    }

    #[test]
    fn stored_and_deflated() {
        let z = zip_of("a.png", 0, b"hi", 2, crc_of(b"hi"));
        let mut r = Cursor::new(z);
        let list = list_zip(&mut r).unwrap();
        assert_eq!(list[0].path, "a.png");
        assert_eq!(read_entry(&mut r, &list[0], ENTRY_MAX).unwrap(), b"hi");

        let body = vec![7u8; 5000];
        let mut enc =
            flate2::write::DeflateEncoder::new(Vec::new(), flate2::Compression::default());
        enc.write_all(&body).unwrap();
        let packed = enc.finish().unwrap();
        let mut r = Cursor::new(zip_of("b.png", 8, &packed, 5000, crc_of(&body)));
        let list = list_zip(&mut r).unwrap();
        assert_eq!(read_entry(&mut r, &list[0], ENTRY_MAX).unwrap(), body);
    }

    #[test]
    fn wrong_crc_refused() {
        let mut r = Cursor::new(zip_of("a.png", 0, b"hi", 2, 12345));
        let list = list_zip(&mut r).unwrap();
        assert_eq!(read_entry(&mut r, &list[0], ENTRY_MAX), None);
    }

    #[test]
    fn deflate_bomb_stops_at_the_cap() {
        // 64 MiB of zeros packs into ~64 KB; the archive lies that it is small
        let mut enc = flate2::write::DeflateEncoder::new(Vec::new(), flate2::Compression::best());
        let zeros = vec![0u8; 1 << 20];
        for _ in 0..64 {
            enc.write_all(&zeros).unwrap();
        }
        let packed = enc.finish().unwrap();
        assert!(packed.len() < 1 << 20);
        for claimed in [10u32, 64 << 20, u32::MAX] {
            let mut r = Cursor::new(zip_of("bomb.png", 8, &packed, claimed, 0));
            let list = list_zip(&mut r).unwrap();
            assert_eq!(
                read_entry(&mut r, &list[0], ENTRY_MAX),
                None,
                "claimed {claimed}"
            );
        }
        // a caller's smaller cap holds too
        let mut r = Cursor::new(zip_of("bomb.png", 8, &packed, 1000, 0));
        let list = list_zip(&mut r).unwrap();
        assert_eq!(read_entry(&mut r, &list[0], 100), None);
    }

    #[test]
    fn lies_about_sizes() {
        // packed size past the end of the file
        let mut z = zip_of("a.png", 0, b"hi", 2, crc_of(b"hi"));
        let mut r = Cursor::new(z.clone());
        let mut list = list_zip(&mut r).unwrap();
        list[0].packed = u32::MAX as u64;
        list[0].size = 2;
        assert_eq!(read_entry(&mut r, &list[0], ENTRY_MAX), None);
        // an entry count far above what the directory holds
        let end = z.len() - 22;
        z[end + 8..end + 12].copy_from_slice(&[0xFF, 0xFF, 0xFF, 0xFF]);
        assert_eq!(list_zip(&mut Cursor::new(z.clone())), None);
        // a directory said to lie past the end
        let mut z2 = zip_of("a.png", 0, b"hi", 2, crc_of(b"hi"));
        let end = z2.len() - 22;
        z2[end + 12..end + 16].copy_from_slice(&u32::MAX.to_le_bytes());
        assert_eq!(list_zip(&mut Cursor::new(z2)), None);
        // not a zip
        assert_eq!(list_zip(&mut Cursor::new(b"hello".to_vec())), None);
    }
}
