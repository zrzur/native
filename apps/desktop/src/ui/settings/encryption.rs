//! (lane e2ee) Settings › My account › Encryption, ported from the web's
//! `settings/user/Encryption.tsx` (0023): switch end-to-end encryption on
//! (12 recovery words and a check of three of them), unlock this device,
//! lock it, start again, new words. Passkeys: listed and removable; adding
//! one and unlocking with one wait for the desktop's passkey PRF (the web
//! hides them where `passkeysAvailable()` is false, as here).

use crate::ui::side::Side as _;
use gpui::{
    AppContext, Context, Entity, Focusable, FontWeight, IntoElement, ParentElement, Render,
    SharedString, StatefulInteractiveElement, Styled, Subscription, Window, div,
    prelude::FluentBuilder, px,
};
use gpui_component::input::{Input, InputEvent, InputState};
use gpui_kit_assets::IconName as L;
use zrzur_e2ee_client::Status;
use zrzur_i18n::t;

use super::parts::{self, Variant, hrow, row, row_button, section};
use crate::state::AppState;
use crate::ui::{arg, colors, tf};
use zeroize::Zeroizing;

/// `TurnOn`'s steps
#[derive(Clone, Copy, PartialEq, Eq)]
enum Step {
    Start,
    Words,
    Check,
}

pub struct EncryptionPage {
    state: Entity<AppState>,
    step: Step,
    starting_over: bool,
    /// (security L2) wiped from memory when dropped or replaced
    words: Zeroizing<Vec<String>>,
    positions: Vec<usize>,
    answers: Vec<Entity<InputState>>,
    wrong: bool,
    busy: bool,
    error: Option<String>,
    passkeys: Vec<String>,
    shown_words: Option<Zeroizing<String>>,
    /// The window this page kept out of screen capture (security L2), to
    /// let it back in when the page goes
    held: Option<gpui::WindowId>,
    _subs: Vec<Subscription>,
}

/// Three different word positions (0..11), in order (`confirmPositions`)
fn confirm_positions() -> Vec<usize> {
    // which words are asked needs no secret randomness: the std hasher's
    // random keys are enough
    use std::hash::{BuildHasher, Hasher};
    let mut left: Vec<usize> = (0..12).collect();
    let mut picked = Vec::new();
    for i in 0..3u64 {
        let mut h = std::collections::hash_map::RandomState::new().build_hasher();
        h.write_u64(i);
        picked.push(left.remove(h.finish() as usize % left.len()));
    }
    picked.sort();
    picked
}

impl EncryptionPage {
    pub fn new(state: Entity<AppState>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        cx.observe(&state, |_, _, cx| cx.notify()).detach();
        // (debug builds only) the test harness drives the steps (lane e2ee)
        #[cfg(debug_assertions)]
        cx.subscribe_in(
            &state,
            window,
            |this, _, ev: &crate::state::StateEvent, window, cx| {
                if let crate::state::StateEvent::Dev(crate::state::DevCommand { name, arg }) = ev {
                    this.dev(name, arg.trim(), window, cx);
                }
            },
        )
        .detach();
        if let Some(e) = crate::e2ee::get(cx) {
            cx.observe(&e, |this, _, cx| {
                if crate::e2ee::status(cx) == Status::Unlocked && this.passkeys.is_empty() {
                    this.load_passkeys(cx);
                }
                cx.notify();
            })
            .detach();
        }
        let mut this = Self {
            state,
            step: Step::Start,
            starting_over: false,
            words: Zeroizing::new(Vec::new()),
            positions: Vec::new(),
            answers: Vec::new(),
            wrong: false,
            busy: false,
            error: None,
            passkeys: Vec::new(),
            shown_words: None,
            held: None,
            _subs: Vec::new(),
        };
        if let Some(e2ee) = crate::e2ee::e2ee(cx) {
            crate::runtime::runtime().spawn(async move { e2ee.refresh().await });
        }
        if crate::e2ee::status(cx) == Status::Unlocked {
            this.load_passkeys(cx);
        }
        this
    }

    fn load_passkeys(&mut self, cx: &mut Context<Self>) {
        let Some(e2ee) = crate::e2ee::e2ee(cx) else {
            return;
        };
        let fut = crate::runtime::run(async move { e2ee.passkeys().await });
        cx.spawn(async move |this, cx| {
            let list = match fut.await {
                Ok(Ok(list)) => list,
                _ => Vec::new(),
            };
            let _ = this.update(cx, |this, cx| {
                this.passkeys = list;
                cx.notify();
            });
        })
        .detach();
    }

    /// `begin`: new keys and the words to write down
    fn begin(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(e2ee) = crate::e2ee::e2ee(cx) else {
            return;
        };
        match e2ee.begin_setup() {
            Ok(words) => {
                self.words = Zeroizing::new(words.split(' ').map(str::to_owned).collect());
                self.positions = confirm_positions();
                self.answers = (0..3)
                    .map(|_| cx.new(|cx| InputState::new(window, cx)))
                    .collect();
                self._subs =
                    self.answers
                        .iter()
                        .map(|a| {
                            cx.subscribe_in(a, window, |this, _, ev: &InputEvent, window, cx| {
                                match ev {
                                    InputEvent::PressEnter { .. } => this.finish(window, cx),
                                    InputEvent::Change => cx.notify(),
                                    _ => {}
                                }
                            })
                        })
                        .collect();
                self.wrong = false;
                self.error = None;
                self.step = Step::Words;
            }
            Err(e) => self.error = Some(e.kind()),
        }
        cx.notify();
    }

    fn cancel(&mut self, cx: &mut Context<Self>) {
        if let Some(e2ee) = crate::e2ee::e2ee(cx) {
            e2ee.cancel_setup();
        }
        self.words = Zeroizing::new(Vec::new());
        self.answers.clear();
        self._subs.clear();
        self.step = Step::Start;
        self.starting_over = false;
        cx.notify();
    }

    /// `finish`: the three words match, the person confirms who they are,
    /// then the wraps are saved and this session becomes a device
    fn finish(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.busy {
            return;
        }
        let ok = self.positions.iter().enumerate().all(|(i, &pos)| {
            self.answers
                .get(i)
                .is_some_and(|a| a.read(cx).value().trim().to_lowercase() == self.words[pos])
        });
        self.wrong = !ok;
        cx.notify();
        if !ok {
            return;
        }
        let start_over = self.starting_over;
        let page = cx.entity();
        crate::ui::modals::account::open_mfa_flow(
            window,
            cx,
            &self.state,
            move |ticket, _window, cx| {
                let Some(ticket) = ticket else { return };
                page.update(cx, |this, cx| this.save(ticket, start_over, cx));
            },
        );
    }

    fn save(&mut self, ticket: String, start_over: bool, cx: &mut Context<Self>) {
        let Some(e2ee) = crate::e2ee::e2ee(cx) else {
            return;
        };
        self.busy = true;
        cx.notify();
        let fut = crate::runtime::run(async move {
            e2ee.finish_setup(&ticket, start_over)
                .await
                .map_err(|e| e.kind())
        });
        cx.spawn(async move |this, cx| {
            let result = fut.await;
            let _ = this.update(cx, |this, cx| {
                this.busy = false;
                match result {
                    Ok(Ok(())) => {
                        this.words = Zeroizing::new(Vec::new());
                        this.answers.clear();
                        this._subs.clear();
                        this.step = Step::Start;
                        this.starting_over = false;
                        this.load_passkeys(cx);
                    }
                    Ok(Err(kind)) => {
                        this.error = Some(crate::errors::error_text(
                            &zrzur_core::codec::error_of_kind(&kind),
                        ))
                    }
                    Err(e) => this.error = Some(e.to_string()),
                }
                cx.notify();
            });
        })
        .detach();
    }

    /// New recovery words: confirm who you are, then show them once
    fn renew_words(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let page = cx.entity();
        crate::ui::modals::account::open_mfa_flow(
            window,
            cx,
            &self.state,
            move |ticket, _window, cx| {
                let Some(ticket) = ticket else { return };
                let Some(e2ee) = crate::e2ee::e2ee(cx) else {
                    return;
                };
                let fut = crate::runtime::run(async move {
                    e2ee.renew_words(&ticket)
                        .await
                        .map(|w| Zeroizing::new(w.to_string()))
                        .map_err(|e| e.kind())
                });
                page.update(cx, |_, cx| {
                    cx.spawn(async move |this, cx| {
                        let result = fut.await;
                        let _ = this.update(cx, |this, cx| {
                            match result {
                                Ok(Ok(words)) => this.shown_words = Some(words),
                                Ok(Err(kind)) => {
                                    this.error = Some(crate::errors::error_text(
                                        &zrzur_core::codec::error_of_kind(&kind),
                                    ))
                                }
                                Err(e) => this.error = Some(e.to_string()),
                            }
                            cx.notify();
                        });
                    })
                    .detach();
                });
            },
        );
    }

    fn remove_passkey(&mut self, id: String, window: &mut Window, cx: &mut Context<Self>) {
        let page = cx.entity();
        crate::ui::modals::account::open_mfa_flow(
            window,
            cx,
            &self.state,
            move |ticket, _window, cx| {
                let Some(ticket) = ticket else { return };
                let Some(e2ee) = crate::e2ee::e2ee(cx) else {
                    return;
                };
                let fut = crate::runtime::run(async move {
                    e2ee.remove_passkey(&id, &ticket)
                        .await
                        .map_err(|e| e.kind())
                });
                page.update(cx, |_, cx| {
                    cx.spawn(async move |this, cx| {
                        let _ = fut.await;
                        let _ = this.update(cx, |this, cx| this.load_passkeys(cx));
                    })
                    .detach();
                });
            },
        );
    }

    /// `WordGrid`: the 12 words, numbered, always left to right (English words)
    fn word_grid(words: &str, p: &crate::theme::Palette) -> gpui::Div {
        let words: Vec<&str> = words.split(' ').collect();
        let mut grid = div()
            .flex()
            .flex_col()
            .gap(px(8.))
            .px(px(16.))
            .py(px(14.))
            .rounded(px(crate::ui::kit::shape::field()))
            .bg(p.boxed)
            .font_family(crate::ui::reading::code_font())
            .text_size(px(14.));
        for (r, line) in words.chunks(3).enumerate() {
            // left to right in Arabic too: the words are English
            let mut cells = div().flex().flex_row().gap(px(16.));
            for (c, word) in line.iter().enumerate() {
                let n = r * 3 + c + 1;
                cells = cells.child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .flex()
                        .flex_row()
                        .gap(px(6.))
                        .child(div().text_color(p.fg_muted).child(format!("{n}.")))
                        .child(
                            div()
                                .font_weight(FontWeight::BOLD)
                                .text_color(p.fg_primary)
                                .child(word.to_string()),
                        ),
                );
            }
            grid = grid.child(cells);
        }
        grid
    }

    /// `Pad`: steps inside a section, with the rows' inner spacing
    fn pad() -> gpui::Div {
        div().flex().flex_col().gap(px(8.)).px(px(16.)).py(px(14.))
    }

    fn body_text(s: impl Into<SharedString>, p: &crate::theme::Palette) -> gpui::Div {
        div()
            .text_size(px(15.))
            .line_height(px(22.4))
            .text_color(p.fg_primary)
            .child(crate::ui::dir_text::says(s.into()))
    }

    /// `TurnOn`
    fn turn_on(
        &self,
        start_over: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> gpui::AnyElement {
        let p = colors(cx);
        let page = cx.entity();
        match self.step {
            Step::Start if !start_over => {
                let pg = page.clone();
                row("e2ee-turn-on", t("Turn on encryption"))
                    .icon(L::Lock)
                    .description(t("New direct messages and groups with people who turned it on too are encrypted. You get 12 recovery words: with them you unlock on a new device. Without them and without a passkey, encrypted messages cannot be recovered, not even by Zrzur."))
                    .control(
                        row_button(&p, "e2ee-turn-on-btn", t("Turn on"), Variant::Filled)
                            .when(self.busy, |d| d.opacity(0.5))
                            .on_click(move |_, window, cx| pg.update(cx, |this, cx| this.begin(window, cx))),
                    )
                    .into_any_element()
            }
            Step::Start => div().into_any_element(),
            Step::Words => {
                let (pg, pg2) = (page.clone(), page.clone());
                Self::pad()
                    .child(Self::body_text(t("Write these 12 words down, in order, and keep them somewhere safe. Anyone with them can read your encrypted messages."), &p))
                    .child(Self::word_grid(&Zeroizing::new(self.words.join(" ")), &p))
                    .child(
                        hrow()
                            .gap(px(8.))
                            .child(parts::button(&p, "e2ee-words-next", t("I wrote them down"), Variant::Filled).on_click(move |_, _, cx| {
                                pg.update(cx, |this, cx| {
                                    this.step = Step::Check;
                                    cx.notify();
                                })
                            }))
                            .child(parts::button(&p, "e2ee-words-cancel", t("Cancel"), Variant::Text).on_click(move |_, _, cx| pg2.update(cx, |this, cx| this.cancel(cx)))),
                    )
                    .into_any_element()
            }
            Step::Check => {
                let (pg, pg2) = (page.clone(), page.clone());
                let mut pad = Self::pad().child(Self::body_text(
                    t("Type these words from your list to check them."),
                    &p,
                ));
                for (i, &pos) in self.positions.iter().enumerate() {
                    let Some(input) = self.answers.get(i) else {
                        continue;
                    };
                    let focused = input.read(cx).focus_handle(cx).is_focused(window);
                    pad = pad.child(
                        div()
                            .flex()
                            .flex_col()
                            .items_on_start()
                            .child(
                                div()
                                    .text_size(px(12.))
                                    .line_height(px(16.))
                                    .font_weight(FontWeight::MEDIUM)
                                    .text_color(p.fg_primary)
                                    .child(tf("Word {0}", &[arg((pos + 1).to_string())])),
                            )
                            .child(
                                div()
                                    .mt(px(4.))
                                    .w_full()
                                    .max_w(px(280.))
                                    .px(px(10.))
                                    .py(px(8.))
                                    .rounded(px(crate::ui::kit::shape::field()))
                                    .border_1()
                                    .border_color(if focused {
                                        p.accent
                                    } else {
                                        parts::field_border()
                                    })
                                    .bg(p.field)
                                    .font_family(crate::ui::reading::code_font())
                                    .text_color(p.fg_primary)
                                    .child(Input::new(input).appearance(false).w_full()),
                            ),
                    );
                }
                if self.wrong {
                    pad = pad.child(
                        div()
                            .text_size(px(14.))
                            .line_height(px(20.))
                            .text_color(p.error)
                            .child(crate::ui::dir_text::says(t(
                                "A word does not match. Check your list.",
                            ))),
                    );
                }
                let finish_label = if start_over {
                    t("Start again")
                } else {
                    t("Turn on encryption")
                };
                pad.child(
                    hrow()
                        .gap(px(8.))
                        .child(
                            parts::button(&p, "e2ee-finish", finish_label, Variant::Filled)
                                .when(self.busy, |d| d.opacity(0.5))
                                .on_click(move |_, window, cx| {
                                    pg.update(cx, |this, cx| this.finish(window, cx))
                                }),
                        )
                        .child(
                            parts::button(&p, "e2ee-check-back", t("Back"), Variant::Text)
                                .on_click(move |_, _, cx| {
                                    pg2.update(cx, |this, cx| {
                                        this.step = Step::Words;
                                        cx.notify();
                                    })
                                }),
                        ),
                )
                .into_any_element()
            }
        }
    }
}

impl Render for EncryptionPage {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        // (security L2) while recovery words are on screen the window stays
        // out of screen shares and recordings
        let words_on_screen = self.step == Step::Words || self.shown_words.is_some();
        if words_on_screen != self.held.is_some() {
            crate::ui::stream_privacy::hold(words_on_screen, window);
            self.held = words_on_screen.then(|| window.window_handle().window_id());
        }
        let p = colors(cx);
        let status = crate::e2ee::status(cx);
        let page = cx.entity();
        let st = self.state.clone();
        let mut main = section(t("End-to-end encryption")).description(t("Direct messages and groups can be end-to-end encrypted: only the people in the chat can read them, on devices they unlocked. Zrzur's servers keep only data they cannot read. Who talks to whom, and when, is still visible to the server."));
        match status {
            Status::Unavailable => {
                main = main.row(
                    row("e2ee-off", t("Encryption is not available on this server.")).icon(L::Lock),
                );
            }
            Status::Loading => {
                main = main.row(row("e2ee-loading", t("Checking…")).icon(L::Lock));
            }
            Status::Off => {
                main = main.child(self.turn_on(false, window, cx));
            }
            Status::Locked | Status::Unlocking => {
                let unlocking = status == Status::Unlocking;
                main = main.row(
                    row("e2ee-locked", t("Locked on this device"))
                        .icon(L::Lock)
                        .description(t("Unlock with a passkey or your 12 recovery words to read and write encrypted chats here."))
                        .control(
                            row_button(&p, "e2ee-unlock", t("Unlock"), Variant::Filled)
                                .when(unlocking, |d| d.opacity(0.5))
                                .on_click(move |_, window, cx| {
                                    if !unlocking {
                                        crate::ui::modals::account::open_e2ee_unlock(window, cx, &st);
                                    }
                                }),
                        ),
                );
                if self.starting_over {
                    main = main.child(self.turn_on(true, window, cx));
                } else {
                    let pg = page.clone();
                    main = main.row(
                        row("e2ee-start-over", t("Lost your words and passkeys?"))
                            .icon(L::Key)
                            .description(t("Start again with new keys. Encrypted messages from before can no longer be read, by anyone. Your chats stay, and new messages are encrypted again."))
                            .control(
                                row_button(&p, "e2ee-start-over-btn", t("Start again"), Variant::Tonal)
                                    .when(unlocking, |d| d.opacity(0.5))
                                    .on_click(move |_, window, cx| {
                                        if unlocking {
                                            return;
                                        }
                                        // starting again: straight to the new words
                                        pg.update(cx, |this, cx| {
                                            this.starting_over = true;
                                            this.begin(window, cx);
                                        })
                                    }),
                            ),
                    );
                }
            }
            Status::Unlocked => {
                main = main.row(
                    row("e2ee-unlocked", t("Unlocked on this device"))
                        .icon(L::LockOpen)
                        .description(t("It locks by itself after 30 minutes without use, when you sign out or close the tab."))
                        .control(row_button(&p, "e2ee-lock", t("Lock now"), Variant::Tonal).on_click(|_, _, cx| crate::e2ee::lock(cx))),
                );
            }
        }
        let mut out = parts::page().child(main.render(&p));
        if status == Status::Unlocked {
            let mut ways = section(t("Ways to unlock"));
            for (i, id) in self.passkeys.iter().enumerate() {
                let (pg, id) = (page.clone(), id.clone());
                ways = ways.row(
                    row(
                        SharedString::from(format!("e2ee-passkey-{i}")),
                        tf("Passkey {0}", &[arg((i + 1).to_string())]),
                    )
                    .icon(L::Key)
                    .control(
                        row_button(
                            &p,
                            SharedString::from(format!("e2ee-passkey-remove-{i}")),
                            t("Remove"),
                            Variant::Tonal,
                        )
                        .on_click(move |_, window, cx| {
                            let id = id.clone();
                            pg.update(cx, |this, cx| this.remove_passkey(id, window, cx))
                        }),
                    ),
                );
            }
            let pg = page.clone();
            ways = ways.row(
                row("e2ee-new-words", t("New recovery words"))
                    .icon(L::Key)
                    .description(t("Your old words stop working once the new ones are made."))
                    .navigational()
                    .on_click(move |window, cx| {
                        pg.update(cx, |this, cx| this.renew_words(window, cx))
                    }),
            );
            if let Some(words) = self.shown_words.clone() {
                let pg = page.clone();
                ways = ways.child(
                    Self::pad().child(Self::word_grid(&words, &p)).child(
                        div().child(
                            parts::button(
                                &p,
                                "e2ee-words-done",
                                t("I wrote them down"),
                                Variant::Filled,
                            )
                            .on_click(move |_, _, cx| {
                                pg.update(cx, |this, cx| {
                                    this.shown_words = None;
                                    cx.notify();
                                })
                            }),
                        ),
                    ),
                );
            }
            out = out.child(ways.render(&p));
        }
        out.children(
            self.error
                .clone()
                .map(|e| parts::note(&p, e).text_color(p.error)),
        )
    }
}

#[cfg(debug_assertions)]
impl EncryptionPage {
    /// (lane e2ee, debug builds only) Drive the turn-on steps from the dev
    /// command file, as clicks would:
    ///   e2ee-page begin|next|back|cancel|finish
    ///   e2ee-confirm-words [file]   fill the three checks: from the words on
    ///                               screen, or from a file of 12 words
    fn dev(&mut self, name: &str, arg: &str, window: &mut Window, cx: &mut Context<Self>) {
        match (name, arg) {
            ("e2ee-page", "begin") => self.begin(window, cx),
            ("e2ee-page", "next") if self.step == Step::Words => {
                self.step = Step::Check;
                cx.notify();
            }
            ("e2ee-page", "back") if self.step == Step::Check => {
                self.step = Step::Words;
                cx.notify();
            }
            ("e2ee-page", "cancel") => self.cancel(cx),
            ("e2ee-page", "finish") => self.finish(window, cx),
            ("e2ee-confirm-words", file) => {
                let from_file: Option<Vec<String>> = (!file.is_empty())
                    .then(|| std::fs::read_to_string(file).ok())
                    .flatten()
                    .map(|w| w.split_whitespace().map(str::to_owned).collect());
                let words = from_file.unwrap_or_else(|| (*self.words).clone());
                for (i, &pos) in self.positions.clone().iter().enumerate() {
                    let word = words.get(pos).cloned().unwrap_or_default();
                    if let Some(input) = self.answers.get(i).cloned() {
                        input.update(cx, |s, cx| s.set_value(word, window, cx));
                    }
                }
                cx.notify();
            }
            _ => {}
        }
    }
}

impl Drop for EncryptionPage {
    /// The page went (settings closed) while words showed: the window
    /// comes back into screen capture
    fn drop(&mut self) {
        if let Some(window) = self.held {
            crate::ui::stream_privacy::release(window);
        }
    }
}
