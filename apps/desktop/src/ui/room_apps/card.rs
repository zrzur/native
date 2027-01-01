//! One activity's card, or an ad's, in the shelf's own frame: what it is, how
//! it looks while one plays, and Start. An ad says that it is one, who paid
//! for it and why it is here; one for something elsewhere has no Start, only
//! a button that says where it goes.

use std::time::Duration;

use gpui::prelude::FluentBuilder as _;
use gpui::{
    AnyElement, App, Context, FontWeight, Hsla, InteractiveElement as _, IntoElement, ObjectFit,
    ParentElement as _, SharedString, StatefulInteractiveElement as _, Styled as _,
    StyledImage as _, Window, div, img, px,
};
use gpui_component::v_flex;
use serde_json::Value;
use zrzur_core::room_activity::RoomActivityKind as Kind;
use zrzur_core::room_app::{RoomAppAd, RoomAppAdKind, RoomAppAdSeen, RoomAppAge, RoomAppCard};
use zrzur_i18n::{t, t_args};

use super::plan::Entry;
use super::shelf::{IN, Page, Shelf, Shows, ad_mark, big_button, face, icon_url, shows};
use super::{link, local, made_by, words};
use crate::media::{self, Kind as MediaKind, State as MediaState};
use crate::theme::Palette;
use crate::ui::dir_text::{auto_wrap, has_rtl, name_one, says, says_line, says_one};
use crate::ui::kit::hrow;
use crate::ui::menus::{self, Item, Menu};
use crate::ui::modals::moderation::{ReportTarget, open_report_content};
use crate::ui::profile::avatar_tone::{self, Rgb};

const BAND: f32 = 92.;
const ICON: f32 = 72.;
/// Two lines of the description before "Show more"
const LINES: usize = 2;
const LINE: f32 = 21.;

/// A description this tall has more to say than its card shows at first
fn folds(tall: f32) -> bool {
    tall > LINE * LINES as f32 + 1.
}

/// Everything a card shows, whichever kind it is of
struct Told<'a> {
    app: Option<&'a RoomAppCard>,
    ad: Option<&'a RoomAppAd>,
    text: String,
    tags: Vec<String>,
    colour: Option<&'a str>,
    preview: Option<&'a Value>,
    cover: Option<&'a Value>,
    age: RoomAppAge,
}

fn told(e: &Entry) -> Told<'_> {
    let of = |app| {
        let a: &RoomAppCard = app;
        Told {
            app: Some(a),
            ad: None,
            text: a.description.clone(),
            tags: words::tags(&a.tags),
            colour: a.colour.as_deref(),
            preview: a.preview.as_ref(),
            cover: a.cover.as_ref(),
            age: a.age,
        }
    };
    match e {
        Entry::Own(k) => {
            let text = link::own_of(&[*k])
                .pop()
                .map(|o| o.line)
                .unwrap_or_default();
            let tags: &[&str] = if *k == Kind::Draw {
                &["drawing", "party"]
            } else {
                &["watching", "social"]
            };
            Told {
                app: None,
                ad: None,
                text,
                tags: tags.iter().filter_map(|w| words::tag(w)).collect(),
                colour: None,
                preview: None,
                cover: None,
                age: RoomAppAge::default(),
            }
        }
        Entry::App(a) => of(a),
        Entry::Ad(ad) => match &ad.what {
            RoomAppAdKind::Activity { app } => Told {
                ad: Some(ad),
                ..of(app)
            },
            RoomAppAdKind::Outside(o) => Told {
                app: None,
                ad: Some(ad),
                text: if o.text.trim().is_empty() {
                    o.line.clone()
                } else {
                    o.text.clone()
                },
                tags: words::tags(&o.tags),
                colour: o.colour.as_deref(),
                preview: o.preview.as_ref(),
                cover: o.cover.as_ref(),
                age: o.age,
            },
        },
    }
}

/// `#rrggbb` as numbers
fn rgb(hex: &str) -> Option<Rgb> {
    let h = hex
        .strip_prefix('#')
        .filter(|h| h.len() == 6 && h.is_ascii())?;
    let of = |i: usize| u8::from_str_radix(&h[i..i + 2], 16).ok();
    Some([of(0)?, of(2)?, of(4)?])
}

fn is_video(file: &Value) -> bool {
    file.get("metadata")
        .and_then(|m| m.get("type"))
        .and_then(Value::as_str)
        == Some("Video")
}

/// Dark or light signs on this colour, whichever reads better
fn on_colour(c: Rgb) -> Hsla {
    let lin = |v: u8| (v as f32 / 255.).powf(2.2);
    let l = 0.2126 * lin(c[0]) + 0.7152 * lin(c[1]) + 0.0722 * lin(c[2]);
    // as far from white (1.05 / (l + .05)) as from near black
    if l > 0.19 {
        gpui::hsla(0., 0., 0.07, 1.)
    } else {
        gpui::white()
    }
}

fn age_word(age: RoomAppAge) -> Option<String> {
    (age != RoomAppAge::All).then(|| super::editor::age_word(age))
}

impl Shelf {
    /// The preview's video goes with the card: its thread, its file and its
    /// picture on the graphics card
    pub(super) fn stop_preview(&mut self, cx: &mut App) {
        if let Some(src) = self.playing.take() {
            if let Some(e) = media::peek(&src) {
                e.pause();
            }
            media::forget(&src);
            media::drop_surface(&src, cx);
        }
    }

    /// Plays without sound, from the start again at its end. Out of view or
    /// with the window away the picture stands still (the player sees to it).
    fn play_preview(&mut self, src: &str, window: &Window, cx: &mut Context<Self>) {
        if self.playing.as_deref() == Some(src) {
            return;
        }
        self.stop_preview(cx);
        self.playing = Some(src.to_owned());
        let e = media::engine(src, MediaKind::Video);
        e.set_muted(true);
        if !crate::ui::profile::looks::motion(cx) {
            return;
        }
        e.play();
        let src = src.to_owned();
        cx.spawn_in(window, async move |this, cx| {
            loop {
                cx.background_executor()
                    .timer(Duration::from_millis(500))
                    .await;
                let goes_on = this.update_in(cx, |this, window, cx| {
                    let Some(e) =
                        media::peek(&src).filter(|_| this.playing.as_deref() == Some(src.as_str()))
                    else {
                        return false;
                    };
                    let seen = this.preview_in_view(window);
                    match e.state() {
                        MediaState::Ended if seen => {
                            e.seek(0.);
                            e.play();
                            media::wake(cx);
                        }
                        MediaState::Playing if !seen => e.pause(),
                        MediaState::Paused if seen => {
                            e.play();
                            media::wake(cx);
                        }
                        MediaState::Failed => {
                            // the cover stands in for it
                            cx.notify();
                            return false;
                        }
                        _ => {}
                    }
                    true
                });
                if !matches!(goes_on, Ok(true)) {
                    return;
                }
            }
        })
        .detach();
        cx.defer(media::wake);
    }

    fn preview_in_view(&self, window: &Window) -> bool {
        // the second child of the card's page
        let list = self.card_scroll.bounds();
        let seen = self.card_scroll.bounds_for_item(1).is_none_or(|b| {
            let top = b.top() + self.card_scroll.offset().y;
            top + b.size.height > list.top() && top < list.bottom()
        });
        seen && crate::overlay::win::visible(crate::overlay::win::hwnd_of(window))
    }

    pub(super) fn card_page(
        &mut self,
        e: &Entry,
        p: &Palette,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let t_ = told(e);
        // the band: the colour it chose, else the one of its icon
        let colour = t_.colour.and_then(rgb).or_else(|| {
            let url = icon_url(self.state.read(cx), e)?;
            let key = SharedString::from(format!("activity-{}", url.rsplit('/').next()?));
            let state = self.state.clone();
            avatar_tone::tone(&state, &key, &url, window, cx)
        });
        let video = t_
            .preview
            .filter(|f| is_video(f))
            .and_then(|f| crate::ui::home_kit::file_url_of(self.state.read(cx), f, "previews"));
        let video =
            video.filter(|src| media::peek(src).is_none_or(|e| e.state() != MediaState::Failed));
        if let Some(src) = &video {
            self.play_preview(src, window, cx);
        }

        let (band, ink) = match colour {
            Some(c) => (
                gpui::Rgba {
                    r: c[0] as f32 / 255.,
                    g: c[1] as f32 / 255.,
                    b: c[2] as f32 / 255.,
                    a: 1.,
                }
                .into(),
                on_colour(c),
            ),
            None => (p.boxed, p.fg_primary),
        };
        let head = div()
            .relative()
            .flex_none()
            .w_full()
            .h(px(BAND + ICON / 2.))
            .child(
                div()
                    .absolute()
                    .top_0()
                    .left_0()
                    .right_0()
                    .h(px(BAND))
                    .rounded_t(px(self.radius()))
                    .bg(band),
            )
            .child(
                hrow()
                    .absolute()
                    .top(px(10.))
                    .left(px(10.))
                    .right(px(10.))
                    .gap(px(4.))
                    .child(
                        on_band(
                            "shelf-card-back",
                            if crate::ui::is_rtl() {
                                "arrow-right"
                            } else {
                                "arrow-left"
                            },
                            t("Back").into_owned(),
                            ink,
                        )
                        .on_click(cx.listener(|this, _, window, cx| this.leave(window, cx))),
                    )
                    .child(div().flex_1())
                    .when(t_.ad.is_some(), |d| d.child(ad_mark()))
                    .children(self.link_button(&t_, ink))
                    .children(self.more_button(e, &t_, ink, cx)),
            )
            .child({
                // over the band's edge, with a ring of the frame's surface
                let icon = div()
                    .absolute()
                    .bottom_0()
                    .p(px(4.))
                    .rounded(px(20.))
                    .bg(self.surface())
                    .child(face(self.state.read(cx), e, ICON, p));
                if crate::ui::is_rtl() {
                    icon.right(px(IN - 4.))
                } else {
                    icon.left(px(IN - 4.))
                }
            });

        let r = crate::ui::kit::shape::card();
        let place = || {
            div()
                .relative()
                .w_full()
                .aspect_ratio(16. / 9.)
                .rounded(px(r))
                .overflow_hidden()
                .bg(p.field)
        };
        let still = t_.preview.filter(|f| !is_video(f)).or(t_.cover).cloned();
        let picture: Option<AnyElement> = match (&video, still, e) {
            // a pixel over on every side: at some scales the player's picture
            // is a hair smaller than its place and showed a black line
            (Some(src), ..) => Some(
                place()
                    .child(div().absolute().inset(px(-1.)).child(media::surface_round(
                        src,
                        px(r + 1.),
                        window,
                        cx,
                    )))
                    .into_any_element(),
            ),
            (None, Some(f), _) => {
                let bucket = if t_.preview.is_some_and(|x| !is_video(x)) {
                    "previews"
                } else {
                    "banners"
                };
                crate::ui::home_kit::file_url_of(self.state.read(cx), &f, bucket).map(|u| {
                    place()
                        .child(
                            img(SharedString::from(u))
                                .absolute()
                                .inset_0()
                                .size_full()
                                .rounded(px(r))
                                .object_fit(ObjectFit::Cover),
                        )
                        .into_any_element()
                })
            }
            (None, None, Entry::Own(k)) => Some(
                super::own_cover(*k, 0., 0.)
                    .w_full()
                    .h_auto()
                    .aspect_ratio(16. / 9.)
                    .into_any_element(),
            ),
            _ => None,
        };

        div()
            .id("shelf-card")
            .size_full()
            .flex()
            .flex_col()
            .overflow_y_scroll()
            .track_scroll(&self.card_scroll)
            .child(head)
            .child(
                div()
                    .flex_none()
                    .w_full()
                    .px(px(IN))
                    .pt(px(12.))
                    .children(picture),
            )
            .child(self.about(e, &t_, p, cx))
            .into_any_element()
    }

    /// Its name, what there is to say, and the button
    fn about(&self, e: &Entry, t_: &Told, p: &Palette, cx: &mut Context<Self>) -> AnyElement {
        let Shows { id, name, .. } = shows(e);
        let test = t_.app.is_some_and(|a| a.test);
        let people = match e {
            Entry::Own(Kind::Watch) => Some(t("Any number").into_owned()),
            Entry::Own(_) => Some("2+".to_owned()),
            _ => t_.app.map(|a| words::people(a.min_people, a.max_people)),
        };
        let chip = |d: gpui::Div| {
            d.flex_none()
                .h(px(24.))
                .px(px(8.))
                .rounded(px(7.))
                .bg(p.field)
                .text_size(px(13.))
                .line_height(px(18.))
                .font_weight(FontWeight::MEDIUM)
                .text_color(p.fg_secondary)
        };
        let chips = hrow()
            .w_full()
            .flex_wrap()
            .gap(px(6.))
            .children(people.map(|n| {
                chip(hrow().gap(px(5.)))
                    .child(crate::ui::kit::icon("users", 14., p.fg_secondary))
                    .child(says_one(n))
            }))
            .children(
                t_.tags
                    .iter()
                    .map(|w| chip(div().flex().items_center()).child(says_one(w.clone()))),
            );

        let text = t_.text.trim().to_owned();
        let description = (!text.is_empty()).then(|| {
            let body = div()
                .relative()
                .w_full()
                .overflow_hidden()
                .text_size(px(15.))
                .line_height(px(LINE))
                .text_color(p.fg_primary);
            // laid out once whole and unseen: only that says how tall it is
            let me = cx.weak_entity();
            let whole = div()
                .absolute()
                .top_0()
                .left_0()
                .w_full()
                .invisible()
                .on_children_prepainted(move |bounds, window, cx| {
                    let tall = bounds.iter().map(|b| f32::from(b.size.height)).sum::<f32>();
                    let me = me.clone();
                    window.defer(cx, move |_, cx| {
                        let _ = me.update(cx, |this, cx| {
                            if this.folds != folds(tall) {
                                this.folds = folds(tall);
                                cx.notify();
                            }
                        });
                    });
                })
                .child(div().w_full().child(auto_wrap(&text)));
            let seen = match self.unfolded {
                true => div().w_full().child(auto_wrap(&text)),
                // an ellipsis is only right where the text runs left to right
                false if has_rtl(&text) || text.contains('\n') => div()
                    .w_full()
                    .max_h(px(LINE * LINES as f32))
                    .overflow_hidden()
                    .child(auto_wrap(&text)),
                false => div().w_full().line_clamp(LINES).child(auto_wrap(&text)),
            };
            v_flex()
                .w_full()
                .gap(px(4.))
                .child(body.child(seen).child(whole))
                .when(self.folds, |d| {
                    let word = if self.unfolded {
                        t("Show less")
                    } else {
                        t("Show more")
                    };
                    d.child(
                        hrow().child(
                            self.link_words("shelf-unfold", word.into_owned(), p)
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.unfolded = !this.unfolded;
                                    cx.notify();
                                })),
                        ),
                    )
                })
        });

        let playing = self.players(&id, cx);
        // the second way in, for its owner and testers alone
        let trial = t_.app.filter(|a| a.can_test && t_.ad.is_none()).map(|_| {
            let word = if self.test_open(&id, cx) {
                t("Join test version")
            } else {
                t("Start test version")
            };
            let off = !self.may_start(&id, cx);
            big_button("shelf-start-test", word.into_owned(), false)
                .w_full()
                .text_color(p.fg_primary)
                .hover(|d| d.bg(crate::ui::frame::tok::nav_hover()))
                .when(self.busy || off, |d| d.opacity(0.6))
                .when(!off, |d| {
                    d.on_click(cx.listener(|this, _, window, cx| this.press(true, window, cx)))
                })
        });
        let button = match t_.ad.map(|a| &a.what) {
            Some(RoomAppAdKind::Outside(o)) => {
                let (ad, url, name) = (
                    id.trim_start_matches("ad-").to_owned(),
                    o.url.clone(),
                    o.name.clone(),
                );
                big_button("shelf-start", words::view_on(&o.shop, &o.host), true)
                    .w_full()
                    .on_click(cx.listener(move |_, _, window, cx| {
                        let Ok(to) = url::Url::parse(&url) else {
                            return;
                        };
                        let (me, ad) = (cx.weak_entity(), ad.clone());
                        // where it goes stands there before anything opens
                        crate::ui::link_open::open_link_warning_then(
                            to,
                            &name,
                            window,
                            cx,
                            move |cx| {
                                let _ = me.update(cx, |this, cx| {
                                    this.count(&ad, RoomAppAdSeen::Pressed, cx)
                                });
                            },
                        );
                        window.refresh();
                    }))
            }
            _ => {
                let word = if playing > 0 { t("Join") } else { t("Start") };
                let off = !self.may_start(&id, cx);
                big_button("shelf-start", word.into_owned(), true)
                    .w_full()
                    .when(self.busy || off, |d| d.opacity(0.6))
                    .when(!off, |d| {
                        d.on_click(cx.listener(|this, _, window, cx| this.press(false, window, cx)))
                    })
            }
        };

        let small = |text: String| {
            div()
                .w_full()
                .text_size(px(13.))
                .line_height(px(18.))
                .text_color(p.fg_secondary)
                .child(says(text))
        };
        let line = |sign: &'static str, text: String| {
            hrow()
                .w_full()
                .gap(px(8.))
                .items_start()
                .child(
                    div()
                        .flex_none()
                        .pt(px(1.))
                        .child(crate::ui::kit::icon(sign, 16., p.fg_muted)),
                )
                .child(div().flex_1().min_w_0().child(small(text)))
        };
        let mut below = v_flex().w_full().gap(px(6.));
        if t_.app.is_some_and(|a| a.purchases) {
            below = below.child(line(
                "shopping-bag",
                t("There is something to buy in it").into_owned(),
            ));
        }
        if let Some(age) = age_word(t_.age) {
            below = below.child(line("info", age));
        }
        if t_.app.is_some() {
            below = below.child(line(
                "cloud",
                t("Runs on the developer's server").into_owned(),
            ));
        }
        if let Some(ad) = t_.ad {
            below = below
                .child(line(
                    "megaphone",
                    words::paid_by(&ad.advertiser, ad.payer.as_deref()),
                ))
                .child(
                    hrow().child(
                        self.link_words("shelf-why", t("Why do I see this?").into_owned(), p)
                            .text_size(px(13.))
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.why = !this.why;
                                cx.notify();
                            })),
                    ),
                );
            if self.why {
                below = below.child(small(words::why_shown()));
            }
        }

        v_flex()
            .flex_none()
            .w_full()
            .p(px(IN))
            .gap(px(12.))
            .child(
                v_flex()
                    .w_full()
                    .gap(px(2.))
                    .child(
                        div()
                            .w_full()
                            .text_size(px(20.))
                            .line_height(px(26.))
                            .font_weight(FontWeight::BOLD)
                            .text_color(p.fg_primary)
                            .child(name_one(name)),
                    )
                    .children(t_.app.filter(|a| !a.developer.is_empty()).map(|a| {
                        hrow()
                            .w_full()
                            .gap(px(10.))
                            .child(
                                div()
                                    .min_w_0()
                                    .text_size(px(13.))
                                    .line_height(px(18.))
                                    .text_color(p.fg_secondary)
                                    .child(says(made_by(&a.developer))),
                            )
                            .when(test, |d| d.child(super::test_mark(p)))
                    }))
                    .when(playing > 0, |d| {
                        d.child(small(t_args(
                            "{0} playing now",
                            &[("0", (playing as i64).into())],
                        )))
                    }),
            )
            .child(chips)
            .children(description)
            .children(self.error.clone().map(|e| {
                div()
                    .w_full()
                    .text_size(px(14.))
                    .line_height(px(20.))
                    .text_color(crate::ui::frame::tok::danger())
                    .child(says(e))
            }))
            .child(v_flex().w_full().gap(px(8.)).child(button).children(trial))
            .child(below)
            .into_any_element()
    }

    fn link_words(&self, id: &'static str, text: String, p: &Palette) -> gpui::Stateful<gpui::Div> {
        div()
            .id(id)
            .role(gpui::Role::Button)
            .cursor_pointer()
            .text_size(px(14.))
            .line_height(px(20.))
            .font_weight(FontWeight::MEDIUM)
            .text_color(p.link)
            .hover(|d| d.underline())
            .child(says_line(text))
    }

    /// One of ours has no address, and an ad for something elsewhere neither
    fn link_button(&self, t_: &Told, ink: Hsla) -> Option<AnyElement> {
        let link = menus::href(&format!("/activities/{}", t_.app?.app_id));
        Some(
            on_band("shelf-card-link", "link", t("Copy link").into_owned(), ink)
                .on_click(move |_, _, cx| {
                    menus::copy(cx, link.clone());
                    crate::ui::kit::snackbar::notify(t("Link copied").into_owned(), cx);
                })
                .into_any_element(),
        )
    }

    fn more_button(
        &self,
        e: &Entry,
        t_: &Told,
        ink: Hsla,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let id = e.id().map(str::to_owned);
        let ad = t_.ad.map(|a| a.id.clone());
        let bot = t_.app.map(|a| a.app_id.clone());
        let name = shows(e).name;
        let me = cx.weak_entity();
        Some(
            on_band("shelf-card-more", "dots-three", t("More").into_owned(), ink)
                .on_click(cx.listener(move |this, _, window, cx| {
                    let (id, ad, bot, name, me) = (
                        id.clone(),
                        ad.clone(),
                        bot.clone(),
                        name.clone(),
                        me.clone(),
                    );
                    // read here: the menu is built while the shelf is still held
                    let (state, hidden) = (
                        this.state.clone(),
                        id.as_ref().is_some_and(|id| this.local.hidden.contains(id)),
                    );
                    let build = move |_: &mut Window, _: &mut App| {
                        let mut rows = vec![];
                        if let Some(bot) = bot.clone() {
                            let st = state.clone();
                            rows.push(
                                Item::new("shelf-profile", t("Profile").into_owned())
                                    .icon("user")
                                    .on(move |window, cx| {
                                        menus::hooks::open(
                                            menus::hooks::Dialog::UserProfile {
                                                user: bot.clone(),
                                                server: None,
                                            },
                                            window,
                                            cx,
                                            &st,
                                        )
                                    })
                                    .into(),
                            );
                        }
                        if let Some(ad) = ad.clone() {
                            let me = me.clone();
                            rows.push(
                                Item::new("shelf-hide-ad", t("Hide this ad").into_owned())
                                    .icon("eye-slash")
                                    .on(move |window, cx| {
                                        let _ = me.update(cx, |this, cx| {
                                            local::hide_ad(this.state.read(cx), &ad);
                                            this.again(window, cx);
                                        });
                                    })
                                    .into(),
                            );
                        } else if let Some(id) = id.clone() {
                            let me = me.clone();
                            let (word, sign) = if hidden {
                                (t("Show in the list again"), "eye")
                            } else {
                                (t("Hide from the list"), "eye-slash")
                            };
                            rows.push(
                                Item::new("shelf-hide", word.into_owned())
                                    .icon(sign)
                                    .on(move |window, cx| {
                                        let _ = me.update(cx, |this, cx| {
                                            local::hide(this.state.read(cx), &id, !hidden);
                                            this.again(window, cx);
                                        });
                                    })
                                    .into(),
                            );
                        }
                        // one of ours is not reported to ourselves
                        if ad.is_some() || bot.is_some() {
                            let (kind, id) = match (&ad, &bot) {
                                (Some(ad), _) => ("RoomAppAd", ad.clone()),
                                (None, bot) => ("Application", bot.clone().unwrap_or_default()),
                            };
                            let (st, name) = (state.clone(), name.clone());
                            rows.push(
                                Item::new("shelf-report", t("Report").into_owned())
                                    .icon("flag")
                                    .destructive()
                                    .on(move |window, cx| {
                                        let target = ReportTarget {
                                            kind: kind.into(),
                                            id: id.clone(),
                                            label: Some(name.clone()),
                                            ..Default::default()
                                        };
                                        open_report_content(window, cx, &st, target);
                                        window.refresh();
                                    })
                                    .into(),
                            );
                        }
                        Menu::new(rows)
                    };
                    menus::open_at(
                        menus::pointer(window),
                        Some(&this.state.clone()),
                        std::rc::Rc::new(build),
                        window,
                        cx,
                    );
                }))
                .into_any_element(),
        )
    }

    /// After something was hidden or shown again: what is kept is read anew,
    /// and the list stands where it was
    fn again(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.local = local::load(self.state.read(cx));
        self.turn_to(Page::All, window, cx);
    }
}

/// A sign on the band: no disc behind it
fn on_band(
    id: &'static str,
    sign: &'static str,
    label: String,
    ink: Hsla,
) -> gpui::Stateful<gpui::Div> {
    div()
        .id(id)
        .role(gpui::Role::Button)
        .aria_label(label.clone())
        .flex_none()
        .size(px(32.))
        .flex()
        .items_center()
        .justify_center()
        .cursor_pointer()
        .opacity(0.86)
        .hover(|d| d.opacity(1.))
        .child(crate::ui::kit::icon(sign, 22., ink))
        .tooltip(crate::ui::kit::tooltip::tooltip(label))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn a_colour_and_what_reads_on_it() {
        assert_eq!(rgb("#dc6b07"), Some([0xdc, 0x6b, 0x07]));
        for bad in ["dc6b07", "#dc6b0", "#gg0000", "", "#dc6b07aa", "#éé00"] {
            assert_eq!(rgb(bad), None, "{bad}");
        }
        let light = |c| on_colour(c) == gpui::white();
        assert!(light([0x3b, 0x2a, 0x6f]) && light([0, 0, 0]) && light([0x90, 0x10, 0x10]));
        assert!(
            !light([255, 255, 255]) && !light([0x7e, 0xa4, 0xac]) && !light([0xdc, 0x9b, 0x07])
        );
    }

    #[test]
    fn an_ad_tells_its_own_story() {
        let ad: RoomAppAd = serde_json::from_value(json!({"_id": "1", "kind": "outside", "advertiser": "Example", "name": "Owls", "line": "Short.", "text": "",
            "tags": ["strategy", "hologram"], "age": "16", "preview": {"_id": "p", "metadata": {"type": "Video"}}}))
        .unwrap();
        let e = Entry::Ad(Box::new(ad));
        let t_ = told(&e);
        assert_eq!(
            (t_.text.as_str(), t_.tags.len(), t_.age),
            ("Short.", 1, RoomAppAge::Sixteen)
        );
        assert!(is_video(t_.preview.unwrap()) && t_.app.is_none());
        assert!(
            !is_video(&json!({"_id": "p", "metadata": {"type": "Image"}}))
                && !is_video(&json!("p"))
        );
        assert_eq!(age_word(RoomAppAge::All), None);
    }
}
