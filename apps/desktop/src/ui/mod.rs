//! Screens. One module per area, mirroring the web client's folders.

pub mod avatar;
pub mod chat;
pub mod friends;
pub mod login;
pub mod markdown;
pub mod members;
pub mod rail;
pub mod shell;
pub mod sidebar;
pub mod time;

use gpui::prelude::*;
use gpui::{
    App, AppContext, Context, Entity, Hsla, IntoElement, ParentElement, Render, SharedString, Styled, Window, div,
    prelude::FluentBuilder, px,
};
use gpui_component::{ActiveTheme as _, Theme, ThemeMode, TitleBar, h_flex, v_flex};
use zrzur_i18n::{Locale, t};

use crate::state::{AppState, Connection, Phase};
use crate::theme::{Palette, UI_FONT};

/// The palette as a global, so every view reads the same colours.
pub struct Colors(pub Palette);
impl gpui::Global for Colors {}

pub fn colors(cx: &App) -> Palette {
    cx.global::<Colors>().0
}

pub fn init(cx: &mut App) {
    cx.set_global(Colors(Palette::dark()));
}

/// The language of the system, if Zrzur speaks it; else English.
pub fn system_locale() -> Locale {
    std::env::var("ZRZUR_LANG")
        .ok()
        .and_then(|l| Locale::from_tag(&l))
        .or_else(|| sys_locale().and_then(|l| Locale::from_tag(&l)))
        .unwrap_or(Locale::En)
}

fn sys_locale() -> Option<String> {
    std::env::var("LANG").ok().or_else(|| std::env::var("LC_ALL").ok())
}

/// gpui-component's theme in Zrzur's colours. The mode change comes first:
/// it reloads the colours and would undo the edits.
pub fn apply_theme(rtl: bool, cx: &mut App) {
    let p = colors(cx);
    Theme::change(ThemeMode::Dark, None, cx);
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
        t.popover = p.boxed;
        t.popover_foreground = p.fg_primary;
        t.title_bar = p.bg_app;
        t.title_bar_border = p.bg_app;
        t.sidebar = p.bg_sidebar;
        t.ring = p.accent_focus;
        t.caret = p.fg_primary;
        t.selection = p.accent.opacity(0.35);
        t.danger = p.danger;
        t.font_family = UI_FONT.into();
        t.font_size = px(15.);
        t.radius = px(8.);
        t.radius_lg = px(12.);
    });
    let dir = if rtl { gpui_base::LayoutDirection::Rtl } else { gpui_base::LayoutDirection::Ltr };
    dir.set_global(cx);
}

/// A message with positional `{0}`, `{1}` … arguments.
pub fn tf(key: &str, args: &[zrzur_i18n::Arg<'_>]) -> String {
    const NAMES: [&str; 6] = ["0", "1", "2", "3", "4", "5"];
    let named: Vec<(&str, zrzur_i18n::Arg<'_>)> = args.iter().cloned().enumerate().map(|(i, a)| (NAMES[i.min(5)], a)).collect();
    zrzur_i18n::t_args(key, &named)
}

pub fn arg(value: impl Into<String>) -> zrzur_i18n::Arg<'static> {
    zrzur_i18n::Arg::Str(std::borrow::Cow::Owned(value.into()))
}

pub fn is_rtl() -> bool {
    zrzur_i18n::locale().is_rtl()
}

/// The window's root view: title bar, then sign-in or the app.
pub struct ZrzurApp {
    state: Entity<AppState>,
    login: Option<Entity<login::LoginView>>,
    shell: Option<Entity<shell::Shell>>,
}

impl ZrzurApp {
    pub fn new(state: Entity<AppState>, _window: &mut Window, cx: &mut Context<Self>) -> Self {
        cx.observe(&state, |_, _, cx| cx.notify()).detach();
        Self { state, login: None, shell: None }
    }
}

impl Render for ZrzurApp {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let p = colors(cx);
        let phase = self.state.read(cx).phase.clone();
        let connection = self.state.read(cx).connection.clone();
        let error = self.state.read(cx).error.clone();

        let body = match phase {
            Phase::SignedOut => {
                self.shell = None;
                let state = self.state.clone();
                let login = self.login.get_or_insert_with(|| cx.new(|cx| login::LoginView::new(state, window, cx)));
                login.clone().into_any_element()
            }
            Phase::Starting | Phase::Connecting if self.state.read(cx).store.ready == false => {
                splash(&p, &t("Connecting…")).into_any_element()
            }
            _ => {
                self.login = None;
                let state = self.state.clone();
                let shell = self.shell.get_or_insert_with(|| cx.new(|cx| shell::Shell::new(state, window, cx)));
                shell.clone().into_any_element()
            }
        };

        let status: Option<(SharedString, Hsla)> = match connection {
            _ if phase == Phase::SignedOut => None,
            Connection::Online => None,
            Connection::Connecting(n) if n > 0 => Some((t("Reconnecting…").into_owned().into(), p.warning)),
            Connection::Offline { .. } => Some((t("Reconnecting…").into_owned().into(), p.warning)),
            _ => None,
        };

        v_flex()
            .size_full()
            .bg(p.bg_app)
            .text_color(p.fg_primary)
            .font_family(cx.theme().font_family.clone())
            .child(
                TitleBar::new().child(
                    h_flex()
                        .w_full()
                        .justify_center()
                        .text_sm()
                        .text_color(p.fg_secondary)
                        .child("Zrzur"),
                ),
            )
            .when_some(status, |d, (text, color)| {
                d.child(h_flex().w_full().h(px(24.)).justify_center().bg(color.opacity(0.18)).text_xs().text_color(color).child(text))
            })
            .when_some(error, |d, e| {
                let state = self.state.clone();
                d.child(
                    h_flex()
                        .id("app-error")
                        .w_full()
                        .px_3()
                        .py_1()
                        .justify_center()
                        .bg(p.error.opacity(0.16))
                        .text_sm()
                        .text_color(p.error)
                        .cursor_pointer()
                        .on_click(move |_, _, cx| state.update(cx, |s, cx| s.clear_error(cx)))
                        .child(e),
                )
            })
            .child(div().flex_1().min_h_0().child(body))
    }
}

fn splash(p: &Palette, text: &str) -> impl IntoElement {
    v_flex()
        .size_full()
        .items_center()
        .justify_center()
        .gap_3()
        .bg(p.bg_app)
        .child(div().text_2xl().font_weight(gpui::FontWeight::BOLD).text_color(p.accent_text).child("Zrzur"))
        .child(div().text_sm().text_color(p.fg_muted).child(text.to_owned()))
}
