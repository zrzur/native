//! Gates in front of a channel, ported from the web client:
//!
//! - `src/interface/channels/AgeGate.tsx` and `AgeGateScreen.tsx`: a
//!   channel marked as mature opens only for adults and after its notice
//!   ([`age_gate`])
//! - `components/client/age.ts`: the account's mature access, mirrored
//!   from the server ([`mature_access`], [`refresh_age`])
//! - `src/interface/channels/text/RulesGate.tsx`: rules screening, the bar
//!   above the message box ([`rules_gate`], [`must_accept_rules`])
//!
//! The geo check of AgeGateScreen uses `VITE_GEO_URL`, which Zrzur's
//! builds leave unset (no region is blocked); it is not ported.

use std::collections::HashSet;

use gpui::{
    AnyElement, App, Entity, FontWeight, IntoElement, ParentElement, Styled, Window, div,
    prelude::FluentBuilder, px,
};
use gpui_component::v_flex;
use zrzur_core::models as v0;
use zrzur_i18n::t;

use super::panels::{self, Size, Variant, icon, row, z};
use crate::state::{AppState, Route};
use crate::theme::Palette;

// --------------------------------------------------------------------- age

/// `MatureAccess` of `GET /auth/account/` → `age`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mature {
    Allowed,
    AgeUnknown,
    VerificationRequired,
    Minor,
}

#[derive(Default)]
struct AgeState {
    /// `None`: not loaded yet (counts as unknown, as the web does)
    access: Option<Mature>,
    loading: bool,
    /// Asked once this session (a refused answer is not asked again on every frame)
    asked: bool,
    /// Channels whose mature notice was accepted (`<id>-nsfw` section state)
    entered: HashSet<String>,
    /// Opens the month-and-year-of-birth prompt (the settings lane's)
    prompt: Option<std::rc::Rc<dyn Fn(&mut Window, &mut App)>>,
}
impl gpui::Global for AgeState {}

fn age(cx: &mut App) -> &mut AgeState {
    if !cx.has_global::<AgeState>() {
        cx.set_global(AgeState::default());
    }
    cx.global_mut::<AgeState>()
}

/// Whether mature content may be opened, and if not why.
pub fn mature_access(cx: &App) -> Mature {
    cx.try_global::<AgeState>()
        .and_then(|a| a.access)
        .unwrap_or(Mature::AgeUnknown)
}

/// Loads the account's age information (`refreshAccountAge`); a failure
/// keeps it unknown, the server still enforces the rules.
pub fn refresh_age(state: &Entity<AppState>, cx: &mut App) {
    if age(cx).loading {
        return;
    }
    let Some(api) = panels::api(state, cx) else {
        return;
    };
    age(cx).loading = true;
    let st = state.clone();
    cx.spawn(async move |cx: &mut gpui::AsyncApp| {
        let result = panels::call(async move { api.account().await }).await;
        let _ = cx.update(|cx| {
            let a = age(cx);
            a.loading = false;
            if let Ok(account) = result {
                a.access = Some(
                    match account
                        .pointer("/age/mature_access")
                        .and_then(|v| v.as_str())
                    {
                        Some("allowed") => Mature::Allowed,
                        Some("verification_required") => Mature::VerificationRequired,
                        Some("minor") => Mature::Minor,
                        _ => Mature::AgeUnknown,
                    },
                );
            }
            st.update(cx, |_, cx| cx.notify());
        });
    })
    .detach();
}

/// What "Add month and year of birth" opens (the age prompt is another
/// lane's): set once at start.
pub fn set_age_prompt(cx: &mut App, f: impl Fn(&mut Window, &mut App) + 'static) {
    age(cx).prompt = Some(std::rc::Rc::new(f));
}

/// Whether the channel is marked as mature (`channel.mature`: the channel
/// or its server).
pub fn is_mature(s: &AppState, channel: &str) -> bool {
    match s.store.channels.get(channel) {
        Some(v0::Channel::TextChannel { nsfw, server, .. }) => {
            *nsfw || s.store.servers.get(server).is_some_and(|sv| sv.nsfw)
        }
        Some(v0::Channel::Group { nsfw, .. }) => *nsfw,
        _ => false,
    }
}

fn back(state: &Entity<AppState>) -> impl Fn(&gpui::ClickEvent, &mut Window, &mut App) + 'static {
    // `history.back()`: the server's home (the native app keeps no page history)
    let st = state.clone();
    move |_, _, cx| {
        let server = st.read(cx).current_server().map(str::to_owned);
        let route = match server {
            Some(s) => Route::Server(s),
            None => Route::Friends,
        };
        st.update(cx, |s, cx| s.navigate(route, cx));
    }
}

/// `AgeGateScreen`: in place of a mature channel's page until it may be
/// opened. `None`: show the channel. Call it before drawing the channel:
///
/// ```ignore
/// if let Some(gate) = crate::ui::gates::age_gate(&self.state, &channel, window, cx) {
///     return gate;
/// }
/// ```
pub fn age_gate(
    state: &Entity<AppState>,
    channel: &str,
    window: &mut Window,
    cx: &mut App,
) -> Option<AnyElement> {
    let _ = window;
    if !is_mature(state.read(cx), channel) {
        return None;
    }
    if !cx.try_global::<AgeState>().is_some_and(|a| a.asked) {
        age(cx).asked = true;
        refresh_age(state, cx);
    }
    let access = mature_access(cx);
    let entered = cx
        .try_global::<AgeState>()
        .is_some_and(|a| a.entered.contains(channel));
    if access == Mature::Allowed && entered {
        return None;
    }
    Some(age_screen(state, channel, access, cx))
}

/// One screen of the age gate for `access`.
fn age_screen(state: &Entity<AppState>, channel: &str, access: Mature, cx: &App) -> AnyElement {
    let name = crate::ui::chat::channel_name(state.read(cx), channel);
    let mut body = vec![div()
        .text_size(px(16.))
        .line_height(px(24.))
        .text_center()
        .text_color(z::fg_primary())
        .child(
            t(match access {
                Mature::AgeUnknown => "This channel is marked as mature. Add your month and year of birth to open it.",
                Mature::VerificationRequired => {
                    "Content marked as mature needs an age check that Zrzur doesn't offer yet, so it is closed for everyone."
                }
                Mature::Minor => "This channel is marked as mature and is only open to adults.",
                Mature::Allowed => "This channel is marked as mature. It may show content that is not suitable for everyone.",
            })
            .into_owned(),
        )
        .into_any_element()];
    if access == Mature::Allowed {
        body.push(
            div()
                .text_size(px(14.))
                .text_center()
                .text_color(z::fg_secondary())
                .child(crate::ui::dir_text::says(t("It is open to you because you stated that you are 18 or over. Zrzur does not verify ages.")))
                .into_any_element(),
        );
    }
    let mut actions = row().mt(px(24.)).gap(px(24.)).child(panels::button(
        "age-back",
        Variant::Text,
        Size::Md,
        false,
        t("Back").into_owned(),
        back(state),
    ));
    match access {
        Mature::AgeUnknown => {
            actions = actions.child(panels::button(
                "age-add",
                Variant::Filled,
                Size::Md,
                false,
                t("Add month and year of birth").into_owned(),
                |_, window, cx| {
                    if let Some(f) = cx.try_global::<AgeState>().and_then(|a| a.prompt.clone()) {
                        f(window, cx);
                    }
                },
            ))
        }
        Mature::Allowed => {
            let ch = channel.to_owned();
            let st = state.clone();
            actions = actions.child(panels::button(
                "age-enter",
                Variant::Filled,
                Size::Md,
                false,
                t("Enter channel").into_owned(),
                move |_, _, cx| {
                    age(cx).entered.insert(ch.clone());
                    st.update(cx, |_, cx| cx.notify());
                },
            ))
        }
        _ => {}
    }
    v_flex()
        .size_full()
        .items_center()
        .justify_center()
        .gap(px(12.))
        .p(px(24.))
        .bg(z::bg_chat())
        .child(icon("warning", 128., z::warning()))
        .child(
            div()
                .text_size(px(24.))
                .line_height(px(32.))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(z::fg_primary())
                .child(name),
        )
        .child(
            v_flex()
                .max_w(px(560.))
                .items_center()
                .gap(px(12.))
                .children(body),
        )
        .child(actions)
        .into_any_element()
}

// ------------------------------------------------------------------- rules

/// `Server.mustAcceptRules`: someone who joined after rules screening was
/// switched on accepts the rules before they can write.
pub fn must_accept_rules(s: &AppState, server: &str) -> bool {
    let Some(srv) = s.store.servers.get(server) else {
        return false;
    };
    let Some(since) = srv.rules_screening_since.as_ref() else {
        return false;
    };
    if srv.rules_channel.is_none() {
        return false;
    }
    let Some(me) = s.store.me().map(|u| u.id.clone()) else {
        return false;
    };
    let Some(member) = s.store.member(server, &me) else {
        return false;
    };
    srv.owner != me && member.joined_at >= *since && member.accepted_rules_at.is_none()
}

#[derive(Default)]
struct RulesState {
    pending: HashSet<String>,
    errors: std::collections::HashMap<String, String>,
}
impl gpui::Global for RulesState {}

fn rules(cx: &mut App) -> &mut RulesState {
    if !cx.has_global::<RulesState>() {
        cx.set_global(RulesState::default());
    }
    cx.global_mut::<RulesState>()
}

/// `POST /servers/{id}/rules/accept`; the member that comes back is stored.
pub fn accept_rules(state: &Entity<AppState>, server: &str, cx: &mut App) {
    let Some(api) = panels::api(state, cx) else {
        return;
    };
    let r = rules(cx);
    if !r.pending.insert(server.to_owned()) {
        return;
    }
    r.errors.remove(server);
    let st = state.clone();
    let sv = server.to_owned();
    st.update(cx, |_, cx| cx.notify());
    cx.spawn(async move |cx: &mut gpui::AsyncApp| {
        let result = panels::call({
            let id = sv.clone();
            async move { api.accept_server_rules::<v0::Member>(&id).await }
        })
        .await;
        let _ = cx.update(|cx| {
            let r = rules(cx);
            r.pending.remove(&sv);
            match result {
                Ok(member) => panels::absorb(&st, vec![], vec![member], cx),
                Err(e) => {
                    r.errors.insert(sv.clone(), e.text);
                }
            }
            st.update(cx, |_, cx| cx.notify());
        });
    })
    .detach();
}

/// `RulesGate`: the bar above the message box. `None` when the rules are
/// accepted (or not screened). Put it above the composer:
///
/// ```ignore
/// .children(crate::ui::gates::rules_gate(&self.state, &server, cx))
/// ```
/// and keep the composer disabled while [`must_accept_rules`] holds.
pub fn rules_gate(state: &Entity<AppState>, server: &str, cx: &App) -> Option<AnyElement> {
    let s = state.read(cx);
    if !must_accept_rules(s, server) {
        return None;
    }
    let srv = s.store.servers.get(server)?;
    let rules_channel = srv.rules_channel.clone();
    let r = cx.try_global::<RulesState>();
    let pending = r.is_some_and(|r| r.pending.contains(server));
    let error = r.and_then(|r| r.errors.get(server).cloned());
    let st = state.clone();
    let sv = server.to_owned();
    Some(
        row()
            .flex_wrap()
            .items_center()
            .gap(px(8.))
            .mx(px(16.))
            .mb(px(8.))
            .px(px(12.))
            .py(px(8.))
            .rounded(px(crate::ui::kit::shape::field()))
            .bg(z::bg_input())
            .text_color(z::fg_primary())
            .child(icon("shield-check", 18., z::fg_secondary()))
            .child(
                panels::start_text(div())
                    .flex_1()
                    .min_w(px(160.))
                    .text_size(px(14.))
                    .when_some(error.clone(), |d, e| d.text_color(z::danger()).child(e))
                    .when(error.is_none(), |d| {
                        d.child(crate::ui::dir_text::says(t(
                            "Accept the server rules to start writing here.",
                        )))
                    }),
            )
            .when_some(rules_channel, |d, rc| {
                let st = st.clone();
                let sv = sv.clone();
                d.child(panels::button(
                    "rules-read",
                    Variant::Text,
                    Size::Sm,
                    false,
                    t("Read the rules").into_owned(),
                    move |_, _, cx| {
                        let route = Route::Channel {
                            server: sv.clone(),
                            channel: rc.clone(),
                        };
                        st.update(cx, |s, cx| s.navigate(route, cx));
                    },
                ))
            })
            .child(panels::button(
                "rules-accept",
                Variant::Filled,
                Size::Sm,
                pending,
                t("Accept the rules").into_owned(),
                move |_, _, cx| accept_rules(&st, &sv, cx),
            ))
            .into_any_element(),
    )
}

// --------------------------------------------------------------------- dev

/// The gates side by side for `panel-preview gates`: each age screen and
/// the rules bar (whatever this account's real state is).
pub fn dev_preview(
    state: &Entity<AppState>,
    channel: &str,
    p: &Palette,
    window: &mut Window,
    cx: &mut App,
) -> AnyElement {
    let _ = p;
    let _ = window;
    let screens: Vec<AnyElement> = [
        Mature::AgeUnknown,
        Mature::VerificationRequired,
        Mature::Minor,
        Mature::Allowed,
    ]
    .into_iter()
    .map(|access| {
        div()
            .w(px(420.))
            .h(px(420.))
            .rounded(px(crate::ui::kit::shape::card()))
            .border_1()
            .border_color(z::border_soft())
            .overflow_hidden()
            .child(age_screen(state, channel, access, cx))
            .into_any_element()
    })
    .collect();
    let server = state
        .read(cx)
        .current_server()
        .unwrap_or_default()
        .to_owned();
    // the rules bar as it looks when screening applies
    let bar = rules_bar_preview(state, &server);
    v_flex()
        .gap(px(16.))
        .p(px(16.))
        .bg(z::bg_app())
        .child(row().flex_wrap().gap(px(16.)).children(screens))
        .child(div().w(px(860.)).child(bar))
        .into_any_element()
}

fn rules_bar_preview(state: &Entity<AppState>, server: &str) -> AnyElement {
    let _ = (state, server);
    row()
        .flex_wrap()
        .items_center()
        .gap(px(8.))
        .mx(px(16.))
        .mb(px(8.))
        .px(px(12.))
        .py(px(8.))
        .rounded(px(crate::ui::kit::shape::field()))
        .bg(z::bg_input())
        .text_color(z::fg_primary())
        .child(icon("shield-check", 18., z::fg_secondary()))
        .child(
            panels::start_text(div())
                .flex_1()
                .min_w(px(160.))
                .text_size(px(14.))
                .child(crate::ui::dir_text::says(t(
                    "Accept the server rules to start writing here.",
                ))),
        )
        .child(panels::button(
            "rules-read-p",
            Variant::Text,
            Size::Sm,
            false,
            t("Read the rules").into_owned(),
            |_, _, _| {},
        ))
        .child(panels::button(
            "rules-accept-p",
            Variant::Filled,
            Size::Sm,
            false,
            t("Accept the rules").into_owned(),
            |_, _, _| {},
        ))
        .into_any_element()
}
