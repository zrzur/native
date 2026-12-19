//! Channel and category settings, ported from the web's
//! `settings/ChannelSettings.tsx` and `settings/CategorySettings.tsx`:
//!
//! | web (settings/…)                                         | here                         |
//! |----------------------------------------------------------|------------------------------|
//! | `ChannelSettings.tsx` `list()` / `title()` / `render()`   | [`groups_for`], [`title`], [`page`] |
//! | `channel/ChannelCard.tsx`                                | [`card`]                     |
//! | `channel/Overview.tsx`, `UserLimitSlider.tsx`            | [`overview`]                 |
//! | `channel/ForumTags.tsx`, `tagEmoji.ts`                   | [`tags`]                     |
//! | `channel/permissions/ChannelPermissionsOverview.tsx`     | [`perms::ChannelPermissionsPage`] |
//! | `channel/permissions/ChannelVisibility.tsx`, `VisibilitySection.tsx`, `VisibilityPeople.tsx`, `visibility.ts` | [`visibility`] |
//! | `ChannelPermissionsEditor` (channel / member / group / category) | [`perms::PermPage`] (on [`super::permissions`]) |
//! | `server/webhooks/ServerWebhooks.tsx` `WebhooksPanel`     | [`webhooks`]                 |
//! | `CategorySettings.tsx`, `category/**`                    | [`category`]                 |
//!
//! Until the settings frame has a channel target, these pages open inside
//! server settings as `channel/<channel id>/<page>`; a category's as
//! `channel/<category id>/<page>` (an id that is no channel but a category
//! of a server).

pub mod category;
pub(crate) mod duration;
pub mod overview;
pub mod perms;
pub mod tags;
pub mod visibility;
pub mod webhooks;

pub use duration::duration;

#[allow(unused_imports)]
use crate::ui::kit::select::{SelectItem, SelectMenu}; // (lane controls) the app's one select
use gpui::{
    AnyView, AppContext, Entity, FontWeight, IntoElement, ParentElement, Render, Styled, Window,
    div, px,
};
use gpui_component::{Icon, v_flex};
use gpui_kit_assets::IconName as L;
use zrzur_core::models as v0;
use zrzur_core::permissions::Perms;
use zrzur_i18n::t;

use super::layout::{self, bits};
use crate::state::AppState;
use crate::theme::Palette;
use crate::ui::settings::parts::{self, hrow, text};
use crate::ui::settings::{Entry, Group};

// ------------------------------------------------------------- lookups

/// The server a channel belongs to (`channel.serverId`).
pub fn server_of(s: &AppState, channel: &str) -> Option<String> {
    match s.store.channels.get(channel) {
        Some(v0::Channel::TextChannel { server, .. }) => Some(server.clone()),
        _ => None,
    }
}

/// `findCategory`: the server and the category with this id.
pub fn find_category<'a>(s: &'a AppState, id: &str) -> Option<(&'a str, &'a v0::Category)> {
    s.store.servers.iter().find_map(|(sid, sv)| {
        sv.categories
            .as_ref()?
            .iter()
            .find(|c| c.id == id)
            .map(|c| (sid.as_str(), c))
    })
}

/// Your permission bits in a channel (`channel.permission`).
pub fn channel_perms(s: &AppState, channel: &str) -> u64 {
    Perms::new(&s.store).channel(channel)
}

/// `channel.havePermission(..)`.
pub fn have(s: &AppState, channel: &str, bit: u64) -> bool {
    channel_perms(s, channel) & bit == bit
}

/// What kind of channel the pages are about.
#[derive(Clone, Copy, Default)]
pub struct Info {
    pub text: bool,
    pub group: bool,
    pub saved: bool,
    pub voice: bool,
    pub forum: bool,
    pub stage: bool,
    pub maker: bool,
    pub temporary: bool,
    pub thread: bool,
}

pub fn info(s: &AppState, channel: &str) -> Info {
    match s.store.channels.get(channel) {
        Some(v0::Channel::TextChannel {
            voice,
            forum,
            parent,
            ..
        }) => Info {
            text: true,
            voice: voice.is_some(),
            forum: forum.is_some(),
            stage: voice.as_ref().is_some_and(|v| v.stage),
            maker: voice.as_ref().is_some_and(|v| v.maker),
            temporary: voice.as_ref().is_some_and(|v| v.temporary.is_some()),
            thread: parent.is_some(),
            ..Info::default()
        },
        Some(v0::Channel::Group { .. }) => Info {
            group: true,
            ..Info::default()
        },
        Some(v0::Channel::SavedMessages { .. }) => Info {
            saved: true,
            ..Info::default()
        },
        _ => Info::default(),
    }
}

/// The channel's name.
pub fn name_of(s: &AppState, channel: &str) -> String {
    match s.store.channels.get(channel) {
        Some(v0::Channel::TextChannel { name, .. } | v0::Channel::Group { name, .. }) => {
            name.clone()
        }
        _ => String::new(),
    }
}

/// `orderedRoles`: highest first (lowest rank).
pub fn ordered_roles(s: &AppState, server: &str) -> Vec<(String, v0::Role)> {
    let Some(sv) = s.store.servers.get(server) else {
        return vec![];
    };
    let mut all: Vec<(String, v0::Role)> = sv
        .roles
        .iter()
        .map(|(id, r)| (id.clone(), r.clone()))
        .collect();
    all.sort_by(|a, b| a.1.rank.cmp(&b.1.rank).then(a.0.cmp(&b.0)));
    all
}

/// Count set bits (`countBits`).
pub fn count_bits(v: u64) -> u32 {
    (v & ((1u64 << 52) - 1)).count_ones()
}

// ------------------------------------------------------------- navigation

/// The page address of a channel (or category) page inside server settings.
pub fn address(channel: &str, sub: &str) -> String {
    format!("channel/{channel}/{sub}")
}

/// `navigate(sub)` inside a channel's (or category's) settings.
pub fn go(state: &Entity<AppState>, channel: &str, sub: &str, cx: &mut gpui::App) {
    let target = crate::state::SettingsTarget::Channel { channel: channel.to_owned(), page: sub.to_owned() };
    state.update(cx, |s, cx| s.open_settings(target, cx));
}

/// "Delete channel" (the list's last entry): the `delete_channel` modal.
pub fn delete(window: &mut Window, cx: &mut gpui::App, state: &Entity<AppState>, channel: &str) {
    crate::ui::modals::delete_channel(window, cx, state, channel);
}

// ------------------------------------------------------------- list

fn entry(id: &'static str, icon: L, label: String) -> Entry {
    Entry {
        id,
        pages: &[],
        icon,
        label,
        description: None,
        danger: false,
    }
}

/// `ChannelSettings.tsx` `list()` (a category's: `CategorySettings.tsx`).
/// The last entry (`delete`) opens the delete dialog: call [`delete`] (or
/// [`category::delete`]) for it.
pub fn groups_for(s: &AppState, channel: &str) -> Vec<Group> {
    if !s.store.channels.contains_key(channel)
        && let Some((server, _)) = find_category(s, channel)
    {
        return category::groups_for(s, server);
    }
    let i = info(s, channel);
    let mut general = vec![entry("overview", L::Info, t("Overview").into_owned())];
    if i.forum && have(s, channel, bits::MANAGE_CHANNEL) {
        general.push(entry("tags", L::Bookmark, t("Tags").into_owned()));
    }
    let mut out = vec![Group {
        title: t("General").into_owned(),
        entries: general,
    }];
    if !i.saved && have(s, channel, bits::MANAGE_PERMISSIONS) {
        out.push(Group {
            title: t("User management").into_owned(),
            entries: vec![entry(
                "permissions",
                L::ShieldCheck,
                t("Permissions").into_owned(),
            )],
        });
    }
    // webhooks post messages: voice rooms have no chat
    if !i.voice && have(s, channel, bits::MANAGE_WEBHOOKS) {
        out.push(Group {
            title: t("Integrations").into_owned(),
            entries: vec![entry("webhooks", L::Webhook, t("Webhooks").into_owned())],
        });
    }
    if !i.group && have(s, channel, bits::MANAGE_CHANNEL) {
        out.push(Group {
            title: String::new(),
            entries: vec![Entry {
                danger: true,
                ..entry("delete", L::Trash, t("Delete channel").into_owned())
            }],
        });
    }
    out
}

/// `ChannelSettings.tsx` `title()` (a category's: `CategorySettings.tsx`).
pub fn title(s: &AppState, channel: &str, page: &str) -> Option<String> {
    let category = (!s.store.channels.contains_key(channel))
        .then(|| find_category(s, channel))
        .flatten();
    if page.starts_with("webhooks/") {
        return Some(t("Webhooks").into_owned());
    }
    if let Some(rest) = page.strip_prefix("permissions/") {
        if rest == "default" {
            return Some(t("Everyone").into_owned());
        }
        if let Some(user) = rest.strip_prefix('@') {
            let server = server_of(s, channel);
            return Some(crate::ui::people::name_in(&s.store, user, server.as_deref()));
        }
        let server = category
            .map(|(sv, _)| sv.to_owned())
            .or_else(|| server_of(s, channel));
        return Some(
            server
                .and_then(|sv| {
                    s.store
                        .servers
                        .get(&sv)?
                        .roles
                        .get(rest)
                        .map(|r| r.name.clone())
                })
                .unwrap_or_default(),
        );
    }
    Some(
        match page {
            "overview" => t("Overview"),
            "tags" => t("Tags"),
            "permissions" => t("Permissions"),
            "webhooks" => t("Webhooks"),
            _ => return None,
        }
        .into_owned(),
    )
}

/// `ChannelSettings.tsx` `render()` (a category's: `CategorySettings.tsx`).
pub fn page(
    state: Entity<AppState>,
    channel: String,
    page: String,
    window: &mut Window,
    cx: &mut gpui::App,
) -> AnyView {
    let s = state.read(cx);
    if !s.store.channels.contains_key(&channel)
        && let Some((server, _)) = find_category(s, &channel)
    {
        let server = server.to_owned();
        return category::page(state, server, channel, page, window, cx);
    }
    if page.starts_with("webhooks") {
        return cx
            .new(|cx| webhooks::WebhooksPanel::for_channel(state, channel, window, cx))
            .into();
    }
    if let Some(rest) = page.strip_prefix("permissions/") {
        let target = if let Some(user) = rest.strip_prefix('@') {
            super::permissions::Target::ChannelMember {
                channel: channel.clone(),
                user: user.to_owned(),
            }
        } else if rest == "default" {
            super::permissions::Target::ChannelDefault {
                channel: channel.clone(),
            }
        } else {
            super::permissions::Target::ChannelRole {
                channel: channel.clone(),
                role: rest.to_owned(),
            }
        };
        return cx
            .new(|cx| perms::PermPage::new(state, channel, target, window, cx))
            .into();
    }
    let i = info(s, &channel);
    match page.as_str() {
        "tags" => cx
            .new(|cx| tags::ForumTagsPage::new(state, channel, window, cx))
            .into(),
        "permissions" if i.group => {
            let target = super::permissions::Target::Group {
                channel: channel.clone(),
            };
            cx.new(|cx| perms::PermPage::new(state, channel, target, window, cx))
                .into()
        }
        "permissions" if i.text => cx
            .new(|cx| perms::ChannelPermissionsPage::new(state, channel, window, cx))
            .into(),
        "permissions" => cx.new(|_| Empty).into(),
        _ => cx
            .new(|cx| overview::ChannelOverviewPage::new(state, channel, window, cx))
            .into(),
    }
}

/// A page with nothing on it (`render()` returning null).
pub struct Empty;

impl Render for Empty {
    fn render(&mut self, _: &mut Window, _: &mut gpui::Context<Self>) -> impl IntoElement {
        div()
    }
}

// ------------------------------------------------------------- shared parts

/// `ChannelCard`: the top of a channel's settings sidebar (the picture or
/// the kind's glyph, the name, "Channel settings").
pub fn card(s: &AppState, p: &Palette, channel: &str) -> impl IntoElement {
    let icon = match s.store.channels.get(channel) {
        Some(v0::Channel::TextChannel { icon, .. } | v0::Channel::Group { icon, .. }) => icon
            .as_ref()
            .and_then(|f| crate::ui::avatar::file_url(s, f)),
        _ => None,
    };
    let voice = info(s, channel).voice;
    let glyph = div()
        .flex_none()
        .size(px(36.))
        .flex()
        .items_center()
        .justify_center()
        .overflow_hidden()
        .text_color(p.fg_secondary)
        .child(match icon {
            Some(url) => gpui::img(gpui::SharedString::from(url))
                .size_full()
                .rounded(px(10.))
                .into_any_element(),
            None => Icon::new(if voice { L::Volume2 } else { L::Hash })
                .size(px(20.))
                .into_any_element(),
        });
    hrow()
        .min_h(px(56.))
        .p(px(8.))
        .mb(px(4.))
        .gap(px(10.))
        .items_center()
        .child(glyph)
        .child(
            v_flex()
                .min_w_0()
                .child(layout::start(
                    text(
                        name_of(s, channel),
                        14.,
                        18.,
                        FontWeight::SEMIBOLD,
                        p.fg_primary,
                    )
                    .truncate(),
                ))
                .child(layout::start(text(
                    if voice {
                        t("Voice channel settings")
                    } else {
                        t("Channel settings")
                    }
                    .into_owned(),
                    12.,
                    16.,
                    FontWeight::MEDIUM,
                    p.fg_muted,
                ))),
        )
}

/// `RoleIcon` / `Dot`: a 12px colour dot, dashed when the role has none.
pub fn role_dot(p: &Palette, colour: Option<&str>) -> gpui::AnyElement {
    match colour.and_then(crate::ui::chat::css_colour) {
        Some(c) => div()
            .flex_none()
            .size(px(12.))
            .rounded_full()
            .bg(c)
            .into_any_element(),
        None => div()
            .flex_none()
            .size(px(12.))
            .rounded_full()
            .border_2()
            .border_dashed()
            .border_color(p.fg_muted)
            .into_any_element(),
    }
}

/// `TitleLine`: the role's name in its colour, with its icon.
pub fn role_title(s: &AppState, p: &Palette, role: &v0::Role) -> gpui::AnyElement {
    let colour = role.colour.as_deref().and_then(crate::ui::chat::css_colour);
    let icon = role
        .icon
        .as_ref()
        .and_then(|f| crate::ui::avatar::file_url(s, f));
    hrow()
        .gap(px(8.))
        .items_center()
        .child(text(
            role.name.clone(),
            14.,
            20.,
            FontWeight::MEDIUM,
            colour.unwrap_or(p.fg_primary),
        ))
        .children(icon.map(|u| {
            gpui::img(gpui::SharedString::from(u))
                .size(px(20.))
                .rounded(px(6.))
        }))
        .into_any_element()
}

/// The "This … is no longer here." section (a category's `Gone`).
pub fn gone(p: &Palette, title: String, description: String) -> gpui::AnyElement {
    parts::untitled()
        .row(
            parts::row("gone", title)
                .icon(L::Folder)
                .description(description),
        )
        .render(p)
}

/// `Form2.Reset` and `Form2.Submit` in a `Row`: Reset (text, off while
/// nothing changed), the submit button, and the spinner while saving.
#[allow(clippy::too_many_arguments)]
pub fn form_buttons(
    p: &Palette,
    id: &str,
    label: String,
    dirty: bool,
    can_save: bool,
    saving: bool,
    on_reset: impl Fn(&mut Window, &mut gpui::App) + 'static,
    on_save: impl Fn(&mut Window, &mut gpui::App) + 'static,
) -> impl IntoElement {
    use gpui::{StatefulInteractiveElement as _, prelude::FluentBuilder as _};
    let reset_on = dirty && !saving;
    let save_on = dirty && can_save && !saving;
    hrow()
        .gap(px(8.))
        .items_center()
        .child(
            parts::button(
                p,
                gpui::SharedString::from(format!("{id}-reset")),
                t("Reset").into_owned(),
                parts::Variant::Text,
            )
            .h(px(36.))
            .px(px(16.))
            .when(!reset_on, |d| d.opacity(0.5))
            .when(reset_on, |d| d.on_click(move |_, w, cx| on_reset(w, cx))),
        )
        .child(
            parts::button(
                p,
                gpui::SharedString::from(format!("{id}-save")),
                label,
                parts::Variant::Filled,
            )
            .h(px(36.))
            .px(px(16.))
            .when(!save_on, |d| d.opacity(0.5))
            .when(save_on, |d| d.on_click(move |_, w, cx| on_save(w, cx))),
        )
        .when(saving, |d| {
            d.child(text(
                t("Saving…").into_owned(),
                13.,
                18.,
                FontWeight::NORMAL,
                p.fg_muted,
            ))
        })
}

/// `Form2.Select` / `FloatingSelect`: the field label and the trigger with
/// its menu of options.
pub fn choose<T: Clone + PartialEq + 'static>(
    p: &Palette,
    id: impl Into<gpui::ElementId>,
    label: Option<String>,
    current: &T,
    options: Vec<(T, String)>,
    width: f32,
    on_pick: impl Fn(T, &mut Window, &mut gpui::App) + 'static,
) -> impl IntoElement {
    use gpui::prelude::FluentBuilder as _;
    let value = options
        .iter()
        .find(|(v, _)| v == current)
        .map(|(_, l)| l.clone())
        .unwrap_or_default();
    let on_pick = std::rc::Rc::new(on_pick);
    let current = current.clone();
    let select = parts::select(p, id, value, width, move |mut menu, _, _| {
        for (v, l) in options.iter().cloned() {
            let f = on_pick.clone();
            let checked = v == current;
            menu = menu.item(
                SelectItem::new(crate::ui::dir_text::auto_line(l))
                    .checked(checked)
                    .on_click(move |_, w, cx| f(v.clone(), w, cx)),
            );
        }
        menu
    });
    v_flex()
        .gap(px(8.))
        .when_some(label, |d, l| {
            d.child(layout::start(text(
                l,
                13.,
                20.,
                FontWeight::SEMIBOLD,
                p.fg_secondary,
            )))
        })
        .child(select)
}

/// A muted hint line (`Hint`: 13/18 `--z-fg-muted`).
pub fn hint(p: &Palette, s: impl Into<gpui::SharedString>) -> gpui::Div {
    layout::start(text(s, 13., 18., FontWeight::NORMAL, p.fg_muted))
}

/// A `TextField` with `autosize` rows: the label and counter, and the field
/// box (the same frame as [`layout::field`]) with a multi-line input.
#[allow(clippy::too_many_arguments)]
pub fn textarea_field(
    p: &Palette,
    id: &'static str,
    label: String,
    input: &Entity<gpui_component::input::TextareaState>,
    max: usize,
    window: &Window,
    cx: &gpui::App,
) -> impl IntoElement {
    use gpui::{Focusable as _, InteractiveElement as _, prelude::FluentBuilder as _};
    let focus = input.read(cx).focus_handle(cx).is_focused(window);
    let len = input.read(cx).value().chars().count();
    let hover = parts::field_border_hover();
    v_flex()
        .w_full()
        .gap(px(8.))
        .child(
            hrow()
                .w_full()
                .justify_between()
                .items_end()
                .gap(px(12.))
                .child(text(
                    label,
                    13.,
                    20.,
                    FontWeight::SEMIBOLD,
                    if focus { p.fg_primary } else { p.fg_secondary },
                ))
                .child(
                    div()
                        .text_size(px(12.))
                        .text_color(if len * 10 >= max * 9 {
                            p.warning
                        } else {
                            p.fg_muted
                        })
                        .child(format!("{len}/{max}")),
                ),
        )
        .child(
            div()
                .id(id)
                .w_full()
                .min_h(px(64.))
                .px(px(14.))
                .py(px(10.))
                .rounded(px(10.))
                .bg(p.field)
                .border_1()
                .border_color(if focus {
                    p.accent
                } else {
                    parts::field_border()
                })
                .when(!focus, |d| d.hover(move |d| d.border_color(hover)))
                .text_size(px(15.))
                .text_color(p.fg_primary)
                .child(
                    gpui_component::input::Textarea::new(input)
                        .appearance(false)
                        .w_full(),
                ),
        )
}
