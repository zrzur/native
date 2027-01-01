//! In the tab "Activity": links to it with a title, a line and a picture of
//! their own, for a post or a promotion. In a chat each is a card
//! ([`super::link_card`]). What the bot makes for its players is not here.

use std::path::PathBuf;

use gpui::prelude::FluentBuilder as _;
use gpui::{
    AppContext as _, Context, Entity, IntoElement, ObjectFit, ParentElement as _, Render,
    SharedString, StatefulInteractiveElement as _, Styled as _, StyledImage as _, Window, div, img,
    px,
};
use gpui_component::input::InputState;
use gpui_component::v_flex;
use gpui_kit_assets::IconName as L;
use zrzur_core::room_app::{DataCreateRoomAppLink, RoomAppLink};
use zrzur_i18n::{t, t_args, t_ctx};

use super::editor::{Bot, picture_kind};
use super::{call, cover, rules};
use crate::state::AppState;
use crate::ui::activity::Came;
use crate::ui::colors;
use crate::ui::kit::hrow;
use crate::ui::modals::frame::{self, Action, Frame};
use crate::ui::modals::{event_parts, kit};
use crate::ui::own_links::ActivityLink;
use crate::ui::settings::parts::{self, Variant, row, section};

/// As the server has them
const MAX_LINKS: usize = 50;
const TITLE: usize = 60;
const LINE: usize = 160;
const CUSTOM: usize = 64;

pub struct Links {
    state: Entity<AppState>,
    bot: Bot,
    all: Vec<RoomAppLink>,
    asked: bool,
    error: Option<String>,
}

impl Links {
    pub fn new(state: Entity<AppState>, bot: Bot) -> Self {
        Self {
            state,
            bot,
            all: vec![],
            asked: false,
            error: None,
        }
    }

    /// `new`: the box
    #[cfg(debug_assertions)]
    pub fn dev(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.create(window, cx);
    }

    fn load(&mut self, window: &Window, cx: &mut Context<Self>) {
        self.asked = true;
        #[cfg(debug_assertions)]
        if super::dev::on() {
            return;
        }
        let bot = self.bot.id.clone();
        call(
            &self.state.clone(),
            window,
            cx,
            move |api| async move { api.room_app_links(&bot).await },
            |this: &mut Self, r, _, cx| {
                match r {
                    Ok(all) => this.all = all,
                    Err((e, _)) => this.error = Some(e),
                }
                cx.notify();
            },
        );
    }

    fn create(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let (state, bot, list) = (
            self.state.clone(),
            self.bot.clone(),
            cx.entity().downgrade(),
        );
        let input = |hint: String, max: usize, window: &mut Window, cx: &mut Context<Self>| {
            cx.new(|cx| {
                InputState::new(window, cx)
                    .placeholder(hint)
                    .validate(move |text, _| text.chars().count() <= max)
            })
        };
        let title = input(bot.name.clone(), TITLE, window, cx);
        let line = input(String::new(), LINE, window, cx);
        let custom = input(String::new(), CUSTOM, window, cx);
        let view = cx.new(|_| NewLink {
            state,
            bot,
            list,
            title,
            line,
            custom,
            picture: None,
            busy: false,
            error: None,
        });
        frame::open(window, cx, frame::CARD, false, view);
    }

    fn delete(&mut self, id: String, window: &Window, cx: &mut Context<Self>) {
        let (bot, gone) = (self.bot.id.clone(), id.clone());
        self.error = None;
        call(
            &self.state.clone(),
            window,
            cx,
            move |api| async move { api.delete_room_app_link(&bot, &id).await },
            move |this: &mut Self, r, _, cx| {
                match r {
                    Ok(()) => this.all.retain(|l| l.id != gone),
                    Err((e, _)) => this.error = Some(e),
                }
                cx.notify();
            },
        );
    }
}

impl Render for Links {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if !self.asked {
            self.load(window, cx);
        }
        let p = colors(cx);
        let mut sec = section(t("Links with a picture of their own").into_owned()).description(t("For a post or an announcement. In a chat the link becomes a card with this title and picture.").into_owned());
        for l in &self.all {
            let href = crate::ui::menus::href(
                &ActivityLink {
                    app: self.bot.id.clone(),
                    link: Some(l.id.clone()),
                    came: Came::default(),
                }
                .path(),
            );
            let id = l.id.clone();
            let line = if l.description.is_empty() {
                self.bot.name.clone()
            } else {
                l.description.clone()
            };
            sec = sec.row(
                row(
                    SharedString::from(format!("room-app-link-{}", l.id)),
                    l.title.clone(),
                )
                .icon(L::Link)
                .description(line)
                .control(
                    hrow()
                        .gap(px(8.))
                        .child(
                            parts::row_button(
                                &p,
                                SharedString::from(format!("room-app-link-copy-{}", l.id)),
                                t("Copy link").into_owned(),
                                Variant::Tonal,
                            )
                            .on_click(move |_, _, cx| {
                                crate::ui::menus::copy(cx, href.clone());
                                crate::ui::kit::snackbar::notify(t("Link copied").into_owned(), cx);
                            }),
                        )
                        .child(
                            parts::icon_button(
                                &p,
                                SharedString::from(format!("room-app-link-gone-{}", l.id)),
                                L::Trash,
                                t("Delete").into_owned(),
                                Variant::Text,
                            )
                            .on_click(cx.listener(
                                move |this, _, window, cx| this.delete(id.clone(), window, cx),
                            )),
                        ),
                ),
            );
        }
        let sec = sec.child(
            hrow()
                .w_full()
                .gap(px(12.))
                .children(self.error.clone().map(|e| {
                    div()
                        .flex_1()
                        .min_w_0()
                        .text_size(px(14.))
                        .line_height(px(20.))
                        .text_color(p.error)
                        .child(crate::ui::dir_text::says(e))
                }))
                .when(self.all.len() < MAX_LINKS, |d| {
                    d.child(
                        parts::button(
                            &p,
                            "room-app-link-new",
                            t("New link").into_owned(),
                            Variant::Tonal,
                        )
                        .on_click(cx.listener(|this, _, window, cx| this.create(window, cx))),
                    )
                }),
        );
        sec.render(&p)
    }
}

struct NewLink {
    state: Entity<AppState>,
    bot: Bot,
    list: gpui::WeakEntity<Links>,
    title: Entity<InputState>,
    line: Entity<InputState>,
    custom: Entity<InputState>,
    picture: Option<PathBuf>,
    busy: bool,
    error: Option<String>,
}

/// What stands in the box, as it is sent; `Err`: what is wrong with it
fn sent(title: &str, line: &str, custom: &str) -> Result<DataCreateRoomAppLink, &'static str> {
    let (title, line, custom) = (title.trim(), line.trim(), custom.trim());
    if title.is_empty() || title.chars().count() > TITLE {
        return Err("link_title");
    }
    if line.chars().count() > LINE {
        return Err("link_description");
    }
    if !custom.is_empty() && !Came::is_custom(custom) {
        return Err("custom_id");
    }
    Ok(DataCreateRoomAppLink {
        title: title.to_owned(),
        description: line.to_owned(),
        picture: None,
        custom_id: (!custom.is_empty()).then(|| custom.to_owned()),
    })
}

impl NewLink {
    fn pick(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let rx = cx.prompt_for_paths(gpui::PathPromptOptions {
            files: true,
            directories: false,
            multiple: false,
            prompt: Some(t("Upload a picture").into_owned().into()),
        });
        cx.spawn_in(window, async move |this, cx| {
            let Ok(Ok(Some(paths))) = rx.await else {
                return;
            };
            let Some(path) = paths.into_iter().next() else {
                return;
            };
            let _ = this.update(cx, |this, cx| {
                let fits = image::ImageReader::open(&path)
                    .ok()
                    .and_then(|r| r.with_guessed_format().ok()?.into_dimensions().ok())
                    .is_some_and(|(w, h)| w >= 640 && h >= 360);
                if fits {
                    (this.picture, this.error) = (Some(path), None);
                } else {
                    this.error = rules::told("link_picture").map(|p| p.text);
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn save(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let read = |i: &Entity<InputState>| i.read(cx).value().to_string();
        let mut data = match sent(&read(&self.title), &read(&self.line), &read(&self.custom)) {
            Ok(data) => data,
            Err(what) => {
                self.error = rules::told(what).map(|p| p.text);
                return cx.notify();
            }
        };
        let picture = match &self.picture {
            None => None,
            Some(path) => match std::fs::read(path)
                .ok()
                .and_then(|b| picture_kind(&b).map(|k| (b, k)))
            {
                Some(p) => Some(p),
                None => {
                    self.error = Some(
                        t("This picture can't be read. Choose a PNG, JPEG, WebP or GIF.")
                            .into_owned(),
                    );
                    return cx.notify();
                }
            },
        };
        if std::mem::replace(&mut self.busy, true) {
            return;
        }
        self.error = None;
        cx.notify();
        let files = self
            .state
            .read(cx)
            .config
            .as_ref()
            .and_then(|c| c.files_url())
            .unwrap_or_default();
        let bot = self.bot.id.clone();
        call(
            &self.state.clone(),
            window,
            cx,
            move |api| async move {
                if let Some((bytes, (mime, ext))) = picture {
                    data.picture = Some(
                        api.upload(&files, "banners", &format!("link.{ext}"), &bytes, mime)
                            .await?,
                    );
                }
                api.create_room_app_link(&bot, &data).await
            },
            |this: &mut Self, r, window, cx| {
                this.busy = false;
                match r {
                    Ok(link) => {
                        let _ = this.list.update(cx, |l, cx| {
                            l.all.push(link);
                            cx.notify();
                        });
                        frame::close(window, cx);
                    }
                    Err((e, _)) => this.error = Some(e),
                }
                cx.notify();
            },
        );
    }
}

impl Render for NewLink {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let p = colors(cx);
        let (w, h) = (event_parts::INNER, event_parts::INNER * 9. / 16.);
        let picture = match &self.picture {
            Some(path) => {
                let r = crate::ui::kit::shape::field();
                div()
                    .w(px(w))
                    .h(px(h))
                    .rounded(px(r))
                    .overflow_hidden()
                    .child(
                        img(path.clone())
                            .size_full()
                            .rounded(px(r))
                            .object_fit(ObjectFit::Cover),
                    )
            }
            None => cover(self.state.read(cx), None, &self.bot.id, w, h),
        };
        let own = self.picture.is_some();
        let save = cx.entity().downgrade();
        Frame::new("room-app-link-new")
            .title(t("New link").into_owned())
            .description(t("In a chat the link becomes a card with this title and picture.").into_owned())
            .show_close(false)
            .actions_at_end()
            .error(self.error.clone())
            .disabled(self.busy)
            .action(Action::cancel())
            .action(Action::new(t("Create").into_owned()).loading(self.busy).on_click(move |window, cx| {
                let _ = save.update(cx, |this, cx| this.save(window, cx));
            }))
            .child(
                v_flex()
                    .w_full()
                    .gap(px(16.))
                    .child(picture.w_full())
                    .child(
                        hrow()
                            .w_full()
                            .gap(px(8.))
                            .child(
                                parts::button(&p, "room-app-link-picture", if own { t("Change picture") } else { t("Upload a picture") }.into_owned(), Variant::Tonal)
                                    .on_click(cx.listener(|this, _, window, cx| this.pick(window, cx))),
                            )
                            .when(own, |d| {
                                d.child(parts::icon_button(&p, "room-app-link-picture-gone", L::Trash, t_ctx("activity", "Remove").into_owned(), Variant::Text).on_click(cx.listener(|this, _, _, cx| {
                                    this.picture = None;
                                    cx.notify();
                                })))
                            }),
                    )
                    .child(kit::field("room-app-link-title", &self.title).label(t("Title").into_owned()).counter(TITLE).render(window, cx))
                    .child(kit::field("room-app-link-line", &self.line).label(t("One line about it").into_owned()).counter(LINE).render(window, cx))
                    .child(
                        kit::field("room-app-link-custom", &self.custom)
                            .label("custom_id")
                            .helper(t_args("Your page gets this word from whoever opens the link. {0} letters at most, no spaces.", &[("0", (CUSTOM as i64).into())]))
                            .ltr()
                            .render(window, cx),
                    ),
            )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_is_sent_and_what_is_wrong_is_said() {
        let ok = sent(" Weekend ", " Two for one ", "").unwrap();
        assert_eq!(
            (ok.title.as_str(), ok.description.as_str(), ok.custom_id),
            ("Weekend", "Two for one", None)
        );
        assert_eq!(
            sent("a", "", "promo-1").unwrap().custom_id.as_deref(),
            Some("promo-1")
        );
        for (title, line, custom, what) in [
            (" ", String::new(), "", "link_title"),
            ("a", "x".repeat(LINE + 1), "", "link_description"),
            ("a", String::new(), "a b", "custom_id"),
        ] {
            assert_eq!(sent(title, &line, custom).unwrap_err(), what);
            assert!(rules::told(what).is_some());
        }
        assert!(rules::told("too_many_links").is_some() && rules::told("link_picture").is_some());
    }
}
