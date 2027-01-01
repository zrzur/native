//! (lane setx) Connections → Activity (`activity`), ported from the web's
//! `settings/user/activity/ActivitySettings.tsx` (the "Share your activity"
//! section) with `detectionStatus.ts`: share what you are doing (friends
//! only when the account is private or under 18), the Steam game, what
//! this device detects, and "What others see now" (`ProfileActivity`).
//! `GET` / `PATCH /users/@me/privacy`.
//!
//! Native backend: the native app has no activity detection yet (the web's
//! desktop bridge `window.native.activity`: running programs, the browser
//! extension, the RPC socket). So the status row says what the web says for
//! a desktop app without the bridge ("update"), and the bridge's parts (the
//! detected programs, the allow / block list, add a program, the extension
//! pairing) are not shown, as on the web without a bridge.
//!
//! (lane overlay) Now the native app detects games itself
//! (`overlay/activity.rs`): the status row says what it detects and the
//! list of games and apps follows (`overlay/activity_page.rs`).

use std::rc::Rc;

use gpui::{
    Context, Entity, FontWeight, IntoElement, ParentElement, Render, Styled, Window, div, px,
};
use gpui_component::v_flex;
use gpui_kit_assets::IconName as L;
use serde_json::{Value, json};
use zrzur_i18n::t;

use super::parts::{self, row, section, text};
use super::setx_kit::{Load, start};
use crate::state::AppState;
use crate::ui::colors;

pub struct ActivityPage {
    state: Entity<AppState>,
    privacy: Load,
    /// (lane overlay) the games and apps on this computer (overlay/activity_page.rs)
    games: Option<Entity<crate::overlay::activity_page::ActivityPage>>,
}

impl ActivityPage {
    pub fn new(state: Entity<AppState>, cx: &mut Context<Self>) -> Self {
        cx.observe(&state, |_, _, cx| cx.notify()).detach();
        let this = Self {
            state,
            privacy: Load::Loading,
            games: None,
        };
        super::setx_kit::load(
            &this.state,
            cx,
            |api| async move { api.privacy_get().await },
            |this: &mut Self, l| this.privacy = l,
        );
        this
    }

    /// `change`: shown at once, sent with `activity_intro_seen`, put back
    /// when the server refuses.
    fn change(&mut self, update: Value, cx: &mut Context<Self>) {
        let Load::Ready(before) = self.privacy.clone() else {
            return;
        };
        let mut next = before.clone();
        if let (Some(n), Some(u)) = (next.as_object_mut(), update.as_object()) {
            for (k, v) in u {
                n.insert(k.clone(), v.clone());
            }
        }
        self.privacy = Load::Ready(next);
        let mut body = update;
        body["activity_intro_seen"] = json!(true);
        crate::ui::api_call(
            &self.state,
            cx,
            move |api| async move { api.privacy_edit(body).await },
            move |this: &mut Self, r, cx| {
                match r {
                    Ok(after) => this.privacy = Load::Ready(after),
                    Err(e) => {
                        this.privacy = Load::Ready(before);
                        log::warn!("[activity] privacy: {e}");
                    }
                }
                cx.notify();
            },
        );
        cx.notify();
    }
}

impl Render for ActivityPage {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let p = colors(cx);
        if self.games.is_none() {
            self.games = Some(crate::overlay::activity_page::view(&self.state, window, cx));
        }
        let privacy = self.privacy.value().cloned();
        let loaded = privacy.is_some();
        let pv = privacy.unwrap_or(Value::Null);
        let shares = pv["share_activity"].as_bool() == Some(true);
        let steam_on = pv["share_steam_activity"].as_bool() == Some(true);
        let friends_only = pv["activity_friends_only"].as_bool() == Some(true);
        let private = pv["private_account"].as_bool() == Some(true);
        let steam_feature = self.state.read(cx).config.as_ref().is_some_and(|c| {
            c.features
                .get("rich_presence_steam")
                .and_then(Value::as_bool)
                == Some(true)
        });
        let view = cx.entity().downgrade();

        let share_flip = {
            let view = view.clone();
            move |cx: &mut gpui::App| {
                let _ = view.update(cx, |this, cx| {
                    this.change(json!({ "share_activity": !shares }), cx)
                });
            }
        };
        let s1 = share_flip.clone();
        let mut share = row("activity-share", t("Share what you are doing"))
            .icon(L::Activity)
            .disabled(!loaded)
            .on_click(move |_, cx| {
                if loaded {
                    s1(cx)
                }
            })
            .control(parts::toggle(
                &p,
                "activity-share-t",
                shares,
                move |_, _, cx| {
                    if loaded {
                        share_flip(cx)
                    }
                },
            ));
        if friends_only {
            share = share.description(if private {
                t("Only your friends see this, because your account is private.")
            } else {
                t("Only your friends see this, because you are under 18 or have not given your age.")
            });
        }
        let mut sec = section(t("Share your activity")).row(share);
        if steam_feature {
            let can = loaded && shares;
            let flip = {
                let view = view.clone();
                move |cx: &mut gpui::App| {
                    let _ = view.update(cx, |this, cx| {
                        this.change(json!({ "share_steam_activity": !steam_on }), cx)
                    });
                }
            };
            let f1 = flip.clone();
            sec = sec.row(
                row("activity-steam", t("Show what you play on Steam"))
                    .icon(L::Gamepad2)
                    .description(t("Your public Steam game, also without the desktop app. Link Steam in Connections first."))
                    .disabled(!can)
                    .on_click(move |_, cx| {
                        if can {
                            f1(cx)
                        }
                    })
                    .control(parts::toggle(&p, "activity-steam-t", steam_on, move |_, _, cx| {
                        if can {
                            flip(cx)
                        }
                    })),
            );
        }
        // `detectionStatus`: native, no bridge → "update"
        // (lane overlay) the native app detects games itself: its status line
        let status = crate::overlay::activity_page::status_line(cx).unwrap_or_else(|| {
            t("Update the Zrzur desktop app to share what you are doing.").into_owned()
        });
        let mut lines = v_flex().gap(px(4.)).child(div().child(status));
        if steam_feature {
            lines = lines.child(div().child(
                if shares && steam_on {
                    t("Steam is on too: a game you play on Steam shows even without the desktop app.")
                } else {
                    t("Without the desktop app, Steam can still show what you play: turn on “Show what you play on Steam”.")
                }
                .into_owned(),
            ));
        }
        sec = sec.row(
            row("activity-status", t("On this device"))
                .icon(L::Monitor)
                .description_el(lines),
        );

        // "What others see now"
        let s = self.state.read(cx);
        if let Some(me) = s.store.me() {
            let shown = if shares {
                crate::ui::profile::activity::render(
                    s,
                    me,
                    true,
                    None,
                    Rc::new(|_: &mut Window, _: &mut gpui::App| {}),
                )
                .map(|d| d.into_any_element())
            } else {
                None
            };
            let body = match shown {
                Some(el) => el,
                None => start(
                    div()
                        .text_size(px(13.))
                        .line_height(px(20.))
                        .text_color(p.fg_secondary),
                )
                .child(
                    if shares {
                        t("Nothing right now.")
                    } else {
                        t("Nothing: sharing is off.")
                    }
                    .into_owned(),
                )
                .into_any_element(),
            };
            sec = sec.child(
                v_flex()
                    .gap(px(8.))
                    .px(px(16.))
                    .py(px(12.))
                    .child(start(text(
                        t("What others see now"),
                        12.,
                        16.,
                        FontWeight::SEMIBOLD,
                        p.fg_muted,
                    )))
                    .child(body),
            );
        }
        v_flex()
            .w_full()
            .max_w(px(920.))
            .gap(px(24.))
            .child(sec.render(&p))
            .children(self.games.clone())
    }
}
