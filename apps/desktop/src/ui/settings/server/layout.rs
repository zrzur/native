//! The parts every server settings page is built from, ported from the
//! web's `settings/server/layout.tsx` (`Anchor`, `PageStack`,
//! `PageWithAside`, `ReadOnlyNote`), `permissionNeed.ts` (`missing`),
//! `access.ts`, and `ui/components/design/SettingsForm.tsx`
//! (`SettingsFormPanel`, `SettingsMediaRow`, `SettingsSaveBar`), plus the
//! web's `TextField` and the three-way `Switch.Override`.
//!
//! Rows, sections, toggles and buttons come from [`crate::ui::settings::parts`].

use gpui::Focusable as _;
use std::rc::Rc;

use gpui::{
    AnyElement, App, AppContext, Context, ElementId, Entity, FontWeight, Hsla, InteractiveElement,
    IntoElement, ParentElement, Render, SharedString, StatefulInteractiveElement, Styled, Window,
    div, prelude::FluentBuilder, px,
};
use gpui_component::{Icon, WindowExt as _, input::InputState, v_flex};
use gpui_kit_assets::IconName as L;
use zrzur_core::permissions::Perms;
use zrzur_i18n::t;

use crate::state::{AppState, SettingsTarget};
use crate::theme::Palette;
use crate::ui::is_rtl;
use crate::ui::settings::parts::{self, Variant, hrow, text};

// ------------------------------------------------------------- permissions

/// Permission bits the settings pages ask about (the backend's
/// `ChannelPermission` values).
pub mod bits {
    pub const MANAGE_CHANNEL: u64 = 1 << 0;
    pub const MANAGE_SERVER: u64 = 1 << 1;
    pub const MANAGE_PERMISSIONS: u64 = 1 << 2;
    pub const MANAGE_ROLE: u64 = 1 << 3;
    pub const MANAGE_CUSTOMISATION: u64 = 1 << 4;
    pub const MANAGE_STICKERS: u64 = 1 << 5;
    pub const KICK_MEMBERS: u64 = 1 << 6;
    pub const BAN_MEMBERS: u64 = 1 << 7;
    pub const TIMEOUT_MEMBERS: u64 = 1 << 8;
    pub const ASSIGN_ROLES: u64 = 1 << 9;
    pub const MANAGE_NICKNAMES: u64 = 1 << 11;
    pub const VIEW_CHANNEL: u64 = 1 << 20;
    pub const MANAGE_WEBHOOKS: u64 = 1 << 24;
    pub const MASQUERADE: u64 = 1 << 28;
    pub const VIEW_AUDIT_LOGS: u64 = 1 << 40;
    pub const ADMINISTRATOR: u64 = 1 << 46;
    pub const MANAGE_SOUNDBOARD: u64 = 1 << 48;
}

/// Your permissions in a server (the backend's own calculation).
pub fn server_perms(s: &AppState, server: &str) -> u64 {
    Perms::new(&s.store).server(server)
}

/// `server.havePermission(..)` for a permission bit.
pub fn have(s: &AppState, server: &str, bit: u64) -> bool {
    server_perms(s, server) & bit == bit
}

/// Whether you own the server.
pub fn is_owner(s: &AppState, server: &str) -> bool {
    s.store
        .servers
        .get(server)
        .is_some_and(|sv| Some(&sv.owner) == s.store.me.as_ref())
}

/// `server.member.ranking`: your best (lowest) role rank; the owner ranks
/// above everything, someone without roles below every role.
pub fn my_ranking(s: &AppState, server: &str) -> i64 {
    if is_owner(s, server) {
        return i64::MIN;
    }
    let Some(sv) = s.store.servers.get(server) else {
        return i64::MAX;
    };
    let Some(me) = s.store.me.as_ref() else {
        return i64::MAX;
    };
    s.store
        .member(server, me)
        .map(|m| {
            m.roles
                .iter()
                .filter_map(|r| sv.roles.get(r))
                .map(|r| r.rank)
                .min()
                .unwrap_or(i64::MAX)
        })
        .unwrap_or(i64::MAX)
}

/// `access.ts` `canOpenServerSettings`.
pub fn can_open_server_settings(s: &AppState, server: &str) -> bool {
    use bits::*;
    let perms = server_perms(s, server);
    is_owner(s, server)
        || [
            MANAGE_SERVER,
            MANAGE_CHANNEL,
            MANAGE_ROLE,
            MANAGE_PERMISSIONS,
            MANAGE_CUSTOMISATION,
            KICK_MEMBERS,
            BAN_MEMBERS,
            TIMEOUT_MEMBERS,
            ASSIGN_ROLES,
            MANAGE_NICKNAMES,
            VIEW_AUDIT_LOGS,
        ]
        .iter()
        .any(|b| perms & b == *b)
}

/// `access.ts` `canSeeMembers`: the member list is for those who act on members.
pub fn can_see_members(s: &AppState, server: &str) -> bool {
    use bits::*;
    let perms = server_perms(s, server);
    [
        MANAGE_SERVER,
        KICK_MEMBERS,
        BAN_MEMBERS,
        TIMEOUT_MEMBERS,
        ASSIGN_ROLES,
        MANAGE_NICKNAMES,
    ]
    .iter()
    .any(|b| perms & b == *b)
}

/// `permissionNeed.ts` `NeededPermission`: what a read-only section needs.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Need {
    ManageServer,
    ManageChannel,
    ManageRole,
    ManageCustomisation,
    ManageSoundboard,
    ManageStickers,
    BanMembers,
    ManageWebhooks,
    ViewAuditLogs,
}

impl Need {
    pub fn bit(self) -> u64 {
        use bits::*;
        match self {
            Need::ManageServer => MANAGE_SERVER,
            Need::ManageChannel => MANAGE_CHANNEL,
            Need::ManageRole => MANAGE_ROLE,
            Need::ManageCustomisation => MANAGE_CUSTOMISATION,
            Need::ManageSoundboard => MANAGE_SOUNDBOARD,
            Need::ManageStickers => MANAGE_STICKERS,
            Need::BanMembers => BAN_MEMBERS,
            Need::ManageWebhooks => MANAGE_WEBHOOKS,
            Need::ViewAuditLogs => VIEW_AUDIT_LOGS,
        }
    }
    /// `ReadOnlyReason`'s names.
    pub fn name(self) -> String {
        t(match self {
            Need::ManageServer => "Manage server",
            Need::ManageChannel => "Manage channel",
            Need::ManageRole => "Manage roles",
            Need::ManageCustomisation => "Manage customisation",
            Need::ManageSoundboard => "Manage soundboard",
            Need::ManageStickers => "Manage stickers",
            Need::BanMembers => "Ban members",
            Need::ManageWebhooks => "Manage webhooks",
            Need::ViewAuditLogs => "View audit log",
        })
        .into_owned()
    }
}

/// `missing(server, permission)`: the permission it takes to change a
/// section, or `None` when you have it.
pub fn missing(s: &AppState, server: &str, need: Need) -> Option<Need> {
    (!have(s, server, need.bit())).then_some(need)
}

// ------------------------------------------------------------- page layout

/// `PageStack`: the sections of a page, 32 apart.
pub fn page_stack() -> gpui::Div {
    v_flex().w_full().min_w_0().gap(px(32.))
}

/// `Anchor`: a section of a page. Head (the small 13/20 600 title every
/// settings page has, yours and the server's, a 13/18 muted line, 2 apart), the read-only reason, then the body (16 apart; at 0.6
/// and closed to the pointer when the person lacks the permission).
pub fn anchor(
    p: &Palette,
    id: impl Into<SharedString>,
    title: Option<SharedString>,
    description: Option<SharedString>,
    needs: Option<Need>,
    body: impl IntoElement,
) -> AnyElement {
    let id: SharedString = id.into();
    let head = title.map(|title| {
        v_flex()
            .gap(px(2.))
            .px(px(2.))
            .child(start(text(
                title,
                13.,
                20.,
                FontWeight::SEMIBOLD,
                p.fg_secondary,
            )))
            .when_some(description, |d, s| {
                d.child(start(text(
                    parts::rtl_sentence(s),
                    13.,
                    18.,
                    FontWeight::NORMAL,
                    p.fg_muted,
                )))
            })
    });
    let body = v_flex()
        .id(SharedString::from(format!("sec-{id}")))
        .relative()
        .w_full()
        .min_w_0()
        .gap(px(16.))
        .child(body)
        .when(needs.is_some(), |d| {
            // `inert`: nothing inside can be reached or changed
            d.opacity(0.6).child(
                div()
                    .id(SharedString::from(format!("inert-{id}")))
                    .absolute()
                    .size_full()
                    .top_0()
                    .left_0()
                    .occlude(),
            )
        });
    v_flex()
        .w_full()
        .min_w_0()
        .gap(px(8.))
        .children(head)
        .when_some(needs, |d, need| d.child(read_only_reason(p, need)))
        .child(body)
        .into_any_element()
}

/// `ReadOnlyReason`.
pub fn read_only_reason(p: &Palette, need: Need) -> gpui::Div {
    read_only_note(
        p,
        zrzur_i18n::t_args(
            "You can see this but not change it. It needs the permission \"{permission}\".",
            &[("permission", need.name().into())],
        ),
    )
}

/// `ReadOnlyNote`: 12/16 padding on the box surface, 14/20 muted.
pub fn read_only_note(p: &Palette, s: impl Into<SharedString>) -> gpui::Div {
    start(
        div()
            .w_full()
            .py(px(12.))
            .px(px(16.))
            .rounded(px(crate::ui::kit::shape::card()))
            .border_1()
            .border_color(parts::card_border())
            .bg(box_bg())
            .text_size(px(14.))
            .line_height(px(20.))
            .text_color(p.fg_muted)
            .child(s.into()),
    )
}

/// `PageWithAside`: the sections and a 280 side card, 24 apart; the card
/// is level with the first box (36 down when the first section has a head).
pub fn with_aside(
    main: impl IntoElement,
    aside: impl IntoElement,
    first_has_head: bool,
) -> gpui::Div {
    // (lane screens) `@media (max-width: 1100px)`: one column, the aside first
    if crate::ui::screens::width() <= 1100. {
        return v_flex()
            .w_full()
            .gap(px(24.))
            .child(div().w_full().child(aside))
            .child(div().w_full().min_w_0().child(main));
    }
    hrow()
        .w_full()
        .items_start()
        .gap(px(24.))
        .child(div().flex_1().min_w_0().child(main))
        .child(
            div()
                .flex_none()
                .w(px(280.))
                .when(first_has_head, |d| d.mt(px(36.)))
                .child(aside),
        )
}

/// `--z-box-bg`
pub fn box_bg() -> Hsla {
    crate::ui::frame::tok::current().box_solid()
}

/// `--z-status-success`
pub fn success() -> Hsla {
    crate::ui::frame::tok::current().status_success
}

/// Text aligned to the start side.
pub fn start(d: gpui::Div) -> gpui::Div {
    if is_rtl() { d.text_right() } else { d }
}

// ------------------------------------------------------------- form parts

/// `SettingsFormPanel`: the padded body of a section (16, gap 16).
pub fn form_panel() -> gpui::Div {
    v_flex().w_full().gap(px(16.)).p(px(16.))
}

/// Whether an input has the keyboard.
pub fn focused(input: &Entity<InputState>, window: &Window, cx: &App) -> bool {
    input.read(cx).focus_handle(cx).is_focused(window)
}

/// The web's `TextField`: label (13/20 600 secondary, primary while
/// focused) with the optional counter, and the 44 high field box (14
/// inline padding, radius 10, field colours, accent border on focus).
pub fn field(
    p: &Palette,
    id: impl Into<ElementId>,
    label: Option<SharedString>,
    input: &Entity<InputState>,
    counter: Option<usize>,
    window: &Window,
    cx: &App,
) -> gpui::Div {
    use crate::ui::kit::text_field::{FieldLook, ease_focus, field_frame_still, field_input};
    let focus = focused(input, window, cx);
    let len = input.read(cx).value().chars().count();
    let near_colour = p.warning;
    // (lane inputs) the one field look
    let id: ElementId = id.into();
    let look = FieldLook::focused(focus);
    let frame = ease_focus(
        field_frame_still(id.clone(), look).child(field_input(input, false)),
        id,
        look,
    );
    v_flex()
        .w_full()
        .gap(px(8.))
        .when(label.is_some() || counter.is_some(), |d| {
            d.child(
                hrow()
                    .w_full()
                    .justify_between()
                    .items_end()
                    .gap(px(12.))
                    .child(
                        text(
                            label.unwrap_or_default(),
                            13.,
                            20.,
                            FontWeight::SEMIBOLD,
                            if focus { p.fg_primary } else { p.fg_secondary },
                        )
                        .min_w_0(),
                    )
                    .when_some(counter, |d, max| {
                        let near = len * 10 >= max * 9;
                        d.child(
                            div()
                                .text_size(px(12.))
                                .text_color(if near { near_colour } else { p.fg_muted })
                                .child(format!("{len}/{max}")),
                        )
                    }),
            )
        })
        .child(frame)
}

/// The helper line under a field (12/16 muted).
pub fn helper(p: &Palette, s: impl Into<SharedString>) -> gpui::Div {
    start(text(s, 12., 16., FontWeight::NORMAL, p.fg_muted))
}

/// An error line (12/16 500 danger with the warning icon).
pub fn error_text(p: &Palette, s: impl Into<SharedString>) -> gpui::Div {
    hrow()
        .gap(px(6.))
        .items_center()
        .text_size(px(12.))
        .line_height(px(16.))
        .font_weight(FontWeight::MEDIUM)
        .text_color(p.error)
        .child(Icon::new(L::CircleAlert).size(px(14.)))
        .child(s.into())
}

/// `SettingsMediaRow`: [picker] [title / explanation], 24 apart, 16 padding.
pub fn media_row(
    p: &Palette,
    picker: impl IntoElement,
    title: impl Into<SharedString>,
    description: Option<SharedString>,
) -> gpui::Div {
    hrow()
        .w_full()
        .items_center()
        .gap(px(24.))
        .p(px(16.))
        .child(picker)
        .child(
            v_flex()
                .flex_1()
                .min_w_0()
                .gap(px(2.))
                .child(start(text(
                    title.into(),
                    14.,
                    20.,
                    FontWeight::MEDIUM,
                    p.fg_primary,
                )))
                .when_some(description, |d, s| {
                    d.child(start(text(
                        parts::rtl_sentence(s),
                        13.,
                        18.,
                        FontWeight::NORMAL,
                        p.fg_muted,
                    )))
                }),
        )
}

/// The section head 13/20 600 secondary of `SettingsSection` for parts
/// that draw their own box (see [`parts::section`]).
pub fn section_head(p: &Palette, s: impl Into<SharedString>) -> gpui::Div {
    start(text(s, 13., 20., FontWeight::SEMIBOLD, p.fg_secondary).px(px(2.)))
}

// ------------------------------------------------------------- save bar

/// `SettingsSaveBar`: "Unsaved changes · Reset · Save changes", or the
/// error. 10/16 padding (10 at the end), radius 10, the popover surface.
pub struct SaveBar {
    pub show: bool,
    pub saving: bool,
    pub error: Option<String>,
    pub can_save: bool,
    pub save_label: Option<String>,
}

impl SaveBar {
    pub fn new(show: bool) -> Self {
        Self {
            show,
            saving: false,
            error: None,
            can_save: true,
            save_label: None,
        }
    }
    pub fn saving(mut self, on: bool) -> Self {
        self.saving = on;
        self
    }
    pub fn error(mut self, e: Option<String>) -> Self {
        self.error = e;
        self
    }
    pub fn can_save(mut self, on: bool) -> Self {
        self.can_save = on;
        self
    }
    pub fn label(mut self, s: impl Into<String>) -> Self {
        self.save_label = Some(s.into());
        self
    }

    pub fn render(
        self,
        p: &Palette,
        id: &str,
        on_reset: impl Fn(&mut Window, &mut App) + 'static,
        on_save: impl Fn(&mut Window, &mut App) + 'static,
    ) -> Option<AnyElement> {
        // (lane setx) the unsaved-changes guard: leaving is held back while dirty
        crate::ui::settings::leave_guard::report(id, self.show || self.saving);
        if !(self.show || self.saving || self.error.is_some()) {
            return None;
        }
        let rtl = is_rtl();
        let error = self.error.is_some();
        let message: AnyElement = match &self.error {
            Some(e) => hrow()
                .gap(px(8.))
                .items_center()
                .child(Icon::new(L::CircleAlert).size(px(18.)))
                .child(e.clone())
                .into_any_element(),
            None => crate::ui::settings::leave_guard::nudge_text(p).unwrap_or_else(|| {
                div()
                    .child(t("Unsaved changes").into_owned())
                    .into_any_element()
            }),
        };
        let disabled = self.saving || !self.can_save;
        let save_label = if self.saving {
            t("Saving…").into_owned()
        } else {
            self.save_label
                .unwrap_or_else(|| t("Save changes").into_owned())
        };
        let saving = self.saving;
        let reset = parts::button(
            p,
            SharedString::from(format!("{id}-reset")),
            t("Reset").into_owned(),
            Variant::Text,
        )
        .h(px(36.))
        .px(px(16.))
        .rounded(px(8.))
        .when(saving, |d| d.opacity(0.5))
        .when(!saving, |d| d.on_click(move |_, w, cx| on_reset(w, cx)));
        let save = parts::button(
            p,
            SharedString::from(format!("{id}-save")),
            save_label,
            Variant::Filled,
        )
        .h(px(36.))
        .px(px(16.))
        .rounded(px(8.))
        .when(disabled, |d| d.opacity(0.5))
        .when(!disabled, |d| d.on_click(move |_, w, cx| on_save(w, cx)));
        let bar = hrow()
            .items_center()
            .gap(px(8.))
            .py(px(10.))
            .when(rtl, |d| d.pr(px(16.)).pl(px(10.)))
            .when(!rtl, |d| d.pl(px(16.)).pr(px(10.)))
            .rounded(px(10.))
            .border_1()
            .border_color(p.float_border)
            .bg(crate::ui::frame::tok::current().popover_bg.flat())
            .shadow(parts::card_lift())
            .child(start(
                div()
                    .flex_1()
                    .min_w_0()
                    .text_size(px(14.))
                    .text_color(if error { p.error } else { p.fg_secondary })
                    .child(message),
            ))
            .child(reset)
            .child(save);
        // (lane setx) `Bar[data-attention]`: warning edge and the shake
        Some(sticky(
            id,
            div()
                .w_full()
                .child(crate::ui::settings::leave_guard::bar(p, bar.w_full(), id)),
        ))
    }
}

thread_local! {
    /// The width of each sticky bar's place in the page (from the last frame).
    static BAR_WIDTH: std::cell::RefCell<std::collections::HashMap<String, gpui::Pixels>> = Default::default();
}

/// `position: sticky; bottom: 16px` (the web's `PageSave`): the bar keeps
/// its place at the end of the page and, while that place is below the
/// window, stays at the bottom edge. Its slot is measured each frame; the
/// bar floats over the page (under dialogs, which draw at priority 10+).
pub fn sticky(id: &str, bar: gpui::Div) -> AnyElement {
    let key = id.to_owned();
    let width = BAR_WIDTH.with(|m| m.borrow().get(&key).copied());
    let measure = gpui::canvas(
        move |bounds, window, _| {
            let changed = BAR_WIDTH.with(|m| {
                m.borrow_mut().insert(key.clone(), bounds.size.width) != Some(bounds.size.width)
            });
            if changed {
                // a refresh during drawing is dropped: ask for the next frame
                window.on_next_frame(|w, _| w.refresh());
            }
        },
        |_, _, _, _| {},
    )
    .absolute()
    .size_full();
    let holder = div().relative().w_full().min_h(px(58.)).child(measure);
    match width {
        Some(w) => holder
            .child(
                gpui::deferred(
                    gpui::anchored()
                        .snap_to_window_with_margin(gpui::Edges {
                            bottom: px(16.),
                            ..Default::default()
                        })
                        .child(bar.w(w)),
                )
                .with_priority(1),
            )
            .into_any_element(),
        None => holder.child(bar.w_full()).into_any_element(),
    }
}

// ------------------------------------------------------------- override switch

/// `Switch.Override` states.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Tri {
    Allow,
    Neutral,
    Deny,
}

/// `Switch.Override`: Allow / Default / Deny, 32×28 segments in a 2px
/// padded group (radius 8, input colours); the chosen one tinted.
pub fn override_switch(
    p: &Palette,
    id: &str,
    value: Tri,
    disabled: bool,
    on_change: impl Fn(Tri, &mut Window, &mut App) + 'static,
) -> impl IntoElement {
    let on_change = Rc::new(on_change);
    let mut group = hrow()
        .flex_none()
        .gap(px(2.))
        .p(px(2.))
        .rounded(px(8.))
        .bg(crate::ui::frame::tok::current().bg_input)
        .border_1()
        .border_color(parts::rgba(255, 255, 255, 0.12))
        .when(disabled, |d| d.opacity(0.5));
    let success = success();
    for (v, icon) in [
        (Tri::Allow, L::Check),
        (Tri::Neutral, L::Minus),
        (Tri::Deny, L::X),
    ] {
        let on = v == value;
        let (bg, fg) = match (v, on) {
            (Tri::Allow, true) => (success.opacity(0.18), success),
            (Tri::Neutral, true) => (p.selected, p.fg_primary),
            (Tri::Deny, true) => (p.error.opacity(0.16), p.error),
            _ => (gpui::transparent_black(), parts::icon_muted()),
        };
        let f = on_change.clone();
        let hover_fg = p.fg_primary;
        group = group.child(
            div()
                .id(SharedString::from(format!("{id}-{v:?}")))
                .w(px(32.))
                .h(px(28.))
                .flex()
                .items_center()
                .justify_center()
                .rounded(px(6.))
                .bg(bg)
                .text_color(fg)
                .when(!disabled, |d| d.cursor_pointer())
                .when(!disabled && !on, |d| {
                    d.hover(move |d| d.text_color(hover_fg))
                })
                .when(!disabled, |d| {
                    d.on_click(move |_, w, cx| {
                        cx.stop_propagation();
                        f(v, w, cx)
                    })
                })
                .child(Icon::new(icon).size(px(16.))),
        );
    }
    group
}

// ------------------------------------------------------------- navigation

/// `useSettingsNavigation().navigate(page)` inside server settings.
pub fn navigate(state: &Entity<AppState>, server: &str, page: &str, cx: &mut App) {
    let target = SettingsTarget::Server {
        server: server.to_owned(),
        page: page.to_owned(),
    };
    state.update(cx, |s, cx| s.open_settings(target, cx));
}

/// The "← Back" line above a sub-page (role editor, a bot's page).
pub fn back_link(
    p: &Palette,
    id: &str,
    label: impl Into<SharedString>,
    on_click: impl Fn(&mut Window, &mut App) + 'static,
) -> impl IntoElement {
    let icon = if is_rtl() {
        L::ArrowRight
    } else {
        L::ArrowLeft
    };
    let hover = p.fg_primary;
    hrow()
        .id(SharedString::from(id.to_owned()))
        .flex_none()
        .gap(px(6.))
        .items_center()
        .cursor_pointer()
        .text_size(px(14.))
        .font_weight(FontWeight::MEDIUM)
        .text_color(p.fg_secondary)
        .hover(move |d| d.text_color(hover))
        .on_click(move |_, w, cx| on_click(w, cx))
        .child(Icon::new(icon).size(px(16.)))
        .child(label.into())
}

// ------------------------------------------------------------- confirm dialog

/// A confirmation dialog (the web's `delete_role`, `ban_member`, … modals
/// share this shape): title, text, Cancel and the action.
pub struct Confirm {
    title: String,
    text: String,
    action: String,
    danger: bool,
    busy: bool,
    error: Option<String>,
    /// A field in the dialog (a name to type): input, label, counter.
    input: Option<(Entity<InputState>, String, Option<usize>)>,
    /// The action needs something typed (or this check to pass).
    needs: Option<Rc<dyn Fn(&str) -> bool>>,
    on_confirm: Rc<dyn Fn(Entity<Confirm>, &mut Window, &mut App)>,
}

impl Confirm {
    /// Marks the dialog as working / done with an error (from the page's call).
    pub fn finish(&mut self, error: Option<String>, cx: &mut Context<Self>) {
        self.busy = false;
        self.error = error;
        cx.notify();
    }
    /// What is typed in the dialog's field.
    pub fn value(&self, cx: &App) -> String {
        self.input
            .as_ref()
            .map(|(i, _, _)| i.read(cx).value().trim().to_owned())
            .unwrap_or_default()
    }
}

/// A [`Confirm`] with a field: `label`, the starting text, the counter,
/// and `check` that the typed text must pass before the action works.
#[allow(clippy::too_many_arguments)]
pub fn confirm_input(
    window: &mut Window,
    cx: &mut App,
    title: impl Into<String>,
    text: impl Into<String>,
    label: impl Into<String>,
    placeholder: impl Into<String>,
    counter: Option<usize>,
    action: impl Into<String>,
    danger: bool,
    check: impl Fn(&str) -> bool + 'static,
    on_confirm: impl Fn(Entity<Confirm>, &mut Window, &mut App) + 'static,
) -> Entity<Confirm> {
    let placeholder: String = placeholder.into();
    let input = cx.new(|cx| InputState::new(window, cx).placeholder(placeholder));
    let view = confirm(window, cx, title, text, action, danger, on_confirm);
    let label: String = label.into();
    view.update(cx, |c, cx| {
        cx.observe(&input, |_, _, cx| cx.notify()).detach();
        c.input = Some((input.clone(), label, counter));
        c.needs = Some(Rc::new(check));
    });
    input.update(cx, |i, cx| i.focus(window, cx));
    view
}

/// Opens a [`Confirm`]. `on_confirm` gets the dialog to report back: call
/// [`Confirm::finish`] with an error, or close it with `window.close_dialog`.
pub fn confirm(
    window: &mut Window,
    cx: &mut App,
    title: impl Into<String>,
    text: impl Into<String>,
    action: impl Into<String>,
    danger: bool,
    on_confirm: impl Fn(Entity<Confirm>, &mut Window, &mut App) + 'static,
) -> Entity<Confirm> {
    let view = cx.new(|_| Confirm {
        title: title.into(),
        text: text.into(),
        action: action.into(),
        danger,
        busy: false,
        error: None,
        input: None,
        needs: None,
        on_confirm: Rc::new(on_confirm),
    });
    let v = view.clone();
    // MotionPresence area "modals": follows the Animations switch
    let motion_entrance = crate::ui::kit::presence::dialog_entrance(cx);
    window.open_dialog(cx, move |dialog, _, cx| {
        let dialog = dialog.entrance(motion_entrance);
        // (lane kit, review item 2) the web Dialog surface, in the theme in effect
        crate::ui::modals::frame::shell(dialog.w(px(474.)).p_0().close_button(false), cx)
            .child(v.clone())
    });
    view
}

impl Render for Confirm {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let p = crate::ui::colors(cx);
        let me = cx.entity();
        let f = self.on_confirm.clone();
        let typed = self.value(cx);
        let blocked = self.needs.as_ref().is_some_and(|n| !n(&typed));
        let busy = self.busy || blocked;
        let field_el = self.input.as_ref().map(|(i, label, counter)| {
            field(
                &p,
                "confirm-field",
                Some(label.clone().into()),
                i,
                *counter,
                window,
                cx,
            )
        });
        let variant = if self.danger {
            Variant::Danger
        } else {
            Variant::Filled
        };
        v_flex()
            .w_full()
            .p(px(24.))
            .gap(px(16.))
            .child(start(text(
                self.title.clone(),
                24.,
                32.,
                FontWeight::BOLD,
                p.fg_primary,
            )))
            .when(!self.text.is_empty(), |d| {
                d.child(start(text(
                    self.text.clone(),
                    14.,
                    20.,
                    FontWeight::NORMAL,
                    p.fg_secondary,
                )))
            })
            .children(field_el)
            .when_some(self.error.clone(), |d, e| d.child(error_text(&p, e)))
            .child(
                hrow()
                    .w_full()
                    .map(crate::ui::kit::justify_row_end)
                    .gap(px(8.))
                    .child(
                        parts::button(
                            &p,
                            "confirm-cancel",
                            t("Cancel").into_owned(),
                            Variant::Text,
                        )
                        .h(px(40.))
                        .min_w(px(100.))
                        .on_click(|_, w, cx| w.close_dialog(cx)),
                    )
                    .child(
                        parts::button(&p, "confirm-ok", self.action.clone(), variant)
                            .h(px(40.))
                            .min_w(px(100.))
                            .when(busy, |d| d.opacity(0.5))
                            .when(!busy, |d| {
                                d.on_click(move |_, w, cx| {
                                    me.update(cx, |c, cx| {
                                        c.busy = true;
                                        c.error = None;
                                        cx.notify();
                                    });
                                    f(me.clone(), w, cx)
                                })
                            }),
                    ),
            )
    }
}

/// Runs an API call for a [`Confirm`] and closes it when it succeeds.
pub fn confirm_call<T, Fut>(
    state: &Entity<AppState>,
    dialog: Entity<Confirm>,
    window: &mut Window,
    cx: &mut App,
    call: impl FnOnce(zrzur_core::Api) -> Fut,
    done: impl FnOnce(&mut App) + 'static,
) where
    T: Send + 'static,
    Fut: std::future::Future<Output = Result<T, zrzur_core::ApiError>> + Send + 'static,
{
    let Some(api) = state.read(cx).api.clone() else {
        return;
    };
    let fut = call(api);
    let handle = window.window_handle();
    cx.spawn(async move |cx| {
        let result = match crate::runtime::run(fut).await {
            Ok(Ok(_)) => Ok(()),
            Ok(Err(e)) => Err(crate::errors::error_text(&e)),
            Err(e) => Err(e.to_string()),
        };
        let _ = cx.update(|cx| match result {
            Ok(()) => {
                let _ = handle.update(cx, |_, w, cx| w.close_dialog(cx));
                done(cx);
            }
            Err(e) => dialog.update(cx, |d, cx| d.finish(Some(e), cx)),
        });
    })
    .detach();
}

/// A small dot-free pill (role chips, counts).
pub fn chip(p: &Palette, s: impl Into<SharedString>) -> gpui::Div {
    div()
        .flex_none()
        .h(px(22.))
        .px(px(8.))
        .flex()
        .items_center()
        .rounded(px(999.))
        .bg(p.fg_primary.opacity(0.07))
        .text_size(px(12.))
        .font_weight(FontWeight::MEDIUM)
        .text_color(p.fg_secondary)
        .child(s.into())
}

/// A centred empty state inside a section (icon, title, line).
pub fn empty_state(
    p: &Palette,
    icon: L,
    title: impl Into<SharedString>,
    line: Option<SharedString>,
) -> gpui::Div {
    v_flex()
        .w_full()
        .items_center()
        .gap(px(8.))
        .pt(px(24.))
        .pb(px(32.))
        .px(px(16.))
        .child(Icon::new(icon).size(px(40.)).text_color(p.fg_muted))
        .child(text(title.into(), 16., 22., FontWeight::SEMIBOLD, p.fg_primary).text_center())
        .when_some(line, |d, s| {
            d.child(
                text(s, 14., 22., FontWeight::NORMAL, p.fg_secondary)
                    .max_w(px(380.))
                    .text_center(),
            )
        })
}

/// A `SettingsRow` whose title is an element (a coloured role name with
/// its icon): the same 52 high row, 12/16 padding, 12 gap, 24 icon slot.
pub fn element_row(
    p: &Palette,
    id: impl Into<ElementId>,
    icon: Option<AnyElement>,
    title: AnyElement,
    description: Option<SharedString>,
    navigational: bool,
    on_click: Option<Rc<dyn Fn(&mut Window, &mut App)>>,
) -> gpui::Stateful<gpui::Div> {
    let hover = p.hover;
    let pressed = p.selected;
    let chevron = if is_rtl() {
        L::ChevronLeft
    } else {
        L::ChevronRight
    };
    hrow()
        .id(id)
        .relative()
        .w_full()
        .min_h(px(52.))
        .py(px(12.))
        .px(px(16.))
        .gap(px(12.))
        .items_center()
        .when_some(on_click, |d, f| {
            d.cursor_pointer()
                .hover(move |d| d.bg(hover))
                .active(move |d| d.bg(pressed))
                .on_click(move |_, w, cx| f(w, cx))
        })
        .when_some(icon, |d, icon| {
            d.child(
                div()
                    .flex_none()
                    .min_w(px(20.))
                    .h(px(24.))
                    .flex()
                    .items_center()
                    .justify_center()
                    .text_color(p.fg_secondary)
                    .child(icon),
            )
        })
        .child(
            v_flex()
                .flex_1()
                .min_w_0()
                .gap(px(2.))
                .child(start(div().child(title)))
                .when_some(description, |d, s| {
                    d.child(start(text(
                        parts::rtl_sentence(s),
                        13.,
                        18.,
                        FontWeight::NORMAL,
                        p.fg_muted,
                    )))
                }),
        )
        .when(navigational, |d| {
            d.child(
                div()
                    .flex_none()
                    .flex()
                    .items_center()
                    .justify_center()
                    .child(
                        Icon::new(chevron)
                            .size(px(16.))
                            .text_color(parts::icon_muted()),
                    ),
            )
        })
}

impl Confirm {
    /// Puts text in the dialog's field.
    pub fn set_value(&mut self, value: String, window: &mut Window, cx: &mut Context<Self>) {
        if let Some((input, _, _)) = &self.input {
            input.update(cx, |i, cx| i.set_value(value, window, cx));
        }
    }
}

// ------------------------------------------------------------- view as role

/// "View server as this role" (`viewServerAs`): the roles each server is
/// being viewed as. The sidebar and the permission checks read it with
/// [`view_as`] and pass it to `Perms::with_view`.
static VIEW_AS: std::sync::Mutex<Option<(String, Vec<String>)>> = std::sync::Mutex::new(None);

pub fn set_view_as(server: &str, roles: Vec<String>) {
    if let Ok(mut v) = VIEW_AS.lock() {
        *v = Some((server.to_owned(), roles));
    }
}

pub fn clear_view_as() {
    if let Ok(mut v) = VIEW_AS.lock() {
        *v = None;
    }
}

/// The server being viewed as roles, and those roles (`None`: as yourself).
pub fn view_as() -> Option<zrzur_core::permissions::ViewAs> {
    let v = VIEW_AS.lock().ok()?.clone()?;
    Some(zrzur_core::permissions::ViewAs {
        server_id: v.0,
        role_ids: v.1,
    })
}

/// `instance.limits().file_upload_size_limits[tag]` (bytes; 0 unknown).
pub fn upload_limit(s: &AppState, tag: &str) -> u64 {
    // the web: `client.limits ?? features.limits.new_user` (global as a fallback)
    let Some(c) = s.config.as_ref() else { return 0 };
    ["new_user", "global"]
        .iter()
        .find_map(|tier| {
            c.features
                .pointer(&format!("/limits/{tier}/file_upload_size_limits/{tag}"))
                .and_then(|v| v.as_u64())
        })
        .unwrap_or(0)
}

/// A file size as everywhere in the app
pub use crate::ui::composer_files::human_size;
