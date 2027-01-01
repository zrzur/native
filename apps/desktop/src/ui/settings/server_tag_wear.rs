//! Edit profile → Server tag (`settings/user/profile/ServerTagSetting.tsx`,
//! proposal 0025, like Discord's Server Tags): which of your servers' tags
//! stands after your name in chats, member lists, mentions and your
//! profile, one at a time, with a live preview. Choosing a row wears it at
//! once; the small remove button takes it off. Before this page the app had
//! no way to wear a tag at all, so a tag set in Server settings → Server tag
//! never showed beside anyone's name.

use std::cell::RefCell;

use gpui::{
    Context, Entity, FontWeight, IntoElement, ParentElement, Render, SharedString,
    StatefulInteractiveElement, Styled, Window, div, px,
};
use gpui_component::v_flex;
use gpui_kit_assets::IconName as L;
use zrzur_i18n::t;
use zrzur_logic::client::server_tags::{WearableServerTag, WornServerTag, api::read_wearable};

use super::parts::{self, hrow, section, text};
use crate::state::AppState;
use crate::ui::settings::server::server_tag::{Look, pill};
use crate::ui::{api_call, arg, colors, tf};

thread_local! {
    /// (dev) `setx-tag-list`: rows shown instead of the server's answer;
    /// choosing one then changes this copy only, nothing is sent
    static FAKE: RefCell<Option<Vec<WearableServerTag>>> = const { RefCell::new(None) };
}

/// (dev) Show these rows instead of `GET /users/@me/server_tags` (`None`: the real list)
pub fn set_fake_list(list: Option<Vec<WearableServerTag>>) {
    FAKE.with(|f| *f.borrow_mut() = list);
}

fn fake_list() -> Option<Vec<WearableServerTag>> {
    FAKE.with(|f| f.borrow().clone())
}

/// The worn tag as the user model keeps it
pub fn to_model(tag: &WornServerTag) -> zrzur_core::models::WornServerTag {
    zrzur_core::models::WornServerTag {
        server: tag.server.clone(),
        tag: tag.tag.clone(),
        badge: tag.badge.clone(),
        colour: tag.colour.clone(),
    }
}

/// Put a worn tag (or none) on a cached user, so every name redraws with it
pub fn set_worn(
    state: &Entity<AppState>,
    user: &str,
    tag: Option<zrzur_core::models::WornServerTag>,
    cx: &mut gpui::App,
) {
    state.update(cx, |s, cx| {
        if let Some(u) = s.store.users.get_mut(user) {
            u.server_tag = tag;
        }
        cx.notify();
    });
    cx.refresh_windows();
}

/// What the rows say about a tag: worn now or not
pub fn is_worn(worn: Option<&zrzur_core::models::WornServerTag>, server: &str) -> bool {
    worn.is_some_and(|w| w.server == server && !w.tag.is_empty())
}

pub struct ServerTagWear {
    state: Entity<AppState>,
    /// `None` while loading
    tags: Option<Vec<WearableServerTag>>,
    saving: bool,
    error: Option<String>,
}

impl ServerTagWear {
    pub fn new(state: Entity<AppState>, cx: &mut Context<Self>) -> Self {
        // a tag put on or taken off elsewhere (`UserUpdate`) shows here at once
        cx.observe(&state, |_, _, cx| cx.notify()).detach();
        let mut this = Self {
            state,
            tags: None,
            saving: false,
            error: None,
        };
        this.load(cx);
        this
    }

    fn load(&mut self, cx: &mut Context<Self>) {
        if let Some(list) = fake_list() {
            self.tags = Some(list);
            return;
        }
        api_call(
            &self.state,
            cx,
            move |api| async move { api.my_server_tags().await },
            |this: &mut Self, r, cx| {
                // `.catch(() => [])`: an error shows the empty state
                this.tags = Some(r.map(|v| read_wearable(&v)).unwrap_or_default());
                cx.notify();
            },
        );
    }

    fn me(&self, cx: &gpui::App) -> Option<String> {
        self.state.read(cx).store.me.clone()
    }

    fn worn(&self, cx: &gpui::App) -> Option<zrzur_core::models::WornServerTag> {
        let s = self.state.read(cx);
        let me = s.store.me.as_ref()?;
        s.store
            .users
            .get(me)?
            .server_tag
            .clone()
            .filter(|w| !w.tag.is_empty())
    }

    /// `wear`: at once on screen, back if refused
    fn wear(&mut self, tag: Option<WornServerTag>, cx: &mut Context<Self>) {
        let Some(me) = self.me(cx) else { return };
        let before = self.worn(cx);
        if tag.as_ref().map(|t| t.server.as_str()) == before.as_ref().map(|t| t.server.as_str())
            || self.saving
        {
            return;
        }
        self.error = None;
        set_worn(&self.state, &me, tag.as_ref().map(to_model), cx);
        if fake_list().is_some() {
            cx.notify();
            return;
        }
        self.saving = true;
        cx.notify();
        let server = tag.map(|t| t.server);
        api_call(
            &self.state,
            cx,
            move |api| async move { api.wear_server_tag(server.as_deref()).await },
            move |this: &mut Self, r, cx| {
                this.saving = false;
                if let Err(e) = r {
                    set_worn(&this.state, &me, before, cx);
                    this.error = Some(e);
                }
                cx.notify();
            },
        );
    }
}

impl Render for ServerTagWear {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let p = colors(cx);
        let worn = self.worn(cx);
        let (name, base) = {
            let s = self.state.read(cx);
            let name = s
                .store
                .me
                .as_deref()
                .map(|me| s.store.display_name(me, None))
                .unwrap_or_default();
            (name, s.config.as_ref().and_then(|c| c.files_url()))
        };
        let look_of = |w: &zrzur_core::models::WornServerTag| Look {
            tag: w.tag.clone(),
            badge: w.badge.clone(),
            colour: w.colour.clone(),
        };

        // `Preview`: your name and the tag you wear now
        let preview = hrow()
            .items_center()
            .gap(px(6.))
            .min_h(px(22.))
            .child(
                div()
                    .min_w(px(0.))
                    .truncate()
                    .text_size(px(14.))
                    .line_height(px(20.))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(p.fg_primary)
                    .child(crate::ui::dir_text::auto_one(&name)),
            )
            .children(
                worn.as_ref()
                    .map(|w| pill(&p, &look_of(w)).into_any_element()),
            );
        let mut sec = section(t("Server tag"))
            .description(t("The tag of one of your servers after your name, in chats, member lists and your profile."))
            .row(parts::row("server-tag-preview", t("Preview")).icon(L::Eye).description_el(preview));

        match &self.tags {
            None => {}
            Some(list) if list.is_empty() => {
                sec = sec.row(
                    parts::row("server-tag-none", t("No server tags yet"))
                        .icon(L::IdCardLanyard)
                        .description(t(
                            "When a server you are in turns on its tag, you can wear it here.",
                        )),
                );
            }
            Some(list) => {
                for tag in list.clone() {
                    let on = is_worn(worn.as_ref(), &tag.worn.server);
                    let entity = cx.entity().downgrade();
                    let choice = tag.worn.clone();
                    let icon = zrzur_logic::client::server_tags::server_file_url(
                        base.as_deref(),
                        tag.server_icon.as_ref(),
                        "icons",
                    );
                    let look = Look {
                        tag: tag.worn.tag.clone(),
                        badge: tag.worn.badge.clone(),
                        colour: tag.worn.colour.clone(),
                    };
                    // worn: a small accent dot (status, no check mark) and the
                    // button that takes it off
                    let control = on.then(|| {
                        let off = cx.entity().downgrade();
                        hrow()
                            .items_center()
                            .gap(px(8.))
                            .child(div().size(px(8.)).rounded_full().bg(p.accent))
                            .child(
                                parts::toolbar_button(
                                    &p,
                                    SharedString::from(format!(
                                        "server-tag-remove-{}",
                                        tag.worn.server
                                    )),
                                    L::X,
                                    16.,
                                )
                                .tooltip(crate::ui::profile::glass::tooltip(tf(
                                    "Stop wearing the tag of {0}",
                                    &[arg(tag.server_name.clone())],
                                )))
                                .on_click(move |_, _, cx| {
                                    cx.stop_propagation();
                                    let _ = off.update(cx, |this, cx| this.wear(None, cx));
                                }),
                            )
                            .into_any_element()
                    });
                    let mut row = parts::row(
                        SharedString::from(format!("server-tag-row-{}", tag.worn.server)),
                        tag.server_name.clone(),
                    )
                    .icon_el(crate::ui::frame::square_avatar(icon, &tag.server_name, 24.))
                    .title_extra(pill(&p, &look))
                    .description(if on {
                        t("Beside your name everywhere.")
                    } else {
                        t("Not beside your name.")
                    })
                    .disabled(self.saving)
                    .on_click(move |_, cx| {
                        let _ = entity.update(cx, |this, cx| this.wear(Some(choice.clone()), cx));
                    });
                    if !on {
                        row = row.navigational();
                    }
                    if let Some(c) = control {
                        row = row.control(c);
                    }
                    sec = sec.row(row);
                }
            }
        }
        v_flex()
            .gap(px(8.))
            .child(sec.render(&p))
            .children(self.error.clone().map(|e| {
                div()
                    .px(px(2.))
                    .child(text(e, 13., 20., FontWeight::NORMAL, p.error))
            }))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn worn(server: &str, tag: &str) -> zrzur_core::models::WornServerTag {
        zrzur_core::models::WornServerTag {
            server: server.into(),
            tag: tag.into(),
            badge: "cat".into(),
            colour: "#ff6fae".into(),
        }
    }

    #[test]
    fn worn_row_is_the_server_worn() {
        assert!(is_worn(Some(&worn("s1", "ZRZ")), "s1"));
        assert!(!is_worn(Some(&worn("s1", "ZRZ")), "s2"));
        assert!(!is_worn(Some(&worn("s1", "")), "s1"));
        assert!(!is_worn(None, "s1"));
    }

    #[test]
    fn model_copy_keeps_every_field() {
        let tag = WornServerTag {
            server: "s1".into(),
            tag: "زر".into(),
            badge: "fox".into(),
            colour: "#57c28b".into(),
        };
        let m = to_model(&tag);
        assert_eq!(
            (
                m.server.as_str(),
                m.tag.as_str(),
                m.badge.as_str(),
                m.colour.as_str()
            ),
            ("s1", "زر", "fox", "#57c28b")
        );
    }

    #[test]
    fn wearable_answer_reads_leniently() {
        let v = serde_json::json!([
            { "server": "s1", "server_name": "One", "tag": "ZRZ", "badge": "cat", "colour": "#ff6fae", "server_icon": { "_id": "abc", "tag": "icons" } },
            { "server_name": "no id" },
            { "server": "s2", "tag": "AB" }
        ]);
        let list = read_wearable(&v);
        assert_eq!(list.len(), 2);
        assert_eq!(list[0].server_name, "One");
        assert_eq!(list[1].worn.badge, "shield");
        assert!(read_wearable(&serde_json::json!({})).is_empty());
    }
}
