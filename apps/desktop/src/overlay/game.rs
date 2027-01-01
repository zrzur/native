//! Which game the overlay is over: the program of the window in front,
//! looked up in Zrzur's list of games (and the programs the person added),
//! or any other program that covers its whole screen. Asked once for each
//! window that comes to the front, never while nothing changes.

use std::sync::Arc;
use std::time::Instant;

use gpui::RenderImage;

use super::activity::{Choices, Detectable, Process, full_list, matches};
use super::win::Front;

#[derive(Clone)]
pub struct Game {
    /// The list's id, or `exe:<file>` for a program on no list
    pub id: String,
    pub name: String,
    /// On Zrzur's list of games (or added by the person)
    pub known: bool,
    pub hwnd: isize,
    pub since: Instant,
    /// The program's own picture
    pub icon: Option<Arc<RenderImage>>,
}

/// Whether an entry is a game and not an app (a music player, an editor)
fn plays(entry: &Detectable) -> bool {
    entry.category == "game" || entry.kind == "Playing"
}

/// The game a program is; a program on no list counts only while it covers
/// the whole screen, and an app that is on the list never does by itself
pub fn name_of(
    process: &Process,
    list: &[Detectable],
    full_screen: bool,
) -> Option<(String, String, bool)> {
    if let Some(e) = list.iter().find(|e| matches(e, process)) {
        return (plays(e) || full_screen).then(|| (e.id.clone(), e.name.clone(), plays(e)));
    }
    if !full_screen {
        return None;
    }
    let file = process.name.to_lowercase();
    let stem = process
        .name
        .rsplit_once('.')
        .map(|(s, _)| s)
        .unwrap_or(&process.name);
    Some((format!("exe:{file}"), stem.to_owned(), false))
}

/// The game in front, if it is one
pub fn in_front(front: &Front, choices: &Choices) -> Option<Game> {
    if !front.other {
        return None;
    }
    let process = super::activity::process_of(front.pid);
    let (id, name, known) = match &process {
        // (development builds) a test program stands for a listed game
        Some(p)
            if cfg!(debug_assertions)
                && std::env::var("ZRZUR_TEST_GAME")
                    .is_ok_and(|n| n.eq_ignore_ascii_case(&p.name)) =>
        {
            ("test-game".to_owned(), "Fake Game".to_owned(), true)
        }
        Some(p) => name_of(p, &full_list(choices), front.full_screen)?,
        // a program Windows tells nothing about, over the whole screen
        None if front.full_screen => ("exe:?".to_owned(), String::new(), false),
        None => return None,
    };
    let icon = process
        .and_then(|p| p.path)
        .and_then(|p| super::win::program_icon(&p))
        .and_then(|(side, bgra)| {
            let buf = image::RgbaImage::from_raw(side, side, bgra)?;
            Some(Arc::new(RenderImage::new(vec![image::Frame::new(buf)])))
        });
    Some(Game {
        id,
        name,
        known,
        hwnd: front.hwnd,
        since: Instant::now(),
        icon,
    })
}

/// How long it is played: `17:26`, `1:02:09`
pub fn clock(secs: u64) -> String {
    let (h, m, s) = (secs / 3600, secs / 60 % 60, secs % 60);
    if h > 0 {
        format!("{h}:{m:02}:{s:02}")
    } else {
        format!("{m}:{s:02}")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn list() -> Vec<Detectable> {
        serde_json::from_str(
            r#"[{"id":"g","name":"A Game","category":"game","kind":"Playing","exe":{"win":["g.exe"],"mac":["g.exe"],"linux":["g.exe"]}},
                {"id":"m","name":"Music","category":"app","kind":"Listening","exe":{"win":["m.exe"],"mac":["m.exe"],"linux":["m.exe"]}}]"#,
        )
        .unwrap()
    }
    fn p(name: &str) -> Process {
        Process {
            pid: 1,
            name: name.into(),
            path: None,
        }
    }

    #[test]
    fn a_game_counts_in_a_window_an_app_does_not() {
        assert_eq!(
            name_of(&p("G.exe"), &list(), false),
            Some(("g".into(), "A Game".into(), true))
        );
        assert_eq!(name_of(&p("m.exe"), &list(), false), None);
        assert_eq!(name_of(&p("other.exe"), &list(), false), None);
    }

    #[test]
    fn any_program_over_the_whole_screen_counts() {
        assert_eq!(
            name_of(&p("Other.exe"), &list(), true),
            Some(("exe:other.exe".into(), "Other".into(), false))
        );
        assert_eq!(
            name_of(&p("m.exe"), &list(), true),
            Some(("m".into(), "Music".into(), false))
        );
    }

    #[test]
    fn the_clock_reads_as_minutes_then_hours() {
        assert_eq!(
            (
                clock(5).as_str(),
                clock(1046).as_str(),
                clock(3729).as_str()
            ),
            ("0:05", "17:26", "1:02:09")
        );
    }
}
