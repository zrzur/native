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
        None => state.api.as_ref().map(|a| a.default_avatar_url(user)),
    }
}

/// Initials for a name, for icons without a picture.
pub fn initials(name: &str) -> String {
    name.split_whitespace().filter_map(|w| w.chars().next()).take(3).collect()
}

/// Round avatar with an optional presence dot.
pub fn avatar(url: Option<String>, size: f32, p: &Palette, presence: Option<Hsla>) -> AnyElement {
    let ring = p.bg_sidebar;
    let picture = match url {
        Some(u) => img(SharedString::from(u))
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
