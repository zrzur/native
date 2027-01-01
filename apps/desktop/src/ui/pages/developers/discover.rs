//! (lane devportal) The bot's Discover tab: the web's
//! `settings/shared/Discoverable.tsx` for a `Bot` (`kind = "bots"`), from
//! the server form in `settings/server/discovery.rs`. Submit the bot to
//! Discover, edit how it is listed, preview the card, take it off at any
//! time (`/bots/:id/discover`). Only public bots can be listed.

#[allow(unused_imports)]
use crate::ui::kit::select::{SelectItem, SelectMenu}; // (lane controls) the app's one select
use gpui::{
    AppContext, Context, Entity, FontWeight, Hsla, InteractiveElement, IntoElement, ParentElement,
    Render, SharedString, StatefulInteractiveElement, Styled, StyledImage, Window, div,
    prelude::FluentBuilder, px,
};
use gpui_component::{
    Icon,
    input::{Input, InputEvent, InputState},
    v_flex,
};
use gpui_kit_assets::IconName as L;
use serde_json::{Value, json};
use zrzur_core::routes_ui::Op;
use zrzur_i18n::{t, t_args}; // (lane infra) the core picks the verb

use crate::state::AppState;
use crate::ui::discover::{BOT_CATEGORIES, category_label, language_label};
use crate::ui::home_kit::{self as kit, js};
use crate::ui::settings::parts::{self, hrow, text};
use crate::ui::settings::server::layout::{SaveBar, box_bg, error_text, start, success};
// K34 listing requirements, shared with the server's Discovery page
use crate::ui::colors;
use crate::ui::discover_listing as listing;

const MAX_TAGS: usize = 5;
/// Languages offered for listings (`LANGUAGES`)
const LANGUAGES: [&str; 18] = [
    "ar", "en", "fr", "de", "es", "tr", "fa", "ku", "ur", "ru", "pt", "it", "nl", "id", "hi", "zh",
    "ja", "ko",
];

/// `statusKind(status)`
fn status_kind(status: &Value) -> &'static str {
    match status {
        Value::String(s) if s == "Pending" => "pending",
        Value::String(s) if s == "UnderReview" => "review",
        Value::Object(m) if m.contains_key("Approved") => "approved",
        Value::Object(m) if m.contains_key("Denied") => "denied",
        _ => "removed",
    }
}

/// `statusReason(status)`
fn status_reason(status: &Value) -> Option<String> {
    status
        .as_object()
        .and_then(|m| m.values().next())
        .and_then(Value::as_str)
        .map(str::to_owned)
}

enum Load {
    Loading,
    Failed(String),
    /// `None`: never submitted
    Ready(Option<Value>),
}

pub struct DiscoverTab {
    state: Entity<AppState>,
    bot_id: String,
    /// the bot as `GET /bots/@me` lists it (`public`, `discoverable`), its user
    bot: Value,
    user: Value,
    /// the bot's profile: description and banner for the preview
    profile: Option<Value>,
    /// it could not be read: banner and description are unknown, not missing
    profile_failed: bool,
    request: Load,
    category: Option<String>,
    language: Option<String>,
    tags: Vec<String>,
    public_page: bool,
    tag_input: Entity<InputState>,
    busy: bool,
    error: Option<String>,
    confirm_remove: bool,
    saved: bool,
}

impl DiscoverTab {
    pub fn new(
        state: Entity<AppState>,
        bot_id: String,
        bot: Value,
        user: Value,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let tag_input =
            cx.new(|cx| InputState::new(window, cx).placeholder(t("Add a tag").into_owned()));
        cx.subscribe_in(
            &tag_input,
            window,
            |this: &mut Self, input, ev: &InputEvent, window, cx| match ev {
                InputEvent::PressEnter { .. } => {
                    let v = input.read(cx).value().to_string();
                    this.add_tag(&v, window, cx);
                }
                InputEvent::Change => {
                    let v = input.read(cx).value().to_string();
                    if v.ends_with(|c: char| c == ',' || c.is_whitespace()) {
                        this.add_tag(&v, window, cx);
                    }
                }
                InputEvent::Blur => {
                    let v = input.read(cx).value().to_string();
                    if !v.is_empty() {
                        this.add_tag(&v, window, cx);
                    }
                }
                _ => {}
            },
        )
        .detach();
        cx.observe(&state, |_, _, cx| cx.notify()).detach();
        // debug: `discover-category <id>`, `discover-tag <tag>`, `discover-language <code>`,
        // `discover-submit`, `discover-save`, `discover-withdraw`
        cx.subscribe_in(
            &state,
            window,
            |this, _, ev: &crate::state::StateEvent, window, cx| {
                if let crate::state::StateEvent::Dev(cmd) = ev {
                    let arg = cmd.arg.trim().to_owned();
                    match cmd.name.as_str() {
                        "discover-category" => this.pick_category(arg, cx),
                        "discover-tag" => this.add_tag(&arg, window, cx),
                        "discover-language" => {
                            this.language = (!arg.is_empty()).then_some(arg);
                            cx.notify();
                        }
                        "discover-submit" => this.submit(cx),
                        "discover-save" => this.save(cx),
                        "discover-withdraw" => this.withdraw(cx),
                        _ => {}
                    }
                }
            },
        )
        .detach();
        let mut this = Self {
            state,
            bot_id,
            bot,
            user,
            profile: None,
            profile_failed: false,
            request: Load::Loading,
            category: None,
            language: None,
            tags: vec![],
            public_page: false,
            tag_input,
            busy: false,
            error: None,
            confirm_remove: false,
            saved: false,
        };
        this.fetch(cx);
        this.load_profile(cx);
        // the Promote block needs to know whether billing is on
        crate::ui::modals::plus::ensure(&this.state, cx);
        this
    }

    /// `profile`: `user.fetchProfile()`
    fn load_profile(&mut self, cx: &mut Context<Self>) {
        let id = self.bot_id.clone();
        kit::load(
            &self.state,
            cx,
            move |api| async move { api.profile_json(&id).await },
            |this: &mut Self, r, cx| {
                match r {
                    Ok(v) => {
                        this.profile = Some(v);
                        this.profile_failed = false;
                    }
                    Err(_) => this.profile_failed = this.profile.is_none(),
                }
                cx.notify();
            },
        );
    }

    /// The bot changed on another tab, or this one opens again: the picture,
    /// name and answer of the server now; details being edited stay.
    pub fn refresh(&mut self, bot: Value, user: Value, cx: &mut Context<Self>) {
        self.bot = bot;
        self.user = user;
        self.load_profile(cx);
        if !self.busy && !self.has_unsaved() {
            self.fetch(cx);
        }
        cx.notify();
    }

    pub fn has_unsaved(&self) -> bool {
        matches!(self.request, Load::Ready(_)) && self.dirty()
    }

    fn fetch(&mut self, cx: &mut Context<Self>) {
        let bot = self.bot_id.clone();
        kit::load(
            &self.state,
            cx,
            move |api| async move {
                match api.bot_listing(&bot, Op::Read, None).await {
                    Ok(v) => Ok(Some(v)),
                    Err(e)
                        if e.kind().as_deref() == Some("NotFound")
                            || matches!(e, zrzur_core::ApiError::Status { status: 404, .. }) =>
                    {
                        Ok(None)
                    }
                    Err(e) => Err(e),
                }
            },
            |this: &mut Self, r, cx| {
                match r {
                    Ok(v) => this.take(v),
                    // a failed refresh keeps what is shown
                    Err(_) if matches!(this.request, Load::Ready(_)) => {}
                    Err(e) => this.request = Load::Failed(e),
                }
                cx.notify();
            },
        );
    }

    /// The form follows the stored request whenever it changes.
    fn take(&mut self, v: Option<Value>) {
        let s = |k: &str| {
            v.as_ref()
                .and_then(|v| v.get(k))
                .and_then(Value::as_str)
                .map(str::to_owned)
        };
        self.category = s("category");
        self.language = s("language");
        self.tags = v
            .as_ref()
            .and_then(|v| v.get("tags"))
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
            .filter_map(|x| x.as_str().map(str::to_owned))
            .collect();
        self.public_page = v
            .as_ref()
            .and_then(|v| v.get("public_page"))
            .and_then(Value::as_bool)
            .unwrap_or(false);
        self.confirm_remove = false;
        self.request = Load::Ready(v);
    }

    fn stored(&self) -> Option<&Value> {
        match &self.request {
            Load::Ready(v) => v.as_ref(),
            _ => None,
        }
    }

    fn state_kind(&self) -> &'static str {
        listing::preview_kind(
            self.stored()
                .and_then(|v| v.get("status"))
                .map(status_kind)
                .unwrap_or("none"),
        )
    }

    fn dirty(&self) -> bool {
        let v = self.stored();
        let s = |k: &str| {
            v.and_then(|v| v.get(k))
                .and_then(Value::as_str)
                .map(str::to_owned)
        };
        let tags: Vec<String> = v
            .and_then(|v| v.get("tags"))
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
            .filter_map(|x| x.as_str().map(str::to_owned))
            .collect();
        let public = v
            .and_then(|v| v.get("public_page"))
            .and_then(Value::as_bool)
            .unwrap_or(false);
        let _ = public;
        s("category") != self.category || s("language") != self.language || tags != self.tags
    }

    fn pick_category(&mut self, id: String, cx: &mut Context<Self>) {
        self.category = if self.category.as_deref() == Some(id.as_str()) {
            None
        } else {
            Some(id)
        };
        cx.notify();
    }

    /// `addTag(raw)`
    fn add_tag(&mut self, raw: &str, window: &mut Window, cx: &mut Context<Self>) {
        let tag = raw
            .trim()
            .trim_end_matches(',')
            .trim()
            .trim_start_matches('#')
            .to_lowercase();
        self.tag_input
            .update(cx, |i, cx| i.set_value(String::new(), window, cx));
        if tag.is_empty() || self.tags.contains(&tag) || self.tags.len() >= MAX_TAGS {
            return;
        }
        let n = tag.chars().count();
        if !(2..=24).contains(&n)
            || !tag
                .chars()
                .all(|c| c.is_alphanumeric() || c == '_' || c == '-')
        {
            self.error = Some(t("Tags use 2–24 letters, numbers, - or _.").into_owned());
            cx.notify();
            return;
        }
        self.error = None;
        self.tags.push(tag);
        cx.notify();
    }

    fn body(&self) -> Value {
        json!({
            "tags": self.tags,
            "category": self.category.clone().unwrap_or_default(),
            "language": self.language.clone().unwrap_or_default(),
        })
    }

    /// `run(action)`: an answer is the new request; none means ask again.
    fn run(&mut self, method: Op, body: Option<Value>, cx: &mut Context<Self>) {
        if self.busy {
            return;
        }
        self.busy = true;
        self.error = None;
        self.saved = false;
        cx.notify();
        let bot = self.bot_id.clone();
        let withdraw = method == Op::Withdraw;
        kit::load(
            &self.state,
            cx,
            // the API error itself comes back, so the K34 refusal is told
            // in plain words (`listingRefusal`)
            move |api| async move { Ok(api.bot_listing(&bot, method, body).await) },
            move |this: &mut Self, r: Result<Result<Value, zrzur_core::ApiError>, String>, cx| {
                this.busy = false;
                let r = r.and_then(|inner| {
                    inner.map_err(|e| {
                        if listing::listing_refused(&e) {
                            listing::refusal_text()
                        } else {
                            crate::ui::modals::error_message(&e)
                        }
                    })
                });
                match r {
                    Ok(_) if withdraw => this.take(None),
                    Ok(v) if v.is_object() => {
                        this.take(Some(v));
                        this.saved = true;
                    }
                    Ok(_) => this.fetch(cx),
                    Err(e) => this.error = Some(e),
                }
                cx.notify();
            },
        );
    }

    fn submit(&mut self, cx: &mut Context<Self>) {
        let body = self.body();
        self.run(Op::Replace, Some(body), cx);
    }

    fn save(&mut self, cx: &mut Context<Self>) {
        let body = self.body();
        self.run(Op::Change, Some(body), cx);
    }

    fn withdraw(&mut self, cx: &mut Context<Self>) {
        if !self.confirm_remove {
            self.confirm_remove = true;
            cx.notify();
            return;
        }
        self.run(Op::Withdraw, None, cx);
    }

    fn reset(&mut self, cx: &mut Context<Self>) {
        let v = self.stored().cloned();
        let confirm = self.confirm_remove;
        self.take(v);
        self.confirm_remove = confirm;
        self.error = None;
        cx.notify();
    }
}

/// `Banner`: a calm box; only the bare icon (in a 38px slot) carries the tone.
fn banner(
    p: &crate::theme::Palette,
    icon: L,
    tone: Hsla,
    title: String,
    line: String,
    reason: Option<String>,
) -> gpui::Div {
    hrow()
        .w_full()
        .items_center()
        .gap(px(14.))
        .py(px(12.))
        .pl(px(12.))
        .pr(px(16.))
        .rounded(px(crate::ui::kit::shape::card()))
        .border_1()
        .border_color(parts::card_border())
        .bg(box_bg())
        .child(
            div()
                .flex_none()
                .size(px(38.))
                // bare icon in the tone, no tile (Maher 2026-12-15)
                .flex()
                .items_center()
                .justify_center()
                .child(Icon::new(icon).size(px(20.)).text_color(tone)),
        )
        .child(
            v_flex()
                .flex_1()
                .min_w_0()
                .gap(px(2.))
                .child(start(text(
                    kit::says(title),
                    14.,
                    20.,
                    FontWeight::SEMIBOLD,
                    p.fg_primary,
                )))
                .child(start(
                    div()
                        .min_w_0()
                        .text_size(px(13.))
                        .line_height(px(18.))
                        .text_color(p.fg_muted)
                        .child(super::para(line.into())),
                ))
                .when_some(reason, |d, r| {
                    d.child(start(text(
                        t_args("Reason: {0}", &[("0", r.into())]),
                        13.,
                        18.,
                        FontWeight::SEMIBOLD,
                        p.fg_primary,
                    )))
                }),
        )
}

/// A big action button (`PrimaryButton data-size="large"`).
fn action(
    p: &crate::theme::Palette,
    id: &'static str,
    label: String,
    icon: Option<L>,
    tone: &str,
    disabled: bool,
) -> gpui::Stateful<gpui::Div> {
    let (bg, fg, hover) = match tone {
        "danger" => (p.danger, gpui::white(), p.danger.opacity(0.9)),
        "secondary" => (p.field, p.fg_primary, p.card_hover),
        _ => (p.accent, gpui::white(), p.accent_hover),
    };
    hrow()
        .id(id)
        .flex_none()
        .h(px(44.))
        .px(px(20.))
        .gap(px(8.))
        .items_center()
        .rounded(px(12.))
        .bg(bg)
        .text_color(fg)
        .text_size(px(14.))
        .font_weight(FontWeight::BOLD)
        .when(tone == "secondary", |d| {
            d.border_1().border_color(parts::border_subtle())
        })
        .when(disabled, |d| d.opacity(0.5))
        .when(!disabled, |d| {
            d.cursor_pointer().hover(move |d| d.bg(hover))
        })
        .when_some(icon, |d, i| d.child(Icon::new(i).size(px(16.))))
        .child(label)
}

impl Render for DiscoverTab {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let p = colors(cx);
        let s = self.state.read(cx);
        let _ = s;
        let page = cx.entity();
        let kind = self.state_kind();
        let mut base = v_flex().w_full().gap(px(16.));

        match &self.request {
            Load::Loading => {
                base = base.child(start(text(
                    t("Loading…").into_owned(),
                    14.,
                    20.,
                    FontWeight::NORMAL,
                    p.fg_muted,
                )));
            }
            Load::Failed(e) => {
                base = base.child(banner(
                    &p,
                    L::CircleAlert,
                    p.danger,
                    t("Can't get discover request status right now").into_owned(),
                    e.clone(),
                    None,
                ));
                let this = cx.entity().downgrade();
                base = base.child(
                    hrow().child(
                        parts::button(
                            &p,
                            "discover-retry",
                            t("Try again").into_owned(),
                            parts::Variant::Tonal,
                        )
                        .on_click(move |_, _, cx| {
                            let _ = this.update(cx, |v, cx| {
                                v.request = Load::Loading;
                                v.fetch(cx);
                                v.load_profile(cx);
                                cx.notify();
                            });
                        }),
                    ),
                );
            }
            Load::Ready(stored) => {
                let reason = stored
                    .as_ref()
                    .and_then(|v| v.get("status"))
                    .and_then(status_reason);
                let status = match kind {
                    "none" => banner(
                        &p,
                        L::Compass,
                        p.fg_secondary,
                        t("Your bot isn't on Discover").into_owned(),
                        t("Let people find your bot and add it to their servers. A moderator reviews every request, and you can take it off at any time.").into_owned(),
                        None,
                    ),
                    "pending" | "review" => banner(
                        &p,
                        L::Hourglass,
                        p.accent_text,
                        t("Your bot is under review").into_owned(),
                        t("You can still change the details below while you wait.").into_owned(),
                        None,
                    ),
                    "approved" => banner(
                        &p,
                        L::CircleCheck,
                        success(),
                        t("This bot is listed on Discover").into_owned(),
                        t("Changes to the details below show up right away. You can remove it at any time.").into_owned(),
                        reason,
                    ),
                    "denied" => banner(
                        &p,
                        L::Ban,
                        p.accent,
                        t("Your discover request has been denied").into_owned(),
                        t("You can request again below").into_owned(),
                        reason,
                    ),
                    _ => banner(
                        &p,
                        L::Ban,
                        p.danger,
                        t("Your discover request has been removed").into_owned(),
                        t("Contact support for more information.").into_owned(),
                        reason,
                    ),
                };
                base = base.child(status);
                // `notPublic`: only public bots can be listed
                if !self.public() {
                    base = base.child(banner(
                        &p,
                        L::TriangleAlert,
                        p.warning,
                        t("Make your bot public first").into_owned(),
                        t("Only public bots can be listed, so others can add them to their servers.").into_owned(),
                        None,
                    ));
                }
                if kind != "removed" {
                    base = base.child(self.columns(&p, kind, cx));
                }
            }
        }
        // `PromoteCta`: the way into paid promotion once the listing is approved
        let listed = self
            .bot
            .get("discoverable")
            .and_then(Value::as_bool)
            .unwrap_or(false);
        if crate::ui::modals::plus::billing_available(cx) && listed {
            let st = self.state.clone();
            let target = crate::ui::modals::promote::PromoteTarget {
                bot: true,
                id: self.bot_id.clone(),
                name: js(&self.user, "display_name")
                    .or_else(|| js(&self.user, "username"))
                    .unwrap_or(&self.bot_id)
                    .to_owned(),
                icon: Some(self.avatar_url(cx)),
            };
            base = base.child(crate::ui::pages::promote_cta(move |window, cx| {
                crate::ui::modals::promote::open_promote(window, cx, &st, target.clone());
            }));
        }
        let in_bar =
            kind != "none" && kind != "denied" && matches!(self.request, Load::Ready(Some(_)));
        let (pr, ps) = (page.clone(), page.clone());
        let bar = in_bar
            .then(|| {
                SaveBar::new(self.dirty())
                    .saving(self.busy)
                    .error(self.error.clone())
                    .render(
                        &p,
                        "discover",
                        move |_, cx| pr.update(cx, |this, cx| this.reset(cx)),
                        move |_, cx| ps.update(cx, |this, cx| this.save(cx)),
                    )
            })
            .flatten();
        // `Heading`: the compass and "Discover"
        let heading = hrow()
            .items_center()
            .gap(px(8.))
            .child(kit::icon("compass", 18., p.fg_secondary))
            .child(text(
                t("Discover").into_owned(),
                16.,
                22.,
                FontWeight::SEMIBOLD,
                p.fg_primary,
            ));
        v_flex()
            .w_full()
            .gap(px(16.))
            .child(heading)
            .child(base)
            .children(bar)
    }
}

impl DiscoverTab {
    /// The form and the card preview, side by side (`Columns`).
    fn columns(&self, p: &crate::theme::Palette, kind: &str, cx: &mut Context<Self>) -> gpui::Div {
        let page = cx.entity();
        let busy = self.busy;
        // K34: avatar, profile banner and profile description before Discover
        // lists it (the same profile the preview card shows)
        let have = [
            self.user.get("avatar").is_some_and(|a| !a.is_null()),
            self.profile
                .as_ref()
                .and_then(|v| v.get("background"))
                .is_some_and(|b| !b.is_null())
                || self.profile_failed,
            self.profile
                .as_ref()
                .and_then(|v| js(v, "content"))
                .is_some_and(|d| !d.trim().is_empty())
                || self.profile_failed,
        ];
        let have = listing::preview_have(have);
        let complete = have.iter().all(|h| *h);
        let label = |s: String| text(s, 12., 16., FontWeight::SEMIBOLD, p.fg_secondary);
        let hint = |s: String| {
            start(
                div()
                    .min_w_0()
                    .text_size(px(13.))
                    .line_height(px(18.))
                    .text_color(p.fg_muted)
                    .child(super::para(s)),
            )
        };

        // category
        let mut options = hrow().w_full().flex_wrap().gap(px(8.)).mt(px(4.));
        for (id, icon_name) in BOT_CATEGORIES {
            let active = self.category.as_deref() == Some(*id);
            let pg = page.clone();
            let border = parts::field_border_hover();
            let hover_fg = p.fg_primary;
            options = options.child(
                hrow()
                    .id(SharedString::from(format!("discover-cat-{id}")))
                    .flex_none()
                    .h(px(40.))
                    .pl(px(13.))
                    .pr(px(16.))
                    .gap(px(8.))
                    .items_center()
                    .rounded(px(12.))
                    .border_1()
                    .border_color(if active {
                        gpui::transparent_black()
                    } else {
                        parts::border_subtle()
                    })
                    .bg(if active { p.accent } else { p.bg_input })
                    .text_color(if active {
                        gpui::white()
                    } else {
                        p.fg_secondary
                    })
                    .text_size(px(14.))
                    .font_weight(FontWeight::SEMIBOLD)
                    .whitespace_nowrap()
                    .cursor_pointer()
                    .when(!active, |d| {
                        d.hover(move |d| d.border_color(border).text_color(hover_fg))
                    })
                    .on_click(move |_, _, cx| {
                        pg.update(cx, |this, cx| this.pick_category(id.to_string(), cx))
                    })
                    .child(kit::icon(
                        icon_name,
                        17.,
                        if active {
                            gpui::white()
                        } else {
                            p.fg_secondary
                        },
                    ))
                    .child(category_label(id)),
            );
        }

        // language
        let current = self.language.clone();
        let shown = current
            .as_deref()
            .map(language_label)
            .unwrap_or_else(|| t("Not set").into_owned());
        let pl = page.clone();
        let language = parts::select(
            p,
            "discover-language",
            shown,
            300.,
            move |mut menu, _, _| {
                let p0 = pl.clone();
                menu = menu.item(
                    SelectItem::new(t("Not set").into_owned())
                        .checked(current.is_none())
                        .on_click(move |_, _, cx| {
                            p0.update(cx, |this, cx| {
                                this.language = None;
                                cx.notify();
                            })
                        }),
                );
                for code in LANGUAGES {
                    let pl = pl.clone();
                    menu = menu.item(
                        SelectItem::new(language_label(code))
                            .checked(current.as_deref() == Some(code))
                            .on_click(move |_, _, cx| {
                                pl.update(cx, |this, cx| {
                                    this.language = Some(code.to_owned());
                                    cx.notify();
                                })
                            }),
                    );
                }
                menu
            },
        );

        // tags
        let mut tag_box = hrow()
            .w_full()
            .flex_wrap()
            .items_center()
            .gap(px(6.))
            .min_h(px(44.))
            .py(px(6.))
            .px(px(8.))
            .rounded(px(12.))
            .border_1()
            .border_color(parts::field_border())
            .bg(p.field);
        for tag in self.tags.clone() {
            let pg = page.clone();
            let t2 = tag.clone();
            tag_box = tag_box.child(
                hrow()
                    .flex_none()
                    .items_center()
                    .gap(px(4.))
                    .h(px(28.))
                    .pl(px(10.))
                    .pr(px(4.))
                    .rounded(px(8.))
                    .bg(p.accent.opacity(0.18))
                    .text_size(px(13.))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(p.fg_primary)
                    // "#fps" stays "#fps" in right-to-left text
                    .child(format!("\u{2068}#{tag}\u{2069}"))
                    .child(
                        div()
                            .id(SharedString::from(format!("discover-untag-{tag}")))
                            .size(px(22.))
                            .rounded(px(6.))
                            .flex()
                            .items_center()
                            .justify_center()
                            .cursor_pointer()
                            .hover(|d| d.bg(gpui::black().opacity(0.2)))
                            .on_click(move |_, _, cx| {
                                pg.update(cx, |this, cx| {
                                    this.tags.retain(|x| x != &t2);
                                    cx.notify();
                                })
                            })
                            .child(Icon::new(L::X).size(px(12.))),
                    ),
            );
        }
        if self.tags.len() < MAX_TAGS {
            tag_box = tag_box.child(
                div()
                    .flex_1()
                    .min_w(px(120.))
                    .h(px(30.))
                    .text_size(px(14.))
                    .child(Input::new(&self.tag_input).appearance(false).w_full()),
            );
        }

        let note = |s: String| {
            hrow()
                .w_full()
                .items_start()
                .gap(px(8.))
                .child(
                    Icon::new(L::Info)
                        .size(px(16.))
                        .text_color(parts::icon_muted())
                        .mt(px(2.))
                        .flex_none(),
                )
                .child(start(
                    div()
                        .flex_1()
                        .min_w_0()
                        .text_size(px(13.))
                        .line_height(px(19.))
                        .text_color(p.fg_muted)
                        .child(super::para(s)),
                ))
        };

        // actions
        let mut actions = hrow().w_full().flex_wrap().items_center().gap(px(8.));
        if kind == "none" || kind == "denied" {
            let busy = busy || !self.public() || !complete;
            let pg = page.clone();
            let label = if kind == "denied" {
                t("Submit again")
            } else {
                t("Submit to Discover")
            };
            actions = actions.child(
                action(
                    p,
                    "discover-submit",
                    label.into_owned(),
                    Some(L::Send),
                    "primary",
                    busy,
                )
                .when(!busy, |d| {
                    d.on_click(move |_, _, cx| pg.update(cx, |this, cx| this.submit(cx)))
                }),
            );
            if !complete {
                actions = actions.child(listing::listing_submit_reason(p).min_w_0());
            }
        } else {
            if kind == "approved" {
                let id = self.bot_id.clone();
                let st = self.state.clone();
                actions = actions.child(
                    action(
                        p,
                        "discover-view",
                        t("View on Discover").into_owned(),
                        Some(L::Compass),
                        "secondary",
                        false,
                    )
                    .on_click(move |_, _, cx| {
                        // `navigate(/discover/bots/:id)`: the bot's own listing (lane gaps)
                        crate::ui::discover::open_bot_listing(&st, &id, cx);
                    }),
                );
            }
            let pg = page.clone();
            let label = if self.confirm_remove {
                t("Click again to confirm")
            } else if kind == "approved" {
                t("Remove from Discover")
            } else {
                t("Cancel request")
            };
            actions = actions.child(
                action(
                    p,
                    "discover-withdraw",
                    label.into_owned(),
                    None,
                    "danger",
                    busy,
                )
                .when(!busy, |d| {
                    d.on_click(move |_, _, cx| pg.update(cx, |this, cx| this.withdraw(cx)))
                }),
            );
        }
        if self.saved && !busy {
            actions = actions.child(
                hrow()
                    .gap(px(4.))
                    .items_center()
                    .text_size(px(13.))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(success())
                    .child(Icon::new(L::Check).size(px(14.)))
                    .child(t("Saved").into_owned()),
            );
        }

        let form = v_flex()
            .flex_grow(1.)
            .flex_basis(px(300.))
            .min_w_0()
            .gap(px(18.))
            .p(px(16.))
            .rounded(px(crate::ui::kit::shape::card()))
            .border_1()
            .border_color(parts::card_border())
            .bg(box_bg())
            .child(listing::listing_requirements(p, true, have, kind == "approved"))
            .child(
                v_flex()
                    .gap(px(6.))
                    .child(start(label(t("Category").into_owned())))
                    .child(hint(t("Where people browsing Discover will find it.").into_owned()))
                    .child(options),
            )
            .child(v_flex().gap(px(6.)).child(start(label(t("Main language").into_owned()))).child(language))
            .child(
                v_flex()
                    .gap(px(6.))
                    .child(
                        hrow()
                            .w_full()
                            .gap(px(8.))
                            .items_center()
                            .child(label(t("Tags").into_owned()))
                            .child(div().flex_1())
                            .child(text(format!("{}/{MAX_TAGS}", self.tags.len()), 12., 16., FontWeight::SEMIBOLD, p.fg_muted)),
                    )
                    .child(hint(t("Up to five words people might search for. Press Enter to add.").into_owned()))
                    .child(tag_box),
            )
            .child(note(t("Every listing gets its own public page on discover.zrzur.com. Anyone can open it without an account and search engines index it, with a preview image and the approximate member and online counts.").into_owned()))
            .child(note(t("The name, avatar, banner and description come from the bot's profile.").into_owned()))
            .when_some(self.error.clone(), |d, e| d.child(error_text(p, e)))
            .child(actions);

        let preview = v_flex()
            .flex_basis(px(274.))
            .flex_shrink(1.)
            .min_w_0()
            .gap(px(6.))
            .child(start(label(t("Preview").into_owned())))
            .child(hint(
                t("This is how it will look on Discover.").into_owned(),
            ))
            .child(self.card(p, cx));

        hrow()
            .w_full()
            .flex_wrap()
            .items_start()
            .gap(px(24.))
            .child(form)
            .child(preview)
    }

    fn public(&self) -> bool {
        self.bot
            .get("public")
            .and_then(Value::as_bool)
            .unwrap_or(false)
    }

    fn avatar_url(&self, cx: &gpui::App) -> String {
        self.user
            .get("avatar")
            .filter(|a| !a.is_null())
            .and_then(|a| kit::file_url_of(self.state.read(cx), a, "avatars"))
            .unwrap_or_else(|| crate::ui::avatar::default_avatar_for(&self.bot_id))
    }

    /// The listing card as Discover draws it (`ListingCard` for a bot):
    /// the art or banner, the round avatar in its ring, name and Bot label,
    /// category and language, description, tags and the server count.
    fn card(&self, p: &crate::theme::Palette, cx: &mut Context<Self>) -> gpui::Div {
        let rtl = crate::ui::is_rtl();
        let s = self.state.read(cx);
        let name = js(&self.user, "username").unwrap_or("").to_owned();
        let about = self
            .profile
            .as_ref()
            .and_then(|v| js(v, "content"))
            .map(str::trim)
            .unwrap_or("")
            .to_owned();
        let banner = self
            .profile
            .as_ref()
            .and_then(|v| v.get("background"))
            .filter(|b| !b.is_null())
            .and_then(|b| kit::file_url_of(s, b, "backgrounds"));
        let icon_url = self.avatar_url(cx);
        let picture = div()
            .relative()
            .h(px(100.))
            .flex_none()
            // (lane detailA) the band takes the card's top corners: GPUI clips square
            .rounded_t(px(crate::ui::kit::shape::card() - 1.))
            .bg(crate::ui::discover_art::sky(&self.bot_id))
            .child(crate::ui::discover_art::listing_art(
                true,
                self.category.as_deref(),
                &self.bot_id,
                0,
                0,
                crate::ui::kit::shape::card() - 1.,
                0.,
            ))
            .when_some(banner, |d, url| {
                d.child(
                    gpui::img(SharedString::from(url))
                        .absolute()
                        .inset_0()
                        .size_full()
                        .rounded_t(px(crate::ui::kit::shape::card() - 1.))
                        .object_fit(gpui::ObjectFit::Cover),
                )
            });
        let ring = div()
            .absolute()
            .top(px(70.))
            .when(!rtl, |d| d.left(px(8.)))
            .when(rtl, |d| d.right(px(8.)))
            .p(px(4.))
            .rounded(px(18.))
            .bg(box_bg())
            .child(crate::ui::avatar::avatar(Some(icon_url), 52., p, None));
        let mut meta = hrow()
            .gap(px(10.))
            .text_size(px(12.))
            .line_height(px(16.))
            .text_color(p.fg_muted);
        let mut has_meta = false;
        if let Some(c) = self
            .category
            .as_deref()
            .filter(|c| !category_label(c).is_empty())
        {
            let icon_name = BOT_CATEGORIES
                .iter()
                .find(|(id, _)| *id == c)
                .map(|(_, i)| *i)
                .unwrap_or("squares-four");
            meta = meta.child(
                hrow()
                    .gap(px(4.))
                    .items_center()
                    .child(kit::icon(icon_name, 14., p.fg_muted))
                    .child(category_label(c)),
            );
            has_meta = true;
        }
        if let Some(l) = &self.language {
            meta = meta.child(
                hrow()
                    .gap(px(4.))
                    .items_center()
                    .child(kit::icon("globe", 14., p.fg_muted))
                    .child(language_label(l)),
            );
            has_meta = true;
        }
        let mut tags = hrow().flex_wrap().gap(px(4.));
        for tag in self.tags.iter().take(5) {
            tags = tags.child(
                hrow()
                    .h(px(22.))
                    .px(px(8.))
                    .items_center()
                    .rounded(px(999.))
                    .bg(p.fg_primary.opacity(0.05))
                    .text_size(px(12.))
                    .text_color(p.fg_secondary)
                    .child(div().text_color(p.fg_muted).child("#"))
                    .child(tag.clone()),
            );
        }
        let count = crate::ui::tf(
            "{0, plural, =0 {Not in any servers yet} one {In # server} other {In # servers}}",
            &[kit::n(0)],
        );
        let featured = self
            .stored()
            .and_then(|v| v.get("featured"))
            .and_then(Value::as_bool)
            .unwrap_or(false);
        let body = v_flex()
            .flex_1()
            .gap(px(6.))
            .pt(px(38.))
            .px(px(12.))
            .pb(px(12.))
            .child(
                hrow()
                    .gap(px(6.))
                    .items_center()
                    .min_w_0()
                    .child(
                        kit::auto_dir(&name)
                            .min_w_0()
                            .truncate()
                            .text_size(px(15.))
                            .line_height(px(22.))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(p.fg_primary),
                    )
                    // the one BotLabel the rest of the app draws
                    .child(crate::ui::profile::bot_label(false, false, "discover-card")),
            )
            .when(has_meta, |d| d.child(meta))
            .child(if about.is_empty() {
                start(
                    div()
                        .text_size(px(13.))
                        .line_height(px(20.))
                        .text_color(p.fg_muted)
                        .child(kit::says(t("No description yet."))),
                )
            } else {
                kit::auto_dir(&about)
                    .text_ellipsis()
                    .line_clamp(3)
                    .text_size(px(13.))
                    .line_height(px(20.))
                    .text_color(p.fg_secondary)
            })
            .when(!self.tags.is_empty(), |d| d.child(tags))
            .child(div().flex_1())
            .child(
                hrow()
                    .gap(px(6.))
                    .items_center()
                    .min_w_0()
                    .text_size(px(13.))
                    .text_color(p.fg_secondary)
                    .child(kit::icon("robot", 16., p.fg_secondary))
                    .child(div().min_w_0().truncate().child(count)),
            );
        v_flex()
            .relative()
            .w(px(274.))
            .min_h(px(360.))
            .overflow_hidden()
            .rounded(px(crate::ui::kit::shape::card()))
            .border_1()
            .border_color(if featured {
                parts::rgba(224, 25, 95, 0.55)
            } else {
                parts::card_border()
            })
            .bg(box_bg())
            .shadow(parts::card_lift())
            .child(picture)
            .child(ring)
            .child(body)
    }
}
