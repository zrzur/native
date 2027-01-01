//! Screens. One module per area, mirroring the web client's folders.

pub mod avatar;
pub use zrzur_ui_kit::bidi_text; // (K38 split) in the kit crate
// lane select: selecting and copying message text
pub use zrzur_ui_kit::selection; // (K38 split) in the kit crate
// lane select: spell checking in text fields (Windows spell checker)
pub mod channel_glyph;
pub mod chat;
pub mod composer_files;
pub mod dock;
#[cfg(debug_assertions)]
pub mod selection_dev;
pub mod side;
pub mod spellcheck;
// (lane dnd) drag to reorder: channel list, tab strip
pub mod dnd;
pub use zrzur_ui_kit::emoji_data; // (K38 split) in the kit crate
// lane chatfx: message embeds
pub mod embeds;
// sites' own players playing in the message (WebView2 on Windows)
/// (0067) activities in voice rooms
pub mod activity;
pub mod emoji_box;
pub mod emoji_picker;
pub mod flag_emoji;
/// (0067) activities of bots: the box, the start card, the developer's tab
pub mod room_apps;
pub mod web_player;
// (lane parity) favourites, most used, skin tone
pub mod emoji_prefs;
pub mod frame;
pub mod friends;
pub mod gift_card;
pub mod home;
pub mod home_kit;
pub mod image_viewer;
/// (lane setx) text direction for sentences, user text and dates
pub use zrzur_ui_kit::dir_text; // (K38 split) in the kit crate
pub mod discover;
pub mod inbox;
pub mod invite_card;
pub mod requests;
pub mod voice_room_card;
// (lane dmove) Move your server from Discord (proposal 0047)
pub mod discord_move;
pub mod language_names;
pub mod link_open;
pub mod teams;
// lane routes
pub mod app_links;
pub mod discover_art;
pub mod jump;
/// (fixP) our own links: one builder and one reader (zrzur.cc first)
pub mod own_links;
// lane listrules: K34 listing requirements (server Discovery, bot Discover)
pub mod discover_listing;
pub mod discover_page;
pub mod discover_parts;
pub mod discover_tournaments;
pub mod login;
pub mod team_form;
pub mod team_manage;
pub mod team_page;
// lane passkey: passkey sign-in and adding a passkey (passkeys.ts)
pub mod passkey_flow;
pub use login::auth::take_pending_invite;
pub mod hide_all;
pub mod markdown;
pub mod math;
pub mod members;
pub mod menus;
pub mod modals;
pub mod pages;
pub mod people;
pub mod poll;
pub mod profile;
pub mod progress_bar;
pub mod rail;
pub mod settings;
pub mod shell;
pub mod sidebar;
pub mod stand_in;
pub mod stream_privacy;
pub mod time;
pub mod voice;
pub mod voice_channel;
pub mod voice_edge;
pub mod voice_mode;
pub mod voice_panel;
pub mod voice_settings;
pub mod voice_switch;
// (lane voicex) in-app tabs and split view; Screen layout's parts
pub mod screen_parts;
pub mod tabs;
// (lane screens) window sizes: phone/tablet/desktop layouts, monitors, side windows
pub mod screens;
// lane panels: side panels, forum, gates, bot interactions, message extras
pub mod forum;
pub mod gates;
pub mod interactions;
pub mod message_extras;
pub mod messages;
pub mod panels;
// lane kit: the shared design kit (one source of truth for every screen)
pub mod kit;
/// (scrolling) wheel speed, smooth scrolling, scrollbars: Settings › Accessibility
pub mod reading;
pub mod scrolling;
// (lane rtlfix) test: rows mirror in Arabic (kit::hrow, or `// ltr-ok`)
#[cfg(test)]
mod rtl_rows;
// (lane infra) test: screens hold no HTTP (named zrzur-core methods instead)
#[cfg(test)]
mod no_http;
// (K38 split) no new `fn hex` / `fn mix` copies (zrzur-design has them)
#[cfg(test)]
mod no_copies;

use gpui::prelude::*;
use gpui::{
    App, AppContext, Context, Entity, Hsla, IntoElement, ParentElement, Render, SharedString,
    Styled, Window, div, prelude::FluentBuilder, px,
};
use gpui_component::{ActiveTheme as _, Theme, ThemeMode, v_flex};
use zrzur_i18n::{Locale, t};

use crate::state::{AppState, Connection, Phase};
use crate::theme::Palette;

/// The palette as a global, so every view reads the same colours (in the kit crate).
pub use zrzur_ui_kit::{Colors, colors};

pub fn init(cx: &mut App) {
    cx.set_global(Colors(Palette::dark()));
    settings::init(cx);
    kit::focus::init(cx); // (lane kit) Tab / Shift+Tab
}

/// The language of the system, if Zrzur speaks it; else English.
pub fn system_locale() -> Locale {
    std::env::var("ZRZUR_LANG")
        .ok()
        .and_then(|l| Locale::from_tag(&l))
        .or_else(|| crate::session::load_locale().and_then(|l| Locale::from_tag(&l)))
        .or_else(|| sys_locale().and_then(|l| Locale::from_tag(&l)))
        .unwrap_or(Locale::En)
}

fn sys_locale() -> Option<String> {
    sys_locale::get_locale()
}

/// gpui-component's theme in Zrzur's colours. The mode change comes first:
/// it reloads the colours and would undo the edits.
pub fn apply_theme(rtl: bool, text_size: f32, cx: &mut App) {
    let p = colors(cx);
    // (lane kit, review items 5/15/16/17) the mode, the popover, the scrim
    // and the corners of the theme in effect
    let tk = kit::tokens(cx);
    Theme::change(
        if tk.dark {
            ThemeMode::Dark
        } else {
            ThemeMode::Light
        },
        None,
        cx,
    );
    Theme::update(cx, |t| {
        t.background = p.bg_chat;
        t.foreground = p.fg_primary;
        t.border = p.border_soft;
        t.input = p.field;
        t.muted = p.boxed;
        t.muted_foreground = p.fg_muted;
        t.accent = p.hover;
        t.accent_foreground = p.fg_primary;
        t.primary = p.accent;
        t.primary_hover = p.accent_hover;
        t.primary_active = p.accent_pressed;
        t.primary_foreground = gpui::white();
        t.button_primary = p.accent;
        t.button_primary_hover = p.accent_hover;
        t.button_primary_active = p.accent_pressed;
        t.button_primary_foreground = gpui::white();
        // `--z-popover-bg` (#11121C in Midnight Pulse), not the box colour
        t.popover = tk.popover_bg.flat();
        t.popover_foreground = p.fg_primary;
        // `--z-scrim` behind dialogs: rgb(3 4 8 / .72) dark, ink 45% light
        t.overlay = tk.scrim;
        t.title_bar = p.bg_app;
        t.title_bar_border = p.bg_app;
        t.sidebar = p.bg_sidebar;
        t.ring = p.accent_focus;
        t.caret = p.fg_primary;
        t.selection = p.accent.opacity(0.35);
        t.danger = p.danger;
        t.font_family = reading::ui_font();
        t.mono_font_family = reading::code_font();
        t.font_size = px(text_size);
        // `--z-shape-field` / `--z-shape-dialog`: follow the corner setting
        t.radius = px(tk.shape_field());
        t.radius_lg = px(tk.shape_dialog());
        // (scrolling) the scrollbars: no track, a soft thumb in the text
        // colour, stronger under the pointer (ui/scrolling.rs)
        t.scrollbar = gpui::transparent_black();
        t.scrollbar_thumb = p.fg_primary.opacity(0.22);
        t.scrollbar_thumb_hover = p.fg_primary.opacity(0.4);
    });
    reading::theme_applied(cx);
    scrolling::apply(cx);
    let dir = if rtl {
        gpui_base::LayoutDirection::Rtl
    } else {
        gpui_base::LayoutDirection::Ltr
    };
    dir.set_global(cx);
}

/// A message with positional `{0}`, `{1}` … arguments.
pub use zrzur_ui_kit::{arg, tf}; // (K38 split) in the kit crate

pub use zrzur_ui_kit::is_rtl;

/// The window's root view: title bar, then sign-in or the app.
pub struct ZrzurApp {
    state: Entity<AppState>,
    login: Option<Entity<login::LoginView>>,
    shell: Option<Entity<shell::Shell>>,
    settings: Option<Entity<settings::SettingsView>>,
    /// Zrzur Voice, the small window (voice_mode.rs)
    voice_mode: Option<Entity<voice_mode::VoiceModeView>>,
    /// start-up timing marks written (startup.rs)
    startup_frame: bool,
    startup_ready: bool,
}

impl ZrzurApp {
    pub fn new(state: Entity<AppState>, _window: &mut Window, cx: &mut Context<Self>) -> Self {
        cx.observe(&state, |_, _, cx| cx.notify()).detach();
        cx.subscribe(&state, |this, state, ev: &crate::state::StateEvent, cx| {
            if matches!(ev, crate::state::StateEvent::LanguageChanged) {
                activity::language_changed(cx);
                let rtl = zrzur_i18n::locale().is_rtl();
                let size = state.read(cx).text_size;
                apply_theme(rtl, size, cx);
                // views keep translated texts: make them again
                this.login = None;
                this.shell = None;
                this.voice_mode = None;
                cx.refresh_windows();
            }
        })
        .detach();
        Self {
            state,
            login: None,
            shell: None,
            settings: None,
            voice_mode: None,
            startup_frame: false,
            startup_ready: false,
        }
    }
}

/// Set when the open session ended elsewhere and another account took its
/// place: the app root then opens `SignedOutModal` once.
pub static SIGNED_OUT_NOTICE: std::sync::atomic::AtomicBool =
    std::sync::atomic::AtomicBool::new(false);

impl Render for ZrzurApp {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        // streamer mode: before anything of this frame is built
        stream_privacy::main_window(self.state.read(cx), window, cx);
        let p = colors(cx);
        let phase = self.state.read(cx).phase.clone();
        // pictures decode at the size they are shown (image_cache::fit_shown)
        crate::image_cache::set_scale(window.scale_factor());
        // players not drawn in this frame hide (web_player)
        web_player::after_frame(window);
        activity::after_frame(window);
        // start-up timing (startup.rs)
        crate::startup::mark("first render");
        crate::startup::count_render();
        crate::ui::messages::scroll_perf::window_start();
        if !std::mem::replace(&mut self.startup_frame, true) {
            window.on_next_frame(|_, _| crate::startup::mark("first frame drawn"));
        }
        if self.state.read(cx).store.ready && !std::mem::replace(&mut self.startup_ready, true) {
            crate::startup::mark("Ready: servers and channels known");
            window.on_next_frame(|_, cx| {
                crate::startup::mark("first usable frame drawn");
                // memory once settled (perf: what idle costs)
                cx.spawn(async move |cx: &mut gpui::AsyncApp| {
                    cx.background_executor()
                        .timer(std::time::Duration::from_secs(20))
                        .await;
                    crate::startup::mark("idle, 20 s after the first usable frame");
                })
                .detach();
            });
        }
        if phase != Phase::SignedOut
            && SIGNED_OUT_NOTICE.swap(false, std::sync::atomic::Ordering::Relaxed)
        {
            let st = self.state.clone();
            window.defer(cx, move |window, cx| {
                crate::ui::modals::account::open_signed_out(window, cx, &st);
            });
        }
        let connection = self.state.read(cx).connection.clone();
        let error = self.state.read(cx).error.clone();

        let body = match phase {
            Phase::SignedOut => {
                self.shell = None;
                self.voice_mode = None;
                let state = self.state.clone();
                let login = self
                    .login
                    .get_or_insert_with(|| cx.new(|cx| login::LoginView::new(state, window, cx)));
                login.clone().into_any_element()
            }
            Phase::Starting | Phase::Connecting if self.state.read(cx).store.ready == false => {
                pages::loading_screen::loading_screen(p.bg_app, p.fg_primary, window, cx)
                    .into_any_element()
            }
            _ if self.state.read(cx).settings.is_some() => {
                // Zrzur Voice has a few of these pages; the rest need the whole app
                if voice_mode::on()
                    && !self
                        .state
                        .read(cx)
                        .settings
                        .as_ref()
                        .is_some_and(voice_mode::has_settings)
                {
                    window.defer(cx, voice_mode::whole_for_settings);
                }
                let target = self.state.read(cx).settings.clone().expect("checked");
                let state = self.state.clone();
                let view = self
                    .settings
                    .get_or_insert_with(|| {
                        cx.new(|cx| settings::SettingsView::new(state, target.clone(), window, cx))
                    })
                    .clone();
                view.update(cx, |v, cx| v.set_target(target, cx));
                view.into_any_element()
            }
            // Zrzur Voice: the small window; the whole app's views are let go
            _ if voice_mode::on() => {
                self.settings = None; // the settings pages go with it
                self.login = None;
                if self.shell.take().is_some() {
                    crate::image_cache::shared(cx).update(cx, |c, cx| c.release_all(window, cx));
                }
                let state = self.state.clone();
                self.voice_mode
                    .get_or_insert_with(|| {
                        cx.new(|cx| voice_mode::VoiceModeView::new(state, window, cx))
                    })
                    .clone()
                    .into_any_element()
            }
            _ => {
                self.voice_mode = None;
                self.settings = None;
                self.login = None;
                // signed in: the invite kept while signing in opens once
                // (`takePendingInvite`)
                if self.shell.is_none()
                    && let Some(code) = take_pending_invite()
                {
                    let st = self.state.clone();
                    window.defer(cx, move |window, cx| {
                        crate::ui::modals::invite_preview(window, cx, &st, &code);
                    });
                }
                if self.shell.is_none() {
                    // (lane pagesx) `ActivityIntro`: the one-time activity question
                    let st = self.state.clone();
                    window.defer(cx, move |window, cx| {
                        pages::activity_intro::maybe_open(&st, window, cx)
                    });
                }
                // (lane gaps) `policyAttentionRequired`: Ready's policy
                // changes open "Review policy changes" (once per run)
                if !self.state.read(cx).store.policy_changes.is_empty() {
                    let changes = self
                        .state
                        .update(cx, |s, _| std::mem::take(&mut s.store.policy_changes));
                    let items: Vec<_> = changes
                        .iter()
                        .filter_map(modals::misc::PolicyItem::from_value)
                        .collect();
                    if !items.is_empty() {
                        let st = self.state.clone();
                        window.defer(cx, move |window, cx| {
                            modals::misc::open_policy_change(window, cx, &st, items);
                        });
                    }
                }
                let state = self.state.clone();
                let shell = self
                    .shell
                    .get_or_insert_with(|| cx.new(|cx| shell::Shell::new(state, window, cx)));
                shell.clone().into_any_element()
            }
        };

        // (lane motion) the start cover: only the mark until the app below
        // is laid out, then it fades into the app (pages/loading_screen.rs)
        let boot_cover = if phase != Phase::SignedOut
            && !(matches!(phase, Phase::Starting | Phase::Connecting)
                && !self.state.read(cx).store.ready)
        {
            pages::loading_screen::cover(p.bg_app, p.fg_primary, window, cx)
        } else {
            None
        };
        let status: Option<(SharedString, Hsla)> = match connection {
            _ if phase == Phase::SignedOut => None,
            Connection::Online => None,
            Connection::Connecting(n) if n > 0 => {
                Some((t("Zrzur is reconnecting…").into_owned().into(), p.warning))
            }
            Connection::Offline { .. } => {
                Some((t("Zrzur is reconnecting…").into_owned().into(), p.warning))
            }
            _ => None,
        };

        // the web's Titlebar: reconnecting replaces the place in the centre,
        // on the frame tinted with the warning colour
        let signed_in = phase != Phase::SignedOut;
        let reconnecting = status
            .as_ref()
            .map(|(text, _)| text.clone())
            .filter(|_| !pages::loading_screen::covering());
        let bar_bg = status
            .as_ref()
            .filter(|_| !pages::loading_screen::covering())
            .map(|(_, color)| frame::mix(*color, frame::tok::bg_frame(), 0.18))
            .unwrap_or(frame::tok::bg_frame());
        #[cfg(windows)]
        let whole_screen = activity::full::here(window);
        #[cfg(not(windows))]
        let whole_screen = false;
        let bar = {
            let s = self.state.read(cx);
            frame::title_bar(
                if signed_in && !pages::loading_screen::covering() {
                    Some(s)
                } else {
                    None
                },
                Some(&self.state),
                reconnecting,
                bar_bg,
                window,
                cx,
            )
        };
        // Zrzur Voice as its arrow at the side of the screen: nothing else
        if voice_mode::on() && voice_edge::shown() == voice_edge::Shown::Tab {
            return kit::focus::root(v_flex())
                .size_full()
                .font_family(cx.theme().font_family.clone())
                .child(body)
                .into_any_element();
        }
        let whole = kit::focus::root(v_flex())
            .size_full()
            .bg(p.bg_app)
            .text_color(p.fg_primary)
            .font_family(cx.theme().font_family.clone())
            // (lane overlay) "Zrzur title bar" off: the system draws its own
            // over the whole screen an activity stands alone
            .when(
                crate::desktop::started().custom_frame && !whole_screen,
                |d| d.child(bar),
            )
            .when_some(error, |d, e| {
                let state = self.state.clone();
                // (lane people) a sentence in the interface's direction (the
                // Arabic full stop on its end), with a close button; it also
                // goes by itself (AppState::fail)
                let close = state.clone();
                d.child(
                    crate::ui::kit::hrow()
                        .id("app-error")
                        .w_full()
                        .px_3()
                        .py_1()
                        .gap_2()
                        .justify_center()
                        .bg(p.error.opacity(0.16))
                        .text_sm()
                        .text_color(p.error)
                        .cursor_pointer()
                        .on_click(move |_, _, cx| state.update(cx, |s, cx| s.clear_error(cx)))
                        .child(div().min_w_0().child(crate::ui::dir_text::says(&e)))
                        .child(
                            div()
                                .id("app-error-close")
                                .flex_none()
                                .rounded(px(4.))
                                .hover(|d| d.bg(p.error.opacity(0.16)))
                                .tooltip(crate::ui::kit::tooltip::tooltip(t("Close").into_owned()))
                                .on_click(move |_, _, cx| {
                                    cx.stop_propagation();
                                    close.update(cx, |s, cx| s.clear_error(cx))
                                })
                                .child(crate::ui::kit::icon::icon("x", 14., p.error)),
                        ),
                )
            })
            // every picture below is held by the app's bounded cache (image_cache.rs)
            .child(
                div()
                    .flex_1()
                    .min_h_0()
                    .relative()
                    .child(
                        gpui::image_cache(crate::image_cache::shared(cx))
                            .size_full()
                            .child(body),
                    )
                    .children(boot_cover),
            )
            // the profile card beside a name (ui/profile/card.rs)
            // (perf) in the same picture cache as the chat: an avatar already
            // shown is not fetched and decoded a second time for the card
            .child(
                gpui::image_cache(crate::image_cache::shared(cx))
                    .child(crate::ui::profile::card_overlay(cx)),
            )
            // the server tag's card (ui/profile/server_card.rs), above dialogs
            .child(
                gpui::image_cache(crate::image_cache::shared(cx))
                    .child(crate::ui::profile::server_card::overlay(cx)),
            )
            // the context menus (ui/menus): drawn above everything, dialogs included
            .child(menus::overlay(cx))
            // the snackbars (ui/kit): last, over everything
            .children(crate::ui::kit::snackbar::snackbar_host(cx))
            // (perf) `ZRZUR_PERF_SCROLL`: the frame's end (messages/scroll_perf.rs)
            .children(crate::ui::messages::scroll_perf::window_probe());
        #[cfg(debug_assertions)]
        let whole = whole.children(stream_privacy::test_mark(window));
        let whole = whole.into_any_element();
        if voice_mode::on() && voice_edge::shown() == voice_edge::Shown::Out {
            return voice_edge::with_handle(whole, &self.state);
        }
        whole
    }
}

fn splash(p: &Palette, text: &str) -> impl IntoElement {
    v_flex()
        .size_full()
        .items_center()
        .justify_center()
        .gap_3()
        .bg(p.bg_app)
        .child(
            div()
                .text_2xl()
                .font_weight(gpui::FontWeight::BOLD)
                .text_color(p.accent_text)
                .child("Zrzur"),
        )
        .child(
            div()
                .text_sm()
                .text_color(p.fg_muted)
                .child(text.to_owned()),
        )
}

/// Runs a core API call off the UI thread and hands the result (or the
/// error in the person's language) back to a view.
pub fn api_call<V, T, Fut>(
    state: &Entity<AppState>,
    cx: &mut Context<V>,
    call: impl FnOnce(zrzur_core::Api) -> Fut,
    done: impl FnOnce(&mut V, Result<T, String>, &mut Context<V>) + 'static,
) where
    V: 'static,
    T: Send + 'static,
    Fut: std::future::Future<Output = Result<T, zrzur_core::ApiError>> + Send + 'static,
{
    let Some(api) = state.read(cx).api.clone() else {
        return;
    };
    let fut = call(api);
    cx.spawn(async move |this, cx| {
        let result = match crate::runtime::run(fut).await {
            Ok(Ok(v)) => Ok(v),
            Ok(Err(e)) => Err(crate::errors::error_text(&e)),
            Err(e) => Err(e.to_string()),
        };
        let _ = this.update(cx, |view, cx| done(view, result, cx));
    })
    .detach();
}
