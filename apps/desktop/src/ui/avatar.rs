//! Avatars, server icons and file links (the web's `useAvatarSrc`,
//! `Avatar` and `ServerIcon`).

use gpui::{
    AnyElement, Hsla, IntoElement, ObjectFit, ParentElement, SharedString, Styled, StyledImage, div, img,
    prelude::FluentBuilder, px,
};
use zrzur_core::models as v0;

use crate::state::AppState;
use crate::theme::Palette;

/// URL of an uploaded file on the instance's file server.
pub fn file_url(state: &AppState, file: &v0::File) -> Option<String> {
    let base = state.config.as_ref()?.files_url()?;
    Some(format!("{}/{}/{}", base.trim_end_matches('/'), file.tag, file.id))
}

/// A person's avatar in this server (server avatar first), else the
/// generated default.
pub fn user_avatar(state: &AppState, user: &str, server: Option<&str>) -> Option<String> {
    let member_file = server.and_then(|s| state.store.member(s, user)).and_then(|m| m.avatar.as_ref());
    let file = member_file.or_else(|| state.store.user(user).and_then(|u| u.avatar.as_ref()));
    match file {
        Some(f) => file_url(state, f),
        None => Some(default_avatar_for(user)),
    }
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

/// The address of an avatar or server icon for a picture drawn `px` wide:
/// the file server's small preview (96 px, `?size=small`, the one the web
/// asks for while saving data) when that is sharp enough at 2x, else the
/// ordinary one (256 px). Avatar and icon previews are still frames either
/// way. Other addresses are left alone.
pub fn at_display_size(url: &str, px: f32) -> String {
    if px > 48. || !url.starts_with("http") || url.contains('?') || url.ends_with("/original") {
        return url.to_owned();
    }
    let path = url.splitn(4, '/').nth(3).unwrap_or("");
    let mut parts = path.rsplit('/');
    let (Some(id), Some(tag)) = (parts.next(), parts.next()) else { return url.to_owned() };
    if matches!(tag, "avatars" | "icons") && !id.is_empty() && id.chars().all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-') {
        format!("{url}?size=small")
    } else {
        url.to_owned()
    }
}

/// Round avatar with an optional presence dot.
pub fn avatar(url: Option<String>, size: f32, p: &Palette, presence: Option<Hsla>) -> AnyElement {
    let ring = p.bg_sidebar;
    let picture = match url.map(with_default_avatar) {
        Some(u) => img(SharedString::from(at_display_size(&u, size)))
            .size(px(size))
            .rounded_full()
            .object_fit(ObjectFit::Cover)
            .with_fallback({
                let bg = p.field;
                move || div().size_full().rounded_full().bg(bg).into_any_element()
            })
            .into_any_element(),
        None => div().size(px(size)).rounded_full().bg(p.field).into_any_element(),
    };
    let dot = (size * 0.32).max(10.);
    div()
        .relative()
        .flex_none()
        .size(px(size))
        .child(picture)
        .when_some(presence, |d, c| {
            d.child(
                div()
                    .absolute()
                    .right(px(-2.))
                    .bottom(px(-2.))
                    .size(px(dot))
                    .rounded_full()
                    .border(px(3.))
                    .border_color(ring)
                    .bg(c),
            )
        })
        .into_any_element()
}

/// The presence colour of a user.
pub fn presence_of(p: &Palette, user: Option<&v0::User>) -> Hsla {
    match user {
        Some(u) => {
            let name = u.status.as_ref().and_then(|s| s.presence.as_ref()).map(|p| format!("{p:?}"));
            p.presence(name.as_deref(), u.online)
        }
        None => p.offline,
    }
}
