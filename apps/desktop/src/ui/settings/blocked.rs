//! Privacy & safety → Blocked, ported from the web's
//! `settings/user/BlockedUsers.tsx`: one section, an empty row or one row
//! per person (avatar 32, display name, @username, Unblock).

use gpui::{
    Context, Entity, IntoElement, ParentElement, Render, SharedString, StatefulInteractiveElement,
    Window,
};
use gpui_kit_assets::IconName as L;
use zrzur_core::models::RelationshipStatus;
use zrzur_i18n::t;

use super::parts::{self, Variant, row, row_button, section};
use crate::state::{AppState, Relation};
use crate::ui::avatar::{avatar, user_avatar};
use crate::ui::colors;

pub struct BlockedPage {
    state: Entity<AppState>,
}

impl BlockedPage {
    pub fn new(state: Entity<AppState>, cx: &mut Context<Self>) -> Self {
        cx.observe(&state, |_, _, cx| cx.notify()).detach();
        Self { state }
    }
}

impl Render for BlockedPage {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let p = colors(cx);
        let s = self.state.read(cx);
        let mut users: Vec<_> = s
            .store
            .users
            .values()
            .filter(|u| u.relationship == RelationshipStatus::Blocked)
            .collect();
        users.sort_by_cached_key(|u| u.username.to_lowercase());
        let mut sec = section(t("Blocked"))
            .description(t("Blocked people can't message you or send requests."));
        if users.is_empty() {
            sec = sec.row(row("blocked-none", t("You haven't blocked anyone")).icon(L::Ban));
        }
        for u in users {
            let id = u.id.clone();
            let st = self.state.clone();
            sec = sec.row(
                row(
                    SharedString::from(format!("blocked-{id}")),
                    crate::ui::people::name_in(&s.store, &id, None),
                )
                .icon_el(avatar(user_avatar(s, &id, None), 32., &p, None))
                .description(format!("@{}", u.username))
                .person(crate::ui::people::profile_click(&self.state, &id, None))
                .control(
                    row_button(
                        &p,
                        SharedString::from(format!("unblock-{id}")),
                        t("Unblock"),
                        Variant::Tonal,
                    )
                    .on_click(move |_, _, cx| {
                        st.update(cx, |s, cx| s.relation(Relation::Unblock, &id, cx))
                    }),
                ),
            );
        }
        parts::page().child(sec.render(&p))
    }
}
