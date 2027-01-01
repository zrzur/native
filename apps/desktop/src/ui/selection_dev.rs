//! Dev commands of lane select (`selection.rs`, `spellcheck.rs`), sent
//! through the dev command file; mouse input is synthesised in the window:
//! - `sel-drag x1 y1 x2 y2`: press at 1, drag to 2, release (window px)
//! - `sel-click x y n`: a click of `n` presses (2 a word, 3 a paragraph)
//! - `sel-right x y`: a right click (the message menu)
//! - `sel-copy`: Ctrl+C, then writes the clipboard to `sel-copied.txt`
//!   next to the command file
//! - `sel-spell <words>`: what the spell checker marks and guesses, to `sel-spell.txt`

use std::time::Duration;

use gpui::{
    App, Keystroke, MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent, PlatformInput,
    point, px,
};

fn out_dir() -> std::path::PathBuf {
    std::env::var("ZRZUR_DEV_COMMANDS")
        .ok()
        .and_then(|p| std::path::Path::new(&p).parent().map(|d| d.to_path_buf()))
        .unwrap_or_else(std::env::temp_dir)
}

/// The app's main window: the biggest one (the overlay and pop-outs are smaller).
fn main_window(cx: &mut App) -> Option<gpui::AnyWindowHandle> {
    let mut best: Option<(gpui::AnyWindowHandle, f32)> = None;
    for w in cx.windows() {
        if let Ok(area) = w.update(cx, |_, window, _| {
            let s = window.viewport_size();
            f32::from(s.width) * f32::from(s.height)
        }) && best.as_ref().is_none_or(|b| area > b.1)
        {
            best = Some((w, area));
        }
    }
    best.map(|b| b.0)
}

fn send(events: Vec<(PlatformInput, u64)>, cx: &mut App) {
    let Some(window) = main_window(cx) else {
        return;
    };
    cx.spawn(async move |cx| {
        for (event, wait) in events {
            let _ = window.update(cx, |_, window, cx| {
                window.dispatch_event(event, cx);
            });
            cx.background_executor()
                .timer(Duration::from_millis(wait))
                .await;
        }
    })
    .detach();
}

fn nums(rest: &str) -> Vec<f32> {
    rest.split_whitespace()
        .filter_map(|s| s.parse().ok())
        .collect()
}

pub fn dev(cmd: &str, rest: &str, cx: &mut App) {
    match cmd {
        "sel-drag" => {
            let n = nums(rest);
            if n.len() < 4 {
                return;
            }
            let (a, b) = (point(px(n[0]), px(n[1])), point(px(n[2]), px(n[3])));
            let mut ev = vec![
                (
                    PlatformInput::MouseMove(MouseMoveEvent {
                        position: a,
                        ..Default::default()
                    }),
                    80,
                ),
                (
                    PlatformInput::MouseDown(MouseDownEvent {
                        button: MouseButton::Left,
                        position: a,
                        click_count: 1,
                        ..Default::default()
                    }),
                    80,
                ),
            ];
            for i in 1..=8 {
                let t = i as f32 / 8.0;
                let p = point(a.x + (b.x - a.x) * t, a.y + (b.y - a.y) * t);
                ev.push((
                    PlatformInput::MouseMove(MouseMoveEvent {
                        position: p,
                        pressed_button: Some(MouseButton::Left),
                        ..Default::default()
                    }),
                    40,
                ));
            }
            ev.push((
                PlatformInput::MouseUp(MouseUpEvent {
                    button: MouseButton::Left,
                    position: b,
                    click_count: 1,
                    ..Default::default()
                }),
                0,
            ));
            send(ev, cx);
        }
        "sel-click" => {
            let n = nums(rest);
            if n.len() < 2 {
                return;
            }
            let at = point(px(n[0]), px(n[1]));
            let count = n.get(2).copied().unwrap_or(1.0) as usize;
            let mut ev = vec![(
                PlatformInput::MouseMove(MouseMoveEvent {
                    position: at,
                    ..Default::default()
                }),
                80,
            )];
            for c in 1..=count {
                ev.push((
                    PlatformInput::MouseDown(MouseDownEvent {
                        button: MouseButton::Left,
                        position: at,
                        click_count: c,
                        ..Default::default()
                    }),
                    30,
                ));
                ev.push((
                    PlatformInput::MouseUp(MouseUpEvent {
                        button: MouseButton::Left,
                        position: at,
                        click_count: c,
                        ..Default::default()
                    }),
                    30,
                ));
            }
            send(ev, cx);
        }
        "sel-right" => {
            let n = nums(rest);
            if n.len() < 2 {
                return;
            }
            let at = point(px(n[0]), px(n[1]));
            send(
                vec![
                    (
                        PlatformInput::MouseMove(MouseMoveEvent {
                            position: at,
                            ..Default::default()
                        }),
                        80,
                    ),
                    (
                        PlatformInput::MouseDown(MouseDownEvent {
                            button: MouseButton::Right,
                            position: at,
                            click_count: 1,
                            ..Default::default()
                        }),
                        30,
                    ),
                    (
                        PlatformInput::MouseUp(MouseUpEvent {
                            button: MouseButton::Right,
                            position: at,
                            click_count: 1,
                            ..Default::default()
                        }),
                        0,
                    ),
                ],
                cx,
            );
        }
        "sel-copy" => {
            let Some(window) = main_window(cx) else {
                return;
            };
            cx.spawn(async move |cx| {
                let _ = window.update(cx, |_, window, cx| {
                    if let Ok(k) = Keystroke::parse("ctrl-c") {
                        window.dispatch_keystroke(k, cx);
                    }
                });
                cx.background_executor()
                    .timer(Duration::from_millis(100))
                    .await;
                let _ = cx.update(|cx| {
                    let text = cx
                        .read_from_clipboard()
                        .and_then(|c| c.text())
                        .unwrap_or_default();
                    let _ = std::fs::write(out_dir().join("sel-copied.txt"), text);
                });
            })
            .detach();
        }
        "sel-spell" => {
            use gpui_component::input::SpellChecker as _;
            let checker = super::spellcheck::checker();
            let mut out = String::new();
            for r in checker.misspelled_words(rest, cx) {
                let word = &rest[r];
                let guesses: Vec<String> = checker
                    .guesses(word, cx)
                    .iter()
                    .map(|g| g.to_string())
                    .collect();
                out.push_str(&format!("{word}: {}\n", guesses.join(", ")));
            }
            let _ = std::fs::write(out_dir().join("sel-spell.txt"), out);
        }
        _ => {}
    }
}
