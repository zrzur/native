//! A listing's own page, in place of Discover's lists:
//! `discover/ServerPage.tsx` (a server: about, similar communities; the
//! side frame with the way in, the facts, Report) and `discover/Detail.tsx`
//! (`BotPage`: about, commands; Add to server, Message, the facts, the
//! permissions it asks for, its legal links, Report). Everything shown
//! comes from the listing and, for a bot, its public invite and commands.

use crate::ui::side::Side as _;
use gpui::{
    AnyElement, Context, Entity, FontWeight, InteractiveElement, IntoElement, ObjectFit,
    ParentElement, Render, SharedString, StatefulInteractiveElement, Styled, StyledImage, Window,
    div, img, prelude::FluentBuilder, px,
};
use gpui_component::v_flex;
use serde_json::Value;
use zrzur_i18n::t;

use super::discover::{Listing, category_label, language_label};
use super::home_kit::{self as kit, hrow, icon, tok};
use super::menus::hooks::{self, Dialog};
use super::settings::parts::{self, Variant};
use crate::state::AppState;

/// What the page asks of Discover's view (back to the lists, another page).
pub enum Go {
    Back,
    Server(String),
    Category {
        bot: bool,
        category: String,
    },
    /// A tag pressed on the page: the lists with that tag (`?tag=`)
    Tag {
        bot: bool,
        tag: String,
    },
}

/// Permissions that let a bot change the server or remove people
const SENSITIVE: [i64; 6] = [1 << 1, 1 << 2, 1 << 3, 1 << 6, 1 << 7, 1 << 37];

fn number(v: i64) -> String {
    zrzur_i18n::current().format_number(v)
}

/// Only ordinary web addresses become links
fn safe_link(url: Option<&str>) -> Option<String> {
    url.filter(|u| {
        let l = u.to_ascii_lowercase();
        l.starts_with("https://") || l.starts_with("http://")
    })
    .map(str::to_owned)
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Join {
    Idle,
    Busy,
    Requested,
    Closed,
}

enum Load {
    Loading,
    Failed,
    /// Not on Discover (any more)
    Gone,
    Ready(Listing),
}

// ------------------------------------------------------------------ parts

thread_local! {
    /// The window is a phone's (600 px or less) while a page draws
    static PHONE: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// `compact`: 760 px wide or less (176 px high there)
fn banner_area(s: &AppState, item: Option<&Listing>, compact: bool) -> AnyElement {
    let mut area = div()
        .relative()
        .h(px(if compact { 176. } else { 280. }))
        .flex_none()
        .overflow_hidden();
    // phones (600 and below): edge to edge, no corners, no side or top edge
    let phone = PHONE.with(std::cell::Cell::get);
    // `--dz-edge`, as the web's BannerArea
    let edge = super::discover_parts::dz::edge();
    area = if phone {
        area.mx(px(-16.)).border_b_1().border_color(edge)
    } else {
        area.rounded(px(crate::ui::kit::shape::card()))
            .border_1()
            .border_color(edge)
    };
    let inner = if phone {
        0.
    } else {
        crate::ui::kit::shape::card() - 1.
    };
    match item {
        None => area = area.bg(tok::box_bg()),
        Some(item) => {
            let banner = item
                .banner
                .as_ref()
                .and_then(|f| kit::file_url_of(s, f, "banners"));
            let art = {
                let (bot, category, id, count, online) = (
                    item.bot,
                    item.category.clone(),
                    item.id.clone(),
                    item.count,
                    item.online,
                );
                move || {
                    super::discover_art::listing_art(
                        bot,
                        category.as_deref(),
                        &id,
                        count,
                        online,
                        inner,
                        inner,
                    )
                    .into_any_element()
                }
            };
            area = match banner {
                // The picture alone, covering the box and clipped to its
                // corners. No sky or drawn art under it: GPUI anti-aliases
                // the picture's rounded edge against what lies beneath, and
                // the listing's sky (orange for some) showed through as a
                // coloured outline. The drawn art only if it fails to load.
                Some(url) => area.bg(super::discover_parts::dz::page()).child(
                    img(url)
                        .absolute()
                        .inset_0()
                        .size_full()
                        .rounded(px(inner))
                        .object_fit(ObjectFit::Cover)
                        .with_fallback(art),
                ),
                None => area.bg(super::discover_art::sky(&item.id)).child(art()),
            };
        }
    }
    area.into_any_element()
}

/// A title or text line on its way: the history's shimmering frame
/// (kit `skeleton`), so every loading line looks and moves the same.
fn skeleton(width: f32, height: f32, cx: &gpui::App) -> AnyElement {
    crate::ui::kit::skeleton::shimmer(6., cx)
        .h(px(height))
        .w(gpui::relative(width))
        .into_any_element()
}

fn loading_page(s: &AppState, compact: bool, cx: &gpui::App) -> AnyElement {
    v_flex()
        .gap(px(16.))
        .child(banner_area(s, None, compact))
        .child(div().from_start().mt(px(24.)).child(skeleton(0.4, 32., cx)))
        .child(div().from_start().child(skeleton(0.7, 16., cx)))
        .child(div().from_start().child(skeleton(0.7, 16., cx)))
        .into_any_element()
}

/// `Message`: a centred notice with an action.
fn message(
    icon_name: &'static str,
    title: String,
    line: Option<String>,
    action: AnyElement,
) -> AnyElement {
    v_flex()
        .items_center()
        .gap(px(12.))
        .py(px(64.))
        .px(px(16.))
        .text_color(tok::fg_secondary())
        .child(icon(icon_name, 32., tok::fg_secondary()))
        .child(
            div()
                .text_size(px(18.))
                .text_color(tok::fg_primary())
                .font_weight(FontWeight::SEMIBOLD)
                .child(title),
        )
        .when_some(line, |d, l| d.child(div().text_center().child(l)))
        .child(action)
        .into_any_element()
}

fn h2(text: String) -> gpui::Div {
    kit::start(
        div()
            .mb(px(12.))
            .text_size(px(18.))
            .line_height(px(26.))
            .font_weight(FontWeight::BOLD)
            .child(text),
    )
}

/// `SidePart`'s small heading
fn side_title(text: String) -> gpui::Div {
    kit::start(
        div()
            .text_size(px(13.))
            .font_weight(FontWeight::SEMIBOLD)
            .text_color(tok::fg_muted())
            .child(text),
    )
}

fn side_part() -> gpui::Div {
    v_flex().gap(px(12.)).py(px(20.)).px(px(24.))
}

/// One fact (`Facts`): the term, the value at the end.
fn fact(term: String, value: AnyElement) -> gpui::Div {
    hrow()
        .justify_between()
        .gap(px(16.))
        .py(px(8.))
        .child(
            div()
                .text_size(px(14.))
                .text_color(tok::fg_secondary())
                .child(term),
        )
        .child(
            div()
                .text_size(px(14.))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(tok::fg_primary())
                .child(value),
        )
}

/// `Facts`: a hairline between the rows, none above the first.
fn facts_list(rows: Vec<gpui::Div>) -> gpui::Div {
    let edge = crate::ui::frame::tok::current().border_subtle;
    let mut list = v_flex();
    for (i, row) in rows.into_iter().enumerate() {
        list = list.child(if i == 0 {
            row.pt_0()
        } else {
            row.border_t_1().border_color(edge)
        });
    }
    list
}

/// `ListingAbout`: the description as the chat renders it (no pictures).
fn about(s: &AppState, cx: &gpui::App, key: &str, text: &str) -> AnyElement {
    let p = super::colors(cx);
    let doc = zrzur_markdown::parse(text);
    let ctx = super::markdown::Ctx {
        store: &s.store,
        server: None,
        p: &p,
        key,
    };
    div()
        .max_w(px(680.))
        .text_size(px(15.))
        .line_height(px(if super::is_rtl() { 26. } else { 24. }))
        .text_color(tok::fg_primary())
        .child(super::markdown::render(&ctx, &doc))
        .into_any_element()
}

fn no_description() -> AnyElement {
    kit::start(
        div()
            .text_size(px(15.))
            .text_color(tok::fg_muted())
            .child(t("No description yet.").into_owned()),
    )
    .into_any_element()
}

/// `Identity`: the icon in its frame over the banner's edge, the name.
/// From 760 px down: the picture above the name, the name 24/32.
fn identity(
    s: &AppState,
    p: &crate::theme::Palette,
    item: &Listing,
    round: bool,
    compact: bool,
) -> AnyElement {
    let icon_url = item
        .icon
        .as_ref()
        .and_then(|f| kit::file_url_of(s, f, if item.bot { "avatars" } else { "icons" }));
    let picture = if round {
        super::avatar::avatar(icon_url, 104., p, None)
    } else {
        crate::ui::frame::server_icon(icon_url, &item.name, 104.)
    };
    // `IconFrame`: 6 of the page's own colour (`--dz-page`) around the
    // picture, its corner the picture's plus 6 so the ring is even (the
    // fixed 28 was tighter than the server shape's 30 and left dark corners)
    let frame_radius = if round {
        px(999.)
    } else {
        crate::ui::frame::server_radius(104.) + px(6.)
    };
    let rtl = super::is_rtl();
    let frame = if compact {
        v_flex()
            .mt(px(-48.))
            .gap(px(12.))
            .when(!rtl, |d| d.items_start())
            .when(rtl, |d| d.items_end())
    } else {
        hrow()
            .mt(px(-56.))
            .gap(px(20.))
            .items_end()
            .when(!rtl, |d| d.pl(px(24.)))
            .when(rtl, |d| d.pr(px(24.)))
    };
    frame
        .child(
            div()
                .flex_none()
                .p(px(6.))
                .rounded(frame_radius)
                .bg(super::discover_parts::dz::page())
                .child(picture),
        )
        .child(
            hrow()
                .when(!compact, |d| d.pb(px(4.)))
                .gap(px(8.))
                .items_center()
                .min_w_0()
                .child(
                    div()
                        .child(crate::ui::dir_text::auto_line(&item.name))
                        .min_w_0()
                        .text_size(px(if compact { 24. } else { 28. }))
                        .line_height(px(if compact { 32. } else { 36. }))
                        .font_weight(FontWeight::BOLD),
                )
                // (lane badges) ServerPage.tsx: `listingBadge` as `BadgeMark size="sm" mode="hover"`
                .when_some(super::discover_parts::listing_badge(item), |d, id| {
                    d.children(crate::ui::profile::badges::mark_hover(
                        id,
                        20.,
                        &format!("discover-page-{}", item.id),
                    ))
                })
                // (lane badges) the shared BotLabel
                .when(item.bot, |d| {
                    d.child(crate::ui::profile::bot_label(
                        item.official,
                        item.verified,
                        &item.id,
                    ))
                }),
        )
        .into_any_element()
}

/// The paid mark (`MarkPill`)
#[allow(dead_code)]
fn mark_pill(item: &Listing) -> Option<AnyElement> {
    let label = match item.boost.as_deref()? {
        "MegaBoost" => t("Headline"),
        "SuperBoost" => t("Spotlight"),
        _ => t("Promoted"),
    };
    Some(
        kit::start(
            hrow()
                .h(px(24.))
                .px(px(8.))
                .gap(px(4.))
                .items_center()
                .rounded(px(999.))
                .border_1()
                .border_color(tok::accent())
                .text_size(px(12.))
                .font_weight(FontWeight::BOLD)
                .child(icon("lightning", 12., tok::fg_primary()))
                .child(label.into_owned()),
        )
        .into_any_element(),
    )
}

/// `Tags`: each tag a filter button, `#` in the mark colour.
fn tags(
    item: &Listing,
    narrow: bool,
    go: std::rc::Rc<dyn Fn(Go, &mut gpui::App)>,
) -> Option<AnyElement> {
    if item.tags.is_empty() {
        return None;
    }
    let tk = crate::ui::frame::tok::current();
    let mut row = div()
        .flex()
        .flex_wrap()
        .when(super::is_rtl(), |d| d.flex_row_reverse())
        .gap(px(8.));
    for (i, tag) in item.tags.iter().enumerate() {
        let go = go.clone();
        let (bot, pick) = (item.bot, tag.clone());
        let hover = tk.border_strong;
        row = row.child(
            hrow()
                .id(SharedString::from(format!("discover-page-tag-{i}")))
                .min_h(px(if narrow { 44. } else { 28. }))
                .px(px(10.))
                .items_center()
                .rounded(px(6.))
                .bg(tk.nav_selected)
                .cursor_pointer()
                .hover(move |d| d.bg(hover))
                .text_size(px(13.))
                .font_weight(FontWeight::MEDIUM)
                .text_color(tk.fg_primary)
                .on_click(move |_, _, cx| {
                    go(
                        Go::Tag {
                            bot,
                            tag: pick.clone(),
                        },
                        cx,
                    )
                })
                .child(
                    div()
                        .font_weight(FontWeight::BOLD)
                        .text_color(super::discover_parts::dz::mark())
                        .child("#"),
                )
                .child(kit::auto_dir(tag)),
        );
    }
    Some(row.into_any_element())
}

/// `ReportButton`
fn report_button(
    id: &'static str,
    label: String,
    on: impl Fn(&mut Window, &mut gpui::App) + 'static,
) -> AnyElement {
    // `ReportButton`: the flag and the words in `--z-fg-muted` 13/20 600,
    // gap 8, turning `--z-danger` in 120 ms when pointed at
    use crate::ui::kit::presence::{Curve, lerp_color, touch_layer, touch_sensor};
    let (rest, red) = (tok::fg_muted(), tok::danger());
    let key = SharedString::from(format!("discover-report-{id}"));
    hrow()
        .id(id)
        .relative()
        .min_h(px(32.))
        .items_center()
        .cursor_pointer()
        .active(|d| d.opacity(0.8))
        .on_click(move |_, window, cx| on(window, cx))
        .child(touch_layer(key.clone(), 120, Curve::Ease, move |t| {
            let c = lerp_color(rest, red, t);
            hrow()
                .gap(px(8.))
                .items_center()
                .text_size(px(13.))
                .line_height(px(20.))
                .font_weight(FontWeight::SEMIBOLD)
                .whitespace_nowrap()
                .text_color(c)
                .child(crate::ui::kit::icon::icon("flag", 16., c))
                .child(crate::ui::dir_text::says_line(label))
                .into_any_element()
        }))
        .child(touch_sensor(key))
        .into_any_element()
}

/// `PrimaryButton`: the page's one filled button.
fn primary(id: &'static str, label: String, disabled: bool) -> gpui::Stateful<gpui::Div> {
    hrow()
        .id(id)
        .h(px(48.))
        .px(px(16.))
        .justify_center()
        .items_center()
        .gap(px(8.))
        .rounded(px(10.))
        .text_size(px(16.))
        .font_weight(FontWeight::SEMIBOLD)
        .when(!disabled, |d| {
            crate::ui::kit::button::filled_look(d).cursor_pointer()
        })
        .when(disabled, |d| {
            d.bg(tok::bg_page()).text_color(tok::fg_muted())
        })
        .child(div().min_w_0().truncate().child(label))
}

/// `PrimaryButton` at 900 px and below: fixed over the page, 16 from the
/// window's sides and foot, 44 high, with its shadow (always in reach of the
/// thumb); wider, in its place in the side frame.
fn thumb_button(button: gpui::Stateful<gpui::Div>, window: &Window) -> AnyElement {
    let size = window.viewport_size();
    let (vw, vh) = (f32::from(size.width), f32::from(size.height));
    if vw > 900. {
        return button.into_any_element();
    }
    gpui::deferred(
        gpui::anchored()
            .position_mode(gpui::AnchoredPositionMode::Window)
            .position(gpui::point(px(16.), px((vh - 16. - 44.).max(0.))))
            .child(
                button
                    .w(px((vw - 32.).max(0.)))
                    .h(px(44.))
                    .shadow(crate::ui::frame::tok::current().popover_lift()),
            ),
    )
    .with_priority(1)
    .into_any_element()
}

/// `Columns`: the page's main column and the side frame (one column when narrow).
fn columns(vw: f32, main: gpui::Div, aside: gpui::Div) -> AnyElement {
    let wide = vw > 900.;
    let aside = aside
        .rounded(px(14.))
        .border_1()
        .border_color(tok::card_border())
        .bg(tok::box_bg());
    if wide {
        // `Columns`: at most 1200 wide, centred
        hrow()
            .w_full()
            .max_w(px(1200.))
            .mx_auto()
            .items_start()
            .gap(px(40.))
            .pb(px(24.))
            .child(main.flex_1().min_w_0())
            .child(aside.flex_none().w(px(344.)).mt(px(24.)))
            .into_any_element()
    } else {
        v_flex()
            .w_full()
            .max_w(px(1200.))
            .mx_auto()
            .gap(px(24.))
            .pb(px(96.))
            .child(main)
            .child(aside)
            .into_any_element()
    }
}

fn page_frame(back: AnyElement, body: AnyElement) -> AnyElement {
    v_flex()
        .w_full()
        .gap(px(12.))
        .child(back)
        .child(body)
        .into_any_element()
}

/// The way back to the lists.
fn back_link(go: impl Fn(&mut gpui::App) + 'static) -> AnyElement {
    hrow()
        .child(
            hrow()
                .id("discover-page-back")
                .h(px(32.))
                .px(px(8.))
                .gap(px(6.))
                .items_center()
                .rounded(px(10.))
                .cursor_pointer()
                .text_size(px(14.))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(tok::fg_secondary())
                .hover(|d| d.bg(tok::nav_hover()))
                .on_click(move |_, _, cx| go(cx))
                .child(icon("caret-left", 16., tok::fg_secondary()))
                .child(t("Back").into_owned()),
        )
        .into_any_element()
}

// ------------------------------------------------------------- the server

pub struct ServerPage {
    state: Entity<AppState>,
    slug: String,
    server: Load,
    similar: Vec<Listing>,
    join: Join,
    on_go: std::rc::Rc<dyn Fn(Go, &mut gpui::App)>,
    /// (0058) Discover's own width
    pane: super::discover::PaneWidth,
}

impl ServerPage {
    pub fn new(
        state: Entity<AppState>,
        slug: String,
        on_go: std::rc::Rc<dyn Fn(Go, &mut gpui::App)>,
        pane: super::discover::PaneWidth,
        cx: &mut Context<Self>,
    ) -> Self {
        let mut this = Self {
            state,
            slug,
            server: Load::Loading,
            similar: vec![],
            join: Join::Idle,
            on_go,
            pane,
        };
        this.load(cx);
        this
    }

    fn load(&mut self, cx: &mut Context<Self>) {
        self.server = Load::Loading;
        cx.notify();
        let slug = self.slug.clone();
        kit::load(
            &self.state,
            cx,
            move |api| async move {
                match api.discover_one("servers", &slug).await {
                    Ok(v) => Ok(Some(v)),
                    // a server that left Discover is not an error
                    Err(e) if e.kind().as_deref() == Some("NotFound") => Ok(None),
                    Err(e) => Err(e),
                }
            },
            |this: &mut Self, r, cx| {
                this.server = match r {
                    Ok(Some(v)) => match Listing::from(&v, false) {
                        Some(item) => {
                            this.load_similar(&item, cx);
                            Load::Ready(item)
                        }
                        None => Load::Gone,
                    },
                    Ok(None) => Load::Gone,
                    Err(e) => {
                        log::warn!("discover page: {e}");
                        Load::Failed
                    }
                };
                cx.notify();
            },
        );
    }

    fn load_similar(&mut self, item: &Listing, cx: &mut Context<Self>) {
        let Some(category) = item.category.clone() else {
            return;
        };
        let me = item.id.clone();
        let pairs: Vec<(&'static str, Option<String>)> =
            vec![("category", Some(category)), ("limit", Some("8".into()))];
        kit::load(
            &self.state,
            cx,
            move |api| async move { api.discover_list("servers", &pairs).await },
            move |this: &mut Self, r, cx| {
                if let Ok(v) = r {
                    // a paid place could not say so inside these links: left out
                    this.similar = super::discover::listings_of(&v, false)
                        .into_iter()
                        .filter(|i| i.id != me && i.boost.is_none())
                        .take(3)
                        .collect();
                    cx.notify();
                }
            },
        );
    }

    fn is_member(&self, cx: &gpui::App) -> bool {
        matches!(&self.server, Load::Ready(i) if self.state.read(cx).store.servers.contains_key(&i.id))
    }

    fn join_server(&mut self, cx: &mut Context<Self>) {
        let Load::Ready(item) = &self.server else {
            return;
        };
        let id = item.id.clone();
        if self.is_member(cx) {
            self.state.update(cx, |s, cx| s.open_server(&id, cx));
            return;
        }
        self.join = Join::Busy;
        cx.notify();
        let sid = id.clone();
        let st = self.state.clone();
        cx.spawn(
            async move |this: gpui::WeakEntity<Self>, cx: &mut gpui::AsyncApp| {
                let Some(api) = cx.update(|cx| st.read(cx).api.clone()) else {
                    return;
                };
                let result =
                    crate::runtime::run(async move { api.discover_join(&sid).await }).await;
                let _ = this.update(cx, |this, cx| {
                    match result {
                        Ok(Ok(v)) if kit::js(&v, "type") == Some("JoinRequest") => {
                            this.join = Join::Requested
                        }
                        Ok(Ok(v)) => {
                            this.join = Join::Idle;
                            super::discover::keep_joined(&this.state, &v, cx);
                            this.state.update(cx, |s, cx| s.open_server(&id, cx));
                        }
                        Ok(Err(e)) => {
                            let text = format!("{e:?}");
                            if [
                                "Locked",
                                "InvitesPaused",
                                "NotFound",
                                "Banned",
                                "InvalidOperation",
                            ]
                            .iter()
                            .any(|k| text.contains(k))
                            {
                                this.join = Join::Closed;
                            } else {
                                this.join = Join::Idle;
                                let m = super::modals::error_message(&e);
                                this.state.update(cx, |s, cx| s.show_error(m, cx));
                            }
                        }
                        Err(e) => {
                            this.join = Join::Idle;
                            this.state
                                .update(cx, |s, cx| s.show_error(e.to_string(), cx));
                        }
                    }
                    cx.notify();
                });
            },
        )
        .detach();
    }
}

impl Render for ServerPage {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let compact = self.pane.vw(window) <= 760.;
        PHONE.with(|p| p.set(self.pane.vw(window) <= 600.));
        let go = self.on_go.clone();
        let back = back_link(move |cx| go(Go::Back, cx));
        let s = self.state.read(cx);
        let p = super::colors(cx);
        let item = match &self.server {
            Load::Loading => return page_frame(back, loading_page(s, compact, cx)),
            Load::Failed => {
                let v = cx.entity();
                let retry = parts::button(
                    &p,
                    "discover-page-retry",
                    t("Try again").into_owned(),
                    Variant::Tonal,
                )
                .on_click(move |_, _, cx| v.update(cx, |this, cx| this.load(cx)))
                .into_any_element();
                return page_frame(
                    back,
                    message(
                        "warning-circle",
                        t("This page couldn't be loaded right now.").into_owned(),
                        None,
                        retry,
                    ),
                );
            }
            Load::Gone => {
                let go = self.on_go.clone();
                let browse = parts::button(
                    &p,
                    "discover-page-browse",
                    t("Browse Discover").into_owned(),
                    Variant::Tonal,
                )
                .on_click(move |_, _, cx| go(Go::Back, cx))
                .into_any_element();
                return page_frame(
                    back,
                    message(
                        "compass",
                        t("This server isn't on Discover.").into_owned(),
                        Some(
                            t("Its owner may have taken it off, or the link is mistyped.")
                                .into_owned(),
                        ),
                        browse,
                    ),
                );
            }
            Load::Ready(item) => item.clone(),
        };
        let member = s.store.servers.contains_key(&item.id);

        // ---- main: identity, about, similar
        let mut main = v_flex()
            .gap(px(32.))
            .child(identity(s, &p, &item, false, compact));
        // `MarkPill`, the same as on the cards (`listingMark`)
        if let Some(mark) = super::discover_parts::mark_pill(&item) {
            main = main.child(kit::start(div().child(mark)));
        }
        let description = item.description.trim();
        main = main.child(
            v_flex()
                .child(h2(t("About this server").into_owned()))
                .child(if description.is_empty() {
                    no_description()
                } else {
                    about(s, cx, &format!("discover-about-{}", item.id), description)
                }),
        );
        if !self.similar.is_empty() {
            // `Similar`: repeat(auto-fill, minmax(232px, 1fr)), gap 8
            let mut list = div()
                .flex()
                .flex_wrap()
                .when(super::is_rtl(), |d| d.flex_row_reverse())
                .gap(px(8.));
            for other in &self.similar {
                let icon_url = other
                    .icon
                    .as_ref()
                    .and_then(|f| kit::file_url_of(s, f, "icons"));
                let go = self.on_go.clone();
                let id = other.id.clone();
                list = list.child(
                    hrow()
                        .id(SharedString::from(format!("discover-similar-{}", other.id)))
                        .flex_1()
                        .flex_basis(px(232.))
                        .min_w(px(232.))
                        .gap(px(12.))
                        .items_center()
                        .p(px(12.))
                        .rounded(px(crate::ui::kit::shape::card()))
                        .border_1()
                        .border_color(tok::card_border())
                        .bg(tok::box_bg())
                        .cursor_pointer()
                        .hover(|d| d.bg(tok::card_bg_hover()))
                        .on_click(move |_, _, cx| go(Go::Server(id.clone()), cx))
                        .child(crate::ui::frame::server_icon(icon_url, &other.name, 44.))
                        .child(
                            v_flex()
                                .min_w_0()
                                .gap(px(2.))
                                .child(
                                    div()
                                        .child(crate::ui::dir_text::auto_line(&other.name))
                                        .truncate()
                                        .text_size(px(15.))
                                        .font_weight(FontWeight::SEMIBOLD),
                                )
                                .child(kit::start(
                                    div()
                                        .text_size(px(12.))
                                        .text_color(tok::fg_secondary())
                                        .child(super::tf(
                                            "{0, plural, one {# member} other {# members}}",
                                            &[kit::n(other.count)],
                                        )),
                                )),
                        ),
                );
            }
            main = main.child(
                v_flex()
                    .child(h2(t("Similar communities").into_owned()))
                    .child(list),
            );
        }

        // ---- the side frame: the way in, the facts, report
        let view = cx.entity();
        let join = self.join;
        // `data-bare`: on a phone a member's part holds only the floating
        // button, so it takes no room
        let narrow = self.pane.vw(window) <= 900.;
        let bare = narrow && member;
        let mut action = side_part().when(bare, |d| d.p_0());
        if join == Join::Requested || join == Join::Closed {
            action = action.child(thumb_button(
                primary(
                    "discover-join",
                    if join == Join::Requested {
                        t("Waiting for approval")
                    } else {
                        t("Joining is closed")
                    }
                    .into_owned(),
                    true,
                ),
                window,
            ));
        } else {
            let label = if member {
                t("Go to server").into_owned()
            } else {
                super::tf("Join {0}", &[kit::s(item.name.clone())])
            };
            action = action.child(thumb_button(
                primary("discover-join", label, join == Join::Busy)
                    .when(join == Join::Busy, |d| d.opacity(0.7))
                    .on_click(move |_, _, cx| {
                        view.update(cx, |this, cx| {
                            if this.join != Join::Busy {
                                this.join_server(cx)
                            }
                        })
                    }),
                window,
            ));
        }
        if !member {
            let (title, line, tone) = match join {
                Join::Requested => (
                    t("Request sent"),
                    t("You'll join as soon as a moderator approves it."),
                    tok::warning(),
                ),
                Join::Closed => (
                    t("Joining is closed right now"),
                    t("Try again later, or look at similar communities."),
                    tok::danger(),
                ),
                _ => (
                    t("Open to everyone"),
                    t("You join right away."),
                    tok::fg_primary(),
                ),
            };
            action = action.child(kit::start(
                v_flex()
                    .gap(px(2.))
                    .text_size(px(13.))
                    .text_color(tok::fg_secondary())
                    .child(
                        div()
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(tone)
                            .child(title.into_owned()),
                    )
                    .child(line.into_owned()),
            ));
        }

        let mut facts: Vec<gpui::Div> = Vec::new();
        if item.online > 0 {
            facts.push(fact(
                t("Online now").into_owned(),
                hrow()
                    .gap(px(6.))
                    .items_center()
                    .child(
                        div()
                            .size(px(8.))
                            .rounded(px(4.))
                            .bg(crate::ui::frame::tok::current().status_success),
                    )
                    .child(number(item.online))
                    .into_any_element(),
            ));
        }
        facts.push(fact(
            t("Members").into_owned(),
            div().child(number(item.count)).into_any_element(),
        ));
        if let Some(c) = item.category.clone() {
            let go = self.on_go.clone();
            let cat = c.clone();
            facts.push(fact(
                t("Category").into_owned(),
                div()
                    .id("discover-page-category")
                    .cursor_pointer()
                    .text_color(tok::fg_primary())
                    .underline()
                    .text_decoration_color(tok::fg_muted())
                    .hover(|d| d.text_decoration_color(tok::fg_primary()))
                    .on_click(move |_, _, cx| {
                        go(
                            Go::Category {
                                bot: false,
                                category: cat.clone(),
                            },
                            cx,
                        )
                    })
                    .child(category_label(&c))
                    .into_any_element(),
            ));
        }
        if let Some(l) = &item.language {
            facts.push(fact(
                t("Language").into_owned(),
                div().child(language_label(l)).into_any_element(),
            ));
        }
        let mut details = side_part()
            .when(!bare, |d| d.border_t_1())
            .border_color(tok::card_border())
            .child(side_title(t("Server details").into_owned()))
            .child(facts_list(facts));
        if let Some(tags) = tags(&item, self.pane.vw(window) <= 900., self.on_go.clone()) {
            details = details.child(tags);
        }

        let st = self.state.clone();
        let (rid, rname) = (item.id.clone(), item.name.clone());
        let report = side_part()
            .border_t_1()
            .border_color(tok::card_border())
            .child(report_button(
                "discover-report-server",
                t("Report server").into_owned(),
                move |window, cx| {
                    hooks::open(
                        Dialog::ReportContent {
                            kind: "DiscoverServer",
                            id: rid.clone(),
                            message: None,
                            label: Some(rname.clone()),
                        },
                        window,
                        cx,
                        &st,
                    )
                },
            ));
        let aside = v_flex().child(action).child(details).child(report);

        let body = v_flex()
            .gap(px(0.))
            .child(banner_area(s, Some(&item), compact))
            .child(columns(self.pane.vw(window), main, aside))
            .into_any_element();
        page_frame(back, body)
    }
}

// ---------------------------------------------------------------- the bot

pub struct BotPage {
    state: Entity<AppState>,
    item: Option<Listing>,
    id: String,
    invite: Option<Value>,
    /// `None` until read, or when this server cannot list them
    registered: Option<Vec<Value>>,
    on_go: std::rc::Rc<dyn Fn(Go, &mut gpui::App)>,
    /// (0058) Discover's own width
    pane: super::discover::PaneWidth,
}

impl BotPage {
    pub fn new(
        state: Entity<AppState>,
        id: String,
        known: Option<Listing>,
        on_go: std::rc::Rc<dyn Fn(Go, &mut gpui::App)>,
        pane: super::discover::PaneWidth,
        cx: &mut Context<Self>,
    ) -> Self {
        let mut this = Self {
            state,
            item: known,
            id,
            invite: None,
            registered: None,
            on_go,
            pane,
        };
        this.load(cx);
        this
    }

    fn load(&mut self, cx: &mut Context<Self>) {
        let id = self.id.clone();
        if self.item.is_none() {
            let id = id.clone();
            kit::load(
                &self.state,
                cx,
                move |api| async move { api.discover_one("bots", &id).await },
                |this: &mut Self, r, cx| {
                    match r.ok().and_then(|v| Listing::from(&v, true)) {
                        Some(item) => this.item = Some(item),
                        // a direct link to a bot that is not listed: back to the lists
                        None => (this.on_go)(Go::Back, cx),
                    }
                    cx.notify();
                },
            );
        }
        let iid = id.clone();
        kit::load(
            &self.state,
            cx,
            move |api| async move { api.discover_public_bot(&iid).await },
            |this: &mut Self, r, cx| {
                if let Ok(v) = r {
                    this.invite = Some(v);
                    cx.notify();
                }
            },
        );
        kit::load(
            &self.state,
            cx,
            move |api| async move { api.discover_bot_commands(&id).await },
            |this: &mut Self, r, cx| {
                if let Ok(v) = r {
                    this.registered = Some(match v {
                        Value::Array(a) => a,
                        other => other
                            .get("commands")
                            .and_then(|c| c.as_array())
                            .cloned()
                            .unwrap_or_default(),
                    });
                    cx.notify();
                }
            },
        );
    }

    fn has(&self, bit: i64) -> bool {
        self.invite
            .as_ref()
            .and_then(|i| i.get("default_permissions"))
            .and_then(|p| p.as_i64().or_else(|| p.as_f64().map(|f| f as i64)))
            .is_some_and(|p| p & bit != 0)
    }

    /// `listedCommands`: registered ones with the description in the
    /// reader's language; only when they could not be read, the ones the
    /// description names.
    fn commands(&self) -> (bool, Vec<(String, String)>) {
        let locale = zrzur_i18n::locale().code().to_owned();
        let language = locale.split('-').next().unwrap_or("").to_owned();
        match &self.registered {
            Some(list) => (
                true,
                list.iter()
                    .filter(|c| kit::js(c, "type").unwrap_or("ChatInput") == "ChatInput")
                    .filter_map(|c| {
                        let name = kit::js(c, "name")?.to_owned();
                        let loc = c.get("description_localizations");
                        let description = loc
                            .and_then(|l| kit::js(l, &locale).or_else(|| kit::js(l, &language)))
                            .or_else(|| kit::js(c, "description"))
                            .unwrap_or("")
                            .to_owned();
                        Some((name, description))
                    })
                    .collect(),
            ),
            None => (
                false,
                commands_in(
                    self.item
                        .as_ref()
                        .map(|i| i.description.as_str())
                        .unwrap_or(""),
                    8,
                )
                .into_iter()
                .map(|n| (n, String::new()))
                .collect(),
            ),
        }
    }
}

/// `commandsIn`: slash commands a description mentions (after a space,
/// bracket or the Arabic "and" written on to the word); never pieces of an
/// address.
fn commands_in(description: &str, limit: usize) -> Vec<String> {
    let chars: Vec<char> = description.chars().collect();
    let word = |c: char| c.is_alphanumeric();
    let mut found: Vec<String> = vec![];
    for i in 0..chars.len() {
        if chars[i] != '/' {
            continue;
        }
        let before_ok = i == 0
            || matches!(
                chars[i - 1],
                ' ' | '\t' | '\n' | '(' | '،' | ',' | ':' | ';' | '؛' | '"' | '«'
            )
            || (chars[i - 1] == 'و' && i >= 2 && chars[i - 2].is_whitespace());
        if !before_ok {
            continue;
        }
        let mut j = i + 1;
        if j >= chars.len() || !word(chars[j]) {
            continue;
        }
        while j < chars.len()
            && (word(chars[j]) || chars[j] == '_' || chars[j] == '-')
            && j - i <= 32
        {
            j += 1;
        }
        let len = j - i - 1;
        if !(2..=32).contains(&len) {
            continue;
        }
        let next = chars.get(j).copied();
        if next.is_some_and(|c| word(c) || c == '_' || c == '/' || c == '-') {
            continue;
        }
        if next == Some('.') && chars.get(j + 1).is_some_and(|c| word(*c)) {
            continue;
        }
        let name: String = chars[i + 1..j].iter().collect();
        if !found.contains(&name) {
            found.push(name);
        }
        if found.len() == limit {
            break;
        }
    }
    found
}

impl Render for BotPage {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let compact = self.pane.vw(window) <= 760.;
        PHONE.with(|p| p.set(self.pane.vw(window) <= 600.));
        let go = self.on_go.clone();
        let back = back_link(move |cx| go(Go::Back, cx));
        let s = self.state.read(cx);
        let Some(item) = self.item.clone() else {
            return page_frame(back, loading_page(s, compact, cx));
        };
        let p = super::colors(cx);

        // ---- main: identity, about, commands
        let mut main = v_flex()
            .gap(px(32.))
            .child(identity(s, &p, &item, true, compact));
        // `MarkPill`, the same as on the cards (`listingMark`)
        if let Some(mark) = super::discover_parts::mark_pill(&item) {
            main = main.child(kit::start(div().child(mark)));
        }
        let description = item.description.trim();
        main = main.child(v_flex().child(h2(t("About this bot").into_owned())).child(
            if description.is_empty() {
                no_description()
            } else {
                about(s, cx, &format!("discover-about-{}", item.id), description)
            },
        ));
        let (registered, commands) = self.commands();
        if !commands.is_empty() {
            let code = |name: &str| {
                div()
                    .font_family(crate::ui::reading::code_font())
                    .text_size(px(14.))
                    .text_color(tok::fg_secondary())
                    .child(format!("\u{200E}/{name}\u{200E}"))
            };
            let mut part = v_flex().child(h2(t("Commands").into_owned()));
            if registered {
                let mut list = v_flex().gap(px(8.));
                for (name, about) in &commands {
                    list = list.child(
                        kit::start(
                            div()
                                .flex()
                                .flex_wrap()
                                .when(crate::ui::is_rtl(), |d| d.flex_row_reverse())
                                .items_baseline()
                                .gap_x(px(12.))
                                .gap_y(px(4.)),
                        )
                        .child(code(name))
                        .when(!about.is_empty(), |d| {
                            d.child(kit::auto_dir(about).text_size(px(14.)))
                        }),
                    );
                }
                part = part.child(list);
            } else {
                let mut row = div()
                    .flex()
                    .flex_wrap()
                    .when(crate::ui::is_rtl(), |d| d.flex_row_reverse())
                    .gap(px(8.));
                for (name, _) in &commands {
                    row = row.child(
                        div()
                            .px(px(8.))
                            .py(px(2.))
                            .rounded(px(6.))
                            .bg(tok::slate1())
                            .child(code(name)),
                    );
                }
                part = part.child(row).child(kit::start(
                    div()
                        .mt(px(8.))
                        .text_size(px(13.))
                        .line_height(px(20.))
                        .text_color(tok::fg_muted())
                        .child(t("Named in the bot's description.").into_owned()),
                ));
            }
            main = main.child(part);
        }

        // ---- the side frame
        let st = self.state.clone();
        let bid = item.id.clone();
        let mut action = side_part().child(thumb_button(
            primary("discover-add-bot", t("Add to server").into_owned(), false).on_click(
                move |_, window, cx| {
                    super::modals::bots::open_add_bot(window, cx, &st, &bid, None);
                },
            ),
            window,
        ));
        if s.config.as_ref().is_some_and(|c| c.feature("bot_dms")) {
            let st = self.state.clone();
            let bid = item.id.clone();
            action = action.child(
                parts::button(
                    &p,
                    "discover-message-bot",
                    t("Message").into_owned(),
                    Variant::Tonal,
                )
                .on_click(move |_, _, cx| st.update(cx, |s, cx| s.open_dm(&bid, cx))),
            );
        }

        let mut facts = vec![fact(
            t("Servers").into_owned(),
            div().child(number(item.count)).into_any_element(),
        )];
        if let Some(c) = item.category.clone() {
            let go = self.on_go.clone();
            let cat = c.clone();
            facts.push(fact(
                t("Category").into_owned(),
                div()
                    .id("discover-page-category")
                    .cursor_pointer()
                    .text_color(tok::fg_primary())
                    .underline()
                    .text_decoration_color(tok::fg_muted())
                    .hover(|d| d.text_decoration_color(tok::fg_primary()))
                    .on_click(move |_, _, cx| {
                        go(
                            Go::Category {
                                bot: true,
                                category: cat.clone(),
                            },
                            cx,
                        )
                    })
                    .child(category_label(&c))
                    .into_any_element(),
            ));
        }
        if let Some(l) = &item.language {
            facts.push(fact(
                t("Language").into_owned(),
                div().child(language_label(l)).into_any_element(),
            ));
        }
        let mut details = side_part()
            .border_t_1()
            .border_color(tok::card_border())
            .child(side_title(t("Bot details").into_owned()))
            .child(facts_list(facts));
        if let Some(tags) = tags(&item, self.pane.vw(window) <= 900., self.on_go.clone()) {
            details = details.child(tags);
        }
        let mut aside = v_flex().child(action).child(details);

        if let Some(invite) = &self.invite {
            let groups: Vec<(String, Vec<i64>)> = vec![
                (
                    t("Server").into_owned(),
                    vec![1 << 1, 1 << 0, 1 << 2, 1 << 3, 1 << 24, 1 << 20],
                ),
                (
                    t("Members").into_owned(),
                    vec![1 << 6, 1 << 7, 1 << 8, 1 << 9, 1 << 11],
                ),
                (
                    t("Messages").into_owned(),
                    vec![
                        1 << 21,
                        1 << 22,
                        1 << 23,
                        1 << 26,
                        1 << 27,
                        1 << 29,
                        1 << 37,
                    ],
                ),
                (t("Voice").into_owned(), vec![1 << 30, 1 << 31]),
            ]
            .into_iter()
            .map(|(title, bits)| {
                (
                    title,
                    bits.into_iter()
                        .filter(|b| self.has(*b))
                        .collect::<Vec<_>>(),
                )
            })
            .filter(|(_, bits)| !bits.is_empty())
            .collect();
            let note = |text: String| {
                kit::start(
                    div()
                        .text_size(px(13.))
                        .line_height(px(20.))
                        .text_color(tok::fg_muted())
                        .child(text),
                )
            };
            let mut gets = side_part()
                .border_t_1()
                .border_color(tok::card_border())
                .child(side_title(t("Permissions").into_owned()));
            if groups.is_empty() {
                gets = gets.child(note(t("None").into_owned()));
            } else {
                for (title, bits) in groups {
                    let mut list = v_flex().gap(px(6.)).child(kit::start(
                        div()
                            .text_size(px(13.))
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(title),
                    ));
                    for bit in bits {
                        let sensitive = SENSITIVE.contains(&bit);
                        let color = if sensitive {
                            tok::warning()
                        } else {
                            tok::fg_secondary()
                        };
                        list = list.child(
                            hrow()
                                .gap(px(8.))
                                .items_center()
                                .text_size(px(14.))
                                .child(icon(
                                    if sensitive { "warning" } else { "check" },
                                    16.,
                                    color,
                                ))
                                .child(super::modals::bots::permission_name(bit)),
                        );
                    }
                    gets = gets.child(list);
                }
                if SENSITIVE.iter().any(|b| self.has(*b)) {
                    gets = gets.child(note(
                        t("Lets the bot change the server or remove people.").into_owned(),
                    ));
                }
            }
            let privacy = safe_link(kit::js(invite, "privacy_policy_url"));
            let terms = safe_link(kit::js(invite, "terms_of_service_url"));
            if privacy.is_some() || terms.is_some() {
                let link = |id: &'static str, label: String, url: String| {
                    hrow()
                        .id(id)
                        .gap(px(6.))
                        .items_center()
                        .cursor_pointer()
                        .text_size(px(14.))
                        .text_color(tok::accent_text())
                        .hover(|d| d.underline())
                        // the link warning applies (`warnBeforeLeaving`)
                        .on_click(move |_, window, cx| {
                            crate::ui::interactions::open_link(&url, window, cx)
                        })
                        .child(label)
                        .child(icon("arrow-square-out", 16., tok::accent_text()))
                };
                let mut links = hrow().gap(px(16.)).flex_wrap();
                if let Some(u) = privacy {
                    links = links.child(link(
                        "discover-bot-privacy",
                        t("Privacy policy").into_owned(),
                        u,
                    ));
                }
                if let Some(u) = terms {
                    links = links.child(link(
                        "discover-bot-terms",
                        t("Terms of Service").into_owned(),
                        u,
                    ));
                }
                gets = gets.child(links);
            }
            aside = aside.child(gets);
        }

        let st = self.state.clone();
        let (rid, rname) = (item.id.clone(), item.name.clone());
        aside = aside.child(
            side_part()
                .border_t_1()
                .border_color(tok::card_border())
                .child(report_button(
                    "discover-report-bot",
                    t("Report bot").into_owned(),
                    move |window, cx| {
                        hooks::open(
                            Dialog::ReportContent {
                                kind: "DiscoverBot",
                                id: rid.clone(),
                                message: None,
                                label: Some(rname.clone()),
                            },
                            window,
                            cx,
                            &st,
                        )
                    },
                )),
        );

        let body = v_flex()
            .child(banner_area(s, Some(&item), compact))
            .child(columns(self.pane.vw(window), main, aside))
            .into_any_element();
        page_frame(back, body)
    }
}

#[cfg(test)]
mod tests {
    use super::commands_in;

    #[test]
    fn finds_commands_but_not_addresses() {
        assert_eq!(
            commands_in("Use /play and /skip, see https://x.com/help", 8),
            vec!["play", "skip"]
        );
        assert_eq!(
            commands_in("اكتب /تشغيل أو و/إيقاف", 8),
            vec!["تشغيل", "إيقاف"]
        );
        assert!(commands_in("a/b /x", 8).is_empty());
    }
}
