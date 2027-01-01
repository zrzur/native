//! Avatars, server icons and file links (the web's `useAvatarSrc`,
//! `Avatar` and `ServerIcon`).

use gpui::{
    AnyElement, Hsla, InteractiveElement, IntoElement, ObjectFit, ParentElement, SharedString,
    Styled, StyledImage, div, img, prelude::FluentBuilder, px,
};
use zrzur_core::models as v0;

use crate::state::AppState;
use crate::theme::Palette;

/// URL of an uploaded file on the instance's file server.
pub fn file_url(state: &AppState, file: &v0::File) -> Option<String> {
    let base = state.config.as_ref()?.files_url()?;
    Some(format!(
        "{}/{}/{}",
        base.trim_end_matches('/'),
        file.tag,
        file.id
    ))
}

/// The SDK's `proxyFile` (`proxiedImageURL`): an outside picture (a
/// masquerade avatar) loads only through the instance's media proxy, so
/// the outside host never sees this computer's address. Our own file server
/// is loaded as is; without a proxy, or for anything but an http(s) address,
/// nothing is loaded.
pub fn proxy_file(state: &AppState, url: &str) -> Option<String> {
    let config = state.config.as_ref()?;
    let address = proxied_image_url(
        url,
        config.proxy_url().as_deref(),
        config.files_url().as_deref(),
    )?;
    // the media proxy ticket (`ProxyTicketKeeper`) goes only on proxy addresses
    if address.contains("/proxy?url=")
        && let Some(t) = proxy_ticket(state)
    {
        let enc: String = t
            .bytes()
            .map(|b| {
                if b.is_ascii_alphanumeric() || b"-_.!~*'()".contains(&b) {
                    (b as char).to_string()
                } else {
                    format!("%{b:02X}")
                }
            })
            .collect();
        return Some(format!("{address}&t={enc}"));
    }
    Some(address)
}

/// `ProxyTicketKeeper`: the session's media proxy ticket. Reading never
/// waits: it gives what is there and asks for a new one in the background
/// 5 minutes before this one ends (after a failure, not again for 5 minutes;
/// older servers lack the route).
#[derive(Default)]
struct Keeper {
    account: Option<String>,
    ticket: Option<zrzur_core::routes_privacy::ProxyTicket>,
    pending: bool,
    retry_at: i64,
}

static KEEPER: std::sync::Mutex<Option<Keeper>> = std::sync::Mutex::new(None);
const REFRESH_BEFORE: i64 = 5 * 60;
const RETRY_AFTER: i64 = 5 * 60;

fn now_secs() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0)
}

fn proxy_ticket(state: &AppState) -> Option<String> {
    let me = state.store.me.clone();
    let mut guard = KEEPER.lock().ok()?;
    let k = guard.get_or_insert_with(Keeper::default);
    if k.account != me {
        // another account (or signed out): never reuse its ticket
        *k = Keeper {
            account: me.clone(),
            ..Keeper::default()
        };
    }
    let now = now_secs();
    let expires = k.ticket.as_ref().map(|t| t.expires_at).unwrap_or(0);
    if expires - now < REFRESH_BEFORE
        && !k.pending
        && now >= k.retry_at
        && me.is_some()
        && let Some(api) = state.api.clone()
    {
        k.pending = true;
        crate::runtime::runtime().spawn(async move {
            let got = api.proxy_ticket().await;
            if let Ok(mut guard) = KEEPER.lock()
                && let Some(k) = guard.as_mut()
                && k.account == me
            {
                k.pending = false;
                match got {
                    Ok(t) => k.ticket = Some(t),
                    Err(_) => k.retry_at = now_secs() + RETRY_AFTER,
                }
            }
        });
    }
    k.ticket
        .as_ref()
        .filter(|t| t.expires_at > now)
        .map(|t| t.ticket.clone())
}

pub(crate) fn proxied_image_url(
    url: &str,
    proxy: Option<&str>,
    own_media: Option<&str>,
) -> Option<String> {
    let lower = url.to_ascii_lowercase();
    let rest = lower
        .strip_prefix("https://")
        .or_else(|| lower.strip_prefix("http://"))?;
    if rest.is_empty()
        || rest.starts_with('/')
        || url.chars().any(|c| c.is_whitespace() || c.is_control())
    {
        return None;
    }
    if own_media.is_some_and(|own| origin_of(url).is_some() && origin_of(url) == origin_of(own)) {
        return Some(url.to_owned());
    }
    let proxy = proxy?.trim_end_matches('/');
    let enc: String = url
        .bytes()
        .map(|b| {
            if b.is_ascii_alphanumeric() || b"-_.!~*'()".contains(&b) {
                (b as char).to_string()
            } else {
                format!("%{b:02X}")
            }
        })
        .collect();
    Some(format!("{proxy}/proxy?url={enc}"))
}

/// `scheme://host[:port]`, lower case
fn origin_of(url: &str) -> Option<String> {
    let lower = url.to_ascii_lowercase();
    let (scheme, rest) = lower.split_once("://")?;
    let authority = rest.split(['/', '?', '#']).next()?;
    let authority = authority.rsplit('@').next()?;
    let authority = match scheme {
        "https" => authority.strip_suffix(":443").unwrap_or(authority),
        "http" => authority.strip_suffix(":80").unwrap_or(authority),
        _ => return None,
    };
    Some(format!("{scheme}://{authority}"))
}

/// A person's avatar in this server (server avatar first), else the
/// generated default.
pub fn user_avatar(state: &AppState, user: &str, server: Option<&str>) -> Option<String> {
    let member_file = server
        .and_then(|s| state.store.member(s, user))
        .and_then(|m| m.avatar.as_ref());
    let file = member_file.or_else(|| state.store.user(user).and_then(|u| u.avatar.as_ref()));
    match file {
        Some(f) => file_url(state, f),
        // an official account wears the logo (the server's `default_avatar?v=2`)
        None if state.store.user(user).is_some_and(|u| u.official) => {
            Some("frame/avatars/official.webp".to_owned())
        }
        None => Some(default_avatar_for(user)),
    }
}

/// `MessageWebhook.avatarURL`: the webhook's picture on the file server
/// (`/avatars/<file>`), else the default face for the webhook's id (the
/// SDK's `/users/<id>/default_avatar`, which `withDefaultAvatar` turns into
/// our own pack).
pub fn webhook_avatar_url(files_url: Option<&str>, webhook: &str, avatar: Option<&str>) -> String {
    match (files_url, avatar.filter(|a| !a.trim().is_empty())) {
        (Some(base), Some(file)) => format!("{}/avatars/{file}", base.trim_end_matches('/')),
        _ => default_avatar_for(webhook),
    }
}

/// The SDK's `Message.avatarURL`: the masquerade picture (outside pictures
/// only through the proxy), else the webhook's picture, else the member's
/// or person's own.
pub fn message_avatar(state: &AppState, m: &v0::Message, server: Option<&str>) -> Option<String> {
    if let Some(u) = m
        .masquerade
        .as_ref()
        .and_then(|q| q.avatar.as_deref())
        .and_then(|a| proxy_file(state, a))
    {
        return Some(u);
    }
    if let Some(w) = &m.webhook {
        let files = state.config.as_ref().and_then(|c| c.files_url());
        return Some(webhook_avatar_url(
            files.as_deref(),
            &m.author,
            w.avatar.as_deref(),
        ));
    }
    user_avatar(state, &m.author, server)
}

/// Zrzur's own avatar pack (the web's `sampleAvatars.ts`, `public/avatars`):
/// twenty faces built from the logo, the default picture of anyone without
/// one. Nobody is ever a letter on a colour.
pub(crate) const AVATARS: [&str; 20] = [
    "avatar-01-raspberry",
    "avatar-02-cherry",
    "avatar-03-coral",
    "avatar-04-tangerine",
    "avatar-05-amber",
    "avatar-06-lemon",
    "avatar-07-lime",
    "avatar-08-leaf",
    "avatar-09-mint",
    "avatar-10-teal",
    "avatar-11-cyan",
    "avatar-12-ocean",
    "avatar-13-royal",
    "avatar-14-indigo",
    "avatar-15-violet",
    "avatar-16-lavender",
    "avatar-17-rose",
    "avatar-18-berry",
    "avatar-19-slate",
    "avatar-20-midnight",
];

/// The pack's own choice for an account (`defaultAvatarIndex`): FNV-1a over
/// `zrzur-default-v1:<id>`, so every client gives the same face.
pub fn default_avatar_index(user: &str) -> usize {
    let mut hash: u32 = 2166136261;
    for byte in format!("zrzur-default-v1:{user}").bytes() {
        hash ^= byte as u32;
        hash = hash.wrapping_mul(16777619);
    }
    (hash % AVATARS.len() as u32) as usize
}

/// The default picture of an account with none of its own (an embedded
/// asset path): a 256 px WebP drawn once from the web's SVG, since GPUI
/// rasterises an SVG picture at twice its 512 px size (4 MB each).
pub fn default_avatar_for(user: &str) -> String {
    format!("frame/avatars/{}.webp", AVATARS[default_avatar_index(user)])
}

/// The web's `withDefaultAvatar`: the server's default picture becomes ours
/// (an address with a query keeps going to the server).
pub fn with_default_avatar(url: String) -> String {
    if let Some(rest) = url.strip_suffix("/default_avatar")
        && let Some(id) = rest.rsplit('/').next()
        && rest.ends_with(&format!("/users/{id}"))
    {
        return default_avatar_for(id);
    }
    url
}

/// Initials for a name, for icons without a picture (the web's
/// `initialsText`, at most two).
pub fn initials(name: &str) -> String {
    super::frame::initials(name)
}

/// (in the kit: avatars draw at it)
pub use zrzur_ui_kit::avatar::at_display_size;

/// Round avatar with an optional presence dot, its hole in the channel
/// list's colour (`--z-bg-sidebar`, the web's default ring).
pub fn avatar(
    url: Option<String>,
    size: f32,
    p: &Palette,
    presence: Option<Presence>,
) -> AnyElement {
    avatar_on(url, size, p, presence, Ring::on(p.bg_sidebar))
}

/// Round avatar with an optional presence dot cut out of `ring` (the
/// surface the avatar sits on, see `Ring`). Every status dot goes through
/// here, so it has one size and one shape everywhere.
pub fn avatar_on(
    url: Option<String>,
    size: f32,
    p: &Palette,
    presence: Option<Presence>,
    ring: Ring,
) -> AnyElement {
    let picture = match url.map(with_default_avatar) {
        Some(u) => img(SharedString::from(at_display_size(&u, size)))
            .size(px(size))
            .rounded_full()
            .object_fit(ObjectFit::Cover)
            .with_fallback({
                let bg = p.field;
                move || div().size_full().rounded_full().bg(bg).into_any_element()
            })
            // the round disc while the picture is on its way, not a hole
            .with_loading({
                let bg = p.field;
                move || div().size_full().rounded_full().bg(bg).into_any_element()
            })
            .into_any_element(),
        None => div()
            .size(px(size))
            .rounded_full()
            .bg(p.field)
            .into_any_element(),
    };
    div()
        .relative()
        .flex_none()
        .size(px(size))
        .child(
            div()
                .when(ring.fade < 1., |d| d.opacity(ring.fade))
                .child(picture),
        )
        .when_some(presence, |d, kind| {
            d.child(status_dot(kind, size, p, &ring))
        })
        .into_any_element()
}

/// The dot once more, without the hole round it, for a place that draws
/// something over the picture (a decoration). Goes into a `relative` box of
/// the picture's size.
pub fn dot_above(kind: Presence, size: f32, p: &Palette) -> AnyElement {
    status_dot(kind, size, p, &Ring::on(gpui::transparent_black()))
}

/// The presence of a user (`User.presence` of the SDK: their own choice
/// while online, else `Invisible`, which the web draws as the offline ring).
pub use zrzur_ui_kit::badge::Presence;

/// What the status dot is cut out of. The web masks a hole into the
/// picture, so the surface behind shows through whatever it is; GPUI has
/// no masks, so the ring is painted in that surface: `under` (the panel),
/// plus the row's own fill over it when the row is selected (`tint`) or
/// hovered (`hover`: the row's `group` and its hover fill), exactly as the
/// row paints them.
#[derive(Clone)]
pub struct Ring {
    under: Hsla,
    tint: Option<Hsla>,
    hover: Option<(SharedString, Hsla)>,
    fade: f32,
}

impl Ring {
    pub fn on(under: Hsla) -> Self {
        Self {
            under,
            tint: None,
            hover: None,
            fade: 1.,
        }
    }
    /// A fill the row always has (selected).
    pub fn tint(mut self, fill: Hsla) -> Self {
        self.tint = Some(fill);
        self
    }
    /// How strong the picture and the dot are (somebody who is offline). Never
    /// fade the element itself: the hole round the dot is painted, so a faded
    /// one lets the picture show through it.
    pub fn fade(mut self, strength: f32) -> Self {
        self.fade = strength;
        self
    }
    /// See [`Ring::fade`].
    pub fn strength(&self) -> f32 {
        self.fade
    }
    /// The fill the row (`.group(group)`) takes on hover.
    pub fn hover(mut self, group: impl Into<SharedString>, fill: Hsla) -> Self {
        self.hover = Some((group.into(), fill));
        self
    }
}

/// `Avatar holepunch="bottom-right"` + `UserStatus.Graphic`, 1:1 with the
/// web: the dot `size ≤ 32 ? size×0.27 : 8.6 + (size−32)×0.16` across
/// (8.6 px at 32, 9.9 at 40, 16.3 at 80), in the bottom-right corner of
/// the picture's box (the SVG is not mirrored in right-to-left), the hole
/// `clamp(size×0.05, 2, 4)` px wider than the dot all round, and the
/// presence's colour: always a full dot (Maher, 2026-12-18).
fn status_dot(kind: Presence, size: f32, p: &Palette, ring: &Ring) -> AnyElement {
    let (dot, gap) = zrzur_ui_kit::avatar::status_dot(size);
    let outer = dot + gap * 2.;
    let color = presence_color(p, kind);
    let mut hole = div().absolute().size_full().rounded_full().bg(ring.under);
    let mut layers = vec![];
    if let Some(t) = ring.tint {
        layers.push(
            div()
                .absolute()
                .size_full()
                .rounded_full()
                .bg(t)
                .into_any_element(),
        );
    }
    if let Some((group, fill)) = ring.hover.clone() {
        layers.push(
            div()
                .absolute()
                .size_full()
                .rounded_full()
                .group_hover(group, move |s| s.bg(fill))
                .into_any_element(),
        );
    }
    hole = hole.children(layers);
    div()
        .absolute()
        .bottom(px(-gap))
        .right(px(-gap))
        .size(px(outer))
        .flex()
        .items_center()
        .justify_center()
        .child(hole)
        .child(zrzur_ui_kit::badge::user_status_in(
            kind,
            color.opacity(ring.fade),
            dot,
        ))
        .into_any_element()
}

/// The colour of a presence in this palette (`--brand-presence-*`).
pub fn presence_color(p: &Palette, kind: Presence) -> Hsla {
    match kind {
        Presence::Online => p.live,
        Presence::Idle => p.idle,
        Presence::Busy => p.dnd,
        Presence::Focus => p.link,
        Presence::Invisible | Presence::Offline => p.offline,
    }
}

/// The presence of a user, for their status dot.
pub fn presence_of(_p: &Palette, user: Option<&v0::User>) -> Presence {
    match user {
        Some(u) if u.online => {
            let name = u
                .status
                .as_ref()
                .and_then(|s| s.presence.as_ref())
                .map(|p| format!("{p:?}"));
            name.as_deref().map_or(Presence::Online, Presence::from_api)
        }
        _ => Presence::Invisible,
    }
}

#[cfg(test)]
mod webhook_avatar_tests {
    use super::*;

    #[test]
    fn a_webhook_picture_comes_from_the_file_server() {
        assert_eq!(
            webhook_avatar_url(
                Some("https://files.example/"),
                "01J0000000000000000000000W",
                Some("abc")
            ),
            "https://files.example/avatars/abc"
        );
    }

    #[test]
    fn a_webhook_without_a_picture_gets_its_default_face() {
        let id = "01J0000000000000000000000W";
        assert_eq!(
            webhook_avatar_url(Some("https://files.example"), id, None),
            default_avatar_for(id)
        );
        assert_eq!(
            webhook_avatar_url(Some("https://files.example"), id, Some("")),
            default_avatar_for(id)
        );
        assert_eq!(
            webhook_avatar_url(None, id, Some("abc")),
            default_avatar_for(id),
            "no file server known yet"
        );
    }
}

#[cfg(test)]
mod proxy_tests {
    use super::proxied_image_url as p;

    #[test]
    fn outside_pictures_go_through_the_proxy() {
        let proxy = Some("https://proxy.example/");
        let own = Some("https://files.example");
        assert_eq!(
            p("https://evil.example/a b.png", proxy, own),
            None,
            "spaces are refused like the SDK"
        );
        assert_eq!(
            p("https://evil.example/a.png?x=1&y", proxy, own).as_deref(),
            Some("https://proxy.example/proxy?url=https%3A%2F%2Fevil.example%2Fa.png%3Fx%3D1%26y")
        );
        assert_eq!(
            p("https://files.example/avatars/1", proxy, own).as_deref(),
            Some("https://files.example/avatars/1")
        );
        assert_eq!(p("https://files.example.evil/x", None, own), None);
        assert_eq!(
            p("https://evil.example/a.png", None, own),
            None,
            "no proxy: not loaded"
        );
        assert_eq!(p("javascript:alert(1)", proxy, own), None);
        assert_eq!(p("data:image/png;base64,AAAA", proxy, own), None);
        assert_eq!(p("//evil.example/a.png", proxy, own), None);
    }
}

/// (lane rtlfix) `GroupPicture.tsx` for a group without a team: the
/// group's icon, else its initials on md primary / on-primary
/// (`primaryContrast`), in a rounded square.
pub fn group_picture(url: Option<String>, name: &str, size: f32) -> AnyElement {
    use super::kit::avatar::{Avatar, AvatarShape};
    Avatar::new(url, name.to_owned(), size)
        .shape(AvatarShape::RoundedSquare)
        .primary_contrast()
        .into_any_element()
}

// (lane rtlfix) `teamOfChat` + `GroupPicture`: a team's chat shows the team
// as it chose to look (`TeamAvatar`: logo, else crest, else monogram); any
// other group its icon or initials. Your own teams are asked for once
// (`GET /users/:me/teams`) to know which groups are team chats.
thread_local! {
    static TEAM_CHATS: std::cell::RefCell<(bool, std::collections::HashMap<String, serde_json::Value>)> =
        Default::default();
}

/// (lane accounts) The team chats asked for belong to the account left.
pub fn forget_team_chats() {
    TEAM_CHATS.with(|t| *t.borrow_mut() = Default::default());
}

/// Asks for your own teams once (the asking half of `teamOfChat`)
pub fn ask_team_chats(state: &gpui::Entity<AppState>, cx: &gpui::App) {
    if TEAM_CHATS.with(|t| t.borrow().0) {
        return;
    }
    let s = state.read(cx);
    let (Some(api), Some(me)) = (s.api.clone(), s.store.me.clone()) else {
        return;
    };
    if s.phase != crate::state::Phase::Ready || me.is_empty() {
        return;
    }
    TEAM_CHATS.with(|t| t.borrow_mut().0 = true);
    cx.spawn(async move |cx: &mut gpui::AsyncApp| {
        let r = crate::runtime::run(async move { api.teams_of_user(&me).await }).await;
        let _ = cx.update(|cx| {
            let Ok(Ok(answer)) = r else { return };
            let rows = super::teams::list_of(&answer, &["teams"]);
            TEAM_CHATS.with(|t| {
                let mut t = t.borrow_mut();
                for row in rows {
                    let team = row
                        .get("team")
                        .filter(|t| t.is_object())
                        .cloned()
                        .unwrap_or(row);
                    if let Some(chat) = team
                        .get("chat")
                        .and_then(|c| c.as_str())
                        .filter(|c| !c.is_empty())
                    {
                        t.1.insert(chat.to_owned(), team.clone());
                    }
                }
            });
            cx.refresh_windows();
        });
    })
    .detach();
}

/// (lane features) whether a group is a team chat (its members follow the
/// team: the server refuses adding or removing them there)
pub fn is_team_chat(channel: &str) -> bool {
    TEAM_CHATS.with(|t| t.borrow().1.contains_key(channel))
}

/// `GroupPicture`: the team of a team chat, else the group's icon or initials
pub fn chat_picture(
    s: &AppState,
    channel: &str,
    url: Option<String>,
    name: &str,
    size: f32,
) -> AnyElement {
    match TEAM_CHATS.with(|t| t.borrow().1.get(channel).cloned()) {
        Some(team) => super::team_page::crest::team_avatar(s, &team, size, None),
        None => group_picture(url, name, size),
    }
}

/// Keeps the team chats in step with the socket (`noteTeam` / `forgetTeam`):
/// a team you join or that changes, one that ends, and one you leave
pub fn on_gateway(e: &zrzur_core::types::EventV1, me: Option<&str>, cx: &mut gpui::App) {
    use zrzur_core::types::EventV1;
    let forget = |team: &str| {
        TEAM_CHATS.with(|t| {
            t.borrow_mut()
                .1
                .retain(|_, v| v.get("_id").and_then(|i| i.as_str()) != Some(team))
        })
    };
    match e {
        EventV1::TeamUpdate(team) => {
            let Ok(value) = serde_json::to_value(team) else {
                return;
            };
            forget(&team.id);
            if let Some(chat) = team.chat.as_deref().filter(|c| !c.is_empty()) {
                TEAM_CHATS.with(|t| t.borrow_mut().1.insert(chat.to_owned(), value));
            }
        }
        EventV1::TeamDelete { id } => forget(id),
        EventV1::TeamMemberUpdate {
            team,
            user,
            member: None,
        } if Some(user.as_str()) == me => forget(team),
        _ => return,
    }
    cx.refresh_windows();
}
