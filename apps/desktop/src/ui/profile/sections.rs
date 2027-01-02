//! The parts of a profile (`ProfileSections.tsx` and the section files):
//! `ProfileSection`, `chip`, `ProfileLinks`, `ProfileRoles`,
//! `ProfileMutuals`, `ProfileJoined`, `ProfileNote`, `BotLabel`, the
//! private notices and the skeleton.

use crate::ui::side::Side as _;
use std::time::Duration;

use gpui::{
    App, Context, Entity, FontWeight, InteractiveElement, IntoElement, ParentElement, SharedString,
    StatefulInteractiveElement, Styled, Window, div, prelude::FluentBuilder, px,
};
use gpui_component::input::{Textarea, TextareaState};
use gpui_component::v_flex;
use serde_json::{Value, json};
use zrzur_core::models as v0;
use zrzur_i18n::t;

use crate::state::AppState;
use crate::ui::frame::tok;
use crate::ui::menus::{icons, perm};
use crate::ui::{arg, tf};

/// A row that follows the reading direction (right to left in Arabic).
pub fn row() -> gpui::Div {
    crate::ui::kit::hrow()
}

/// `PROFILE_SECTIONS`, the default order.
const SECTIONS: [&str; 7] = [
    "about",
    "links",
    "creations",
    "wearing",
    "member_since",
    "connections",
    "games",
];

/// `visibleSections`: the person's order, or the default; unknown ids out.
pub fn visible_sections(sections: Option<&[String]>) -> Vec<String> {
    match sections {
        Some(list) => list
            .iter()
            .filter(|s| SECTIONS.contains(&s.as_str()))
            .cloned()
            .collect(),
        None => SECTIONS.iter().map(|s| (*s).to_owned()).collect(),
    }
}

/// `ProfileSection`: a small title over its content, no box.
pub fn section(title: Option<String>) -> gpui::Div {
    v_flex()
        .gap(px(8.))
        .min_w(px(0.))
        .text_color(super::tone::ink2())
        .when_some(title, |d, title| {
            d.child(
                div()
                    .text_size(px(12.))
                    .line_height(px(16.))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(super::tone::fg_muted())
                    .child(crate::ui::dir_text::says(&title)),
            )
        })
}

/// `chip`: a link or a role, 28 px.
pub fn chip() -> gpui::Div {
    row()
        .gap(px(4.))
        .min_w(px(0.))
        .max_w_full()
        .min_h(px(28.))
        .px(px(12.))
        .rounded(px(8.))
        .border_1()
        .border_color(super::tone::border_subtle())
        .bg(super::tone::bg_raised())
        .text_size(px(12.))
        .line_height(px(16.))
        .font_weight(FontWeight::MEDIUM)
        .text_color(super::tone::fg_primary())
}

pub fn plain(text: String) -> gpui::Div {
    div()
        .text_size(px(13.))
        .line_height(px(20.))
        .text_color(super::tone::ink2())
        .child(text)
}

/// `PrivateNotice`: a lock and the words.
pub fn lock_notice(strong: Option<String>, text: String) -> gpui::Div {
    row()
        .items_center()
        .gap(px(12.))
        .text_size(px(13.))
        .line_height(px(18.))
        .text_color(super::tone::ink2())
        .child(icons::icon("lock-simple", 20., super::tone::ink2()))
        .child(
            v_flex()
                .gap(px(2.))
                .when_some(strong, |d, s| {
                    d.child(
                        div()
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(super::tone::fg_primary())
                            .child(s),
                    )
                })
                .child(text),
        )
}

/// `ProfileSkeleton`: quiet bars while the profile loads.
/// (ProfileCard.tsx `Skeleton`: 16 px bars at 40 %, 100 %, 72 %, a 120 px
/// box, 100 %; gap 12, radius 8, the box 10)
pub fn skeleton() -> gpui::Div {
    let bar = |w: f32| {
        div()
            .h(px(16.))
            .w(gpui::relative(w))
            .rounded(px(8.))
            .bg(super::tone::bg_raised())
    };
    v_flex()
        .items_on_start()
        .gap(px(12.))
        .child(bar(0.4))
        .child(bar(1.))
        .child(bar(0.72))
        .child(
            div()
                .h(px(120.))
                .w_full()
                .rounded(px(10.))
                .bg(super::tone::bg_raised()),
        )
        .child(bar(1.))
}

/// `BotLabel`: the filled "Bot" tag (a check when verified; "Official bot"
/// for a bot Zrzur runs).
pub fn bot_label_for(user: &v0::User) -> gpui::AnyElement {
    // (lane badges) one BotLabel for every view: profile/marks.rs
    let verified = user.bot.as_ref().is_some_and(|b| b.verified);
    super::marks::bot_label(user.official_bot, verified, &user.id)
}

// -------------------------------------------------------------------- links

const KNOWN_SITES: &[(&str, &str)] = &[
    ("bsky.app", "Bluesky"),
    ("facebook.com", "Facebook"),
    ("github.com", "GitHub"),
    ("instagram.com", "Instagram"),
    ("kick.com", "Kick"),
    ("linkedin.com", "LinkedIn"),
    ("reddit.com", "Reddit"),
    ("soundcloud.com", "SoundCloud"),
    ("spotify.com", "Spotify"),
    ("steamcommunity.com", "Steam"),
    ("steampowered.com", "Steam"),
    ("threads.net", "Threads"),
    ("tiktok.com", "TikTok"),
    ("twitch.tv", "Twitch"),
    ("twitter.com", "X"),
    ("x.com", "X"),
    ("youtu.be", "YouTube"),
    ("youtube.com", "YouTube"),
];

/// `profileLinkUrl`: https only, no user or password; its host.
fn link_host(link: &str) -> Option<String> {
    let rest = link.strip_prefix("https://")?;
    let authority = rest.split(['/', '?', '#']).next()?;
    if authority.contains('@') || authority.is_empty() || link.chars().any(char::is_whitespace) {
        return None;
    }
    let host = authority.split(':').next()?.to_ascii_lowercase();
    (!host.is_empty()).then_some(host)
}

/// `linkDomain`
fn link_domain(host: &str) -> String {
    let parts: Vec<&str> = host.split('.').collect();
    let shared = parts.len() >= 3
        && ["co", "com", "org", "net", "ac", "gov", "edu"].contains(&parts[parts.len() - 2])
        && parts[parts.len() - 1].len() == 2
        && parts[parts.len() - 1]
            .chars()
            .all(|c| c.is_ascii_lowercase());
    let take = if shared { 3 } else { 2 };
    parts[parts.len().saturating_sub(take)..].join(".")
}

/// `linkName`: a known site's name; any other its name without the ending,
/// unless it reads like a known site on another domain.
fn link_name(host: &str) -> String {
    let domain = link_domain(host);
    if let Some((_, name)) = KNOWN_SITES.iter().find(|(d, _)| *d == domain) {
        return (*name).to_owned();
    }
    let first = domain.split('.').next().unwrap_or("").to_owned();
    let lookalike = KNOWN_SITES.iter().any(|(site, name)| {
        name.to_lowercase() == first.to_lowercase()
            || site.split('.').next() == Some(first.as_str())
    });
    if lookalike {
        return domain;
    }
    let mut c = first.chars();
    match c.next() {
        Some(f) => f.to_uppercase().collect::<String>() + c.as_str(),
        None => domain,
    }
}

/// `ProfileLinks`: safe links as chips; a press goes through the link warning.
pub fn links(list: &[String], window: &Window, fit: super::chip_row::Fit) -> Option<gpui::Div> {
    let mut safe: Vec<(String, String)> = list
        .iter()
        .filter_map(|l| link_host(l).map(|h| (l.clone(), h)))
        .collect();
    if safe.is_empty() {
        return None;
    }
    let one = safe.len() == 1;
    // `ProfileChipRow`: one row; the rest behind "+N more"
    let widths: Vec<f32> = safe
        .iter()
        .map(|(_, host)| {
            let name = link_name(host);
            let mut w = super::chip_row::text_width(window, &name, FontWeight::SEMIBOLD).min(110.)
                + 14.
                + 4.
                + 26.;
            if one && name != link_domain(host) {
                w += 4.
                    + super::chip_row::text_width(window, &link_domain(host), FontWeight::NORMAL);
            }
            w
        })
        .collect();
    let mut hidden = 0;
    if !fit.open
        && let Some(keep) = super::chip_row::fits(&widths, fit.room)
    {
        hidden = safe.len() - keep;
        safe.truncate(keep);
    }
    let row = row()
        .when(fit.open, |d| d.flex_wrap())
        .when(!fit.open, |d| d.overflow_hidden())
        .gap(px(8.))
        .children(safe.into_iter().enumerate().map(|(i, (url, host))| {
            let name = link_name(&host);
            let domain = link_domain(&host);
            let show_site = one && name != domain;
            let open = url.clone();
            chip()
                .id(SharedString::from(format!("profile-link-{i}")))
                .cursor_pointer()
                .hover(|d| d.bg(super::tone::nav_hover()))
                .tooltip(crate::ui::profile::glass::tooltip(url.clone()))
                .on_click(move |_, window, cx| {
                    crate::ui::interactions::open_link(&open, window, cx)
                })
                .child(icons::icon("link", 14., super::tone::fg_primary()))
                .child(
                    div()
                        .max_w(px(110.))
                        .truncate()
                        .font_weight(FontWeight::SEMIBOLD)
                        .child(name),
                )
                .when(show_site, |d| {
                    d.child(
                        div()
                            .font_weight(FontWeight::NORMAL)
                            .text_color(super::tone::fg_muted())
                            .child(domain),
                    )
                })
                .flex_none()
        }))
        .when(hidden > 0, |d| {
            d.child(super::chip_row::more(
                "profile-links-more",
                hidden,
                fit.on_more.clone(),
            ))
        });
    Some(section(Some(t("Links").into_owned())).child(row))
}

// -------------------------------------------------------------------- roles

/// `ProfileRoles` (full): "Roles in {server}", best role first; someone who
/// may change them takes one off with its x and gives one with +.
pub fn roles(
    state: &Entity<AppState>,
    s: &AppState,
    server: &str,
    member: &v0::Member,
    window: &Window,
    fit: Option<super::chip_row::Fit>,
) -> Option<gpui::Div> {
    let sv = s.store.servers.get(server)?;
    let me = s.store.me.clone().unwrap_or_default();
    let is_self = member.id.user == me;
    let editable = perm::is_owner(s, server)
        || (perm::server(s, server, zrzur_core::permissions::Permission::AssignRoles)
            && (is_self || perm::inferior_to_me(s, server, &member.id.user)));
    let my_rank = perm::ranking(s, server, &me);
    let mut list: Vec<(String, v0::Role)> = member
        .roles
        .iter()
        .filter_map(|r| sv.roles.get(r).map(|role| (r.clone(), role.clone())))
        .collect();
    list.sort_by_key(|(_, r)| r.rank);
    if list.is_empty() && !editable {
        return None;
    }
    let owner = perm::is_owner(s, server);
    let in_card = fit.is_some();
    // `ProfileChipRow` (`all` on the full profile): the card folds the rest
    let mut hidden = 0;
    if let Some(fit) = fit.as_ref().filter(|f| !f.open) {
        let widths: Vec<f32> = list
            .iter()
            .map(|(_, r)| {
                super::chip_row::text_width(window, &r.name, FontWeight::MEDIUM) + 12. + 4. + 26.
            })
            .collect();
        let room = fit.room
            - if editable {
                super::chip_row::text_width(window, &t("Add role"), FontWeight::MEDIUM)
                    + 24.
                    + super::chip_row::GAP
            } else {
                0.
            };
        if let Some(keep) = super::chip_row::fits(&widths, room) {
            hidden = list.len() - keep;
            list.truncate(keep);
        }
    }
    let folded = fit.as_ref().is_some_and(|f| !f.open);
    let chips = list.into_iter().map(|(id, role)| {
        let colour = role
            .colour
            .as_deref()
            .and_then(crate::ui::chat::css_colour)
            .unwrap_or(super::tone::fg_muted());
        let can_give = editable && (owner || (role.rank as f64) > my_rank);
        let dot: gpui::AnyElement = if can_give {
            let (st, sid, uid, rid, roles) = (
                state.clone(),
                server.to_owned(),
                member.id.user.clone(),
                id.clone(),
                member.roles.clone(),
            );
            let name = role.name.clone();
            div()
                .id(SharedString::from(format!("role-remove-{id}")))
                .size(px(12.))
                .rounded_full()
                .bg(colour)
                .flex()
                .items_center()
                .justify_center()
                .cursor_pointer()
                .tooltip(crate::ui::profile::glass::tooltip(tf(
                    "Remove {0}",
                    &[arg(name.clone())],
                )))
                .on_click(move |_, _, cx| remove_role(&st, &sid, &uid, &roles, &rid, cx))
                .into_any_element()
        } else {
            // ProfileRoles: an 8 px dot (12 px only where it removes the role)
            div()
                .size(px(8.))
                .rounded_full()
                .bg(colour)
                .into_any_element()
        };
        chip()
            .child(dot)
            .child(
                div()
                    .min_w(px(0.))
                    .truncate()
                    .child(crate::ui::dir_text::auto_one(&role.name)),
            )
            .into_any_element()
    });
    let mut row = row()
        .when(!folded, |d| d.flex_wrap())
        .gap(px(8.))
        .children(chips);
    if let Some(fit) = fit.filter(|_| hidden > 0) {
        row = row.child(super::chip_row::more(
            "profile-roles-more",
            hidden,
            fit.on_more,
        ));
    }
    if editable {
        let (st, sid, uid) = (state.clone(), server.to_owned(), member.id.user.clone());
        row = row.child(
            chip()
                .id("role-add")
                .cursor_pointer()
                .hover(|d| {
                    d.bg(super::tone::nav_hover())
                        .text_color(super::tone::fg_primary())
                })
                .on_click(move |_, window, cx| {
                    crate::ui::menus::hooks::open(
                        crate::ui::menus::hooks::Dialog::UserProfileRoles {
                            server: sid.clone(),
                            user: uid.clone(),
                        },
                        window,
                        cx,
                        &st,
                    )
                })
                // the words, no "+" (Maher: no cross shapes, 2026-12-11)
                .text_color(super::tone::ink2())
                .child(t("Add role").into_owned()),
        );
    }
    // the card says "Roles"; the full profile "Roles in {server}"
    let title = if in_card {
        t("Roles").into_owned()
    } else {
        tf(
            "Roles in {0}",
            &[arg(crate::ui::pages::applications::isolate(&sv.name))],
        ) /* (lane sweep) name kept whole */
    };
    Some(section(Some(title)).child(row))
}

fn remove_role(
    state: &Entity<AppState>,
    server: &str,
    user: &str,
    roles: &[String],
    role: &str,
    cx: &mut App,
) {
    let Some(api) = state.read(cx).api.clone() else {
        return;
    };
    let keep: Vec<String> = roles.iter().filter(|r| *r != role).cloned().collect();
    let (sv, who) = (server.to_owned(), user.to_owned());
    let st = state.downgrade();
    cx.spawn(async move |cx| {
        let result = crate::runtime::run(async move {
            api.edit_member_value(&sv, &who, &json!({ "roles": keep }))
                .await
        })
        .await;
        if let Ok(Err(e)) = result {
            let _ = st.update(cx, |s, cx| s.show_error(crate::errors::error_text(&e), cx));
        }
    })
    .detach();
}

// ------------------------------------------------------------------ mutuals

/// `ProfileMutuals` (full): servers and friends in common.
pub fn mutuals(
    state: &Entity<AppState>,
    s: &AppState,
    m: &v0::MutualResponse,
    p: &crate::theme::Palette,
) -> gpui::Div {
    let servers: Vec<&v0::Server> = m
        .servers
        .iter()
        .filter_map(|id| s.store.servers.get(id))
        .collect();
    let friends: Vec<String> = m.users.clone();
    let mut out = section(Some(t("In common").into_owned()));
    if servers.is_empty() && friends.is_empty() {
        return out.child(plain(t("No servers or friends in common.").into_owned()));
    }
    let label = |text: String| {
        div()
            .text_size(px(12.))
            .line_height(px(16.))
            .text_color(super::tone::fg_muted())
            .child(text)
    };
    if !servers.is_empty() {
        let row = row()
            .flex_wrap()
            .gap(px(8.))
            .children(servers.into_iter().map(|sv| {
                let (st, sid) = (state.clone(), sv.id.clone());
                let icon = sv
                    .icon
                    .as_ref()
                    .and_then(|f| crate::ui::avatar::file_url(s, f));
                chip()
                    .id(SharedString::from(format!("mutual-server-{}", sv.id)))
                    .cursor_pointer()
                    .hover(|d| d.bg(super::tone::nav_hover()))
                    .on_click(move |_, window, cx| {
                        super::close_shown(window, cx);
                        st.update(cx, |s, cx| s.open_server(&sid, cx));
                    })
                    // the server's rounded square (Maher 2026-12-18), 16 px as the web
                    .child(crate::ui::frame::server_icon(icon, &sv.name, 16.))
                    .child(
                        div()
                            .min_w(px(0.))
                            .truncate()
                            .child(crate::ui::dir_text::auto_one(&sv.name)),
                    )
            }));
        out = out.child(label(t("Servers").into_owned())).child(row);
    }
    if !friends.is_empty() {
        let row = row()
            .flex_wrap()
            .gap(px(8.))
            .children(friends.into_iter().map(|id| {
                let st = state.clone();
                let name = crate::ui::people::name_in(&s.store, &id, None);
                let pic = crate::ui::avatar::user_avatar(s, &id, None);
                let uid = id.clone();
                chip()
                    .id(SharedString::from(format!("mutual-friend-{id}")))
                    .cursor_pointer()
                    .hover(|d| d.bg(super::tone::nav_hover()))
                    .on_click(move |_, window, cx| {
                        super::close_shown(window, cx);
                        super::open(window, cx, &st, &uid, None);
                    })
                    .child(crate::ui::avatar::avatar(pic, 16., p, None))
                    .child(
                        div()
                            .min_w(px(0.))
                            .truncate()
                            .child(crate::ui::dir_text::auto_one(&name)),
                    )
            }));
        out = out.child(label(t("Friends").into_owned())).child(row);
    }
    out
}

// ------------------------------------------------------------------- joined

/// `ProfileJoined`: on Zrzur since, and in this server since.
pub fn joined(
    s: &AppState,
    user: &str,
    server: Option<&str>,
    member: Option<&v0::Member>,
) -> gpui::Div {
    let date = |ms: i64| {
        crate::ui::time::timestamp(ms / 1000, zrzur_markdown::TimestampStyle::LongDate)
            .trim()
            .to_owned()
    };
    let since = date(crate::ui::time::ulid_ms(user));
    let fact = |pic: gpui::AnyElement, text: String| {
        // (lane profile) the mark in a 20 px slot, centred on the 20 px line
        row()
            .items_start()
            .gap(px(8.))
            .min_w(px(0.))
            .child(
                div()
                    .size(px(20.))
                    .flex_shrink_0()
                    .flex()
                    .items_center()
                    .justify_center()
                    .child(pic),
            )
            .child(div().min_w(px(0.)).child(crate::ui::dir_text::says(&text)))
    };
    let mut facts = v_flex()
        .gap(px(4.))
        .text_size(px(13.))
        .line_height(px(20.))
        .text_color(super::tone::ink2())
        // (lane people) the Zrzur mark (`zrzur-app-mark.svg`), never a robot;
        // in the card's ink so it suits a themed profile too (no tile: Maher's
        // no-icon-tiles rule)
        .child(fact(
            crate::ui::kit::icon::bot_icon(16., super::tone::ink2()).into_any_element(),
            tf("Zrzur since {0}", &[arg(since)]),
        ));
    if let (Some(sid), Some(m)) = (server, member)
        && let Some(sv) = s.store.servers.get(sid)
    {
        #[allow(deprecated)]
        let joined_ms = m.joined_at.to_unix_timestamp_ms();
        let icon = sv
            .icon
            .as_ref()
            .and_then(|f| crate::ui::avatar::file_url(s, f));
        facts = facts.child(fact(
            crate::ui::frame::server_icon(icon, &sv.name, 16.),
            tf(
                "in {0} since {1}",
                &[
                    arg(crate::ui::pages::applications::isolate(&sv.name)),
                    arg(date(joined_ms)),
                ],
            ),
        ));
    }
    section(None).child(facts)
}

// --------------------------------------------------------------------- note

const MAX_NOTE: usize = 256;
const SAVE_AFTER: Duration = Duration::from_millis(700);

/// `ProfileNote`: a private note about the person, kept with the account
/// (`/users/{id}/note`), or on this device when the server has no notes.
pub struct Note {
    input: Entity<TextareaState>,
    loaded: bool,
    synced: bool,
    failed: bool,
    saved: String,
    value: String,
    serial: u64,
}

impl Note {
    /// There is one, kept or being written
    pub fn written(&self, cx: &gpui::App) -> bool {
        !self.value.is_empty() || !self.saved.is_empty() || !self.input.read(cx).value().is_empty()
    }
}

/// The plain file older builds kept notes in; read once, moved into the
/// encrypted notes file and emptied (privacy lane).
fn notes_file() -> std::path::PathBuf {
    crate::session::data_dir().join("profile-notes.json")
}

fn local_key(me: &str, them: &str) -> String {
    format!("zrzur:note:{me}:{them}")
}

fn plain_notes() -> serde_json::Map<String, Value> {
    std::fs::read_to_string(notes_file())
        .ok()
        .and_then(|t| serde_json::from_str::<serde_json::Map<String, Value>>(&t).ok())
        .unwrap_or_default()
}

/// (privacy lane) Notes kept on this device: one file per account, sealed
/// with XChaCha20-Poly1305 under `session::notes_key` (credential store).
/// Kept at sign-out, like the web's localStorage notes.
fn sealed_path(me: &str) -> Option<std::path::PathBuf> {
    let ok = !me.is_empty()
        && me.len() <= 64
        && me
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-');
    ok.then(|| {
        crate::session::data_dir()
            .join("notes")
            .join(format!("notes-{me}.bin"))
    })
}

/// The notes key of the last account asked for, so typing does not read
/// the credential store on every key.
static NOTES_KEY: std::sync::Mutex<
    Option<(String, zrzur_cache::Zeroizing<[u8; zrzur_cache::KEY_LEN]>)>,
> = std::sync::Mutex::new(None);

fn notes_cipher(me: &str) -> Option<zrzur_cache::XChaCha> {
    if let Ok(held) = NOTES_KEY.lock()
        && let Some((who, key)) = held.as_ref()
        && who == me
    {
        return Some(zrzur_cache::XChaCha::new(key));
    }
    let (key, fresh) = crate::session::notes_key(me)?;
    if let Ok(mut held) = NOTES_KEY.lock() {
        *held = Some((me.to_owned(), key.clone()));
    }
    if fresh && let Some(path) = sealed_path(me) {
        let _ = std::fs::remove_file(path); // sealed under a lost key
    }
    Some(zrzur_cache::XChaCha::new(&key))
}

fn load_sealed(me: &str, cipher: &zrzur_cache::XChaCha) -> serde_json::Map<String, Value> {
    use zrzur_cache::Cipher as _;
    sealed_path(me)
        .and_then(|p| std::fs::read(p).ok())
        .and_then(|b| cipher.open(b).ok())
        .and_then(|plain| serde_json::from_slice(&plain).ok())
        .unwrap_or_default()
}

fn save_sealed(
    me: &str,
    cipher: &zrzur_cache::XChaCha,
    map: &serde_json::Map<String, Value>,
) -> bool {
    use zrzur_cache::Cipher as _;
    let Some(path) = sealed_path(me) else {
        return false;
    };
    if map.is_empty() {
        return std::fs::remove_file(&path).is_ok() || !path.exists();
    }
    let Ok(sealed) = serde_json::to_vec(map)
        .map_err(|_| ())
        .and_then(|v| cipher.seal(v).map_err(|_| ()))
    else {
        return false;
    };
    let tmp = path.with_extension("tmp");
    path.parent()
        .is_some_and(|d| std::fs::create_dir_all(d).is_ok())
        && std::fs::write(&tmp, sealed).is_ok()
        && std::fs::rename(&tmp, &path).is_ok()
}

/// Moves this account's notes from the old plain file into the sealed file
/// (the cache copy one build made is moved per key in `read_local`).
fn migrate(me: &str, cipher: &zrzur_cache::XChaCha, map: &mut serde_json::Map<String, Value>) {
    let prefix = format!("zrzur:note:{me}:");
    let mut changed = false;
    let path = notes_file();
    if path.exists() {
        let mut plain = plain_notes();
        let mine: Vec<String> = plain
            .keys()
            .filter(|k| k.starts_with(&prefix))
            .cloned()
            .collect();
        for key in mine {
            if let Some(v) = plain.remove(&key) {
                map.entry(key).or_insert(v);
                changed = true;
            }
        }
        if changed && !save_sealed(me, cipher, map) {
            return; // keep the plain file until the sealed one is written
        }
        if plain.is_empty() {
            let _ = std::fs::remove_file(&path);
        } else if let Ok(text) = serde_json::to_string(&plain) {
            let _ = std::fs::write(&path, text);
        }
    }
}

fn read_local(s: &mut AppState, me: &str, key: &str) -> String {
    let Some(cipher) = notes_cipher(me) else {
        return String::new();
    };
    let mut map = load_sealed(me, &cipher);
    migrate(me, &cipher, &mut map);
    if !map.contains_key(key)
        && let Some(text) = s.cached_value::<String>(key)
    {
        map.insert(key.to_owned(), Value::String(text));
        if save_sealed(me, &cipher, &map) {
            s.set_cached_value::<String>(key, None);
        }
    }
    map.get(key)
        .and_then(|v| v.as_str())
        .map(str::to_owned)
        .unwrap_or_default()
}

fn write_local(me: &str, key: &str, text: Option<&str>) {
    let Some(cipher) = notes_cipher(me) else {
        log::warn!(
            "profile note: no key in the credential store, the note is not kept on this device"
        );
        return;
    };
    let mut map = load_sealed(me, &cipher);
    match text.filter(|t| !t.trim().is_empty()) {
        Some(t) => {
            map.insert(key.to_owned(), Value::String(t.to_owned()));
        }
        None => {
            map.remove(key);
        }
    }
    if !save_sealed(me, &cipher, &map) {
        log::warn!("profile note: could not be written");
    }
}

impl Note {
    pub fn new(input: Entity<TextareaState>) -> Self {
        Self {
            input,
            loaded: false,
            synced: true,
            failed: false,
            saved: String::new(),
            value: String::new(),
            serial: 0,
        }
    }

    /// `loadNote`: the server's note wins (a local one is then dropped);
    /// without the server's notes the device's own.
    pub fn load<V: 'static>(
        &mut self,
        state: &Entity<AppState>,
        them: &str,
        window: &mut Window,
        cx: &mut Context<V>,
    ) where
        V: NoteHost,
    {
        // (secfix) the account's key (server and user), not the bare user id
        let me = state.read(cx).open_account_key().unwrap_or_default();
        let key = local_key(&me, them);
        let local = state.update(cx, |s, _| read_local(s, &me, &key));
        let me2 = me.clone();
        let Some(api) = state.read(cx).api.clone() else {
            return;
        };
        let who = them.to_owned();
        cx.spawn_in(window, async move |this, cx| {
            let result = crate::runtime::run(async move { api.user_note(&who).await }).await;
            let _ = this.update_in(cx, |host, window, cx| {
                let note = host.note();
                match result {
                    Ok(Ok(v)) => {
                        let server = v
                            .get("note")
                            .and_then(|n| n.as_str())
                            .unwrap_or("")
                            .to_owned();
                        note.synced = true;
                        if !server.is_empty() {
                            if !local.is_empty() {
                                write_local(&me2, &key, None);
                            }
                            note.saved = server.clone();
                            note.value = server;
                        } else {
                            note.value = local;
                        }
                    }
                    _ => {
                        note.synced = false;
                        note.value = local;
                    }
                }
                note.loaded = true;
                let (input, value) = (note.input.clone(), note.value.clone());
                input.update(cx, |i, cx| i.set_value(value, window, cx));
                cx.notify();
            });
        })
        .detach();
    }

    /// Typing: saved 700 ms after the last key (or on the device at once).
    pub fn write<V: NoteHost + 'static>(
        &mut self,
        state: &Entity<AppState>,
        them: &str,
        text: String,
        cx: &mut Context<V>,
    ) {
        if !self.loaded || text == self.value {
            return;
        }
        let text: String = text.chars().take(MAX_NOTE).collect();
        self.value = text.clone();
        if !self.synced {
            // (secfix) the account's key (server and user)
            let me = state.read(cx).open_account_key().unwrap_or_default();
            write_local(&me, &local_key(&me, them), Some(&text));
            return;
        }
        self.serial += 1;
        let serial = self.serial;
        let (state, them) = (state.clone(), them.to_owned());
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(SAVE_AFTER).await;
            let _ = this.update(cx, |host, cx| {
                if host.note().serial == serial {
                    host.note().flush(&state, &them, cx);
                }
            });
        })
        .detach();
    }

    /// `saveNote` now.
    pub fn flush<V: NoteHost + 'static>(
        &mut self,
        state: &Entity<AppState>,
        them: &str,
        cx: &mut Context<V>,
    ) {
        self.serial += 1;
        if !self.synced || self.value.trim() == self.saved.trim() {
            return;
        }
        let Some(api) = state.read(cx).api.clone() else {
            return;
        };
        let text: String = self.value.chars().take(MAX_NOTE).collect();
        let who = them.to_owned();
        cx.spawn(async move |this, cx| {
            let sent = text.clone();
            let result =
                crate::runtime::run(async move { api.set_user_note(&who, &sent).await }).await;
            let _ = this.update(cx, |host, cx| {
                let note = host.note();
                match result {
                    Ok(Ok(v)) => {
                        note.saved = v
                            .get("note")
                            .and_then(|n| n.as_str())
                            .map(str::to_owned)
                            .unwrap_or(text);
                        note.failed = false;
                    }
                    _ => note.failed = true,
                }
                cx.notify();
            });
        })
        .detach();
    }

    pub fn input(&self) -> Entity<TextareaState> {
        self.input.clone()
    }

    pub fn render(&self) -> gpui::Div {
        let hint = if self.failed {
            t("The note could not be saved. Try again in a moment.")
        } else if !self.synced {
            t("Only you can see this. It stays on this device.")
        } else {
            t("Only you can see this. It is kept with your account, on all your devices.")
        };
        section(Some(t("Note").into_owned()))
            .child(
                div()
                    .w_full()
                    .child(
                        // the card's own colours, not the theme's: a dark
                        // card in the light theme had a white box
                        Textarea::new(&self.input)
                            .bg(super::tone::bg_raised())
                            .border_color(super::tone::border_subtle())
                            .text_color(super::tone::fg_primary())
                            .disabled(!self.loaded),
                    ),
            )
            .child(
                div()
                    .text_size(px(12.))
                    .line_height(px(16.))
                    .text_color(if self.failed {
                        tok::danger()
                    } else {
                        super::tone::fg_muted()
                    })
                    .child(hint.into_owned()),
            )
    }
}

/// The view that holds a [`Note`].
pub trait NoteHost {
    fn note(&mut self) -> &mut Note;
}

impl NoteHost for super::ProfileView {
    fn note(&mut self) -> &mut Note {
        &mut self.note
    }
}
