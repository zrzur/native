//! Profile → Server profiles (`ServerProfiles` in
//! `settings/user/profile/EditProfile.tsx`): a different nickname or avatar
//! per server. Each server opens its identity dialog (`server_identity`).

use gpui::{Entity, IntoElement, ParentElement};
use gpui_kit_assets::IconName as L;
use zrzur_i18n::t;

use super::parts::{self, row, section};
use crate::state::AppState;
use crate::theme::Palette;

pub fn render(state: &Entity<AppState>, p: &Palette, cx: &gpui::App) -> gpui::Div {
    let s = state.read(cx);
    let me = s.store.me.clone().unwrap_or_default();
    // the SDK's `servers.toList()`: in the order the server list shows them
    let servers: Vec<(String, String, Option<String>)> = s
        .store
        .ordered_servers()
        .into_iter()
        .map(|sv| {
            (
                sv.id.clone(),
                sv.name.clone(),
                sv.icon
                    .as_ref()
                    .and_then(|f| crate::ui::avatar::file_url(s, f)),
            )
        })
        .collect();
    let mut part = section(t("Server profiles")).description(t(
        "Use a different nickname or avatar in a specific server.",
    ));
    if servers.is_empty() {
        part = part.row(
            row("sp-empty", t("You're not in any servers yet"))
                .icon(L::UsersRound)
                .description(t("Server profiles appear here once you join one.")),
        );
    } else {
        for (id, name, icon) in servers {
            let (st, sid, me) = (state.clone(), id.clone(), me.clone());
            part = part.row(
                row(gpui::SharedString::from(format!("sp-{id}")), name.clone())
                    .icon_el(crate::ui::frame::server_icon(icon, &name, 24.))
                    .navigational()
                    .on_click(move |window, cx| {
                        crate::ui::menus::hooks::open(
                            crate::ui::menus::hooks::Dialog::ServerIdentity {
                                server: sid.clone(),
                                user: me.clone(),
                            },
                            window,
                            cx,
                            &st,
                        )
                    }),
            );
        }
    }
    parts::page().child(part.render(p).into_any_element())
}
