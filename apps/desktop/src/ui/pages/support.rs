//! (lane pages) Messages from the Zrzur team and the official conversation,
//! ported from `components/app/interface/support`:
//!
//! | web                  | here                                   |
//! |----------------------|----------------------------------------|
//! | `NoticeCenter.tsx`   | [`NoticeCenter`] (start with [`start_notices`]) |
//! | `official.ts`        | [`is_official_channel`]                |
//! | `OfficialBanner.tsx` | [`official_banner`]                    |
//!
//! `SaveDataOffer.tsx` (the browser's "save data" offer) has no desktop
//! counterpart: the desktop app has no data saver.

use std::collections::HashSet;
use std::time::Duration;

use gpui::{
    App, AppContext, Context, Entity, FontWeight, IntoElement, ParentElement, Render, SharedString,
    StatefulInteractiveElement, Styled, WeakEntity, Window, div, px,
};
use gpui_component::v_flex;
use gpui_kit_assets::IconName as L;
use serde_json::Value;
use zrzur_core::models as v0;
use zrzur_i18n::t;

use super::super::home_kit::{self as kit, hrow, start, tok};
use super::super::modals::frame::{self as dlg, Action, ActionVariant, Frame, Size};
use super::super::settings::parts::{self, Variant};
use crate::state::AppState;

/// How often to look again while the app is open
const RECHECK: Duration = Duration::from_secs(15 * 60);

// ------------------------------------------------------------ official

/// `isOfficialChannel`: the private conversation with an official account.
pub fn is_official_channel(s: &AppState, channel: &str) -> bool {
    match s.store.channels.get(channel) {
        Some(ch @ v0::Channel::DirectMessage { .. }) => {
            s.store.dm_partner(ch).is_some_and(|u| u.official)
        }
        _ => false,
    }
}

/// `OfficialBanner`: in place of the message box in the conversation with
/// Zrzur's official account. A note, not an action.
pub fn official_banner() -> impl IntoElement {
    hrow()
        .items_center()
        .gap(px(12.))
        .mx(px(16.))
        .mb(px(16.))
        .py(px(12.))
        .px(px(16.))
        .rounded(px(crate::ui::kit::shape::card()))
        .bg(tok::box_bg())
        .border_1()
        .border_color(tok::card_border())
        .child(
            div()
                .flex_none()
                .child(kit::icon("shield-check", 24., tok::accent())),
        )
        .child(
            v_flex()
                .flex_1()
                .min_w_0()
                .gap(px(2.))
                .child(
                    start(div())
                        .text_size(px(15.))
                        .font_weight(FontWeight::BOLD)
                        .text_color(tok::fg_primary())
                        .child(t("Only the Zrzur team can write here.").into_owned()),
                )
                .child(
                    start(div())
                        .text_size(px(13.))
                        .text_color(tok::fg_secondary())
                        .child(crate::ui::dir_text::says(t(
                            "For help, open Settings and choose Contact support.",
                        ))),
                ),
        )
}

// ------------------------------------------------------------- notices

/// A notice (`NoticeView`); texts in ar / en / de.
#[derive(Clone, Debug)]
struct Notice {
    id: String,
    tone: String,
    title: Value,
    body: Value,
    link: Option<String>,
}

impl Notice {
    fn from(v: &Value) -> Option<Notice> {
        Some(Notice {
            id: v.get("_id")?.as_str()?.to_owned(),
            tone: v
                .get("tone")
                .and_then(Value::as_str)
                .unwrap_or("info")
                .to_owned(),
            title: v.get("title").cloned().unwrap_or(Value::Null),
            body: v.get("body").cloned().unwrap_or(Value::Null),
            link: v.get("link").and_then(Value::as_str).map(str::to_owned),
        })
    }
}

/// The text in the app's language, else English.
fn text(value: &Value) -> String {
    let lang = zrzur_i18n::locale().code();
    let lang = &lang[..2.min(lang.len())];
    value
        .get(lang)
        .and_then(Value::as_str)
        .filter(|s| !s.is_empty())
        .or_else(|| value.get("en").and_then(Value::as_str))
        .unwrap_or_default()
        .to_owned()
}

/// `NoticeCenter`: looks at `/support/notices` after the first screen and
/// every 15 minutes. An important notice opens at once; another one waits
/// behind a small line with "Read" ([`NoticeCenter::render_offer`]). "Got
/// it" dismisses it for good. Failures are silent: the notice waits for the
/// next check. It also tells the server the app's language
/// (`PUT /support/locale`).
pub struct NoticeCenter {
    state: Entity<AppState>,
    told: HashSet<String>,
    open: Option<Notice>,
    /// a quieter notice waiting behind "Read"
    offer: Option<Notice>,
    locale_sent: Option<String>,
}

struct Notices(Entity<NoticeCenter>);
impl gpui::Global for Notices {}

/// Starts the notice centre of the window (once) and returns it.
pub fn start_notices(
    state: &Entity<AppState>,
    window: &mut Window,
    cx: &mut App,
) -> Entity<NoticeCenter> {
    if let Some(n) = cx.try_global::<Notices>() {
        return n.0.clone();
    }
    let st = state.clone();
    let center = cx.new(|_| NoticeCenter {
        state: st,
        told: HashSet::new(),
        open: None,
        offer: None,
        locale_sent: None,
    });
    cx.set_global(Notices(center.clone()));
    let weak = center.downgrade();
    window
        .spawn(cx, async move |cx| {
            // after the first screen
            cx.background_executor().timer(Duration::from_secs(5)).await;
            loop {
                let alive = cx.update(|window, cx| {
                    weak.update(cx, |c, cx| {
                        c.send_locale(cx);
                        c.check(window, cx)
                    })
                    .is_ok()
                });
                if !matches!(alive, Ok(true)) {
                    break;
                }
                cx.background_executor().timer(RECHECK).await;
            }
        })
        .detach();
    center
}

impl NoticeCenter {
    /// Messages from Zrzur are written in the language the app is used in.
    fn send_locale(&mut self, cx: &mut Context<Self>) {
        if self.state.read(cx).api.is_none() {
            return;
        }
        let locale = zrzur_i18n::locale().code().to_owned();
        if self.locale_sent.as_deref() == Some(locale.as_str()) {
            return;
        }
        self.locale_sent = Some(locale.clone());
        kit::load(
            &self.state,
            cx,
            move |api| async move { api.set_support_locale(&locale).await },
            |_: &mut Self, _, _| {},
        );
    }

    fn check(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.state.read(cx).api.is_none() {
            return;
        }
        let window_handle = window.window_handle();
        kit::load(
            &self.state,
            cx,
            |api| async move { api.support_notices().await },
            move |this: &mut Self, r, cx| {
                let Ok(list) = r else { return };
                let fresh: Vec<Notice> = list
                    .as_array()
                    .into_iter()
                    .flatten()
                    .filter_map(Notice::from)
                    .filter(|n| !this.told.contains(&n.id))
                    .collect();
                if fresh.is_empty() || this.open.is_some() {
                    return;
                }
                let next = fresh
                    .iter()
                    .find(|n| n.tone == "important")
                    .cloned()
                    .unwrap_or_else(|| fresh[0].clone());
                this.told.insert(next.id.clone());
                if next.tone == "important" {
                    let me = cx.entity();
                    cx.defer(move |cx| {
                        let _ = window_handle.update(cx, |_, window, cx| {
                            me.update(cx, |c, cx| c.show(next, window, cx))
                        });
                    });
                } else {
                    this.offer = Some(next);
                    cx.notify();
                }
            },
        );
    }

    /// Opens the notice as a dialog.
    fn show(&mut self, notice: Notice, window: &mut Window, cx: &mut Context<Self>) {
        self.offer = None;
        self.open = Some(notice.clone());
        let center = cx.entity().downgrade();
        let view = cx.new(|_| NoticeDialog { center, notice });
        dlg::open(window, cx, Size::Md, false, view);
        cx.notify();
    }

    fn dismiss(&mut self, notice: &Notice, cx: &mut Context<Self>) {
        self.open = None;
        let id = notice.id.clone();
        kit::load(
            &self.state,
            cx,
            move |api| async move { api.dismiss_support_notice(&id).await },
            // shown again next time when this fails; nothing is lost
            |_: &mut Self, _, _| {},
        );
    }
}

/// The quieter notice waiting behind "Read" (the web's snackbar at the
/// bottom): its title and the "Read" and close buttons, for the shell to
/// draw over the bottom of the window. `None` when there is none.
pub fn notice_offer(cx: &App) -> Option<gpui::AnyElement> {
    let center = cx.try_global::<Notices>()?.0.clone();
    let notice = center.read(cx).offer.clone()?;
    let p = crate::ui::colors(cx);
    let (read_me, close_me) = (center.downgrade(), center.downgrade());
    Some(
        hrow()
            .items_center()
            .gap(px(8.))
            .py(px(8.))
            .px(px(16.))
            .rounded(px(crate::ui::kit::shape::menu()))
            .bg(tok::bg_raised())
            .border_1()
            .border_color(tok::card_border())
            .shadow(kit::popover_lift())
            .child(
                start(div())
                    .flex_1()
                    .min_w_0()
                    .text_ellipsis()
                    .line_clamp(2)
                    .text_size(px(14.))
                    .child(text(&notice.title)),
            )
            .child(
                parts::button(&p, "notice-read", t("Read").into_owned(), Variant::Text).on_click(
                    move |_, window, cx| {
                        let n = notice.clone();
                        let _ = read_me.update(cx, |c, cx| c.show(n, window, cx));
                    },
                ),
            )
            .child(
                parts::toolbar_button(&p, "notice-close", L::X, 16.).on_click(move |_, _, cx| {
                    let _ = close_me.update(cx, |c, cx| {
                        c.offer = None;
                        cx.notify();
                    });
                }),
            )
            .into_any_element(),
    )
}

struct NoticeDialog {
    center: WeakEntity<NoticeCenter>,
    notice: Notice,
}

impl Render for NoticeDialog {
    fn render(&mut self, _window: &mut Window, _cx: &mut Context<Self>) -> impl IntoElement {
        let n = self.notice.clone();
        let mut actions = vec![];
        if let Some(link) = n.link.clone().filter(|l| l.starts_with("https://")) {
            actions.push(
                Action::new(t("Learn more").into_owned())
                    .variant(ActionVariant::Secondary)
                    .on_click(move |_, cx| {
                        cx.open_url(&link);
                    }),
            );
        }
        let center = self.center.clone();
        let done = n.clone();
        actions.push(
            Action::new(t("Got it").into_owned())
                .variant(ActionVariant::Primary)
                .on_click(move |window, cx| {
                    let _ = center.update(cx, |c, cx| c.dismiss(&done, cx));
                    dlg::close(window, cx);
                }),
        );
        let body = text(&n.body);
        Frame::new(SharedString::from(format!("notice-{}", n.id)))
            .title(text(&n.title))
            .description(t("A message from the Zrzur team").into_owned())
            .actions(actions)
            .child(
                kit::auto_dir(&body)
                    .text_size(px(15.))
                    .line_height(px(22.))
                    .text_color(tok::fg_primary())
                    .child(body.clone()),
            )
    }
}
