//! What this computer keeps of an activity between two starts: files its
//! developer marked as the same for everybody, so that a big game loads once
//! (proposal 0076, 3; rules C1 to C7 of the review of 2026-12-25).
//!
//! The engine keeps nothing: it stays private, in a folder that goes with
//! each run. The app keeps the files itself and gives them to the page of the
//! same activity and account (`kept.rs`). Each file lies sealed under a key of
//! the account, with a name that says neither its address nor its activity,
//! and says inside what it is: one that was changed, cut, swapped or is too
//! old is not a file, and the page loads it again.
//!
//! Nothing in here may stop a game: every fault is the answer "not kept".
#![cfg_attr(not(windows), allow(dead_code))]

use std::cell::Cell;
use std::collections::{HashMap, HashSet};
use std::fs;
use std::io::{Read as _, Write as _};
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, SystemTime};

use sha2::{Digest as _, Sha256};
use zrzur_cache::{Cipher as _, KEY_LEN, XChaCha, Zeroizing};

/// A piece of a file as it is sealed: a large one is never whole in memory
/// while it is written
const PIECE: usize = 1 << 20;
/// What a sealed piece may have more than its content (nonce, seal, name)
const MORE: usize = 256;
/// Kept this long at most, whatever the developer says, and unused this long
const LONGEST: u64 = 30 * 24 * 60 * 60;
/// Not worth the disk for less
const SHORTEST: u64 = 60 * 60;
/// Longest part after the `?` of an address that is kept: `?v=3`, not a story
const QUERY: usize = 64;
/// Its developer's words for the content only; the rules for the page (CSP and
/// the rest) are always those of this start
pub const OF_FILE: [&str; 2] = ["content-type", "content-language"];
/// The file with the server's mark ([`Shelf::said`])
const MARK: &str = "mark";
const NEW: &str = "new-";
const GONE: &str = "gone-";

#[derive(Clone, Copy)]
pub struct Limits {
    /// one file
    pub file: u64,
    /// one activity of one account
    pub app: u64,
    /// all activities of all accounts
    pub all: u64,
    /// left free on the disk
    pub free: u64,
}

pub const LIMITS: Limits = Limits {
    file: 75 << 20,
    app: 1 << 30,
    all: 3 << 30,
    free: 5 << 30,
};

/// Whose files: an account of this app (`AppState::open_account_key`) and the
/// id of a bot
#[derive(Clone, Debug)]
pub struct Owner {
    pub account: String,
    pub app: String,
}

fn root() -> PathBuf {
    // beside the folder of the engine's runs, which is swept at every start
    crate::session::data_dir().join("activity-files")
}

fn now() -> u64 {
    std::time::UNIX_EPOCH.elapsed().map_or(0, |d| d.as_secs())
}

/// Each part counts with its length, so two lists never look the same
fn hash(key: &[u8], parts: &[&[u8]]) -> String {
    let mut h = Sha256::new();
    h.update(key);
    for p in parts {
        h.update((p.len() as u64).to_le_bytes());
        h.update(p);
    }
    h.finalize()
        .iter()
        .take(20)
        .map(|b| format!("{b:02x}"))
        .collect()
}

/// Found without the key: at sign-out that is gone already
fn account_folder(root: &Path, account: &str) -> PathBuf {
    root.join(hash(b"account", &[account.as_bytes()]))
}

fn app_folder(root: &Path, key: &[u8; KEY_LEN], owner: &Owner) -> PathBuf {
    account_folder(root, &owner.account).join(hash(key, &[b"app", owner.app.as_bytes()]))
}

// ------------------------------------------------------- what may be kept

/// The part of an address after the activity's own origin, if a file from
/// there may be kept at all: nothing of ours (`/.zrzur/`: the frame, tickets,
/// faces), nothing that looks like a key in the address.
pub fn path_of<'a>(origin: &str, address: &'a str) -> Option<&'a str> {
    let path = address.split('#').next()?.strip_prefix(origin)?;
    let low = path.to_ascii_lowercase();
    let (place, query) = low.split_once('?').unwrap_or((&low, ""));
    // written in an odd way it might be another place than it seems
    if !place.starts_with('/')
        || place.starts_with("/.zrzur")
        || ["%2e", "%2f", "%5c", "//", "/./", "/../"]
            .iter()
            .any(|odd| place.contains(odd))
    {
        return None;
    }
    if query.len() > QUERY
        || [
            "token", "ticket", "auth", "secret", "session", "code", "key", "sig", "pass", "user",
        ]
        .iter()
        .any(|word| query.contains(word))
    {
        return None;
    }
    Some(path)
}

/// What the gateway said about an answer
#[derive(Clone, Copy, Debug)]
pub struct Answer<'a> {
    pub status: i32,
    pub cache_control: &'a str,
    pub vary: &'a str,
    pub content_type: &'a str,
    pub sets_cookie: bool,
}

/// For how many seconds this may be kept; `None`: not at all. The gateway says
/// `vary: cookie` for everything the developer did not mark as public, and
/// `private` for everything.
pub fn lasts(a: &Answer) -> Option<u64> {
    let words = |s: &str| {
        s.to_ascii_lowercase()
            .split(',')
            .map(|w| w.trim().to_owned())
            .filter(|w| !w.is_empty())
            .collect::<Vec<_>>()
    };
    let (vary, says) = (words(a.vary), words(a.cache_control));
    // a page is asked for at every start: that is how a stopped activity does
    // not open
    let kind = a.content_type.to_ascii_lowercase();
    let page = kind.contains("html") || kind.contains("event-stream");
    if a.status != 200
        || a.sets_cookie
        || page
        || vary.is_empty()
        || vary.iter().any(|w| w != "accept-encoding")
    {
        return None;
    }
    if says.iter().any(|w| w == "no-store" || w == "no-cache") {
        return None;
    }
    let seconds: u64 = says
        .iter()
        .find_map(|w| w.strip_prefix("max-age="))?
        .parse()
        .ok()?;
    (seconds >= SHORTEST).then_some(seconds.min(LONGEST))
}

/// The server's mark: another one after each approved revision and each new
/// address, the same for every person
pub fn is_mark(m: &str) -> bool {
    (8..=64).contains(&m.len())
        && m.bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
}

// ------------------------------------------------------------ what is kept

/// How often something was emptied below a root. Files on their way from
/// before never come back, and nothing is put in place while it goes.
static TURNS: Mutex<Option<HashMap<PathBuf, u64>>> = Mutex::new(None);

fn turns<R>(root: &Path, f: impl FnOnce(&mut u64) -> R) -> R {
    let mut all = TURNS.lock().unwrap_or_else(|e| e.into_inner());
    f(all
        .get_or_insert_default()
        .entry(root.to_owned())
        .or_insert(0))
}

#[derive(serde::Serialize, serde::Deserialize)]
struct Head {
    at: u64,
    until: u64,
    /// of [`OF_FILE`]
    says: Vec<(String, String)>,
}

/// What a kept file says about itself ([`OF_FILE`]), and its content
pub type Whole = (Vec<(String, String)>, Vec<u8>);

/// Given up while it was read: the server is quicker
#[derive(Debug, PartialEq)]
pub struct Slow;

/// The files of one activity and one account, for one start of it
pub struct Shelf {
    root: PathBuf,
    home: PathBuf,
    app: String,
    key: Zeroizing<[u8; KEY_LEN]>,
    cipher: XChaCha,
    limits: Limits,
    clock: fn() -> u64,
    turn: u64,
    /// of this start, once the server said it, and the names of what is there
    known: Mutex<Option<(String, HashSet<String>)>>,
    /// bytes here and everywhere, as this start knows them
    here: AtomicU64,
    all: AtomicU64,
}

impl Shelf {
    /// Not on the app's own thread: it reads the disk and the key store.
    /// Without a key store nothing is kept, never something open.
    pub fn open(owner: &Owner) -> Option<Shelf> {
        let root = root();
        let turn = turns(&root, |t| *t);
        let (key, fresh) = crate::session::activity_key(&owner.account)?;
        if fresh {
            // the key it was sealed with is lost
            let _ = fs::remove_dir_all(account_folder(&root, &owner.account));
        }
        Self::at(root, key, owner, LIMITS, now, turn)
    }

    fn at(
        root: PathBuf,
        key: Zeroizing<[u8; KEY_LEN]>,
        owner: &Owner,
        limits: Limits,
        clock: fn() -> u64,
        turn: u64,
    ) -> Option<Shelf> {
        let home = app_folder(&root, &key, owner);
        if let Err(e) = fs::create_dir_all(&home) {
            log::warn!("activity: no files are kept: {e}");
            return None;
        }
        let cipher = XChaCha::new(&key);
        let (here, all) = (sum(&files_in(&home)), sum(&all_files(&root)));
        Some(Shelf {
            root,
            home,
            app: owner.app.clone(),
            key,
            cipher,
            limits,
            clock,
            turn,
            known: Mutex::new(None),
            here: here.into(),
            all: all.into(),
        })
    }

    fn alive(&self) -> bool {
        turns(&self.root, |t| *t) == self.turn
    }

    /// The server let the person in and says what runs now. Before that
    /// nothing is given out; files of another mark go.
    pub fn said(&self, mark: &str) {
        if !is_mark(mark) || !self.alive() {
            return;
        }
        let place = self.home.join(MARK);
        let same = fs::read(&place)
            .ok()
            .and_then(|b| self.cipher.open(b).ok())
            .is_some_and(|b| b == mark.as_bytes());
        if !same {
            for f in files_in(&self.home) {
                let _ = fs::remove_file(&f.path);
            }
            self.here.store(0, Ordering::Relaxed);
        }
        // written each time: its age says when the activity was last opened
        if let Ok(sealed) = self.cipher.seal(mark.as_bytes().to_vec()) {
            let _ = fs::write(&place, sealed);
        }
        let names = files_in(&self.home)
            .into_iter()
            .filter_map(|f| Some(f.path.file_name()?.to_str()?.to_owned()))
            .collect();
        *self.known.lock().unwrap_or_else(|e| e.into_inner()) = Some((mark.to_owned(), names));
    }

    /// App and mark are part of the name: a file of another app or revision is
    /// never found, not even one laid there by hand or one that could not be deleted
    fn name(&self, mark: &str, path: &str) -> String {
        hash(
            &self.key[..],
            &[
                b"file",
                self.app.as_bytes(),
                mark.as_bytes(),
                path.as_bytes(),
            ],
        )
    }

    fn known<R>(&self, path: &str, f: impl FnOnce(String, &mut HashSet<String>) -> R) -> Option<R> {
        let mut known = self.known.lock().unwrap_or_else(|e| e.into_inner());
        let (mark, names) = known.as_mut()?;
        Some(f(self.name(mark, path), names))
    }

    /// Quick, from memory
    pub fn has(&self, path: &str) -> bool {
        self.known(path, |name, all| all.contains(&name)) == Some(true) && self.alive()
    }

    /// The server spoke and nothing was emptied since
    #[cfg(test)]
    pub fn is_ready(&self) -> bool {
        self.known("", |_, _| ()).is_some() && self.alive()
    }

    #[cfg(test)]
    pub fn read(&self, path: &str) -> Option<Whole> {
        self.read_while(path, |_| true).unwrap()
    }

    /// What it says about itself, and its content; whole and unchanged, or
    /// `None` (then it is gone too). `go_on` hears after each piece how many
    /// bytes were read; at its no the reading ends with [`Slow`] and the file stays.
    pub fn read_while(
        &self,
        path: &str,
        go_on: impl Fn(u64) -> bool,
    ) -> Result<Option<Whole>, Slow> {
        let stopped = Cell::new(false);
        let got = self.look(
            path,
            |read| {
                stopped.set(!go_on(read));
                !stopped.get()
            },
            &stopped,
        );
        if stopped.get() { Err(Slow) } else { Ok(got) }
    }

    fn look(&self, path: &str, go_on: impl Fn(u64) -> bool, stopped: &Cell<bool>) -> Option<Whole> {
        if !self.alive() {
            return None;
        }
        let name = self.known(path, |name, all| all.contains(&name).then_some(name))??;
        let place = self.home.join(&name);
        let got = self.whole(&place, &name, go_on);
        if stopped.get() {
            return None;
        }
        if got.is_some() {
            // the one used last goes last
            let _ = fs::OpenOptions::new()
                .write(true)
                .open(&place)
                .and_then(|f| f.set_modified(SystemTime::now()));
        } else {
            let _ = fs::remove_file(&place);
            self.known(path, |name, all| all.remove(&name));
        }
        // emptied while it was read
        got.filter(|_| self.alive())
    }

    fn whole(&self, place: &Path, name: &str, go_on: impl Fn(u64) -> bool) -> Option<Whole> {
        let mut from = fs::File::open(place).ok()?;
        let size = from.metadata().ok()?.len();
        if size > self.limits.file.saturating_mul(2) {
            return None;
        }
        let mut body = Vec::with_capacity(size as usize);
        let (mut head, mut count) = (None, 0u32);
        loop {
            let mut length = [0u8; 4];
            from.read_exact(&mut length).ok()?;
            let length = u32::from_le_bytes(length) as usize;
            if length > PIECE + MORE {
                return None;
            }
            let mut sealed = vec![0u8; length];
            from.read_exact(&mut sealed).ok()?;
            let piece = self.cipher.open(sealed).ok()?;
            // the right piece of the right file
            let last = *piece.get(name.len() + 4)?;
            if &piece[..name.len()] != name.as_bytes()
                || piece[name.len()..name.len() + 4] != count.to_le_bytes()
            {
                return None;
            }
            let content = &piece[name.len() + 5..];
            if count == 0 {
                let h: Head = serde_json::from_slice(content).ok()?;
                // a clock set back makes nothing young again
                if !(h.at..h.until).contains(&(self.clock)()) {
                    return None;
                }
                head = Some(h);
            } else {
                body.extend_from_slice(content);
            }
            count += 1;
            if last == 1 {
                break;
            }
            if !go_on(body.len() as u64) {
                return None;
            }
        }
        // nothing behind the last one
        if from.read(&mut [0u8; 1]).ok()? != 0 {
            return None;
        }
        Some((head?.says, body))
    }

    /// A file on its way to the disk; `length` if the server said it
    pub fn begin(
        &self,
        path: &str,
        seconds: u64,
        says: Vec<(String, String)>,
        length: Option<u64>,
    ) -> Option<Writing<'_>> {
        static COUNT: AtomicU64 = AtomicU64::new(0);
        if !self.alive()
            || length.is_some_and(|l| l > self.limits.file)
            || free(&self.root).is_some_and(|f| f < self.limits.free)
        {
            return None;
        }
        let name = self.known(path, |name, _| name)?;
        let on_way = self.home.join(format!(
            "{NEW}{}-{}",
            std::process::id(),
            COUNT.fetch_add(1, Ordering::Relaxed)
        ));
        let file = fs::File::create(&on_way).ok()?;
        let mut w = Writing {
            shelf: self,
            path: path.to_owned(),
            name,
            on_way,
            file: Some(file),
            rest: Vec::new(),
            count: 0,
            got: 0,
            size: 0,
            length,
        };
        let at = (self.clock)();
        let head = serde_json::to_vec(&Head {
            at,
            until: at + seconds.min(LONGEST),
            says,
        })
        .ok()?;
        w.piece(&head, false)?;
        Some(w)
    }

    /// Over a limit the oldest go, a little more than needed so that this is
    /// not done for each file
    fn trim(&self) {
        if self.here.load(Ordering::Relaxed) <= self.limits.app
            && self.all.load(Ordering::Relaxed) <= self.limits.all
        {
            return;
        }
        let here = shorten(files_in(&self.home), self.limits.app);
        let all = shorten(all_files(&self.root), self.limits.all);
        self.here.store(here.min(all), Ordering::Relaxed);
        self.all.store(all, Ordering::Relaxed);
        // what went is not known any more
        if let Some((_, names)) = self
            .known
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .as_mut()
        {
            names.retain(|n| self.home.join(n).exists());
        }
    }
}

/// Dropped before [`Writing::finish`]: nothing stays of it
pub struct Writing<'a> {
    shelf: &'a Shelf,
    path: String,
    name: String,
    on_way: PathBuf,
    file: Option<fs::File>,
    rest: Vec<u8>,
    count: u32,
    /// of the content, and on the disk
    got: u64,
    size: u64,
    length: Option<u64>,
}

impl Writing<'_> {
    fn piece(&mut self, content: &[u8], last: bool) -> Option<()> {
        let mut plain = Vec::with_capacity(self.name.len() + 5 + content.len());
        plain.extend_from_slice(self.name.as_bytes());
        plain.extend_from_slice(&self.count.to_le_bytes());
        plain.push(last as u8);
        plain.extend_from_slice(content);
        let sealed = self.shelf.cipher.seal(plain).ok()?;
        let file = self.file.as_mut()?;
        file.write_all(&(sealed.len() as u32).to_le_bytes()).ok()?;
        file.write_all(&sealed).ok()?;
        self.count += 1;
        self.size += sealed.len() as u64 + 4;
        Some(())
    }

    /// `None`: too large, or the disk does not want it
    pub fn push(&mut self, content: &[u8]) -> Option<()> {
        self.got += content.len() as u64;
        if self.got > self.shelf.limits.file {
            return None;
        }
        self.rest.extend_from_slice(content);
        while self.rest.len() > PIECE {
            let rest = self.rest.split_off(PIECE);
            let full = std::mem::replace(&mut self.rest, rest);
            self.piece(&full, false)?;
        }
        Some(())
    }

    /// Whole: it takes its place at once, over one that another window of the
    /// app put there meanwhile
    pub fn finish(mut self) -> bool {
        if self.length.is_some_and(|l| l != self.got) {
            return false;
        }
        let rest = std::mem::take(&mut self.rest);
        if self.piece(&rest, true).is_none() {
            return false;
        }
        drop(self.file.take());
        let s = self.shelf;
        let put = turns(&s.root, |t| {
            *t == s.turn && fs::rename(&self.on_way, s.home.join(&self.name)).is_ok()
        });
        if put {
            s.known(&self.path, |name, all| {
                // only if no other mark came in between
                if name == self.name {
                    all.insert(name);
                }
            });
            s.here.fetch_add(self.size, Ordering::Relaxed);
            s.all.fetch_add(self.size, Ordering::Relaxed);
            s.trim();
        }
        put
    }
}

impl Drop for Writing<'_> {
    fn drop(&mut self) {
        drop(self.file.take());
        // in its place by then, or not wanted
        let _ = fs::remove_file(&self.on_way);
    }
}

// ----------------------------------------------------------- how much it is

struct Kept {
    path: PathBuf,
    size: u64,
    used: SystemTime,
}

impl Kept {
    /// One that is being written, by this app or another window of it
    fn is_on_way(&self) -> bool {
        self.path
            .file_name()
            .is_some_and(|n| n.to_string_lossy().starts_with(NEW))
    }
}

fn folders(of: &Path) -> Vec<PathBuf> {
    fs::read_dir(of)
        .into_iter()
        .flatten()
        .flatten()
        .filter(|e| e.file_type().is_ok_and(|t| t.is_dir()))
        .map(|e| e.path())
        .collect()
}

fn files_in(home: &Path) -> Vec<Kept> {
    fs::read_dir(home)
        .into_iter()
        .flatten()
        .flatten()
        .filter(|e| e.file_name() != MARK)
        .filter_map(|e| {
            let m = e.metadata().ok().filter(|m| m.is_file())?;
            Some(Kept {
                path: e.path(),
                size: m.len(),
                used: m.modified().unwrap_or(SystemTime::UNIX_EPOCH),
            })
        })
        .collect()
}

fn all_files(root: &Path) -> Vec<Kept> {
    folders(root)
        .iter()
        .flat_map(|a| folders(a))
        .flat_map(|h| files_in(&h))
        .collect()
}

fn sum(files: &[Kept]) -> u64 {
    files.iter().map(|f| f.size).sum()
}

fn shorten(mut files: Vec<Kept>, most: u64) -> u64 {
    let mut have = sum(&files);
    if have <= most {
        return have;
    }
    files.sort_by_key(|f| f.used);
    for f in files {
        if have <= most - most / 10 {
            break;
        }
        if !f.is_on_way() && fs::remove_file(&f.path).is_ok() {
            have -= f.size;
        }
    }
    have
}

#[cfg(windows)]
fn free(at: &Path) -> Option<u64> {
    use std::os::windows::ffi::OsStrExt as _;
    let at: Vec<u16> = at.as_os_str().encode_wide().chain([0]).collect();
    let mut free = 0u64;
    let ok = unsafe {
        windows_sys::Win32::Storage::FileSystem::GetDiskFreeSpaceExW(
            at.as_ptr(),
            &mut free,
            std::ptr::null_mut(),
            std::ptr::null_mut(),
        )
    };
    (ok != 0).then_some(free)
}

#[cfg(not(windows))]
fn free(_: &Path) -> Option<u64> {
    None
}

/// What this account's activities take on this computer, for the settings
pub fn size(account: &str) -> u64 {
    size_below(&root(), account)
}

fn size_below(root: &Path, account: &str) -> u64 {
    folders(&account_folder(root, account))
        .iter()
        .map(|h| sum(&files_in(h)))
        .sum()
}

// ------------------------------------------------------------- it is emptied

/// All of `what` is out of its place when this returns, and what runs now
/// neither reads nor writes there any more. The deleting itself goes on behind.
fn empty(root: &Path, what: &Path) -> Option<std::thread::JoinHandle<()>> {
    static COUNT: AtomicU64 = AtomicU64::new(0);
    let out = turns(root, |t| {
        *t += 1;
        if !what.exists() {
            return None;
        }
        let out = root.join(format!(
            "{GONE}{}-{}-{}",
            std::process::id(),
            now(),
            COUNT.fetch_add(1, Ordering::Relaxed)
        ));
        // a file open in it may hold the folder in its place
        Some(if fs::rename(what, &out).is_ok() {
            out
        } else {
            what.to_owned()
        })
    })?;
    Some(std::thread::spawn(move || {
        for _ in 0..20 {
            if fs::remove_dir_all(&out).is_ok() || !out.exists() {
                return;
            }
            std::thread::sleep(Duration::from_millis(250));
        }
        log::warn!("activity: some kept files go at the next start");
    }))
}

/// Signed out, removed from this computer, or the button in the settings
pub fn forget_account(account: &str) {
    let root = root();
    drop(empty(&root, &account_folder(&root, account)));
}

/// Taken back, removed, stopped or blocked. Returns at once.
pub fn forget_app(account: &str, app: &str) {
    let root = root();
    // what runs stops using it now, the key store may take a moment
    turns(&root, |t| *t += 1);
    let owner = Owner {
        account: account.to_owned(),
        app: app.to_owned(),
    };
    std::thread::spawn(move || {
        if account_folder(&root, &owner.account).exists()
            && let Some((key, _)) = crate::session::activity_key(&owner.account)
        {
            drop(empty(&root, &app_folder(&root, &key, &owner)));
        }
    });
}

/// Once, when the app starts: what was on its way out or in, and what nobody
/// used for long
pub fn sweep() {
    sweep_below(&root(), Duration::from_secs(LONGEST));
}

fn sweep_below(root: &Path, unused: Duration) {
    let older = |at: SystemTime, than: Duration| at.elapsed().is_ok_and(|e| e > than);
    for account in folders(root) {
        if account
            .file_name()
            .is_some_and(|n| n.to_string_lossy().starts_with(GONE))
        {
            let _ = fs::remove_dir_all(&account);
            continue;
        }
        for home in folders(&account) {
            for f in files_in(&home) {
                let most = if f.is_on_way() {
                    Duration::from_secs(24 * 60 * 60)
                } else {
                    unused
                };
                if older(f.used, most) {
                    let _ = fs::remove_file(&f.path);
                }
            }
            let mark = home.join(MARK);
            if files_in(&home).is_empty()
                && fs::metadata(&mark)
                    .and_then(|m| m.modified())
                    .is_ok_and(|at| older(at, unused))
            {
                let _ = fs::remove_file(&mark);
                // stays if something came into it meanwhile
                let _ = fs::remove_dir(&home);
            }
        }
        let _ = fs::remove_dir(&account);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::AtomicU32;

    const DAY: u64 = 24 * 60 * 60;
    const M1: &str = "revision-1";

    /// A root of its own, gone with it
    struct Room(PathBuf);
    impl Drop for Room {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }
    impl Room {
        fn new() -> Self {
            static N: AtomicU32 = AtomicU32::new(0);
            let at = std::env::temp_dir().join(format!(
                "zrzur-files-{}-{}",
                std::process::id(),
                N.fetch_add(1, Ordering::Relaxed)
            ));
            fs::create_dir_all(&at).unwrap();
            Room(at)
        }
        fn shelf(&self, account: &str, app: &str) -> Shelf {
            self.with(account, app, Limits { free: 0, ..LIMITS }, now)
        }
        /// each account has a key of its own
        fn with(&self, account: &str, app: &str, limits: Limits, clock: fn() -> u64) -> Shelf {
            let mut key = Zeroizing::new([7u8; KEY_LEN]);
            key[0] = account.as_bytes()[0];
            let turn = turns(&self.0, |t| *t);
            Shelf::at(
                self.0.clone(),
                key,
                &Owner {
                    account: account.into(),
                    app: app.into(),
                },
                limits,
                clock,
                turn,
            )
            .unwrap()
        }
        fn started(&self, account: &str, app: &str) -> Shelf {
            let s = self.shelf(account, app);
            s.said(M1);
            s
        }
        fn everything(&self) -> Vec<PathBuf> {
            fn walk(at: &Path, out: &mut Vec<PathBuf>) {
                for e in fs::read_dir(at).unwrap().flatten() {
                    out.push(e.path());
                    if e.path().is_dir() {
                        walk(&e.path(), out);
                    }
                }
            }
            let mut out = vec![];
            walk(&self.0, &mut out);
            out
        }
    }

    fn put(s: &Shelf, path: &str, body: &[u8]) -> bool {
        let says = vec![("content-type".to_owned(), "application/wasm".to_owned())];
        let Some(mut w) = s.begin(path, DAY, says, Some(body.len() as u64)) else {
            return false;
        };
        body.chunks(700_000).all(|c| w.push(c).is_some()) && w.finish()
    }

    fn get(s: &Shelf, path: &str) -> Option<Vec<u8>> {
        s.read(path).map(|(_, b)| b)
    }

    fn file_of(s: &Shelf, path: &str) -> PathBuf {
        s.home.join(s.known(path, |n, _| n).unwrap())
    }

    fn aged(at: &Path, days: u64) {
        fs::OpenOptions::new()
            .write(true)
            .open(at)
            .unwrap()
            .set_modified(SystemTime::now() - Duration::from_secs(days * DAY))
            .unwrap();
    }

    #[test]
    fn a_big_file_is_there_at_the_next_start() {
        let r = Room::new();
        // around the edge of a piece too
        for size in [0, 1, PIECE - 1, PIECE, PIECE + 1, 3 * PIECE + 5] {
            let body: Vec<u8> = (0..size).map(|i| (i * 31 % 251) as u8).collect();
            assert!(put(&r.started("a", "game"), "/big.wasm", &body));
            let next = r.started("a", "game");
            assert!(next.has("/big.wasm"));
            let (says, got) = next.read("/big.wasm").unwrap();
            assert_eq!(
                (says, got == body),
                (
                    vec![("content-type".to_owned(), "application/wasm".to_owned())],
                    true
                ),
                "{size}"
            );
        }
    }

    #[test]
    fn a_slow_file_is_given_up_and_stays() {
        let r = Room::new();
        let s = r.started("a", "game");
        let body = vec![7; 3 * PIECE + 5];
        assert!(put(&s, "/x", &body));
        let heard = std::cell::RefCell::new(vec![]);
        let half = s.read_while("/x", |read| {
            heard.borrow_mut().push(read);
            read < 2 * PIECE as u64
        });
        assert_eq!(
            (half.err(), heard.into_inner()),
            (Some(Slow), vec![0, PIECE as u64, 2 * PIECE as u64])
        );
        assert!(s.has("/x") && s.read("/x").unwrap().1 == body);
    }

    // C1
    #[test]
    fn another_app_and_another_account_find_nothing() {
        let r = Room::new();
        let mine = r.started("a", "game");
        assert!(put(&mine, "/x", b"mine"));
        for (account, app) in [("a", "other"), ("b", "game")] {
            let s = r.started(account, app);
            assert!(!s.has("/x") && get(&s, "/x").is_none(), "{account} {app}");
            assert_ne!(s.home, mine.home);
            // laid into its folder by hand it is no file of its own either
            let there = file_of(&s, "/x");
            fs::copy(file_of(&mine, "/x"), &there).unwrap();
            let s = r.started(account, app);
            assert!(s.has("/x") && get(&s, "/x").is_none(), "{account} {app}");
            assert!(!there.exists());
        }
        assert_eq!(get(&mine, "/x").unwrap(), b"mine");
    }

    // C1, C3: neither names nor contents say anything
    #[test]
    fn the_disk_says_nothing() {
        let r = Room::new();
        let s = r.started("maher", "01GAMEGAME");
        assert!(put(
            &s,
            "/levels/castle.bin",
            b"a very plain text of a file"
        ));
        for p in r.everything() {
            let name = p
                .strip_prefix(&r.0)
                .unwrap()
                .to_string_lossy()
                .to_lowercase();
            let body = if p.is_file() {
                fs::read(&p).unwrap()
            } else {
                vec![]
            };
            for word in [
                "maher",
                "gamegame",
                "castle",
                "plain text",
                "application",
                M1,
            ] {
                assert!(
                    !name.contains(word)
                        && !String::from_utf8_lossy(&body).to_lowercase().contains(word),
                    "{word} in {name}"
                );
            }
        }
    }

    // C3
    #[test]
    fn what_may_be_kept() {
        let good = Answer {
            status: 200,
            cache_control: "private, max-age=31536000, immutable",
            vary: "accept-encoding",
            content_type: "application/wasm",
            sets_cookie: false,
        };
        assert_eq!(lasts(&good), Some(LONGEST));
        assert_eq!(
            lasts(&Answer {
                cache_control: "private, max-age=3600, must-revalidate",
                ..good
            }),
            Some(3600)
        );
        for bad in [
            Answer {
                status: 206,
                ..good
            },
            Answer {
                status: 404,
                ..good
            },
            Answer {
                sets_cookie: true,
                ..good
            },
            // the developer said private, or nothing
            Answer {
                vary: "cookie",
                ..good
            },
            Answer {
                vary: "Cookie, accept-encoding",
                ..good
            },
            Answer { vary: "", ..good },
            Answer {
                vary: "accept-encoding, accept-language",
                ..good
            },
            Answer { vary: "*", ..good },
            Answer {
                cache_control: "private, No-Store, max-age=7200",
                ..good
            },
            Answer {
                cache_control: "private, no-cache, max-age=7200",
                ..good
            },
            Answer {
                cache_control: "private, max-age=0",
                ..good
            },
            Answer {
                cache_control: "private, max-age=300",
                ..good
            },
            Answer {
                cache_control: "private",
                ..good
            },
            Answer {
                content_type: "text/html; charset=utf-8",
                ..good
            },
            Answer {
                content_type: "application/xhtml+xml",
                ..good
            },
            Answer {
                content_type: "Text/Event-Stream",
                ..good
            },
        ] {
            assert_eq!(lasts(&bad), None, "{bad:?}");
        }
    }

    // C3
    #[test]
    fn addresses_that_are_never_kept() {
        let own = "https://01game.a.example";
        for (address, path) in [
            ("/a.js", "/a.js"),
            ("/a.js?v=3", "/a.js?v=3"),
            ("/a.js#x", "/a.js"),
            ("/", "/"),
        ] {
            assert_eq!(path_of(own, &format!("{own}{address}")), Some(path));
        }
        for bad in [
            "/.zrzur/start?ticket=x",
            "/.zrzur/frame",
            "/.ZRZUR/frame",
            "/%2ezrzur/frame",
            "/.zrzur/avatar/7",
            "/a/%2e%2E/.zrzur/x",
            "//evil.example/x",
            "/a.js?token=1",
            "/a.js?launch_Ticket=1",
            "/a?user=7",
            "/a?v=0123456789012345678901234567890123456789012345678901234567890123456789",
        ] {
            assert_eq!(path_of(own, &format!("{own}{bad}")), None, "{bad}");
        }
        for bad in [
            "https://01game.a.example.evil/x",
            "https://02game.a.example/x",
            "http://01game.a.example/x",
            "blob:https://01game.a.example/x",
            "data:text/plain,x",
        ] {
            assert_eq!(path_of(own, bad), None, "{bad}");
        }
    }

    // C4
    #[test]
    fn nothing_before_the_server_spoke() {
        let r = Room::new();
        assert!(put(&r.started("a", "game"), "/x", b"1"));
        let s = r.shelf("a", "game");
        assert!(!s.is_ready() && !s.has("/x") && s.read("/x").is_none() && !put(&s, "/y", b"2"));
        for no_mark in ["", "short", "with a space", "a/../../../b", &"x".repeat(65)] {
            s.said(no_mark);
            assert!(!s.is_ready(), "{no_mark}");
        }
        s.said(M1);
        assert!(s.is_ready() && s.has("/x"));
    }

    // C5
    #[test]
    fn a_new_revision_or_address_empties_it() {
        let r = Room::new();
        let old = r.started("a", "game");
        assert!(put(&old, "/x", b"old"));
        let kept = file_of(&old, "/x");
        let new = r.shelf("a", "game");
        new.said("revision-2");
        assert!(!new.has("/x") && !kept.exists());
        // the window that still runs the old one: its files are nobody's
        assert!(put(&old, "/x", b"old"));
        let new = r.shelf("a", "game");
        new.said("revision-2");
        assert!(!new.has("/x") && new.read("/x").is_none());
        assert!(put(&new, "/x", b"new"));
        assert_eq!(get(&new, "/x").unwrap(), b"new");
    }

    // C5
    #[test]
    fn emptied_while_it_runs() {
        let r = Room::new();
        let (a, other) = (r.started("a", "game"), r.started("b", "game"));
        assert!(put(&a, "/x", b"1") && put(&other, "/x", b"2"));
        let mut on_way = a.begin("/y", DAY, vec![], None).unwrap();
        assert!(on_way.push(b"half").is_some());
        let home = account_folder(&r.0, "a");
        empty(&r.0, &home).unwrap().join().unwrap();
        assert!(!a.has("/x") && a.read("/x").is_none() && !on_way.finish() && !put(&a, "/z", b"3"));
        assert!(!home.exists() && size_below(&r.0, "a") == 0);
        assert!(
            !r.everything()
                .iter()
                .any(|p| p.to_string_lossy().contains(GONE))
        );
        // the next start begins again; the other account kept its own
        let a = r.started("a", "game");
        assert!(!a.has("/x") && put(&a, "/x", b"4"));
        assert_eq!(get(&r.started("b", "game"), "/x").unwrap(), b"2");
    }

    // C5: the folder is back (another window made it), the turn alone says no
    #[test]
    fn a_file_from_before_never_comes_back() {
        let r = Room::new();
        let a = r.started("a", "game");
        let mut on_way = a.begin("/y", DAY, vec![], None).unwrap();
        assert!(on_way.push(b"1").is_some());
        turns(&r.0, |t| *t += 1);
        assert!(!on_way.finish());
        assert!(!r.started("a", "game").has("/y") && files_in(&a.home).is_empty());
    }

    #[test]
    fn only_the_one_that_is_taken_back() {
        let r = Room::new();
        let (a, b) = (r.started("a", "game"), r.started("a", "chess"));
        assert!(put(&a, "/x", b"1") && put(&b, "/x", b"2"));
        empty(&r.0, &a.home).unwrap().join().unwrap();
        assert!(!a.home.exists());
        assert_eq!(get(&r.started("a", "chess"), "/x").unwrap(), b"2");
        assert!(size_below(&r.0, "a") > 0);
    }

    // C6
    #[test]
    fn the_oldest_go_first() {
        let r = Room::new();
        let limits = Limits {
            file: 100_000,
            app: 310_000,
            all: 500_000,
            free: 0,
        };
        let open = |app: &str| {
            let s = r.with("a", app, limits, now);
            s.said(M1);
            s
        };
        let s = open("game");
        let body = [1u8; 90_000];
        assert!(!put(&s, "/huge", &[1u8; 100_001]), "one file");
        // one whose length nobody said
        let mut w = s.begin("/huge", DAY, vec![], None).unwrap();
        assert!(w.push(&body).is_some() && w.push(&body).is_none());
        drop(w);
        for (i, p) in ["/1", "/2", "/3"].iter().enumerate() {
            assert!(put(&s, p, &body));
            aged(&file_of(&s, p), 9 - i as u64);
        }
        // read again: it is not the oldest any more
        assert!(get(&s, "/1").is_some());
        assert!(put(&s, "/4", &body));
        assert_eq!(
            ["/1", "/2", "/3", "/4"].map(|p| s.has(p)),
            [true, false, true, true]
        );
        assert!(!file_of(&s, "/2").exists() && sum(&files_in(&s.home)) <= limits.app);
        // all together, over the accounts and activities
        aged(&file_of(&s, "/3"), 9);
        let two = open("chess");
        for p in ["/1", "/2", "/3"] {
            assert!(put(&two, p, &body));
        }
        assert!(sum(&all_files(&r.0)) <= limits.all && !file_of(&s, "/3").exists());
        assert!(["/1", "/2", "/3"].iter().all(|p| get(&two, p).is_some()));
        // the one whose file went does not stumble over it
        assert!(get(&s, "/3").is_none());
    }

    #[test]
    fn a_full_disk_keeps_nothing() {
        let r = Room::new();
        let s = r.with(
            "a",
            "game",
            Limits {
                free: u64::MAX,
                ..LIMITS
            },
            now,
        );
        s.said(M1);
        assert_eq!(put(&s, "/x", b"1"), cfg!(not(windows)));
    }

    // C7
    #[test]
    fn a_changed_file_is_no_file() {
        let r = Room::new();
        let body = vec![5u8; 2 * PIECE + 100];
        type Harm = fn(&mut Vec<u8>);
        let harms: [(&str, Harm); 7] = [
            ("first byte", |b| b[0] ^= 1),
            ("a byte in the middle", |b| {
                let at = b.len() / 2;
                b[at] ^= 1
            }),
            ("last byte", |b| *b.last_mut().unwrap() ^= 1),
            ("cut", |b| b.truncate(b.len() - 200)),
            ("cut after a piece", |b| {
                // the head, then one whole piece
                let head = 4 + u32::from_le_bytes(b[..4].try_into().unwrap()) as usize;
                let one = 4 + u32::from_le_bytes(b[head..head + 4].try_into().unwrap()) as usize;
                b.truncate(head + one);
            }),
            ("longer", |b| b.push(0)),
            ("empty", |b| b.clear()),
        ];
        for (what, harm) in harms {
            assert!(put(&r.started("a", "game"), "/x", &body));
            let s = r.started("a", "game");
            let at = file_of(&s, "/x");
            let mut b = fs::read(&at).unwrap();
            harm(&mut b);
            fs::write(&at, b).unwrap();
            assert!(
                s.read("/x").is_none() && !s.has("/x") && !at.exists(),
                "{what}"
            );
            // and it is loaded again
            assert!(
                put(&s, "/x", &body) && s.read("/x").unwrap().1 == body,
                "{what}"
            );
        }
    }

    // C7: whole pieces of the same activity in another order or place
    #[test]
    fn swapped_files_and_pieces() {
        let r = Room::new();
        let s = r.started("a", "game");
        assert!(put(&s, "/x", &vec![1u8; 2 * PIECE + 9]) && put(&s, "/y", b"y"));
        fs::copy(file_of(&s, "/y"), file_of(&s, "/x")).unwrap();
        assert!(s.read("/x").is_none());
        assert!(put(&s, "/x", &vec![1u8; 2 * PIECE + 9]));
        let at = file_of(&s, "/x");
        let b = fs::read(&at).unwrap();
        let mut ends = vec![0];
        while *ends.last().unwrap() < b.len() {
            let e = *ends.last().unwrap();
            ends.push(e + 4 + u32::from_le_bytes(b[e..e + 4].try_into().unwrap()) as usize);
        }
        let p = |i: usize| &b[ends[i]..ends[i + 1]];
        assert_eq!(ends.len(), 5);
        fs::write(&at, [p(0), p(2), p(1), p(3)].concat()).unwrap();
        assert!(s.read("/x").is_none());
    }

    #[test]
    fn it_gets_old() {
        fn later() -> u64 {
            now() + 2 * DAY
        }
        fn earlier() -> u64 {
            now() - DAY
        }
        let r = Room::new();
        for clock in [later as fn() -> u64, earlier] {
            assert!(put(&r.started("a", "game"), "/x", b"1"));
            let s = r.with("a", "game", Limits { free: 0, ..LIMITS }, clock);
            s.said(M1);
            assert!(s.has("/x") && s.read("/x").is_none() && !s.has("/x"));
        }
    }

    #[test]
    fn a_broken_download_leaves_nothing() {
        let r = Room::new();
        let s = r.started("a", "game");
        let mut w = s.begin("/x", DAY, vec![], Some(10)).unwrap();
        assert!(w.push(b"half").is_some() && !w.finish());
        drop(s.begin("/x", DAY, vec![], None).unwrap());
        assert!(!s.has("/x") && files_in(&s.home).is_empty());
    }

    #[test]
    fn a_folder_that_is_no_folder() {
        let r = Room::new();
        let s = r.started("a", "game");
        assert!(put(&s, "/x", b"1"));
        fs::remove_dir_all(&s.home).unwrap();
        assert!(s.read("/x").is_none() && !put(&s, "/y", b"2"));
        // a file lies where the folder should be
        fs::write(&s.home, b"?").unwrap();
        let turn = turns(&r.0, |t| *t);
        assert!(
            Shelf::at(
                r.0.clone(),
                Zeroizing::new(*s.key),
                &Owner {
                    account: "a".into(),
                    app: "game".into()
                },
                LIMITS,
                now,
                turn
            )
            .is_none()
        );
    }

    #[test]
    fn two_windows_of_one_activity() {
        let r = Room::new();
        let (one, two) = (r.started("a", "game"), r.started("a", "game"));
        let body = |n: u8| vec![n; PIECE + 7];
        std::thread::scope(|t| {
            for (s, n) in [(&one, 1u8), (&two, 2)] {
                t.spawn(move || {
                    for _ in 0..15 {
                        put(s, "/x", &body(n));
                        // never a mix of both, and never a stop
                        if let Some(got) = get(s, "/x") {
                            assert!(got == body(1) || got == body(2));
                        }
                    }
                });
            }
        });
        assert!(put(&one, "/x", &body(3)));
        assert!(get(&r.started("a", "game"), "/x").unwrap() == body(3));
        assert_eq!(files_in(&one.home).len(), 1, "nothing half stays");
    }

    #[test]
    fn the_sweep_takes_only_what_is_old() {
        let r = Room::new();
        let s = r.started("a", "game");
        assert!(put(&s, "/old", b"1") && put(&s, "/new", b"2"));
        aged(&file_of(&s, "/old"), 40);
        fs::create_dir_all(r.0.join(format!("{GONE}1-1-1"))).unwrap();
        let (left, busy) = (
            s.home.join(format!("{NEW}1-1")),
            s.home.join(format!("{NEW}1-2")),
        );
        fs::write(&left, b"x").unwrap();
        fs::write(&busy, b"x").unwrap();
        aged(&left, 2);
        let long_ago = r.started("b", "chess");
        aged(&long_ago.home.join(MARK), 40);
        sweep_below(&r.0, Duration::from_secs(LONGEST));
        assert!(
            !r.0.join(format!("{GONE}1-1-1")).exists()
                && !left.exists()
                && busy.exists()
                && !long_ago.home.exists()
        );
        let s = r.started("a", "game");
        assert!(!s.has("/old") && s.has("/new"));
    }
}
