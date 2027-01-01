//! Discovery, ported from the web's `pages.tsx` `DiscoveryPage` and
//! `shared/Discoverable.tsx` (for a server): submit the server to
//! Discover, edit how it is listed, preview the card, take it off at any
//! time. Discover is served by the Zrzur API (`/servers/:id/discover`).
//! Only the owner changes it.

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

use super::super::layout::{
    SaveBar, anchor, box_bg, error_text, is_owner, page_stack, read_only_note, start, success,
};
use crate::state::AppState;
use crate::ui::discover::{SERVER_CATEGORIES, category_label, language_label};
use crate::ui::settings::parts::{self, hrow, text};
use crate::ui::{api_call, colors};
// K34 listing requirements, shared with the bot's Discover tab
use crate::ui::discover_listing::{listing_error, listing_requirements, listing_submit_reason};

const MAX_TAGS: usize = 5;
/// Languages offered for listings (`LANGUAGES`)
const LANGUAGES: [&str; 18] = [
    "ar", "en", "fr", "de", "es", "tr", "fa", "ku", "ur", "ru", "pt", "it", "nl", "id", "hi", "zh",
    "ja", "ko",
];

/// A category's Lucide icon (the web's Phosphor names in `categories.tsx`).
fn category_icon(id: &str) -> L {
    match id {
        "gaming" => L::Gamepad2,
        "community" => L::Users,
        "education" => L::Library,
        "technology" => L::Cpu,
        "art" => L::Paintbrush,
        "music" => L::Music,
        "entertainment" => L::PartyPopper,
        "anime" => L::Sparkles,
        "sports" => L::Medal,
        "science" => L::FlaskConical,
        "languages" => L::Languages,
        _ => L::LayoutGrid,
    }
}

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

pub struct DiscoveryPage {
    state: Entity<AppState>,
    server: String,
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

impl DiscoveryPage {
    pub fn new(
        state: Entity<AppState>,
        server: String,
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
            server,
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
        // the Promote block needs to know whether billing is on
        crate::ui::modals::plus::ensure(&this.state, cx);
        this
    }

    fn fetch(&mut self, cx: &mut Context<Self>) {
        let server = self.server.clone();
        api_call(
            &self.state,
            cx,
            move |api| async move {
                match api.server_listing(&server, Op::Read, None).await {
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
        crate::ui::discover_listing::preview_kind(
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
        s("category") != self.category
            || s("language") != self.language
            || tags != self.tags
            || public != self.public_page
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
            "public_page": self.public_page,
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
        let server = self.server.clone();
        let withdraw = method == Op::Withdraw;
        api_call(
            &self.state,
            cx,
            // the API error itself comes back, so the K34 refusal is told
            // in plain words (`listingRefusal`)
            move |api| async move { Ok(api.server_listing(&server, method, body).await) },
            move |this: &mut Self, r: Result<Result<Value, zrzur_core::ApiError>, String>, cx| {
                this.busy = false;
                let r = r.and_then(|inner| inner.map_err(|e| listing_error(&e)));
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
                    title,
                    14.,
                    20.,
                    FontWeight::SEMIBOLD,
                    p.fg_primary,
                )))
                .child(start(text(line, 13., 18., FontWeight::NORMAL, p.fg_muted)))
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
        .child(crate::ui::dir_text::says_line(&label))
}

impl Render for DiscoveryPage {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let p = colors(cx);
        let s = self.state.read(cx);
        if !is_owner(s, &self.server) {
            return page_stack().child(anchor(
                &p,
                "discovery",
                None,
                None,
                None,
                read_only_note(
                    &p,
                    t("Only the owner of the server can change how it appears in Discover.")
                        .into_owned(),
                ),
            ));
        }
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
                        t("Your server isn't on Discover").into_owned(),
                        t("Let people find and join your server. A moderator reviews every request, and you can take it off at any time.").into_owned(),
                        None,
                    ),
                    "pending" | "review" => banner(
                        &p,
                        L::Hourglass,
                        p.accent_text,
                        t("Your server is under review").into_owned(),
                        t("You can still change the details below while you wait.").into_owned(),
                        None,
                    ),
                    "approved" => banner(
                        &p,
                        // Discover's own icon: no green dot (Maher 2026-12-23)
                        L::Compass,
                        p.fg_primary,
                        t("This server is listed on Discover").into_owned(),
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
                if kind != "removed" {
                    base = base.child(self.columns(&p, kind, cx));
                }
            }
        }
        // `PromoteCta`: the way into paid promotion once the listing is approved
        let listed = self
            .state
            .read(cx)
            .store
            .servers
            .get(&self.server)
            .is_some_and(|sv| sv.discoverable);
        if crate::ui::modals::plus::billing_available(cx) && listed {
            let (state, server) = (self.state.clone(), self.server.clone());
            base = base.child(crate::ui::pages::promote_cta(move |window, cx| {
                crate::ui::modals::promote::open_promote_server(window, cx, &state, &server);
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
        page_stack()
            .child(anchor(&p, "discovery", None, None, None, base))
            .children(bar)
    }
}

impl DiscoveryPage {
    /// The form and the card preview, side by side (`Columns`).
    fn columns(&self, p: &crate::theme::Palette, kind: &str, cx: &mut Context<Self>) -> gpui::Div {
        let page = cx.entity();
        let busy = self.busy;
        // K34: icon, banner and description before Discover lists it
        let have = {
            let sv = self.state.read(cx).store.servers.get(&self.server);
            [
                sv.is_some_and(|v| v.icon.is_some()),
                sv.is_some_and(|v| v.banner.is_some()),
                sv.and_then(|v| v.description.as_deref())
                    .is_some_and(|d| !d.trim().is_empty()),
            ]
        };
        let have = crate::ui::discover_listing::preview_have(have);
        let complete = have.iter().all(|h| *h);
        let label = |s: String| text(s, 12., 16., FontWeight::SEMIBOLD, p.fg_secondary);
        let hint = |s: String| start(text(s, 13., 18., FontWeight::NORMAL, p.fg_muted));

        // category
        let mut options = hrow().w_full().flex_wrap().gap(px(8.)).mt(px(4.));
        for (id, _) in SERVER_CATEGORIES {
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
                    .child(Icon::new(category_icon(id)).size(px(17.)))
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

        // search engines
        let pp = page.clone();
        let public = self.public_page;
        let search = hrow()
            .w_full()
            .items_center()
            .justify_between()
            .gap(px(16.))
            .child(
                v_flex()
                    .flex_1()
                    .min_w_0()
                    .gap(px(4.))
                    .child(start(text(t("Show the server's page in search engines").into_owned(), 14., 20., FontWeight::SEMIBOLD, p.fg_primary)))
                    .child(hint(
                        t("The page on discover.zrzur.com shows only the name, icon, description, tags, language and the approximate member count, with a Join button. Never messages or members. Off, search engines are asked not to list it.")
                            .into_owned(),
                    )),
            )
            .child(parts::toggle(p, "discover-public-page", public, move |on, _, cx| {
                pp.update(cx, |this, cx| {
                    if !this.busy {
                        this.public_page = on;
                        cx.notify();
                    }
                })
            }));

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
                    text(s, 13., 19., FontWeight::NORMAL, p.fg_muted)
                        .flex_1()
                        .min_w_0(),
                ))
        };

        // actions
        let mut actions = hrow().w_full().flex_wrap().items_center().gap(px(8.));
        if kind == "none" || kind == "denied" {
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
                    busy || !complete,
                )
                .when(!busy && complete, |d| {
                    d.on_click(move |_, _, cx| pg.update(cx, |this, cx| this.submit(cx)))
                }),
            );
            if !complete {
                actions = actions.child(listing_submit_reason(p).min_w_0());
            }
        } else {
            if kind == "approved" {
                let id = self.server.clone();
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
                        cx.open_url(&crate::ui::own_links::discover_server(&id))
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
            .child(listing_requirements(p, false, have, kind == "approved"))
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
            .child(search)
            .child(note(t("The name, icon, banner and description come from your server's Overview settings.").into_owned()))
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

    /// The listing card as Discover draws it (`ListingCard`): banner, the
    /// icon in its ring, name, description, tags and the member count.
    fn card(&self, p: &crate::theme::Palette, cx: &mut Context<Self>) -> gpui::Div {
        let s = self.state.read(cx);
        let sv = s.store.servers.get(&self.server);
        let name = sv.map(|v| v.name.clone()).unwrap_or_default();
        let description = sv
            .and_then(|v| v.description.clone())
            .filter(|d| !d.trim().is_empty());
        let icon = sv
            .and_then(|v| v.icon.as_ref())
            .and_then(|f| crate::ui::avatar::file_url(s, f));
        let banner = sv
            .and_then(|v| v.banner.as_ref())
            .and_then(|f| crate::ui::avatar::file_url(s, f));
        let count = sv.map(|v| v.approximate_member_count).unwrap_or(0);
        // the server's real mark: Zrzur's own for an official server, the
        // seal for a verified one, nothing for the rest
        let mark = sv.and_then(|v| {
            crate::ui::profile::server_status_badges(v.flags as u32, 16., "discovery-preview")
        });
        let ring = p.bg_sidebar;
        let picture = div()
            .relative()
            .w_full()
            .h(px(100. + 30.))
            .child(
                div()
                    .absolute()
                    .top_0()
                    .left_0()
                    .w_full()
                    .h(px(100.))
                    // (lane detailA) the banner takes the card's top corners: GPUI clips square
                    .rounded_t(px(crate::ui::kit::shape::card() - 1.))
                    .bg(p.accent.opacity(0.35))
                    .overflow_hidden()
                    .when_some(banner, |d, u| {
                        d.child(
                            gpui::img(SharedString::from(u))
                                .size_full()
                                .rounded_t(px(crate::ui::kit::shape::card() - 1.))
                                .object_fit(gpui::ObjectFit::Cover),
                        )
                    }),
            )
            .child(
                div()
                    .absolute()
                    .top(px(70.))
                    // on the start side, as Discover's own card
                    .map(|d| {
                        if crate::ui::is_rtl() {
                            d.right(px(14.))
                        } else {
                            d.left(px(14.))
                        }
                    })
                    .size(px(60.))
                    // the server's rounded square, the ring 4 px of the card colour
                    .rounded(crate::ui::frame::server_radius(52.) + px(4.))
                    .bg(ring)
                    .flex()
                    .items_center()
                    .justify_center()
                    .child(crate::ui::frame::server_icon_on(icon, &name, 52., p.field)),
            );
        let mut tags = hrow().w_full().flex_wrap().gap(px(6.));
        for tag in self.tags.iter().take(5) {
            tags = tags.child(
                div()
                    .px(px(8.))
                    .h(px(22.))
                    .flex()
                    .items_center()
                    .rounded(px(6.))
                    .bg(p.fg_primary.opacity(0.07))
                    .text_size(px(12.))
                    .text_color(p.fg_secondary)
                    .child(format!("\u{2068}#{tag}\u{2069}")),
            );
        }
        v_flex()
            .w(px(274.))
            .min_h(px(360.))
            .overflow_hidden()
            .rounded(px(crate::ui::kit::shape::card()))
            .border_1()
            .border_color(parts::card_border())
            .bg(p.card)
            .shadow(parts::card_lift())
            .child(picture)
            .child(
                v_flex()
                    .flex_1()
                    .px(px(16.))
                    .pt(px(8.))
                    .pb(px(16.))
                    .gap(px(8.))
                    .child(
                        hrow()
                            .gap(px(6.))
                            .items_center()
                            .child(text(
                                crate::ui::dir_text::auto_line(&name),
                                16.,
                                22.,
                                FontWeight::BOLD,
                                p.fg_primary,
                            )) // (lane sweep) dir="auto"
                            .children(mark),
                    )
                    .child(match description {
                        Some(d) => start(
                            text(d, 13., 18., FontWeight::NORMAL, p.fg_secondary)
                                .text_ellipsis()
                                .line_clamp(3),
                        ),
                        None => start(text(
                            t("No description yet.").into_owned(),
                            13.,
                            18.,
                            FontWeight::NORMAL,
                            p.fg_muted,
                        )),
                    })
                    .when(!self.tags.is_empty(), |d| d.child(tags))
                    .child(div().flex_1())
                    .child(
                        hrow()
                            .gap(px(6.))
                            .items_center()
                            .text_size(px(13.))
                            .text_color(p.fg_secondary)
                            .child(Icon::new(L::Users).size(px(16.)))
                            .child(crate::ui::dir_text::says(t_args(
                                "{0, plural, one {# member} other {# members}}",
                                &[("0", count.into())],
                            ))),
                    ),
            )
    }
}
