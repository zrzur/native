//! Opening a link a person or bot put in a message, as the web's
//! `RenderAnchor` does: Zrzur's own gift links open the redeem dialog,
//! other links go through `zrzur_logic::common::link_safety::link_click`,
//! and any site that is not ours or trusted shows `LinkWarning.tsx`
//! (`components/modal/modals/LinkWarning.tsx`, ported below).

use gpui::{
    App, AppContext as _, Context, Entity, FontWeight, Global, IntoElement, ParentElement, Render,
    Styled, WeakEntity, Window, div, prelude::FluentBuilder, px,
};
use gpui_component::v_flex;
use url::Url;
use zrzur_i18n::t;
use zrzur_logic::common::link_safety::{self as safety, LinkClick, Scrutiny, msg};

use super::chat::tokens;
use super::{arg, tf};
use crate::state::AppState;
use crate::ui::modals::frame::{self, Action, ActionVariant, Frame, Size};

struct LinkState(WeakEntity<AppState>);
impl Global for LinkState {}

/// Lets links find the app state (for gift links). The chat view calls it.
pub fn set_state(state: &Entity<AppState>, cx: &mut App) {
    cx.set_global(LinkState(state.downgrade()));
}

/// The app state given to [`set_state`] (the image viewer's menu uses it).
pub fn app_state(cx: &App) -> Option<Entity<AppState>> {
    cx.try_global::<LinkState>().and_then(|s| s.0.upgrade())
}

/// A click on a link in a message (markdown, an embed, a file). `display`
/// is the text the link showed (the address itself when it showed that).
pub fn open_user_link(url: &str, display: &str, window: &mut Window, cx: &mut App) {
    // (fixP) `zrzur://` places (invite, server, channel) open in the app;
    // no other `zrzur://` link is taken from a message
    if url.trim_start().starts_with("zrzur:") {
        if let Some(state) = app_state(cx) {
            crate::ui::app_links::open_in_app(url, &state, window, cx);
        }
        return;
    }
    if !safety::is_allowed_link(url) {
        return;
    }
    // `/gift/<code>` on our own site: the redeem dialog (gift_card.rs)
    if let Some(code) = crate::ui::gift_card::code_in_message(url) {
        let state = cx.try_global::<LinkState>().and_then(|s| s.0.upgrade());
        if let Some(state) = state {
            crate::ui::modals::plus::open_gift_redeem(window, cx, &state, &code);
            return;
        }
    }
    // (lane routes) our own invite, bot, event, server and channel links open in the app (app_links.rs)
    if let Some(state) = app_state(cx)
        && crate::ui::app_links::open_in_app(url, &state, window, cx)
    {
        return;
    }
    let Ok(parsed) = Url::parse(url) else { return };
    let saved = crate::logic::stores()
        .lock()
        .link_safety
        .saved_origins
        .clone();
    let origin = crate::ui::modals::app_origin();
    // the desktop app has no in-app browser: links open in the system one
    match safety::link_click(&parsed, display, &saved, false, Some(origin.as_str())) {
        LinkClick::Open => {
            if safety::is_openable_url(parsed.as_str()) {
                cx.open_url(parsed.as_str());
            }
        }
        LinkClick::OpenBeside(page) => {
            if safety::is_openable_url(&page) {
                cx.open_url(&page);
            }
        }
        LinkClick::Warn { .. } => open_link_warning(parsed, display, window, cx),
    }
}

/// A file's own address (open, download): the web links these straight to
/// the file server (`<a href download>`), so a file on our server opens at
/// once; any other address goes through `open_user_link`.
pub fn open_file_link(url: &str, window: &mut Window, cx: &mut App) {
    let files = cx
        .try_global::<LinkState>()
        .and_then(|s| s.0.upgrade())
        .and_then(|st| {
            st.read(cx)
                .config
                .as_ref()
                .and_then(|c| c.files_url())
                .map(|u| u.to_string())
        });
    let same_origin = |a: &str, b: &str| match (Url::parse(a), Url::parse(b)) {
        (Ok(a), Ok(b)) => a.origin() == b.origin(),
        _ => false,
    };
    if files.as_deref().is_some_and(|f| same_origin(f, url)) && safety::is_openable_url(url) {
        cx.open_url(url);
    } else {
        open_user_link(url, url, window, cx);
    }
}

/// `LinkWarningModal`.
pub fn open_link_warning(url: Url, display: &str, window: &mut Window, cx: &mut App) {
    open_link_warning_then(url, display, window, cx, |_| {});
}

/// [`open_link_warning`]; `opened` hears of the yes
pub fn open_link_warning_then(
    url: Url,
    display: &str,
    window: &mut Window,
    cx: &mut App,
    opened: impl Fn(&mut App) + 'static,
) {
    let view = cx.new(|_| LinkWarningView {
        warning: safety::LinkWarning::new(url, display),
        checked: false,
        opened: std::rc::Rc::new(opened),
    });
    frame::open(window, cx, Size::Md, false, view);
}

struct LinkWarningView {
    warning: safety::LinkWarning,
    checked: bool,
    opened: std::rc::Rc<dyn Fn(&mut App)>,
}

/// `Link`: underlined, breaks anywhere
fn link_text(text: String) -> gpui::Div {
    div().underline().child(text)
}

/// `Scrutinise`: a danger-coloured column, 14/20
fn scrutinise() -> gpui::Div {
    v_flex()
        .gap(px(4.))
        .text_size(px(14.))
        .line_height(px(20.))
        .text_color(crate::ui::frame::tok::danger())
}

/// `<0>Be careful!</0><1/>This is not the same …`: bold first part, a line
/// break, then the rest.
fn be_careful() -> gpui::Div {
    let full = t(msg::BE_CAREFUL).into_owned();
    let bold = full
        .split("<0>")
        .nth(1)
        .and_then(|r| r.split("</0>").next())
        .unwrap_or_default()
        .to_owned();
    let rest = full
        .split("<1/>")
        .nth(1)
        .unwrap_or_default()
        .trim()
        .to_owned();
    // (lane polish3) `says`: in Arabic the "!" and ":" end the sentence on
    // the left (GPUI shaped them at the right end)
    v_flex()
        .child(
            div()
                .font_weight(FontWeight::BOLD)
                .child(crate::ui::dir_text::says(&bold)),
        )
        .child(div().child(crate::ui::dir_text::says(&rest)))
}

impl Render for LinkWarningView {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let w = &self.warning;
        let me = cx.weak_entity();
        let checkbox = |id: &'static str, label: String, checked: bool| {
            let me = me.clone();
            crate::ui::modals::kit::checkbox(
                id,
                checked,
                false,
                label,
                cx,
                move |v: bool, _: &mut Window, cx: &mut App| {
                    me.update(cx, |this, cx| {
                        this.checked = v;
                        cx.notify();
                    })
                    .ok();
                },
            )
        };
        let scrutiny = w.scrutiny();
        let (url, remember) = (w.url.to_string(), w.remember_on_continue(self.checked));
        let opened = self.opened.clone();
        let can_continue = w.can_continue(self.checked);
        let z_fg = crate::ui::frame::tok::fg_primary();
        let z_muted = crate::ui::frame::tok::fg_muted();

        let body = v_flex()
            .gap(px(12.))
            // `Destination`: the site's name, the full address under it
            .child(
                v_flex()
                    .gap(px(2.))
                    .py(px(12.))
                    .px(px(14.))
                    .rounded(px(crate::ui::kit::shape::card()))
                    .border_1()
                    .border_color(tokens::box_border())
                    .bg(tokens::box_bg())
                    .child(
                        div()
                            .text_size(px(15.))
                            .font_weight(FontWeight::BOLD)
                            .text_color(z_fg)
                            .child(w.hostname().to_owned()),
                    )
                    .child(
                        div()
                            .text_size(px(13.))
                            .text_color(z_muted)
                            .child(w.url.to_string()),
                    ),
            )
            .when(w.insecure(), |d| {
                d.child(scrutinise().child(crate::ui::dir_text::says(t(msg::INSECURE))))
            })
            .when(w.lookalike(), |d| {
                d.child(scrutinise().child(crate::ui::dir_text::says(t(msg::LOOKALIKE))))
            })
            .when(w.shows_understand_box(), |d| {
                d.child(checkbox(
                    "link-understand",
                    t(msg::UNDERSTAND).into_owned(),
                    self.checked,
                ))
            })
            .map(|d| match scrutiny {
                Scrutiny::Words => d.child(div().child(crate::ui::dir_text::says(tf(
                    msg::CLICKED_ON,
                    &[arg(w.display.clone())],
                )))),
                Scrutiny::OtherAddress => d.child(
                    scrutinise()
                        .child(be_careful())
                        .child(link_text(w.display.clone()))
                        .child(checkbox(
                            "link-understand-2",
                            t(msg::UNDERSTAND).into_owned(),
                            self.checked,
                        )),
                ),
                Scrutiny::Same => d.when(w.shows_dont_ask_box(), |d| {
                    let origin = w.url.origin().ascii_serialization();
                    d.child(checkbox(
                        "link-dont-ask",
                        format!("{}{origin}", t(msg::DONT_ASK)),
                        self.checked,
                    ))
                }),
            });

        Frame::new("link-warning")
            .title(t(msg::TITLE).into_owned())
            .action(Action::cancel())
            .action(
                Action::new(t(msg::CONTINUE).into_owned())
                    .variant(ActionVariant::Primary)
                    .disabled(!can_continue)
                    .on_click(move |window, cx| {
                        if !safety::is_openable_url(&url) {
                            return;
                        }
                        frame::close(window, cx);
                        cx.open_url(&url);
                        opened(cx);
                        if let Some(origin) = remember.clone() {
                            crate::logic::stores().lock().update("linkSafety", |st| {
                                st.link_safety.trust(&origin);
                            });
                        }
                    }),
            )
            .child(body)
    }
}
