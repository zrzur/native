//! Friends (the web's `src/interface/Friends.tsx`): the header with the
//! filters Online / All / Pending / Blocked, the search and "Add friend";
//! the groups of people as card rows with their actions; the Spam folder
//! of friend requests (proposal 0026); the empty places with the mascot's
//! moods. "Add friend" opens the web's `AddFriendModal`
//! (`components/modal/modals/AddFriend.tsx`): [`open_add_friend`].

use crate::ui::side::Side as _;
use std::collections::HashSet;

use gpui::{
    AnyElement, App, AppContext, Context, Entity, FontWeight, InteractiveElement, IntoElement,
    ParentElement, Render, SharedString, StatefulInteractiveElement, Styled, Subscription, Window,
    div, prelude::FluentBuilder, px,
};
use gpui_component::{
    Disableable as _, Sizable as _, WindowExt as _,
    button::{Button, ButtonVariants as _},
    input::{Input, InputEvent, InputState},
    v_flex,
};
use zrzur_core::models::{Presence, RelationshipStatus, User};
use zrzur_i18n::t;

use super::avatar::{Ring, presence_of, user_avatar};
use super::home_kit::{self as kit, Art, hrow, icon, tok};
use super::settings::parts::{self, Variant};
use crate::state::{AppState, Phase, Relation, StateEvent};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Page {
    Online,
    All,
    Pending,
    Blocked,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Kind {
    Friend,
    Incoming,
    Outgoing,
    Blocked,
}

pub struct FriendsView {
    state: Entity<AppState>,
    page: Page,
    query: Entity<InputState>,
    show_spam: bool,
    /// Friend requests the server put in the Spam folder (`spamRequests.ts`)
    spam: HashSet<String>,
    spam_loaded: bool,
    /// (lane screens) the page's own width, as last drawn (the web header
    /// reads its own width with a ResizeObserver)
    width: std::rc::Rc<std::cell::Cell<f32>>,
    /// narrow: the search opened in the header in place of the filters
    search_open: bool,
    /// (lane rtlfix) the filters scroll sideways when the header is short
    /// (`ListTabs` overflowX auto); in Arabic it starts at its right end
    tabs_scroll: gpui::ScrollHandle,
    tabs_placed: bool,
    _subs: Vec<Subscription>,
}

impl FriendsView {
    pub fn new(state: Entity<AppState>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let query = cx.new(|cx| InputState::new(window, cx).placeholder(t("Search").into_owned()));
        let subs = vec![
            cx.subscribe_in(&query, window, |_, _, ev: &InputEvent, _, cx| {
                if let InputEvent::Change = ev {
                    cx.notify();
                }
            }),
        ];
        cx.observe(&state, |this: &mut Self, _, cx| {
            this.load_spam(cx);
            cx.notify();
        })
        .detach();
        cx.subscribe_in(
            &state,
            window,
            |this: &mut Self, _, ev: &StateEvent, window, cx| {
                if let StateEvent::Dev(d) = ev {
                    match d.name.as_str() {
                        "tab" => {
                            this.page = match d.arg.as_str() {
                                "all" => Page::All,
                                "pending" => Page::Pending,
                                "blocked" => Page::Blocked,
                                _ => Page::Online,
                            };
                            cx.notify();
                        }
                        "friends-search" => {
                            let q = d.arg.clone();
                            this.query.update(cx, |s, cx| s.set_value(q, window, cx));
                            cx.notify();
                        }
                        "friends-spam" => {
                            this.show_spam = d.arg != "off";
                            cx.notify();
                        }
                        "add-friend" => open_add_friend(window, cx, &this.state),
                        _ => {}
                    }
                }
            },
        )
        .detach();
        let mut this = Self {
            state,
            page: Page::Online,
            query,
            show_spam: false,
            width: Default::default(),
            search_open: false,
            tabs_scroll: gpui::ScrollHandle::new(),
            tabs_placed: false,
            spam: HashSet::new(),
            spam_loaded: false,
            _subs: subs,
        };
        this.load_spam(cx);
        this
    }

    fn load_spam(&mut self, cx: &mut Context<Self>) {
        if self.spam_loaded {
            return;
        }
        let s = self.state.read(cx);
        if s.phase != Phase::Ready || s.api.is_none() {
            return;
        }
        self.spam_loaded = true;
        kit::load(
            &self.state,
            cx,
            |api| async move { api.home_spam_friend_requests().await },
            |this: &mut Self, r, cx| {
                if let Ok(v) = r {
                    this.spam = v
                        .as_array()
                        .into_iter()
                        .flatten()
                        .filter_map(|x| x.as_str().map(str::to_owned))
                        .collect();
                    cx.notify();
                }
            },
        );
    }
}

/// Whether a name or username holds the search's words (`anyTextMatches`:
/// case and Arabic letter forms folded).
fn matches(store: &zrzur_core::Store, user: &User, q: &str) -> bool {
    if q.is_empty() {
        return true;
    }
    let q = fold(q);
    fold(&store.display_name(&user.id, None)).contains(&q) || fold(&user.username).contains(&q)
}

/// Folds case, Arabic diacritics and letter forms (`arabicFold.ts`).
pub fn fold(text: &str) -> String {
    // `foldText` (case, Arabic letter forms and marks), the shared logic
    zrzur_logic::common::arabic_fold::fold_text(text)
}

impl Render for FriendsView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        // (lane buttons) SearchField: 200 -> 300 while focused or holding words
        let search_focused =
            gpui::Focusable::focus_handle(self.query.read(cx), cx).is_focused(window);
        let search_active = search_focused || !self.query.read(cx).value().is_empty();
        let grow_t =
            crate::ui::kit::search_grow::progress("friends-search-t", search_active, window, cx);
        let grow_w =
            crate::ui::kit::search_grow::width("friends-search-w", search_active, window, cx);
        let s = self.state.read(cx);
        let p = super::colors(cx);
        let q = self.query.read(cx).value().trim().to_owned();
        let store = &s.store;

        let mut friends: Vec<&User> = vec![];
        let mut incoming = vec![];
        let mut spam = vec![];
        let mut outgoing = vec![];
        let mut blocked = vec![];
        for u in store.users.values() {
            match u.relationship {
                RelationshipStatus::Friend => friends.push(u),
                RelationshipStatus::Incoming if self.spam.contains(&u.id) => spam.push(u),
                RelationshipStatus::Incoming => incoming.push(u),
                RelationshipStatus::Outgoing => outgoing.push(u),
                RelationshipStatus::Blocked => blocked.push(u),
                _ => {}
            }
        }
        let pending_count = incoming.len();
        let sort = |list: &mut Vec<&User>| {
            list.retain(|u| matches(store, u, &q));
            list.sort_by_cached_key(|u| fold(&store.display_name(&u.id, None)));
        };
        for list in [
            &mut friends,
            &mut incoming,
            &mut spam,
            &mut outgoing,
            &mut blocked,
        ] {
            sort(list);
        }
        let online: Vec<&User> = friends.iter().copied().filter(|u| u.online).collect();

        // ---- header
        // (lane screens) Friends.tsx: the header reads its own width; beside
        // the lists (or in a split side or a part) the page is narrow on a
        // wide screen too. Below 720 the search is an icon that opens in
        // place of the filters; the phone and tablet layouts (and a pane
        // under 520, where the four filters alone fill the header) put the
        // filters and the search on their own rows; the words of "Add
        // friend" from 900.
        let measured = self.width.get();
        let width = if measured > 0. {
            measured
        } else {
            f32::from(window.viewport_size().width) - 332.
        };
        let rows = !crate::ui::screens::desktop() || width < 520.;
        let narrow = width < 720.;
        let show_field = !narrow || self.search_open || !q.is_empty();
        let view = cx.entity();
        let tabs = [
            (Page::Online, t("Online")),
            (Page::All, t("All")),
            (Page::Pending, t("Pending")),
            (Page::Blocked, t("Blocked")),
        ];
        let mut tab_items: Vec<AnyElement> = Vec::new();
        for (page, label) in tabs {
            let selected = self.page == page;
            let v = view.clone();
            tab_items.push(
                hrow()
                    .id(SharedString::from(format!("friends-tab-{page:?}")))
                    .flex_none()
                    .h(px(30.))
                    .px(px(12.))
                    .gap(px(6.))
                    .items_center()
                    .rounded(px(8.))
                    .cursor_pointer()
                    .text_size(px(14.))
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(if selected {
                        tok::fg_primary()
                    } else {
                        tok::fg_secondary()
                    })
                    .when(selected, |d| d.bg(tok::slate1()))
                    .when(!selected, |d| {
                        d.hover(|d| d.bg(tok::nav_hover()).text_color(tok::fg_primary()))
                    })
                    .on_click(move |_, _, cx| {
                        v.update(cx, |this, cx| {
                            this.page = page;
                            cx.notify();
                        })
                    })
                    .child(label.into_owned())
                    .when(page == Page::Pending && pending_count > 0, |d| {
                        d.child(kit::list_count(pending_count))
                    })
                    .into_any_element(),
            );
        }
        // (lane rtlfix) GPUI cannot scroll a reversed row: the strip is laid out
        // left to right with the tabs in reading order for the language, and in
        // Arabic it first shows its right end (the first tab)
        let rtl = crate::ui::is_rtl();
        let tab_count = tab_items.len();
        if rtl {
            tab_items.reverse();
            if !self.tabs_placed {
                self.tabs_scroll.scroll_to_item(tab_count.saturating_sub(1));
                self.tabs_placed = true;
            }
        }
        let tab_row = gpui::div()
            .id("friends-tabs-strip")
            .flex() // ltr-ok: a scrolling strip, ordered by hand above
            .flex_row()
            .items_center()
            .flex_shrink_1()
            .min_w_0()
            .gap(px(4.))
            .overflow_x_scroll()
            .track_scroll(&self.tabs_scroll)
            .children(tab_items);
        let st = self.state.clone();
        let add_button = hrow()
            .id("friends-add")
            .flex_none()
            .h(px(32.))
            .px(px(12.))
            .gap(px(8.))
            .items_center()
            .rounded(px(10.))
            .map(crate::ui::kit::button::filled_look)
            .cursor_pointer()
            .text_size(px(15.))
            .font_weight(FontWeight::SEMIBOLD)
            .tooltip(crate::ui::kit::tooltip::tooltip(
                t("Add friend").into_owned(),
            ))
            .on_click(move |_, window, cx| open_add_friend(window, cx, &st))
            .child(crate::ui::kit::button::on_fill_icon(
                "user-plus",
                16.,
                crate::ui::frame::tok::current().on_accent,
            ))
            // the words come with room (the main area is 900 wide or more)
            .when(width >= 900., |d| d.child(t("Add friend").into_owned()));
        let search_box = || {
            crate::ui::kit::search_grow::field("friends-search", grow_t).child(
                div().flex_1().min_w_0().child(
                    Input::new(&self.query)
                        .appearance(false)
                        .small()
                        .cleanable(true),
                ),
            )
        };
        let v = view.clone();
        let search_icon = div()
            .id("friends-search-icon")
            .flex_none()
            .size(px(32.))
            .flex()
            .items_center()
            .justify_center()
            .rounded(px(8.))
            .cursor_pointer()
            .hover(|d| d.bg(tok::nav_hover()))
            .tooltip(crate::ui::kit::tooltip::tooltip(t("Search").into_owned()))
            .on_click(move |_, window, cx| {
                v.update(cx, |this, cx| {
                    this.search_open = true;
                    this.query.update(cx, |i, cx| i.focus(window, cx));
                    cx.notify();
                })
            })
            .child(icon("magnifying-glass", 18., tok::fg_secondary()));
        let divider = || {
            div()
                .flex_none()
                .w(px(1.))
                .h(px(20.))
                .mx(px(4.))
                .bg(tok::slate2())
        };
        let title_text = t("Friends").into_owned();
        // the title keeps its word; the filters scroll instead (ListTabs)
        let title = kit::header_title(title_text, 16.);
        let mut header = kit::page_header("users").child(title);
        let mut filters = None;
        if rows {
            header = header.child(div().flex_1());
            filters = Some(
                v_flex()
                    .w_full()
                    .gap(px(8.))
                    .pt(px(8.))
                    .px(px(16.))
                    .pb(px(12.))
                    .border_b_1()
                    .border_color(tok::border_subtle())
                    .child(hrow().w_full().child(tab_row))
                    .child(search_box().w_full().h(px(44.))),
            );
        } else if narrow && show_field {
            header = header
                .child(divider())
                .child(search_box().flex_1().min_w_0());
        } else {
            header = header.child(divider()).child(tab_row).child(div().flex_1());
            header = if show_field {
                header.child(search_box().flex_shrink_1().w(px(grow_w)).min_w(px(120.)))
            } else {
                header.child(search_icon)
            };
        }
        // web `Header`: `overflow: hidden`, so a pane too narrow for the
        // title, the filters and the button clips at its own edge instead of
        // drawing past it (lane rtlfix)
        let header = header.overflow_hidden().child(add_button);
        // an empty search closes again when it loses the keyboard (`onBlur`)
        if q.is_empty()
            && self.search_open
            && (!narrow
                || !gpui::Focusable::focus_handle(self.query.read(cx), cx).is_focused(window))
        {
            self.search_open = false;
        }
        let probe_w = self.width.clone();
        let probe = gpui::canvas(
            move |b, window, cx| {
                let w = f32::from(b.size.width);
                if (probe_w.get() - w).abs() > 0.5 {
                    probe_w.set(w);
                    crate::ui::kit::remeasure::redraw(window, cx);
                }
            },
            |_, _, _, _| {},
        )
        .absolute()
        .size_full();

        // ---- results
        let add_action = |label: String, st: Entity<AppState>| -> AnyElement {
            parts::button(&p, "friends-empty-add", label, Variant::Tonal)
                .on_click(move |_, window, cx| open_add_friend(window, cx, &st))
                .into_any_element()
        };
        let searching = !q.is_empty();
        let no_match = || t("No one matches that search").into_owned();
        let mut results = v_flex().w_full().flex_grow_1();
        match self.page {
            Page::Online => {
                results = if online.is_empty() {
                    results.child(kit::centered(if searching {
                        kit::empty_state(Art::Search, no_match(), None, None)
                    } else {
                        kit::empty_state(
                            Art::Online,
                            t("No friends online right now").into_owned(),
                            Some(
                                t("When your friends come online, they show up here.").into_owned(),
                            ),
                            Some(add_action(
                                t("Add a friend").into_owned(),
                                self.state.clone(),
                            )),
                        )
                    }))
                } else {
                    results.child(self.group(t("Online").into_owned(), &online, Kind::Friend, cx))
                };
            }
            Page::All => {
                results = if friends.is_empty() {
                    results.child(kit::centered(if searching {
                        kit::empty_state(Art::Search, no_match(), None, None)
                    } else {
                        kit::empty_state(
                            Art::Friends,
                            t("Your friends list is empty").into_owned(),
                            Some(
                                t("Add people by their username to chat, call and play together.")
                                    .into_owned(),
                            ),
                            Some(add_action(t("Add friend").into_owned(), self.state.clone())),
                        )
                    }))
                } else {
                    results.child(self.group(
                        t("All friends").into_owned(),
                        &friends,
                        Kind::Friend,
                        cx,
                    ))
                };
            }
            Page::Pending => {
                let spam_len = spam.len();
                let spam_toggle = |show: bool| -> AnyElement {
                    let v = view.clone();
                    div()
                        .id("friends-spam-toggle")
                        .flex_none()
                        .mx_auto()
                        .my(px(8.))
                        .px(px(12.))
                        .h(px(32.))
                        .flex()
                        .items_center()
                        .rounded(px(10.))
                        .cursor_pointer()
                        .text_size(px(13.))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(tok::fg_secondary())
                        .hover(|d| d.bg(tok::nav_hover()).text_color(tok::fg_primary()))
                        .on_click(move |_, _, cx| {
                            v.update(cx, |this, cx| {
                                this.show_spam = !this.show_spam;
                                cx.notify();
                            })
                        })
                        .child(if show {
                            t("Hide spam requests").into_owned()
                        } else {
                            super::tf("Show spam requests ({0})", &[kit::n(spam_len as i64)])
                        })
                        .into_any_element()
                };
                if incoming.is_empty()
                    && outgoing.is_empty()
                    && !(self.show_spam && !spam.is_empty())
                {
                    results = results.child(kit::centered(kit::empty_state(
                        Art::Pending,
                        t("No pending requests").into_owned(),
                        Some(t("Friend requests you send or receive wait here.").into_owned()),
                        (!spam.is_empty()).then(|| spam_toggle(self.show_spam)),
                    )));
                } else {
                    if !incoming.is_empty() {
                        results = results.child(self.group(
                            t("Incoming").into_owned(),
                            &incoming,
                            Kind::Incoming,
                            cx,
                        ));
                    }
                    if !outgoing.is_empty() {
                        results = results.child(self.group(
                            t("Outgoing").into_owned(),
                            &outgoing,
                            Kind::Outgoing,
                            cx,
                        ));
                    }
                    if !spam.is_empty() {
                        results = results.child(spam_toggle(self.show_spam));
                        if self.show_spam {
                            results = results.child(self.group(
                                t("Spam requests").into_owned(),
                                &spam,
                                Kind::Incoming,
                                cx,
                            ));
                        }
                    }
                }
            }
            Page::Blocked => {
                results = if blocked.is_empty() {
                    results.child(kit::centered(kit::empty_state(
                        Art::Blocked,
                        t("You haven't blocked anyone").into_owned(),
                        Some(t("Blocked people can't message you or send requests.").into_owned()),
                        None,
                    )))
                } else {
                    results.child(self.group(
                        t("Blocked").into_owned(),
                        &blocked,
                        Kind::Blocked,
                        cx,
                    ))
                };
            }
        }

        v_flex()
            .relative()
            .size_full()
            .bg(tok::bg_page())
            .text_color(tok::fg_primary())
            .child(probe)
            .child(header)
            .children(filters)
            .child(
                div()
                    .id("friends-scroll")
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .px(px(12.))
                    .child(
                        v_flex()
                            .w_full()
                            .min_h_full()
                            .pt(px(16.))
                            .px(px(24.))
                            .pb(px(32.))
                            .child(results),
                    ),
            )
    }
}

/// Keeps an empty place in the middle of what is left of the page.
impl FriendsView {
    /// `Group`: "Title — N", then the people as rows on one card.
    fn group(&self, title: String, users: &[&User], kind: Kind, cx: &Context<Self>) -> AnyElement {
        let mut rows = v_flex()
            .w_full()
            .rounded(px(crate::ui::kit::shape::card()))
            .border_1()
            .border_color(tok::card_border())
            .bg(tok::box_bg())
            .overflow_hidden();
        for (i, user) in users.iter().enumerate() {
            rows = rows.child(self.person(user, kind, i > 0, i + 1 == users.len(), cx));
        }
        v_flex()
            .w_full()
            .max_w(px(860.))
            .mx_auto()
            .mb(px(20.))
            .child(kit::start(
                div()
                    .px(px(4.))
                    .pb(px(8.))
                    .text_size(px(12.))
                    .line_height(px(16.))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(tok::fg_muted())
                    .child(format!("{title} — {}", users.len())),
            ))
            .child(rows)
            .into_any_element()
    }

    /// `Person`: one row with what can be done with that person.
    fn person(
        &self,
        user: &User,
        kind: Kind,
        hairline: bool,
        last: bool,
        cx: &Context<Self>,
    ) -> AnyElement {
        let s = self.state.read(cx);
        let p = super::colors(cx);
        let name = crate::ui::people::name_in(&s.store, &user.id, None);
        let status = match kind {
            Kind::Incoming => t("Incoming friend request").into_owned(),
            Kind::Outgoing => t("Outgoing friend request").into_owned(),
            Kind::Blocked => t("Blocked").into_owned(),
            Kind::Friend => user
                .status
                .as_ref()
                .and_then(|st| st.text.clone())
                .filter(|t| !t.trim().is_empty())
                .unwrap_or_else(|| {
                    if user.online {
                        match user.status.as_ref().and_then(|st| st.presence.clone()) {
                            Some(Presence::Busy) => t("Do not disturb"),
                            Some(Presence::Idle) => t("Idle"),
                            Some(Presence::Focus) => t("Focus"),
                            _ => t("Online"),
                        }
                        .into_owned()
                    } else {
                        t("Offline").into_owned()
                    }
                }),
        };
        let uid = user.id.clone();
        let group: SharedString = format!("friend-row-{uid}").into();
        let st = self.state.clone();

        let mut actions = hrow().flex_none().gap(px(8.)).items_center();
        let act = |key: &str,
                   ic: &'static str,
                   tip: String,
                   hover: gpui::Hsla,
                   action: Option<Relation>| {
            let (st, uid) = (self.state.clone(), uid.clone());
            kit::round_action(SharedString::from(format!("friend-{key}-{uid}")), ic, hover)
                .tooltip(crate::ui::kit::tooltip::tooltip(tip.clone()))
                .on_click(move |_, _, cx| {
                    cx.stop_propagation();
                    st.update(cx, |s, cx| match action {
                        Some(r) => s.relation(r, &uid, cx),
                        None => s.open_dm(&uid, cx),
                    })
                })
        };
        actions = match kind {
            Kind::Friend => actions.child(act(
                "message",
                "chat-circle",
                t("Message").into_owned(),
                tok::accent_text(),
                None,
            )),
            Kind::Incoming => actions
                .child(act(
                    "accept",
                    "check",
                    t("Accept").into_owned(),
                    tok::success(),
                    Some(Relation::Accept),
                ))
                .child(act(
                    "ignore",
                    "x",
                    t("Ignore").into_owned(),
                    tok::danger(),
                    Some(Relation::Remove),
                )),
            Kind::Outgoing => actions.child(act(
                "cancel",
                "x",
                t("Cancel request").into_owned(),
                tok::danger(),
                Some(Relation::Remove),
            )),
            Kind::Blocked => {
                let (st, uid) = (self.state.clone(), uid.clone());
                actions.child(
                    parts::button(
                        &p,
                        SharedString::from(format!("friend-unblock-{uid}")),
                        t("Unblock").into_owned(),
                        Variant::Tonal,
                    )
                    .h(px(28.))
                    .text_size(px(13.))
                    .on_click(move |_, _, cx| {
                        cx.stop_propagation();
                        st.update(cx, |s, cx| s.relation(Relation::Unblock, &uid, cx))
                    }),
                )
            }
        };
        actions = actions.child(more_button(&self.state, user, kind));

        let presence = (kind == Kind::Friend).then(|| presence_of(&p, Some(user)));
        let name_look = crate::ui::profile::name_style::NameLook::of(user.style.as_ref(), true);
        let styled =
            name_look.font.is_some() || name_look.has_own_colour() || name_look.effect.is_some();
        hrow()
            .id(SharedString::from(format!("friend-{uid}")))
            .group(group.clone())
            .relative()
            .h(px(62.))
            .px(px(14.))
            .gap(px(12.))
            .items_center()
            .cursor_pointer()
            // (lane detailA) the card's corners on the first / last row's hover fill
            .when(!hairline, |d| {
                d.rounded_t(px(crate::ui::kit::shape::card() - 1.))
            })
            .when(last, |d| {
                d.rounded_b(px(crate::ui::kit::shape::card() - 1.))
            })
            .hover(|d| d.bg(tok::card_bg_hover()))
            .on_click({
                let uid = uid.clone();
                move |_, window, cx| super::profile::open(window, cx, &st, &uid, None)
            })
            .when(hairline, |d| {
                d.child(
                    div()
                        .absolute()
                        .top_0()
                        .at_start_edge(px(62.))
                        .at_end_edge(px(14.))
                        .h(px(1.))
                        .bg(tok::border_subtle()),
                )
            })
            // (lane worn) `AvatarDecoration size 36` round the picture
            .child(crate::ui::profile::worn::person(
                s,
                user.style.as_ref(),
                36.,
                &format!("friend:{uid}"),
                user_avatar(s, &uid, None),
                presence,
                Ring::on(tok::box_bg()).hover(group.clone(), tok::card_bg_hover()),
                &p,
                cx,
            ))
            .child(
                v_flex()
                    .flex_1()
                    .min_w_0()
                    .child(
                        hrow()
                            .gap(px(6.))
                            .items_baseline()
                            .min_w_0()
                            // (lane worn) `<b style={nameStyle(user.style)}>`
                            .child(if styled {
                                div()
                                    .flex()
                                    .flex_shrink_1()
                                    .min_w_0()
                                    .overflow_hidden().map(crate::ui::profile::name_style::room)
                                    .child(crate::ui::profile::name_style::styled_name(
                                        name.clone(),
                                        name_look,
                                        16.,
                                        20.,
                                        FontWeight::SEMIBOLD,
                                        tok::fg_primary(),
                                    ))
                            } else {
                                kit::auto_dir(&name)
                                    .flex_shrink_1()
                                    .min_w_0()
                                    .truncate()
                                    .text_size(px(16.))
                                    .line_height(px(20.))
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_color(tok::fg_primary())
                            })
                            .child(
                                div()
                                    .flex_none()
                                    .opacity(0.)
                                    .group_hover(group, |d| d.opacity(1.))
                                    .text_size(px(14.))
                                    .text_color(tok::fg_muted())
                                    .child(user.username.clone()),
                            ),
                    )
                    .child(
                        div()
                            .min_w_0()
                            .truncate()
                            .text_size(px(14.))
                            .line_height(px(18.))
                            .text_color(tok::fg_muted())
                            .child(super::sidebar::status_words(
                                s,
                                (kind == Kind::Friend).then_some(user),
                                &status,
                                16.,
                            )),
                    ),
            )
            .child(actions)
            .into_any_element()
    }
}

/// "More": the person's menu, the web's full `UserContextMenu` at the
/// pointer (`contextMenuHandler: "click"`), the same one as everywhere else
fn more_button(state: &Entity<AppState>, user: &User, _kind: Kind) -> impl IntoElement {
    let (st, uid) = (state.clone(), user.id.clone());
    Button::new(SharedString::from(format!("friend-more-{uid}")))
        .ghost()
        .small()
        // (lane buttons) no icon in a circle (Maher): the kit button radius
        .rounded(px(crate::ui::kit::shape::button()))
        .size(px(34.))
        .bg(tok::slate1())
        .border_1()
        .border_color(tok::btn_surface_border())
        .tooltip(t("More").into_owned())
        .child(icon("dots-three-vertical", 18., tok::icon_neutral()))
        .on_click(move |ev, window, cx| {
            cx.stop_propagation();
            crate::ui::menus::open_user_menu(
                &st,
                crate::ui::menus::UserMenuTarget {
                    user: uid.clone(),
                    ..Default::default()
                },
                ev.position(),
                window,
                cx,
            )
        })
}

// ------------------------------------------------------------ add friend

/// Opens "Add a new friend" (`AddFriendModal`): a username, then the
/// request; an official account says it cannot be added.
pub fn open_add_friend(window: &mut Window, cx: &mut App, state: &Entity<AppState>) {
    // the dialog lane's port (modals/account.rs `AddFriendModal`)
    super::modals::account::open_add_friend(window, cx, state);
}

/// The older local dialog, kept until the account port is checked by hand.
#[allow(dead_code)]
fn open_add_friend_local(window: &mut Window, cx: &mut App, state: &Entity<AppState>) {
    let view = cx.new(|cx| AddFriend::new(state.clone(), window, cx));
    super::modals::show(
        window,
        cx,
        Some(t("Add a new friend").into_owned()),
        420.,
        view.clone(),
    );
    view.read(cx)
        .name
        .clone()
        .update(cx, |s, cx| s.focus(window, cx));
}

pub struct AddFriend {
    state: Entity<AppState>,
    name: Entity<InputState>,
    pending: bool,
    error: Option<String>,
    _subs: Vec<Subscription>,
}

impl AddFriend {
    fn new(state: Entity<AppState>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let name = cx.new(|cx| InputState::new(window, cx).placeholder(t("username").into_owned()));
        let subs = vec![cx.subscribe_in(
            &name,
            window,
            |this: &mut Self, _, ev: &InputEvent, window, cx| match ev {
                InputEvent::PressEnter { .. } => this.submit(window, cx),
                InputEvent::Change => cx.notify(),
                _ => {}
            },
        )];
        Self {
            state,
            name,
            pending: false,
            error: None,
            _subs: subs,
        }
    }

    fn submit(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let username = self.name.read(cx).value().trim().to_owned();
        if username.is_empty() || self.pending {
            return;
        }
        let Some(api) = self.state.read(cx).api.clone() else {
            return;
        };
        self.pending = true;
        self.error = None;
        cx.notify();
        let handle = window.window_handle();
        cx.spawn(
            async move |this: gpui::WeakEntity<Self>, cx: &mut gpui::AsyncApp| {
                let result =
                    crate::runtime::run(async move { api.send_friend_request(&username).await })
                        .await;
                let _ = handle.update(cx, |_, window, cx| {
                    let _ = this.update(cx, |this, cx| {
                        this.pending = false;
                        match result {
                            Ok(Ok(user)) => {
                                this.state.update(cx, |s, cx| {
                                    s.store.upsert_user(user);
                                    cx.notify();
                                });
                                window.close_dialog(cx);
                            }
                            Ok(Err(e)) if e.kind().as_deref() == Some("OfficialAccount") => {
                                this.error = Some(
                                    t("This is an official Zrzur account. It can't be added.")
                                        .into_owned(),
                                );
                            }
                            Ok(Err(e)) => this.error = Some(super::modals::error_message(&e)),
                            Err(e) => this.error = Some(e.to_string()),
                        }
                        cx.notify();
                    });
                });
            },
        )
        .detach();
    }
}

impl Render for AddFriend {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let p = super::colors(cx);
        let empty = self.name.read(cx).value().trim().is_empty();
        v_flex()
            .gap(px(12.))
            .child(
                v_flex()
                    .gap(px(6.))
                    .child(kit::start(
                        div()
                            .text_size(px(13.))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(p.fg_secondary)
                            .child(t("Username").into_owned()),
                    ))
                    .child(
                        crate::ui::kit::TextField::new("add-friend-name", &self.name)
                            .disabled(self.pending),
                    ),
            )
            .when_some(self.error.clone(), |d, e| {
                d.child(kit::start(
                    div().text_size(px(13.)).text_color(tok::danger()).child(e),
                ))
            })
            .child(
                hrow()
                    .map(crate::ui::kit::justify_row_end)
                    .gap(px(8.))
                    .child(
                        Button::new("add-friend-close")
                            .ghost()
                            .label(t("Close").into_owned())
                            .on_click(|_, window, cx| window.close_dialog(cx)),
                    )
                    .child(
                        Button::new("add-friend-send")
                            .primary()
                            .label(t("Send request").into_owned())
                            .loading(self.pending)
                            .disabled(empty || self.pending)
                            .on_click(cx.listener(|this, _, window, cx| this.submit(window, cx))),
                    ),
            )
    }
}
