//! The page behind an invite link for someone who is not signed in:
//! `components/auth/src/invite/InvitePage.tsx` and `inviteLogic.ts`. The
//! server's card (banner, icon, name, members, who invited, description,
//! the channels inside), then "Join" which goes on to create an account
//! (or "Log in" at the top); the invite is kept for after that.

use std::sync::Mutex;
use std::time::{Duration, Instant};

use gpui::{
    Context, Div, FontWeight, IntoElement, ObjectFit, ParentElement, SharedString, Styled, Window,
    div, img, prelude::*, px,
};
use gpui_component::v_flex;
use serde_json::Value;
use zrzur_i18n::t;

use super::super::{LoginView, picture, row, text};
use super::flows::AuthRequest;
use super::{Flow, Route, error_kind};
use crate::theme::Palette;
use crate::ui::{arg, tf};

/// What the page knows about the invite.
pub(in crate::ui) enum Invite {
    Loading,
    /// no answer: offline, the server down
    Offline,
    /// `deadReason`: the link ended, or the server paused invites
    Dead {
        paused: bool,
    },
    Server(Box<Value>),
}

/// `deadReason` of a failed `GET /invites/:code`.
fn dead(kind: Option<&str>) -> Option<bool> {
    match kind {
        Some("InvitesPaused") => Some(true),
        Some("NotFound") | Some("InvalidOperation") => Some(false),
        _ => None,
    }
}

/// `isInviteCode` / `rememberInvite`'s rule.
pub fn is_invite_code(code: &str) -> bool {
    !code.is_empty()
        && code.len() <= 64
        && code.chars().all(|c| c.is_ascii_alphanumeric() || c == '-')
}

static PENDING_INVITE: Mutex<Option<(String, Instant)>> = Mutex::new(None);
/// `PENDING_MS`: a kept invite is good for a day.
const PENDING_FOR: Duration = Duration::from_secs(24 * 60 * 60);

/// `rememberInvite`: keeps the invite while the person logs in or makes an
/// account.
pub fn remember_invite(code: &str) {
    if is_invite_code(code)
        && let Ok(mut p) = PENDING_INVITE.lock()
    {
        *p = Some((code.to_owned(), Instant::now()));
    }
}

/// `takePendingInvite`: the invite to open once signed in, once. For the
/// signed-in app: call it after sign-in and open the invite it returns.
pub fn take_pending_invite() -> Option<String> {
    let (code, at) = PENDING_INVITE.lock().ok()?.take()?;
    (at.elapsed() <= PENDING_FOR).then_some(code)
}

/// `memberCount`: the count with the language's grouping.
fn member_count(n: i64) -> String {
    zrzur_i18n::current().format("{n, number}", &[("n", zrzur_i18n::Arg::Int(n.max(0)))])
}

impl LoginView {
    /// Opens the invite page and asks the server about the invite.
    pub(in crate::ui) fn open_invite(
        &mut self,
        code: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !is_invite_code(&code) {
            self.flow = Flow::Invite {
                code,
                state: Invite::Dead { paused: false },
            };
            return;
        }
        self.request(
            AuthRequest::InviteInfo { code: code.clone() },
            window,
            cx,
            |this, result, window, cx| {
                let Flow::Invite { state, code } = &mut this.flow else {
                    return;
                };
                *state = match result {
                    Ok(v) if v.get("type").and_then(Value::as_str) == Some("Server") => {
                        if v.get("invites_paused").and_then(Value::as_bool) == Some(true) {
                            Invite::Dead { paused: true }
                        } else {
                            Invite::Server(Box::new(v))
                        }
                    }
                    // a group invite opens in the app once signed in
                    Ok(_) => {
                        remember_invite(code);
                        this.navigate(Route::Login, window, cx);
                        return;
                    }
                    Err(e) => match dead(error_kind(&e).as_deref()) {
                        Some(paused) => Invite::Dead { paused },
                        None => Invite::Offline,
                    },
                };
            },
        );
        self.flow = Flow::Invite {
            code,
            state: Invite::Loading,
        };
    }

    fn file(&self, file: Option<&Value>, bucket: &str) -> Option<SharedString> {
        let id = file?.get("_id")?.as_str()?;
        let base = self.files.as_deref()?;
        Some(format!("{}/{bucket}/{id}", base.trim_end_matches('/')).into())
    }

    /// `onJoin` for someone not signed in: make an account (or, where the
    /// server takes new people by link, finish it on the web, which asks
    /// for the birth month and a captcha).
    fn join(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Flow::Invite { code, .. } = &self.flow else {
            return;
        };
        let code = code.clone();
        if self.join_by_link
            && let Some(page) = self.web_page(&format!("/invite/{code}"), cx)
        {
            cx.open_url(&page);
            return;
        }
        remember_invite(&code);
        self.navigate(Route::Create { code: None }, window, cx);
    }

    /// The whole invite page (it has its own frame, not the sign-in one).
    pub(in crate::ui) fn invite_page(
        &mut self,
        p: &Palette,
        rtl: bool,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Div {
        let mark = self.art.mark(32.);
        let code = match &self.flow {
            Flow::Invite { code, .. } => code.clone(),
            _ => String::new(),
        };
        let top = row(rtl)
            .flex_none()
            .h(px(64.))
            .px(px(32.))
            .items_center()
            .justify_between()
            .child(
                row(rtl)
                    .id("invite-brand")
                    .items_center()
                    .gap(px(10.))
                    .cursor_pointer()
                    .child(picture(mark, 32.))
                    .child(crate::ui::pages::design_bits::brand_name(p.header_primary))
                    .on_click(
                        cx.listener(|this, _, window, cx| this.navigate(Route::Login, window, cx)),
                    ),
            )
            .child({
                let code = code.clone();
                div()
                    .id("invite-login")
                    .flex()
                    .items_center()
                    .min_h(px(44.))
                    .px(px(8.))
                    .rounded(px(8.))
                    .text_size(px(15.))
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(p.fg_secondary)
                    .hover(|s| s.text_color(p.fg_primary))
                    .cursor_pointer()
                    .child(t("Log in").into_owned())
                    .on_click(cx.listener(move |this, _, window, cx| {
                        remember_invite(&code);
                        this.navigate(Route::Login, window, cx);
                    }))
            });

        let box_bg: gpui::Rgba = crate::ui::frame::tok::current().box_solid().into();
        let box_border: gpui::Rgba = crate::ui::frame::tok::current().box_border().into();
        let flow = std::mem::replace(&mut self.flow, Flow::Login);
        let body: Div = match &flow {
            Flow::Invite {
                state: Invite::Loading,
                ..
            } => v_flex()
                .w_full()
                .max_w(px(960.))
                .overflow_hidden()
                .rounded(px(crate::ui::kit::shape::card()))
                .bg(box_bg)
                .border_1()
                .border_color(box_border)
                .child(
                    div()
                        .h(px(180.))
                        .rounded_t(px(crate::ui::kit::shape::card() - 1.))
                        .bg(crate::ui::frame::tok::current().bg_raised),
                )
                .child(
                    v_flex()
                        .gap(px(12.))
                        .p(px(32.))
                        .child(
                            div()
                                .w(relative_w(0.6))
                                .h(px(28.))
                                .rounded(px(8.))
                                .bg(p.field),
                        )
                        .child(
                            div()
                                .w(relative_w(0.4))
                                .h(px(16.))
                                .rounded(px(8.))
                                .bg(p.field),
                        ),
                ),
            Flow::Invite {
                state: Invite::Offline,
                ..
            } => {
                let again = {
                    let code = code.clone();
                    self.action_button(
                        "invite-retry",
                        p,
                        t("Try again").into_owned(),
                        false,
                        move |this, _, window, cx| this.open_invite(code.clone(), window, cx),
                        cx,
                    )
                };
                let icon = self.art.icon("wifi-slash", 48., p.fg_muted, 0., 0.);
                notice(
                    p,
                    icon,
                    box_bg,
                    box_border,
                    t("We couldn't open this invite").into_owned(),
                    t("Check your connection and try again. The link itself may be fine.")
                        .into_owned(),
                    window,
                )
                .child(crate::ui::kit::hrow().w(px(320.)).mt(px(12.)).child(again))
            }
            Flow::Invite {
                state: Invite::Dead { paused },
                ..
            } => {
                let (title, body) = if *paused {
                    (
                        t("This server isn't taking new people right now"),
                        t(
                            "The people who run it have paused invites for a while. Try the same link again later.",
                        ),
                    )
                } else {
                    (
                        t("This invite link has ended"),
                        t(
                            "Links can run out or be switched off. Ask the person who sent it for a new one.",
                        ),
                    )
                };
                let open = self.action_button(
                    "invite-open",
                    p,
                    t("Open Zrzur").into_owned(),
                    false,
                    |this, _, window, cx| {
                        let _ = take_pending_invite();
                        this.navigate(Route::Login, window, cx);
                    },
                    cx,
                );
                let icon = self.art.icon("link", 48., p.fg_muted, 0., 0.);
                notice(
                    p,
                    icon,
                    box_bg,
                    box_border,
                    title.into_owned(),
                    body.into_owned(),
                    window,
                )
                .child(crate::ui::kit::hrow().w(px(320.)).mt(px(12.)).child(open))
            }
            Flow::Invite {
                state: Invite::Server(data),
                ..
            } => self.invite_card(p, rtl, data, box_bg, box_border, cx),
            _ => div(),
        };
        self.flow = flow;

        v_flex()
            .size_full()
            .bg(p.bg_app)
            .text_color(p.fg_primary)
            .child(top)
            .child(
                div()
                    .id("invite-stage")
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .child(
                        crate::ui::kit::hrow()
                            .min_h_full()
                            .w_full()
                            .items_center()
                            .justify_center()
                            .px(px(32.))
                            .pb(px(48.))
                            .child(body),
                    ),
            )
    }

    fn invite_card(
        &mut self,
        p: &Palette,
        rtl: bool,
        data: &Value,
        box_bg: gpui::Rgba,
        box_border: gpui::Rgba,
        cx: &mut Context<Self>,
    ) -> Div {
        let s = |k: &str| {
            data.get(k)
                .and_then(Value::as_str)
                .unwrap_or_default()
                .to_owned()
        };
        let name = s("server_name");
        let inviter = s("user_name");
        let custom = data.get("custom_link").and_then(Value::as_bool) == Some(true);
        let asks_first = data.get("server_access").and_then(Value::as_str) == Some("Approval");
        let members = member_count(
            data.get("member_count")
                .and_then(Value::as_i64)
                .unwrap_or(0),
        );
        let banner = self.file(data.get("server_banner"), "banners");
        let icon = self.file(data.get("server_icon"), "icons");
        let inviter_avatar = self.file(data.get("user_avatar"), "avatars");
        let users = self.art.icon("users", 16., p.fg_secondary, 0., 0.);

        // (lane detailA) the banner takes the card's top corners (GPUI clips
        // square); the server icon is round, its ring a padding of the page colour
        let top = crate::ui::kit::shape::card() - 1.;
        let banner = div()
            .h(px(180.))
            .w_full()
            .rounded_t(px(top))
            .bg(crate::ui::frame::tok::current().bg_raised)
            .overflow_hidden()
            .children(banner.map(|u| {
                img(u)
                    .size_full()
                    .rounded_t(px(top))
                    .object_fit(ObjectFit::Cover)
            }));
        let icon_el = div()
            .p(px(4.))
            .rounded_full()
            .bg(p.bg_app)
            .child(match icon {
                Some(u) => img(u)
                    .size(px(88.))
                    .rounded_full()
                    .object_fit(ObjectFit::Cover)
                    .into_any_element(),
                None => div()
                    .size(px(88.))
                    .rounded_full()
                    .bg(p.field)
                    .flex()
                    .items_center()
                    .justify_center()
                    .child(text(
                        crate::ui::dir_text::auto_line(crate::ui::avatar::initials(&name)),
                        28.,
                        36.,
                        FontWeight::BOLD,
                        p.fg_primary,
                    ))
                    .into_any_element(),
            });
        let meta = row(rtl)
            .flex_wrap()
            .items_center()
            .gap_x(px(16.))
            .gap_y(px(8.))
            .text_size(px(13.))
            .text_color(p.fg_secondary)
            .child(
                row(rtl)
                    .items_center()
                    .gap(px(6.))
                    .child(picture(users, 16.))
                    .child(super::super::directed(&tf(
                        "Members: {0}",
                        &[arg(members.clone())],
                    ))),
            )
            .when(!custom, |d| {
                d.child(
                    row(rtl)
                        .items_center()
                        .gap(px(6.))
                        .child(match inviter_avatar.clone() {
                            Some(u) => img(u)
                                .size(px(20.))
                                .rounded_full()
                                .object_fit(ObjectFit::Cover)
                                .into_any_element(),
                            None => div()
                                .size(px(20.))
                                .rounded_full()
                                .bg(p.field)
                                .into_any_element(),
                        })
                        .child(super::super::directed(&tf(
                            "{0} invited you",
                            &[arg(inviter.clone())],
                        ))),
                )
            });
        let description = data
            .get("server_description")
            .and_then(Value::as_str)
            .filter(|d| !d.is_empty())
            .map(|d| {
                // shown as plain text: the description is the server's own words
                let plain: String = d.lines().take(5).collect::<Vec<_>>().join("\n");
                div()
                    .text_size(px(15.))
                    .text_color(p.fg_secondary)
                    .child(plain)
            });
        let inside_list =
            |items: Vec<Div>| {
                v_flex()
                    .w_full()
                    .rounded(px(10.))
                    .border_1()
                    .border_color(p.border_soft)
                    .children(items.into_iter().enumerate().map(|(i, d)| {
                        d.when(i > 0, |d| d.border_t_1().border_color(p.border_soft))
                    }))
            };
        let mut info = v_flex()
            .flex_1()
            .min_w_0()
            .gap(px(16.))
            .pt(px(16.))
            .child(
                v_flex()
                    .gap(px(8.))
                    .mt(px(-60.))
                    .when(rtl, |d| d.items_end())
                    .child(icon_el)
                    .child(text(
                        name.clone(),
                        28.,
                        36.,
                        FontWeight::BOLD,
                        p.header_primary,
                    ))
                    .child(meta),
            )
            .children(description);
        if asks_first {
            let lock = self.art.icon("lock-simple", 20., p.fg_muted, 0., 0.);
            info = info.child(inside_list(vec![
                row(rtl)
                    .items_center()
                    .gap(px(12.))
                    .min_h(px(48.))
                    .px(px(16.))
                    .py(px(8.))
                    .child(picture(lock, 20.))
                    .child(
                        v_flex()
                            .min_w_0()
                            .child(text(
                                t("This server asks before letting people in").into_owned(),
                                15.,
                                22.,
                                FontWeight::MEDIUM,
                                p.fg_primary,
                            ))
                            .child(text(
                                t("Someone who runs it will look at your request.").into_owned(),
                                13.,
                                18.,
                                FontWeight::NORMAL,
                                p.fg_muted,
                            )),
                    ),
            ]));
        } else if let Some(inside) = data
            .get("inside")
            .and_then(Value::as_array)
            .filter(|a| !a.is_empty())
        {
            let rows = inside
                .iter()
                .map(|c| {
                    let voice = c.get("voice").and_then(Value::as_bool) == Some(true);
                    let glyph = self.art.icon(
                        if voice { "speaker-high" } else { "hash" },
                        20.,
                        p.fg_muted,
                        0.,
                        0.,
                    );
                    row(rtl)
                        .items_center()
                        .gap(px(12.))
                        .min_h(px(48.))
                        .px(px(16.))
                        .py(px(8.))
                        .child(picture(glyph, 20.))
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .overflow_hidden()
                                .text_ellipsis()
                                .whitespace_nowrap()
                                .font_weight(FontWeight::MEDIUM)
                                .text_color(p.fg_primary)
                                .child(
                                    c.get("name")
                                        .and_then(Value::as_str)
                                        .unwrap_or_default()
                                        .to_owned(),
                                ),
                        )
                        .when(voice, |d| {
                            d.child(text(
                                t("Voice").into_owned(),
                                13.,
                                18.,
                                FontWeight::NORMAL,
                                p.fg_muted,
                            ))
                        })
                })
                .collect();
            info = info
                .child(text(
                    t("Inside").into_owned(),
                    13.,
                    18.,
                    FontWeight::MEDIUM,
                    p.fg_muted,
                ))
                .child(inside_list(rows));
        }

        let label = if asks_first {
            t("Ask to join").into_owned()
        } else {
            tf("Join {0}", &[arg(name.clone())])
        };
        let join = self.action_button(
            "invite-join",
            p,
            label,
            false,
            |this, _, window, cx| this.join(window, cx),
            cx,
        );
        let code = match &self.flow {
            Flow::Invite { code, .. } => code.clone(),
            _ => String::new(),
        };
        let already = super::flows::rich_text(
            &t("Already on Zrzur? <0>Log in</0>"),
            13.,
            20.,
            p.fg_secondary,
            p.accent_text,
            rtl,
            cx.listener(move |this, _, window, cx| {
                remember_invite(&code);
                this.navigate(Route::Login, window, cx);
            }),
        );
        let side = v_flex()
            .flex_none()
            .w(px(360.))
            .mt(px(24.))
            .gap(px(16.))
            .p(px(24.))
            .rounded(px(crate::ui::kit::shape::card()))
            .bg(box_bg)
            .border_1()
            .border_color(box_border)
            .child(
                v_flex()
                    .when(rtl, |d| d.items_end())
                    .child(text(
                        if custom {
                            name.clone()
                        } else {
                            tf("{0} invited you", &[arg(inviter)])
                        },
                        18.,
                        26.,
                        FontWeight::BOLD,
                        p.header_primary,
                    ))
                    .child(text(
                        tf("Members: {0}", &[arg(members)]),
                        13.,
                        20.,
                        FontWeight::NORMAL,
                        p.fg_secondary,
                    )),
            )
            .child(join)
            .child(already);

        v_flex()
            .relative()
            .w_full()
            .max_w(px(960.))
            .overflow_hidden()
            .rounded(px(crate::ui::kit::shape::card()))
            .bg(box_bg)
            .border_1()
            .border_color(box_border)
            .child(banner)
            .child(
                row(rtl)
                    .items_start()
                    .gap(px(32.))
                    .px(px(32.))
                    .pb(px(32.))
                    .child(info)
                    .child(side),
            )
    }
}

fn relative_w(share: f32) -> gpui::DefiniteLength {
    gpui::relative(share)
}

/// `Notice`: a centred card with a title and a line.
fn notice(
    p: &Palette,
    icon: std::sync::Arc<gpui::Image>,
    bg: gpui::Rgba,
    border: gpui::Rgba,
    title: String,
    body: String,
    window: &Window,
) -> Div {
    let center = gpui::TextAlign::Center;
    v_flex()
        .w_full()
        .max_w(px(520.))
        .items_center()
        .gap(px(12.))
        .px(px(32.))
        .py(px(48.))
        .rounded(px(16.))
        .bg(bg)
        .border_1()
        .border_color(border)
        .child(picture(icon, 48.))
        // lines broken in reading order (Arabic too), centred like the web
        .child(super::super::paragraph(
            &title,
            22.,
            30.,
            FontWeight::BOLD,
            p.header_primary,
            456.,
            center,
            window,
        ))
        .child(super::super::paragraph(
            &body,
            16.,
            24.,
            FontWeight::NORMAL,
            p.fg_secondary,
            320.,
            center,
            window,
        ))
}
