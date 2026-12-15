//! Discover → Tournaments (`src/interface/tournaments/DiscoverTournaments.tsx`):
//! public tournaments of every server, featured ones first. Filters: the
//! game (typed in Discover's search at the top), the region as words and
//! the status as a word with a list. The cards and the tournament pages are
//! the pages lane's (`ui/pages/tournaments`): a card opens
//! [`crate::ui::pages::tournaments::open_tournament`].

use std::time::Duration;

use gpui::{
    AnyElement, Context, Entity, FontWeight, InteractiveElement, IntoElement, ParentElement, Render, SharedString,
    StatefulInteractiveElement, Styled, Task, Window, div, prelude::FluentBuilder, px,
};
use gpui_component::v_flex;
use reqwest::Method;
use serde_json::Value;
use zrzur_i18n::{t, t_ctx};

use super::home_kit::{self as kit, hrow, icon, tok};
use super::pages::tournaments::{data, labels};
use super::settings::parts::{self, Variant};
use crate::state::AppState;

/// `REGIONS` (`REGION_CHOICES`)
const REGIONS: [&str; 8] = ["All", "Europe", "NorthAmerica", "SouthAmerica", "Mena", "Africa", "Asia", "Oceania"];
/// Statuses Discover can filter by ("" is everything not over)
const STATUSES: [&str; 5] = ["", "Registration", "CheckIn", "Running", "Finished"];
/// One page (the server sends up to 50)
const PAGE: usize = 50;

pub struct DiscoverTournaments {
    state: Entity<AppState>,
    game: String,
    region: String,
    status: String,
    items: Vec<Value>,
    loading: bool,
    more: Option<String>,
    failed: Option<String>,
    token: u64,
    timer: Option<Task<()>>,
    /// `live_now` of the summary: the sky glows when something is live
    live: i64,
    /// (lane pagesx) the tournament news this list has caught up with
    seen: u64,
    /// (lane pagesx) Discover's own width (`discover::PaneWidth`)
    pub pane: super::discover::PaneWidth,
}

/// (lane pagesx) Bumped by the gateway's tournament events
/// (`commentary_strip::on_gateway`): an open list loads again.
pub static CHANGED: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

/// `lastByStart`: the cursor for a server that sends no `next`.
fn last_by_start(items: &[Value]) -> Option<String> {
    let start = |v: &Value| data::at(v, "starts_at").unwrap_or(0);
    items
        .iter()
        .max_by(|a, b| start(a).cmp(&start(b)).then_with(|| data::id(a).cmp(data::id(b))))
        .map(|v| data::id(v).to_owned())
}

impl DiscoverTournaments {
    pub fn new(state: Entity<AppState>, cx: &mut Context<Self>) -> Self {
        let mut this = Self {
            state,
            game: String::new(),
            region: String::new(),
            status: String::new(),
            items: vec![],
            loading: true,
            more: None,
            failed: None,
            token: 0,
            timer: None,
            live: 0,
            seen: CHANGED.load(std::sync::atomic::Ordering::Relaxed),
            pane: Default::default(),
        };
        this.load(None, cx);
        data::call(
            &this.state,
            cx,
            Method::GET,
            "/discover/tournaments/summary".into(),
            None,
            |this: &mut Self, r, cx| {
                if let Ok(v) = r {
                    this.live = data::n(&v, "live_now");
                    cx.notify();
                }
            },
        );
        this
    }

    /// The game typed at the top: asked once the typing pauses.
    pub fn set_game(&mut self, words: String, cx: &mut Context<Self>) {
        self.timer = Some(cx.spawn(async move |this: gpui::WeakEntity<Self>, cx: &mut gpui::AsyncApp| {
            cx.background_executor().timer(Duration::from_millis(350)).await;
            let _ = this.update(cx, |this, cx| {
                if this.game != words {
                    this.game = words;
                    this.load(None, cx);
                }
            });
        }));
    }

    fn filtered(&self) -> bool {
        !self.game.is_empty() || !self.region.is_empty() || !self.status.is_empty()
    }

    pub fn load(&mut self, after: Option<String>, cx: &mut Context<Self>) {
        self.token += 1;
        let token = self.token;
        self.loading = true;
        self.failed = None;
        let path = format!(
            "/discover/tournaments{}",
            data::q(&[
                ("game", Some(self.game.clone())),
                ("region", Some(self.region.clone())),
                ("status", Some(self.status.clone())),
                ("after", after.clone()),
            ])
        );
        cx.notify();
        data::call(&self.state, cx, Method::GET, path, None, move |this: &mut Self, r, cx| {
            if token != this.token {
                return;
            }
            this.loading = false;
            match r {
                Ok(answer) => {
                    let page: Vec<Value> = data::list_of(&answer, "tournaments").iter().map(data::discover_item_of).collect();
                    this.more = data::s(&answer, "next")
                        .map(str::to_owned)
                        .or_else(|| (page.len() >= PAGE).then(|| last_by_start(&page)).flatten());
                    if after.is_some() {
                        for item in page {
                            if !this.items.iter().any(|x| data::id(x) == data::id(&item)) {
                                this.items.push(item);
                            }
                        }
                    } else {
                        this.items = page;
                    }
                }
                Err(e) => this.failed = Some(e.text),
            }
            cx.notify();
        });
    }

    fn card(&self, item: &Value, cx: &mut Context<Self>) -> AnyElement {
        let s = self.state.read(cx);
        let st = self.state.clone();
        let server = data::s(item, "server").unwrap_or_default().to_owned();
        let id = data::id(item).to_owned();
        let server_name = data::s(item, "server_name").map(str::to_owned);
        // (lane pagesx) `DiscoverCard`: the banner card, not the server's list card
        super::pages::tournament_discover_card::discover_card(s, item, server_name, move |_, cx| {
            super::pages::tournaments::open_tournament(&st, &server, &id, cx)
        })
    }

    /// `WordMenu` for the status.
    fn status_menu(&self, cx: &Context<Self>) -> AnyElement {
        use gpui_component::button::{Button, ButtonVariants as _};
        use gpui_component::menu::{DropdownMenu as _, PopupMenuItem};
        let name = |v: &str| {
            if v.is_empty() {
                t("Not over yet").into_owned()
            } else {
                labels::status(v)
            }
        };
        let chosen = !self.status.is_empty();
        let label = name(&self.status);
        let me = cx.entity().downgrade();
        let current = self.status.clone();
        Button::new("discover-status")
            .ghost()
            .p_0()
            .h(px(28.))
            .child(
                hrow()
                    .gap(px(4.))
                    .items_center()
                    .text_size(px(20.))
                    .line_height(px(28.))
                    .font_weight(FontWeight::BOLD)
                    .text_color(if chosen { tok::fg_primary() } else { tok::fg_muted() })
                    .child(label)
                    .child(icon("caret-down", 16., if chosen { tok::fg_primary() } else { tok::fg_muted() })),
            )
            .dropdown_menu(move |mut menu, _, _| {
                for value in STATUSES {
                    let me = me.clone();
                    menu = menu.item(PopupMenuItem::new(name(value)).checked(value == current).on_click(move |_, _, cx| {
                        let _ = me.update(cx, |this, cx| {
                            this.status = value.to_owned();
                            this.load(None, cx);
                        });
                    }));
                }
                menu
            })
            .into_any_element()
    }
}

impl Render for DiscoverTournaments {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        // a tournament changed somewhere (gateway): the first page again
        let changed = CHANGED.load(std::sync::atomic::Ordering::Relaxed);
        if changed != self.seen && !self.loading {
            self.seen = changed;
            self.load(None, cx);
        }
        let p = super::colors(cx);
        let view = cx.entity();
        let columns = self.pane.columns(window);

        // the servers tab's header: the sky, the title on its lower part
        let hero = v_flex()
            .gap(px(8.))
            .py(px(24.))
            .px(px(24.))
            .rounded(px(20.))
            .bg(tok::hex(0x141B3A))
            .when(self.live > 0, |d| d.border_1().border_color(tok::rgba(224, 25, 95, 0.35)))
            .child(kit::start(
                div()
                    .text_size(px(36.))
                    .line_height(px(44.))
                    .font_weight(FontWeight::BOLD)
                    .child(kit::plain(&t("Find your next <0>tournament</0>"))),
            ))
            .child(kit::start(
                div()
                    .text_size(px(15.))
                    .line_height(px(22.))
                    .text_color(tok::fg_secondary())
                    .child(kit::says(t("Public tournaments of every server on Zrzur.").into_owned())),
            ));

        // region as Discover's words, the status a word with a list
        let mut words = div().flex().flex_wrap().items_center().gap_x(px(16.)).gap_y(px(4.));
        for value in REGIONS {
            let current = self.region == if value == "All" { "" } else { value };
            let v = view.clone();
            words = words.child(
                div()
                    .id(SharedString::from(format!("discover-region-{value}")))
                    .cursor_pointer()
                    .text_size(px(20.))
                    .line_height(px(28.))
                    .font_weight(FontWeight::BOLD)
                    .text_color(if current { tok::fg_primary() } else { tok::fg_muted() })
                    .hover(|d| d.text_color(tok::fg_primary()))
                    .on_click(move |_, _, cx| {
                        v.update(cx, |this, cx| {
                            this.region = if value == "All" { String::new() } else { value.to_owned() };
                            this.load(None, cx);
                        })
                    })
                    .child(if value == "All" {
                        t("All").into_owned()
                    } else {
                        labels::region(value)
                    }),
            );
        }
        words = words.child(self.status_menu(cx));

        let mut out = v_flex().gap(px(16.)).pb(px(32.)).child(hero).child(words);

        if let Some(_why) = &self.failed {
            let v = view.clone();
            out = out.child(kit::empty_state(
                kit::Art::Offline,
                t("Tournaments couldn't be loaded").into_owned(),
                None,
                Some(
                    parts::button(&p, "discover-tournaments-retry", t("Try again").into_owned(), Variant::Tonal)
                        .on_click(move |_, _, cx| v.update(cx, |this, cx| this.load(None, cx)))
                        .into_any_element(),
                ),
            ));
        } else if self.loading && self.items.is_empty() {
            out = out.child(v_flex().items_center().py(px(36.)).child(kit::progress()));
        } else if self.items.is_empty() {
            let filtered = self.filtered();
            let clear = filtered.then(|| {
                let v = view.clone();
                parts::button(&p, "discover-tournaments-clear", t("Clear filters").into_owned(), Variant::Tonal)
                    .on_click(move |_, _, cx| {
                        v.update(cx, |this, cx| {
                            this.game.clear();
                            this.region.clear();
                            this.status.clear();
                            this.load(None, cx);
                        })
                    })
                    .into_any_element()
            });
            out = out.child(kit::empty_state(
                kit::Art::Search,
                if filtered {
                    t("No tournament matches these filters.")
                } else {
                    t("No public tournaments right now.")
                }
                .into_owned(),
                (!filtered).then(|| t("Public tournaments of every server show here.").into_owned()),
                clear,
            ));
        } else {
            let heading = |icon_name: Option<&'static str>, text: String| {
                kit::start(
                    hrow()
                        .gap(px(6.))
                        .items_center()
                        .text_size(px(18.))
                        .line_height(px(26.))
                        .font_weight(FontWeight::BOLD)
                        .when_some(icon_name, |d, i| d.child(icon(i, 16., tok::fg_primary())))
                        .child(text),
                )
            };
            let items = self.items.clone();
            let featured: Vec<&Value> = items.iter().filter(|i| data::b(i, "featured")).collect();
            let rest: Vec<&Value> = items.iter().filter(|i| !data::b(i, "featured")).collect();
            let wall = |this: &Self, list: &[&Value], cx: &mut Context<Self>| {
                let mut grid = div().grid().grid_cols(columns).gap(px(8.)).w_full();
                for item in list {
                    grid = grid.child(this.card(item, cx));
                }
                grid
            };
            if !featured.is_empty() {
                out = out.child(heading(Some("star"), t_ctx("discover: featured row", "Featured").into_owned()));
                out = out.child(wall(self, &featured, cx));
                if !rest.is_empty() {
                    out = out.child(heading(None, t("All tournaments").into_owned()));
                }
            }
            out = out.child(wall(self, &rest, cx));
            if let Some(next) = self.more.clone() {
                let v = view.clone();
                out = out.child(
                    hrow().justify_center().child(
                        parts::button(&p, "discover-tournaments-more", t("Show more").into_owned(), Variant::Tonal)
                            .when(self.loading, |d| d.opacity(0.5))
                            .on_click(move |_, _, cx| {
                                let next = next.clone();
                                v.update(cx, |this, cx| {
                                    if !this.loading {
                                        this.load(Some(next), cx)
                                    }
                                })
                            }),
                    ),
                );
            }
        }
        out
    }
}
