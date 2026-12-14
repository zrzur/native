//! The member list on the end side of a server channel: online people
//! grouped under their highest hoisted role, then offline (the web's
//! `MemberSidebar`). Uses the members the store holds; the full list is
//! fetched once per server.

use gpui::prelude::*;
use gpui::{App, Entity, FontWeight, InteractiveElement, IntoElement, ParentElement, Styled, div, px};
use gpui_component::{h_flex, v_flex};
use zrzur_i18n::t;

use super::avatar::{avatar, presence_of, user_avatar};
use super::colors;
use crate::state::AppState;
use crate::theme::sizes;

pub fn render(state: &Entity<AppState>, cx: &App) -> Option<impl IntoElement> {
    let p = colors(cx);
    let s = state.read(cx);
    let server_id = s.current_server()?;
    s.current_channel()?;
    let server = s.store.servers.get(server_id)?;

    // hoisted roles, highest first (lowest rank number)
    let mut hoisted: Vec<(&String, &zrzur_core::models::Role)> = server.roles.iter().filter(|(_, r)| r.hoist).collect();
    hoisted.sort_by_key(|(_, r)| r.rank);

    let mut groups: Vec<(String, Vec<String>)> = hoisted.iter().map(|(_, r)| (r.name.clone(), vec![])).collect();
    let mut online = Vec::new();
    let mut offline = Vec::new();
    for ((sid, uid), member) in &s.store.members {
        if sid != server_id {
            continue;
        }
        let user = s.store.user(uid);
        let is_online = user.is_some_and(|u| u.online && !matches!(u.status.as_ref().and_then(|st| st.presence.as_ref()), Some(zrzur_core::models::Presence::Invisible)));
        if !is_online {
            offline.push(uid.clone());
            continue;
        }
        let top = hoisted.iter().position(|(rid, _)| member.roles.contains(rid));
        match top {
            Some(i) => groups[i].1.push(uid.clone()),
            None => online.push(uid.clone()),
        }
    }
    groups.push((t("Online").into_owned(), online));
    groups.push((t("Offline").into_owned(), offline));

    let mut list = v_flex().id("members").w(px(sizes::MEMBERS)).h_full().flex_none().bg(p.bg_sidebar).px_2().py_3().overflow_y_scroll();
    for (title, mut ids) in groups {
        if ids.is_empty() {
            continue;
        }
        ids.sort_by_cached_key(|u| s.store.display_name(u, Some(server_id)).to_lowercase());
        list = list.child(
            div()
                .pt_3()
                .pb_1()
                .px_2()
                .text_xs()
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(p.fg_muted)
                .child(format!("{} — {}", title.to_uppercase(), ids.len())),
        );
        for uid in ids {
            let user = s.store.user(&uid);
            let offline = !user.is_some_and(|u| u.online);
            let name = s.store.display_name(&uid, Some(server_id));
            let status = user.and_then(|u| u.status.as_ref()).and_then(|st| st.text.clone());
            list = list.child(
                h_flex()
                    .id(gpui::SharedString::from(format!("member:{uid}")))
                    .h(px(44.))
                    .px_2()
                    .gap_3()
                    .rounded(px(6.))
                    .cursor_pointer()
                    .hover(|d| d.bg(p.hover))
                    .when_offline(offline)
                    .child(avatar(user_avatar(s, &uid, Some(server_id)), 32., &p, Some(presence_of(&p, user))))
                    .child(
                        v_flex()
                            .flex_1()
                            .min_w_0()
                            .child(div().text_sm().truncate().text_color(p.channels_default).child(name))
                            .children(status.map(|st| div().text_xs().truncate().text_color(p.fg_muted).child(st))),
                    ),
            );
        }
    }
    Some(list)
}

trait OfflineExt {
    fn when_offline(self, offline: bool) -> Self;
}

impl<E: Styled> OfflineExt for E {
    fn when_offline(self, offline: bool) -> Self {
        if offline { self.opacity(0.45) } else { self }
    }
}
