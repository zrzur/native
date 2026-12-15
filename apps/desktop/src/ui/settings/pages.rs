//! The user settings pages the desktop app shows in the web's layout
//! before their feature is native. Each fn names the web file it ports.
//! Switches and choices here keep their state for the session only.

use std::collections::HashMap;

use gpui::{Context, Entity, FontWeight, IntoElement, ParentElement, Render, SharedString, Styled, Window, div, px};
use gpui_kit_assets::IconName as L;
use zrzur_i18n::t;

use super::parts::{self, Variant, hrow, row, row_button, section, segmented, slider, slider_value, text, toggle, untitled};
use crate::state::{AppState, SettingsTarget};
use crate::ui::colors;

pub struct StaticPage {
    state: Entity<AppState>,
    page: String,
    flags: HashMap<&'static str, bool>,
    choice: HashMap<&'static str, &'static str>,
}

impl StaticPage {
    pub fn new(state: Entity<AppState>, page: String, cx: &mut Context<Self>) -> Self {
        cx.observe(&state, |_, _, cx| cx.notify()).detach();
        let flags = HashMap::from([("profile_effects", true), ("name_styles", true), ("blur", true)]);
        Self { state, page, flags, choice: HashMap::new() }
    }

    /// A switch that keeps its state in this page.
    fn switch(&self, key: &'static str, cx: &mut Context<Self>) -> impl IntoElement {
        let p = colors(cx);
        let page = cx.entity();
        toggle(&p, SharedString::from(format!("sw-{key}")), self.flags.get(key).copied().unwrap_or(false), move |v, _, cx| {
            page.update(cx, |this, cx| {
                this.flags.insert(key, v);
                cx.notify();
            })
        })
    }

    fn pick(&self, key: &'static str, default: &'static str, options: Vec<(&'static str, &str)>, cx: &mut Context<Self>) -> impl IntoElement {
        let p = colors(cx);
        let page = cx.entity();
        let value = self.choice.get(key).copied().unwrap_or(default);
        segmented(
            &p,
            key,
            &value,
            options.into_iter().map(|(v, l)| (v, SharedString::from(t(l).into_owned()), None)).collect(),
            move |v, _, cx| {
                page.update(cx, |this, cx| {
                    this.choice.insert(key, v);
                    cx.notify();
                })
            },
        )
    }

    fn go(&self, page: &'static str) -> impl Fn(&mut Window, &mut gpui::App) + 'static {
        let st = self.state.clone();
        move |_, cx| st.update(cx, |s, cx| s.open_settings(SettingsTarget::User(page.into()), cx))
    }

    /// `Encryption.tsx`
    fn encryption(&self, p: &crate::theme::Palette) -> gpui::Div {
        parts::page().child(
            section(t("End-to-end encryption"))
                .description(t("Direct messages and groups can be end-to-end encrypted: only the people in the chat can read them, on devices they unlocked. Zrzur's servers keep only data they cannot read. Who talks to whom, and when, is still visible to the server."))
                .row(row("e2ee-off", t("Encryption is not available on this server.")).icon(L::Lock))
                .render(p),
        )
    }

    /// `Accessibility.tsx`
    fn accessibility(&self, cx: &mut Context<Self>) -> gpui::Div {
        let p = colors(cx);
        let size = self.state.read(cx).text_size;
        let st = self.state.clone();
        parts::page()
            .child(
                section(t("Motion"))
                    .row(
                        row("ac-motion", t("Reduce motion"))
                            .icon(L::PersonStanding)
                            .description(format!("{} {}", t("Swaps movement and zoom for short fades."), t("Your device allows full motion.")))
                            .control(self.pick("reduce_motion", "system", vec![("system", "Follow device"), ("on", "Reduce"), ("off", "Full")], cx)),
                    )
                    .row(row("ac-anim", t("All animation settings")).icon(L::Sparkles).navigational().on_click(self.go("appearance")))
                    .render(&p),
            )
            .child(
                section(t("Reading"))
                    .row(row("ac-size", t("Message text size")).icon(L::CaseSensitive).control(
                        hrow()
                            .items_center()
                            .gap(px(12.))
                            .child(slider(&p, "ac-size-s", (size - 12.) / 8., 188., move |f, _, cx| {
                                let v = (12. + f * 8.).round();
                                st.update(cx, |s, cx| {
                                    if (s.text_size - v).abs() > 0.1 {
                                        s.set_text_size(v, cx)
                                    }
                                })
                            }))
                            .child(slider_value(&p, format!("{size:.0}px"))),
                    ))
                    .render(&p),
            )
            .child(
                section(t("Contrast"))
                    .row(
                        row("ac-contrast", t("High Contrast"))
                            .icon(L::SunMoon)
                            .description(t("Pure black and white with a bright accent, larger text, clear focus rings and underlined links, for low vision and bright screens."))
                            .control(self.switch("high_contrast", cx)),
                    )
                    .row(
                        row("ac-blur", t("Transparency and blur"))
                            .icon(L::Sparkles)
                            .description(t("Frosted menus and overlays. Turn off on older computers."))
                            .control(self.switch("blur", cx)),
                    )
                    .render(&p),
            )
    }

    /// `Keybinds.tsx`: the reference list with its keys.
    fn keybinds(&self, cx: &mut Context<Self>) -> gpui::Div {
        let p = colors(cx);
        let kbd = |k: &str| {
            div()
                .px(px(6.))
                .min_w(px(22.))
                .h(px(22.))
                .flex()
                .items_center()
                .justify_center()
                .rounded(px(10.))
                .bg(p.field)
                .border_1()
                .border_color(parts::field_border())
                .child(text(k.to_owned(), 12., 16., FontWeight::SEMIBOLD, p.fg_secondary))
        };
        let keys = |combos: &[&[&str]]| {
            let mut r = hrow().gap(px(8.)).items_center();
            for (i, combo) in combos.iter().enumerate() {
                if i > 0 {
                    r = r.child(text("/", 12., 16., FontWeight::NORMAL, p.fg_muted));
                }
                let mut c = hrow().gap(px(4.));
                for k in combo.iter() {
                    c = c.child(kbd(k));
                }
                r = r.child(c);
            }
            r
        };
        let entry = |id: &'static str, title: &str, desc: Option<&str>, combos: &[&[&str]]| {
            let r = row(id, t(title)).control(keys(combos));
            match desc {
                Some(d) => r.description(t(d)),
                None => r,
            }
        };
        let reset = untitled().row(
            row("kb-reset", t("Reset all shortcuts")).icon(L::RotateCcw).control(row_button(&p, "kb-reset-b", t("Reset"), Variant::Tonal)),
        );
        let calls = section(t("Calls"))
            .row(entry("kb-mute", "Mute or unmute", None, &[&["Ctrl", "Shift", "M"]]))
            .row(entry("kb-deafen", "Deafen or undeafen", None, &[&["Ctrl", "Shift", "D"]]))
            .row(entry("kb-accept", "Accept a call", None, &[&["Ctrl", "Shift", "Enter"]]))
            .row(entry("kb-decline", "Decline a call", None, &[&["Ctrl", "Shift", "Backspace"]]))
            .row(entry("kb-corner", "Move the small call card to another corner", Some("While the card is focused."), &[&["←"], &["→"], &["↑"], &["↓"]]));
        let messages = section(t("Messages"))
            .row(entry("kb-send", "Send", None, &[&["Enter"]]))
            .row(entry("kb-newline", "New line", None, &[&["Shift", "Enter"]]))
            .row(entry("kb-suggest", "Accept a suggestion", Some("While names or emoji are suggested."), &[&["Tab"], &["Enter"]]))
            .row(entry("kb-bold", "Bold text", None, &[&["Ctrl", "B"]]))
            .row(entry("kb-italic", "Italic text", None, &[&["Ctrl", "I"]]))
            .row(entry("kb-underline", "Underlined text", None, &[&["Ctrl", "U"]]))
            .row(entry("kb-edit-last", "Edit your last message", Some("When the message box is empty."), &[&["↑"]]))
            .row(entry("kb-cancel-edit", "Cancel editing", None, &[&["Esc"]]))
            .row(entry("kb-newest", "Jump to the newest message", Some("Also marks the channel as read."), &[&["Esc"]]))
            .row(entry("kb-scroll", "Scroll the messages", None, &[&["Page Up"], &["Page Down"]]));
        parts::page().child(reset.render(&p)).child(calls.render(&p)).child(messages.render(&p))
    }

    /// `SaveData.tsx`
    fn save_data(&self, cx: &mut Context<Self>) -> gpui::Div {
        let p = colors(cx);
        let change = |id: &'static str, icon: L, s: &str| row(id, t(s)).icon(icon);
        parts::page()
            .child(
                untitled()
                    .description(t("For weak or metered internet."))
                    .row(row("sd-on", t("On this device")).icon(L::CloudDownload).control(self.switch("save_data", cx)))
                    .render(&p),
            )
            .child(
                section(t("What changes while it is on"))
                    .row(change("sd-gif", L::Film, "GIFs and videos do not load or play until you tap them."))
                    .row(change("sd-emoji", L::FaceSlightlySmiling, "Animated emoji show still."))
                    .row(change("sd-camera", L::Video, "Your own camera is sent smaller."))
                    .render(&p),
            )
    }

    /// `Advanced.tsx`
    fn advanced(&self, cx: &mut Context<Self>) -> gpui::Div {
        let p = colors(cx);
        let mut setting = |key: &'static str, icon: L, title: &str, desc: &str, cx: &mut Context<Self>| {
            row(SharedString::from(format!("adv-{key}")), t(title)).icon(icon).description(t(desc)).control(self.switch(key, cx))
        };
        let display = section(t("Display"))
            .row(setting("compact_mode", L::List, "Compact mode", "Fit more messages on screen with tighter spacing.", cx))
            .row(setting(
                "profile_effects",
                L::Sparkles,
                "Show profile effects",
                "Play the short effects people add to their profiles. They never play with reduced motion on.",
                cx,
            ))
            .row(setting(
                "name_styles",
                L::CaseSensitive,
                "Show name styles",
                "Fonts, colours and effects people chose for their names. Off shows every name plain.",
                cx,
            ));
        let features = section(t("New features"))
            .row(setting(
                "video_tab",
                L::Play,
                "Video tab",
                "Watch a video or a live stream from YouTube, Kick, Twitch and 25 sites large, beside the chat. Adds “Watch large” under videos in messages.",
                cx,
            ))
            .row(setting(
                "own_window",
                L::AppWindow,
                "Open in a new window",
                "Open a channel or a tab in a window of its own, for a second screen beside a game.",
                cx,
            ));
        let dev = section(t("Developer tools")).row(setting("copy_id", L::Copy, "Show “Copy ID” in context menus", "Copy the ID of a user, message, channel or server.", cx));
        parts::page().child(display.render(&p)).child(features.render(&p)).child(dev.render(&p))
    }

    /// `support/ContactSupport.tsx`
    fn support(&self, p: &crate::theme::Palette) -> gpui::Div {
        parts::page()
            .child(
                untitled()
                    .row(
                        row("sup-write", t("Write to support"))
                            .icon(L::Headset)
                            .description(t("Ask the Zrzur team about your account, payments, safety or anything else. We answer here."))
                            .navigational(),
                    )
                    .render(p),
            )
            .child(section(t("Your tickets")).row(row("sup-none", t("You haven't written to support yet.")).icon(L::Inbox)).render(p))
    }

    /// `Feedback.tsx`
    fn feedback(&self, p: &crate::theme::Palette) -> gpui::Div {
        parts::page().child(
            untitled()
                .row(
                    row("fb-bug", t("Report a bug"))
                        .icon(L::Bug)
                        .description(t("Send a bug or a private security report to the Zrzur team and follow its status. Verified reports earn Bug Hunter."))
                        .navigational(),
                )
                .row(
                    row("fb-idea", t("Suggest a feature or send feedback"))
                        .icon(L::MessageSquareText)
                        .description(t("Write to the Zrzur team. Your message is read by people and you get the answer in Contact support."))
                        .navigational()
                        .on_click(self.go("support")),
                )
                .render(p),
        )
    }

    /// `connections/Connections.tsx`: one section per service.
    fn connections(&self, p: &crate::theme::Palette) -> gpui::Div {
        let mut page = parts::page();
        for (name, icon) in [
            ("Steam", L::Gamepad2),
            ("Twitch", L::Tv),
            ("GitHub", L::Github),
            ("Battle.net", L::Gamepad),
            ("Spotify", L::Music),
            ("Xbox", L::Gamepad2),
            ("PlayStation", L::Gamepad2),
            ("Bluesky", L::Cloud),
        ] {
            page = page.child(
                section(name)
                    .row(row(SharedString::from(format!("conn-{name}")), crate::ui::tf("{0} can't be linked on this server yet.", &[crate::ui::arg(name)])).icon(icon))
                    .render(p),
            );
        }
        page
    }

    /// Pages whose web content needs a feature the desktop app does not
    /// have yet: the web's empty state.
    fn empty(&self, p: &crate::theme::Palette, icon: L, title: &str) -> gpui::Div {
        parts::page().child(untitled().row(row("empty", t(title)).icon(icon)).render(p))
    }
}

impl Render for StaticPage {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let p = colors(cx);
        match self.page.as_str() {
            "encryption" => self.encryption(&p),
            "accessibility" => self.accessibility(cx),
            "keybinds" => self.keybinds(cx),
            "data" => self.save_data(cx),
            "advanced" => self.advanced(cx),
            "support" => self.support(&p),
            "feedback" | "reports" => self.feedback(&p),
            "connections" => self.connections(&p),
            "sounds" => super::notifications::sounds(&p),
            "activity" => self.empty(&p, L::Activity, "Not shared."),
            "connected-apps" => self.empty(&p, L::Bot, "No apps are connected to your account."),
            "server-profiles" => self.empty(&p, L::UsersRound, "You're not in any servers yet"),
            "badges" => self.empty(&p, L::Award, "No badges yet. Each one below says how to earn it."),
            "stickers" => self.empty(&p, L::Sticker, "No stickers yet"),
            "camera" => self.empty(&p, L::Video, "Camera"),
            "screen" => self.empty(&p, L::MonitorUp, "Screen share"),
            "game-keys" => self.empty(&p, L::Keyboard, "Keys in games"),
            _ => div(),
        }
    }
}
