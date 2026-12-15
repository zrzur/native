//! Who can see a channel or a category, ported from the web's
//! `channel/permissions/visibility.ts` (the API's own order) and
//! `VisibilitySection.tsx` (one switch to make it private, one button per
//! role to let it in or keep it out). The channel's people
//! (`VisibilityPeople.tsx`) live with the channel page in [`super::perms`].

use std::collections::HashMap;
use std::rc::Rc;

use gpui::{
    AnyElement, App, FontWeight, InteractiveElement, IntoElement, ParentElement, SharedString,
    StatefulInteractiveElement, Styled, Window, div, prelude::FluentBuilder, px,
};
use gpui_kit_assets::IconName as L;
use zrzur_core::models as v0;
use zrzur_i18n::t;

use super::super::layout::{bits, element_row};
use super::super::permissions::is_administrator;
use super::{ordered_roles, role_dot};
use crate::state::AppState;
use crate::theme::Palette;
use crate::ui::settings::parts::{self, Variant, row, text};

/// An allow / deny pair.
pub type Pair = (u64, u64);

const VIEW: u64 = bits::VIEW_CHANNEL;

/// A stored override (`pair()`).
pub fn pair_of(a: i64, d: i64) -> Pair {
    (a as u64, d as u64)
}

fn apply(value: u64, o: Option<Pair>) -> u64 {
    match o {
        Some((a, d)) => (value | a) & !d,
        None => value,
    }
}

/// `sees`: whether a member holding only this role (or no role) sees the
/// channel, worked out in the API's order (`serverChannelPermission`).
/// `role` is the role's own permissions and its override here.
pub fn sees(server_default: u64, everyone: Pair, role: Option<(Pair, Option<Pair>)>) -> bool {
    let server = apply(server_default, role.map(|r| r.0));
    // Administrator comes from the server default and roles only
    if server & bits::ADMINISTRATOR == bits::ADMINISTRATOR {
        return true;
    }
    let mut perm = apply(server_default, Some(everyone));
    if let Some((permissions, over)) = role {
        perm = apply(perm, Some(permissions));
        perm = apply(perm, over);
    }
    perm & VIEW == VIEW
}

/// `everyoneOverride`: @everyone with View denied, or no longer denied.
pub fn everyone_override(everyone: Pair, make_private: bool) -> Pair {
    if make_private {
        (everyone.0 & !VIEW, everyone.1 | VIEW)
    } else {
        (everyone.0, everyone.1 & !VIEW)
    }
}

/// `roleOverride`: the role's override that lets it in, or keeps it out
/// (denied only when it would still see the channel without its own allow).
pub fn role_override(
    server_default: u64,
    everyone: Pair,
    permissions: Pair,
    current: Option<Pair>,
    see: bool,
) -> Pair {
    let current = current.unwrap_or((0, 0));
    let next = (current.0 & !VIEW, current.1 & !VIEW);
    if see {
        return (next.0 | VIEW, next.1);
    }
    if sees(server_default, everyone, Some((permissions, Some(next)))) {
        return (next.0, next.1 | VIEW);
    }
    next
}

/// `memberAdd`: one person's own override with View allowed.
pub fn member_add(current: Option<Pair>) -> Pair {
    let v = current.unwrap_or((0, 0));
    ((v.0 & !VIEW) | VIEW, v.1 & !VIEW)
}

/// `memberRemove`: one person's own override without the View bits.
pub fn member_remove(current: Option<Pair>) -> Pair {
    let v = current.unwrap_or((0, 0));
    (v.0 & !VIEW, v.1 & !VIEW)
}

/// `listedPeople`: those let in on a private channel, or kept out of an open one.
pub fn listed_people(overrides: &HashMap<String, Pair>, is_private: bool) -> Vec<String> {
    let mut out: Vec<String> = overrides
        .iter()
        .filter(|(_, v)| {
            if is_private {
                v.0 & VIEW == VIEW
            } else {
                v.1 & VIEW == VIEW
            }
        })
        .map(|(id, _)| id.clone())
        .collect();
    out.sort();
    out
}

/// The overrides in force: @everyone's and each role's.
#[derive(Clone, Default)]
pub struct Overrides {
    pub everyone: Pair,
    pub roles: HashMap<String, Pair>,
}

/// The overrides of a category.
pub fn category_overrides(c: &v0::Category) -> Overrides {
    Overrides {
        everyone: c
            .default_permissions
            .as_ref()
            .map(|f| pair_of(f.a, f.d))
            .unwrap_or((0, 0)),
        roles: c
            .role_permissions
            .iter()
            .map(|(id, f)| (id.clone(), pair_of(f.a, f.d)))
            .collect(),
    }
}

/// The category a server channel is in.
pub fn category_of<'a>(s: &'a AppState, channel: &str) -> Option<&'a v0::Category> {
    let server = super::server_of(s, channel)?;
    s.store
        .servers
        .get(&server)?
        .categories
        .as_ref()?
        .iter()
        .find(|c| c.channels.iter().any(|id| id == channel))
}

/// The overrides a channel uses now: its category's while it follows it.
pub fn channel_overrides(s: &AppState, channel: &str) -> Overrides {
    let Some(v0::Channel::TextChannel {
        default_permissions,
        role_permissions,
        permissions_synced,
        ..
    }) = s.store.channels.get(channel)
    else {
        return Overrides::default();
    };
    if *permissions_synced && let Some(c) = category_of(s, channel) {
        return category_overrides(c);
    }
    Overrides {
        everyone: default_permissions
            .as_ref()
            .map(|f| pair_of(f.a, f.d))
            .unwrap_or((0, 0)),
        roles: role_permissions
            .iter()
            .map(|(id, f)| (id.clone(), pair_of(f.a, f.d)))
            .collect(),
    }
}

/// The server's @everyone permissions.
pub fn server_default(s: &AppState, server: &str) -> u64 {
    s.store
        .servers
        .get(server)
        .map(|v| v.default_permissions as u64)
        .unwrap_or(0)
}

/// Whether people with no role are kept out.
pub fn is_private(s: &AppState, server: &str, o: &Overrides) -> bool {
    !sees(server_default(s, server), o.everyone, None)
}

/// `VisibilityWords`: a channel and a category say it differently.
pub struct Words {
    pub title: String,
    pub private_title: String,
    pub private_on: String,
    pub private_off: String,
    pub administrator: String,
    pub role_sees: String,
    pub role_hidden: String,
    pub owner: String,
}

impl Words {
    pub fn channel() -> Self {
        Words {
            title: t("Who can see this channel").into_owned(),
            private_title: t("Private channel").into_owned(),
            private_on: t("Only the roles you let in below can see it.").into_owned(),
            private_off: t("Everyone in the server can see it.").into_owned(),
            administrator: t("Administrator: sees every channel").into_owned(),
            role_sees: t("Can see this channel").into_owned(),
            role_hidden: t("Can't see this channel").into_owned(),
            owner: t("The server owner sees every channel.").into_owned(),
        }
    }
    pub fn category() -> Self {
        Words {
            title: t("Who can see this category").into_owned(),
            private_title: t("Private category").into_owned(),
            private_on: t("Hidden from everyone except the roles you let in below. Its name stays visible to people who can see a channel inside it, and to those who manage channels or permissions or read the audit log.").into_owned(),
            private_off: t("Everyone in the server can see it.").into_owned(),
            administrator: t("Administrator: sees every category").into_owned(),
            role_sees: t("Can see this category").into_owned(),
            role_hidden: t("Can't see this category").into_owned(),
            owner: t("The server owner and whoever manages channels or permissions see every category.").into_owned(),
        }
    }
}

/// What a change saves: "default" (everyone) or a role id, and the override.
pub type OnSet = Rc<dyn Fn(String, Pair, &mut Window, &mut App)>;

/// `VisibilitySection`: the private switch, a row per role (highest
/// first) with Hide / Let in, the `more` rows (a channel's people), and
/// the owner's line.
#[allow(clippy::too_many_arguments)]
pub fn section(
    p: &Palette,
    s: &AppState,
    server: &str,
    overrides: &Overrides,
    can_edit: bool,
    busy: bool,
    error: Option<String>,
    words: &Words,
    test: &str,
    more: Vec<AnyElement>,
    on_set: OnSet,
) -> AnyElement {
    let base = server_default(s, server);
    let private = !sees(base, overrides.everyone, None);
    let disabled = !can_edit || busy;

    let mut description = div().child(if private {
        words.private_on.clone()
    } else {
        words.private_off.clone()
    });
    if let Some(e) = error {
        description = description.child(div().text_color(p.error).child(e));
    }
    let f = on_set.clone();
    let everyone = overrides.everyone;
    let flip = move |window: &mut Window, cx: &mut App| {
        f(
            "default".into(),
            everyone_override(everyone, !private),
            window,
            cx,
        )
    };
    let flip = Rc::new(flip);
    let flip2 = flip.clone();
    let mut toggle = parts::toggle(
        p,
        SharedString::from(format!("{test}-private-toggle")),
        private,
        move |_, w, cx| flip2(w, cx),
    )
    .into_any_element();
    if disabled {
        toggle = div()
            .relative()
            .opacity(0.5)
            .child(toggle)
            .child(div().absolute().size_full().top_0().left_0().occlude())
            .into_any_element();
    }
    let mut private_row = row(
        SharedString::from(format!("{test}-private")),
        words.private_title.clone(),
    )
    .icon(if private { L::Lock } else { L::Globe })
    .description_el(description)
    .disabled(disabled)
    .control(toggle);
    if !disabled {
        private_row = private_row.on_click(move |w, cx| flip(w, cx));
    }
    let mut sec = parts::section(words.title.clone()).row(private_row);

    for (id, role) in ordered_roles(s, server) {
        let permissions = pair_of(role.permissions.a, role.permissions.d);
        let over = overrides.roles.get(&id).copied();
        let visible = sees(base, overrides.everyone, Some((permissions, over)));
        // an administrator sees everything; nothing here changes that
        let admin = is_administrator(permissions.0);
        let colour = role.colour.as_deref().and_then(crate::ui::chat::css_colour);
        let title = text(
            role.name.clone(),
            14.,
            20.,
            FontWeight::MEDIUM,
            colour.unwrap_or(p.fg_primary),
        )
        .into_any_element();
        let description = if admin {
            words.administrator.clone()
        } else if visible {
            words.role_sees.clone()
        } else {
            words.role_hidden.clone()
        };
        let mut el = element_row(
            p,
            SharedString::from(format!("{test}-role-{id}")),
            Some(role_dot(p, role.colour.as_deref())),
            title,
            Some(description.into()),
            false,
            None,
        );
        if !admin {
            let f = on_set.clone();
            let everyone = overrides.everyone;
            let rid = id.clone();
            let label = if visible { t("Hide") } else { t("Let in") }.into_owned();
            let variant = if visible {
                Variant::Text
            } else {
                Variant::Tonal
            };
            let button = parts::button(
                p,
                SharedString::from(format!("{test}-visibility-role-{id}")),
                label,
                variant,
            )
            .when(disabled, |d| d.opacity(0.5))
            .when(!disabled, move |d| {
                d.on_click(move |_, w, cx| {
                    f(
                        rid.clone(),
                        role_override(base, everyone, permissions, over, !visible),
                        w,
                        cx,
                    )
                })
            });
            el = el.child(gpui_component::h_flex().flex_none().child(button));
        }
        sec = sec.child(el);
    }
    for m in more {
        sec = sec.child(m);
    }
    sec = sec.row(
        row(
            SharedString::from(format!("{test}-owner")),
            words.owner.clone(),
        )
        .icon(L::Crown),
    );
    sec.render(p).into_any_element()
}

/// `px` for the picker box (`PickerBox`: 4/12 block, 16 inline).
pub fn picker_box() -> gpui::Div {
    div().pt(px(4.)).pb(px(12.)).px(px(16.))
}
