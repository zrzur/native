//! (lane studio) `studio/StudioHome.tsx`: what the creator has, by state,
//! whatever waits for them on top, and one way to start a new design;
//! with `parts.tsx` `Thumb`.

use gpui::{
    AnyElement, App, Context, FontWeight, InteractiveElement, IntoElement, ObjectFit,
    ParentElement, StatefulInteractiveElement, Styled, StyledImage, Window, div, img,
    linear_color_stop, linear_gradient, prelude::FluentBuilder, px, relative,
};
use gpui_component::{input::Input, v_flex};
use serde_json::Value;
use zrzur_i18n::t;

use super::parts::{self, Tone, num, s};
use super::{Load, Place, Studio, dialogs, sid};
use crate::ui::home_kit::{self as kit, hrow, tok};
use crate::ui::kit::{Button, ButtonSize, ButtonVariant};

/// `STUDIO_PAGE`: designs shown at once, and added by Show more.
pub const PAGE: usize = 25;

/// `STUDIO_MAX_ITEMS`
const MAX_ITEMS: i64 = 50;

/// `STUDIO_FILTERS`: no review step for creators (no "In review", "Needs you").
pub const FILTERS: [&str; 4] = ["all", "drafts", "published", "withdrawn"];

fn filter_label(id: &str) -> String {
    match id {
        "drafts" => t("Drafts"),
        "review" => t("In review"),
        "attention" => t("Needs you"),
        "published" => t("Published"),
        "withdrawn" => t("Withdrawn"),
        _ => t("All"),
    }
    .into_owned()
}

/// `--z-designs-art-ground`
pub(crate) fn art_ground() -> gpui::Hsla {
    tok::hex(0x1a1c2b)
}

/// `kinds()`: the types this server takes.
pub(crate) fn kinds(studio: &Studio, cx: &App) -> Vec<&'static str> {
    let (effects, frames) = (studio.effects(cx), studio.frames(cx));
    super::KINDS
        .into_iter()
        .filter(|k| (*k != "effects" || effects) && (*k != "frames" || frames))
        .collect()
}

fn counts(items: &[Value]) -> [usize; 6] {
    // all, drafts, review, attention, published, withdrawn
    let mut c = [items.len(), 0, 0, 0, 0, 0];
    for item in items {
        for tab in parts::filters_of(item) {
            let i = match tab {
                "drafts" => 1,
                "review" => 2,
                "attention" => 3,
                "published" => 4,
                _ => 5,
            };
            c[i] += 1;
        }
    }
    c
}

fn count_of(c: &[usize; 6], id: &str) -> usize {
    match id {
        "drafts" => c[1],
        "review" => c[2],
        "attention" => c[3],
        "published" => c[4],
        "withdrawn" => c[5],
        _ => c[0],
    }
}

/// `list()` under the tab, type and search.
pub(crate) fn list(studio: &Studio) -> Vec<&Value> {
    parts::studio_list(studio.items(), studio.filter, studio.kind, &studio.asked)
}

/// `shownDeletable()`
pub(crate) fn deletable_shown(studio: &Studio) -> Vec<&Value> {
    let ro = studio.read_only();
    list(studio)
        .into_iter()
        .filter(|i| parts::actions_of(i, ro).remove)
        .collect()
}

/// `pickedItems()`: the picked designs still in the list.
pub(crate) fn picked_items(studio: &Studio) -> Vec<Value> {
    let ro = studio.read_only();
    studio
        .items()
        .iter()
        .filter(|i| studio.picked.contains(s(i, "_id")) && parts::actions_of(i, ro).remove)
        .cloned()
        .collect()
}

/// `removePicked`: delete for good, three at a time; a design out in
/// Designs is withdrawn first when the server asks for that.
pub(crate) fn remove_picked(studio: &mut Studio, cx: &mut Context<Studio>) {
    let items = picked_items(studio);
    if items.is_empty() || studio.removing.is_some() {
        return;
    }
    studio.remove_failed = 0;
    studio.removing = Some((0, items.len()));
    cx.notify();
    let Some(api) = studio.state.read(cx).api.clone() else {
        return;
    };
    cx.spawn(
        async move |this: gpui::WeakEntity<Studio>, cx: &mut gpui::AsyncApp| {
            let mut gone: Vec<String> = vec![];
            for chunk in items.chunks(3) {
                let mut jobs = vec![];
                for item in chunk.iter().cloned() {
                    let api = api.clone();
                    jobs.push(crate::runtime::run(async move {
                        let id = s(&item, "_id").to_owned();
                        match api.delete_community_item(&id).await {
                            Ok(()) => Ok(id),
                            // out in Designs: withdrawn, then deleted
                            Err(e) if s(&item, "status") == "Archived" => Err(e),
                            Err(_) => {
                                api.archive_community_item(&id).await?;
                                api.delete_community_item(&id).await.map(|_| id)
                            }
                        }
                    }));
                }
                for job in jobs {
                    let ok = match job.await {
                        Ok(Ok(id)) => {
                            gone.push(id);
                            true
                        }
                        _ => false,
                    };
                    let _ = this.update(cx, |v, cx| {
                        if !ok {
                            v.remove_failed += 1;
                        }
                        if let Some((done, _)) = &mut v.removing {
                            *done += 1;
                        }
                        cx.notify();
                    });
                }
            }
            let _ = this.update(cx, |v, cx| {
                for id in &gone {
                    v.picked.remove(id);
                }
                if let Load::Done(list) = &mut v.mine {
                    list.retain(|i| !gone.iter().any(|g| g == s(i, "_id")));
                }
                v.removing = None;
                if !gone.is_empty() {
                    // the design limit counts fewer now
                    v.refresh_perms(cx);
                }
                if v.remove_failed == 0 {
                    v.close_asks += 1;
                }
                cx.notify();
            });
        },
    )
    .detach();
}

/// `Thumb`: a design's art, small in the list, large beside its history.
pub(crate) fn thumb(
    studio: &mut Studio,
    item: &Value,
    large: bool,
    cx: &mut Context<Studio>,
) -> AnyElement {
    let p = crate::ui::colors(cx);
    let kind = s(item, "kind").to_owned();
    let status = s(item, "status");
    let pending_file = (status == "Published")
        .then(|| item.get("pending").and_then(|p| p.get("file")))
        .flatten()
        .filter(|f| f.is_object());
    let file = pending_file
        .or_else(|| item.get("file"))
        .cloned()
        .unwrap_or(Value::Null);
    let file_id = s(&file, "_id").to_owned();
    let private_creator = studio.creator() == Some("Suspended");
    let public = !private_creator && status == "Published" && pending_file.is_none();
    let base = studio
        .state
        .read(cx)
        .config
        .as_ref()
        .and_then(|c| c.files_url())
        .map(|b| b.trim_end_matches('/').to_owned());
    let safe = !file_id.is_empty()
        && file_id
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-');
    let url_of = |bucket: &str, original: bool| {
        base.as_ref().filter(|_| safe).map(|b| {
            format!(
                "{b}/{bucket}/{file_id}{}",
                if original { "/original" } else { "" }
            )
        })
    };
    // a still in the list (public: the media server's still; private: the
    // file itself, with the session); an effect shows its still frame
    let source = if kind == "Effect" {
        url_of("effects", false)
    } else {
        url_of("decorations", !public)
    };
    let picture: Option<gpui::ImageSource> = match source {
        Some(u) if public => Some(u.into()),
        Some(u) => studio.private_image(&u, cx).map(Into::into),
        None => None,
    };
    let (avatar, name) = studio.wearer(cx);
    let art: AnyElement = match (kind.as_str(), picture) {
        (_, None) => div().into_any_element(),
        ("Decoration", Some(src)) => {
            let size = if large { 96. } else { 32. };
            div()
                .relative()
                .size(px(size))
                .flex()
                .items_center()
                .justify_center()
                .child(crate::ui::avatar::avatar(avatar, size, &p, None))
                .child(
                    img(src)
                        .absolute()
                        .size(px(size * 1.5))
                        .left(px(-size * 0.25))
                        .top(px(-size * 0.25))
                        .object_fit(ObjectFit::Contain),
                )
                .into_any_element()
        }
        ("Effect", Some(src)) => {
            let h = if large { 320. } else { 48. };
            div()
                .h(px(h))
                .w(px(h * 9. / 16.))
                .rounded(px(10.))
                .overflow_hidden()
                .bg(p.bg_app)
                .child(img(src).size_full().object_fit(ObjectFit::Cover))
                .into_any_element()
        }
        (_, Some(src)) => {
            // `NameplateArt`: the plate behind a member-list row
            let rtl = crate::ui::is_rtl();
            let fade = linear_gradient(
                if rtl { 270. } else { 90. },
                linear_color_stop(p.bg_sidebar, 0.),
                linear_color_stop(p.bg_sidebar.opacity(0.), 0.65),
            );
            hrow()
                .relative()
                .w_full()
                .h(px(48.))
                .px(px(10.))
                .gap(px(10.))
                .items_center()
                .rounded(px(10.))
                .overflow_hidden()
                .bg(p.bg_sidebar)
                .child(
                    img(src)
                        .absolute()
                        .inset_0()
                        .size_full()
                        .object_fit(ObjectFit::Cover),
                )
                .child(div().absolute().inset_0().bg(fade))
                .child(crate::ui::avatar::avatar(
                    avatar,
                    if large { 30. } else { 22. },
                    &p,
                    None,
                ))
                .child(
                    div()
                        .min_w_0()
                        .overflow_hidden()
                        .text_ellipsis()
                        .whitespace_nowrap()
                        .text_size(px(if large { 14. } else { 12. }))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(gpui::white())
                        .child(kit::rtl_line(&name)),
                )
                .into_any_element()
        }
    };
    div()
        .flex()
        .flex_none()
        .items_center()
        .justify_center()
        .rounded(px(10.))
        .overflow_hidden()
        .bg(art_ground())
        .when(!large, |d| d.w(px(88.)).h(px(56.)).p(px(4.)))
        .when(large, |d| d.w_full().min_h(px(240.)).p(px(24.)))
        .child(art)
        .into_any_element()
}

fn tab(
    id: &'static str,
    label: String,
    count: usize,
    on: bool,
    me: gpui::WeakEntity<Studio>,
) -> AnyElement {
    let accent = tok::accent();
    hrow()
        .id(sid("studio-tab", id))
        .flex_none()
        .items_center()
        .gap(px(8.))
        .h(px(44.))
        .px(px(12.))
        .border_b(px(2.))
        .border_color(if on {
            accent
        } else {
            gpui::transparent_black()
        })
        .text_size(px(14.))
        .font_weight(if on {
            FontWeight::SEMIBOLD
        } else {
            FontWeight::MEDIUM
        })
        .text_color(if on {
            tok::fg_primary()
        } else {
            tok::fg_secondary()
        })
        .whitespace_nowrap()
        .cursor_pointer()
        .hover(|d| d.text_color(tok::fg_primary()))
        .on_click(move |_, _, cx| {
            let _ = me.update(cx, |v, cx| {
                v.filter = id;
                v.shown = PAGE;
                cx.notify();
            });
        })
        .child(label)
        .child(parts::count_chip(count))
        .into_any_element()
}

fn chip(id: &'static str, label: String, on: bool, me: gpui::WeakEntity<Studio>) -> AnyElement {
    div()
        .id(sid("studio-kind", id))
        .flex_none()
        .flex()
        .items_center()
        .h(px(32.))
        .px(px(12.))
        .rounded(px(999.))
        .border_1()
        .border_color(if on {
            tok::accent()
        } else {
            tok::border_subtle()
        })
        .when(on, |d| d.bg(tok::accent_14()))
        .text_size(px(13.))
        .text_color(if on {
            tok::accent_text()
        } else {
            tok::fg_secondary()
        })
        .whitespace_nowrap()
        .cursor_pointer()
        .when(!on, |d| d.hover(|d| d.text_color(tok::fg_primary())))
        .on_click(move |_, _, cx| {
            let _ = me.update(cx, |v, cx| {
                v.kind = id;
                v.shown = PAGE;
                cx.notify();
            });
        })
        .child(label)
        .into_any_element()
}

/// One column of the list's grid (`28px 88px 1.6fr 1fr 120px 140px auto`).
fn col(width: Option<f32>, grow: f32) -> gpui::Div {
    let mut d = div().min_w_0();
    match width {
        Some(w) => d = d.flex_none().w(px(w)),
        None => {
            d = d.flex_basis(relative(0.));
            d.style().flex_grow = Some(grow);
            d.style().flex_shrink = Some(1.);
        }
    }
    d
}

pub fn render(studio: &mut Studio, window: &mut Window, cx: &mut Context<Studio>) -> AnyElement {
    let me = cx.entity().downgrade();
    let read_only = studio.read_only();
    let items: Vec<Value> = studio.items().to_vec();
    let c = counts(&items);
    let perms = studio.perms().cloned().unwrap_or(Value::Null);
    // the studio's own width: the window less the rail and the page's sides
    let narrow = f32::from(window.viewport_size().width) - 72. - 64. < 760.;

    // ---- crumbs and head
    let leave = me.clone();
    let crumbs = parts::crumbs(
        vec![(
            "studio-crumb-designs".into(),
            t("Designs").into_owned(),
            Box::new(move |_, cx| {
                let _ = leave.update(cx, |v, cx| v.leave(cx));
            }),
        )],
        t("Creator Studio").into_owned(),
    );
    let mut actions: Vec<AnyElement> = vec![];
    {
        let m = me.clone();
        actions.push(
            Button::new("studio-specs")
                .variant(ButtonVariant::Tonal)
                .icon("download-simple")
                .label(t("Specs and templates").into_owned())
                .on_click(move |_, window, cx| {
                    dialogs::open(window, cx, m.clone(), dialogs::Ask::Specs)
                })
                .into_any_element(),
        );
    }
    if !read_only {
        let (pack, new) = (me.clone(), me.clone());
        actions.push(
            Button::new("studio-pack")
                .variant(ButtonVariant::Tonal)
                .icon("archive")
                .label(t("Upload pack").into_owned())
                .on_click(move |_, _, cx| {
                    let _ = pack.update(cx, |v, cx| v.go(Place::Pack, cx));
                })
                .into_any_element(),
        );
        actions.push(
            Button::new("studio-new")
                .variant(ButtonVariant::Filled)
                .icon("plus")
                .label(t("New design").into_owned())
                .on_click(move |_, _, cx| {
                    let _ = new.update(cx, |v, cx| v.go(Place::New(None), cx));
                })
                .into_any_element(),
        );
    }
    let head = parts::page_head(t("Creator Studio"), None, actions);

    // ---- stats
    let worn: i64 = items
        .iter()
        .filter(|i| s(i, "status") == "Published")
        .map(parts::popularity)
        .sum();
    let kept = (c[0] - c[5]) as i64;
    let mut cells: Vec<(String, String)> = vec![
        (num(c[4] as i64), t("Published").into_owned()),
        (num(c[1] as i64), t("Drafts").into_owned()),
        (num(worn), t("Worn by").into_owned()),
    ];
    if perms.get("unlimited_designs").and_then(Value::as_bool) == Some(true) {
        cells.push(("∞".into(), t("No limits").into_owned()));
    } else {
        let max = perms
            .get("max_designs")
            .and_then(Value::as_i64)
            .unwrap_or(MAX_ITEMS);
        cells.push((
            format!("{} / {}", num(kept), num(max)),
            t("Of your design limit").into_owned(),
        ));
        if let Some(per_day) = perms
            .get("max_designs_per_day")
            .and_then(Value::as_i64)
            .filter(|n| *n > 0)
        {
            let today = perms
                .get("designs_today")
                .and_then(Value::as_i64)
                .unwrap_or(0);
            cells.push((
                format!("{} / {}", num(today), num(per_day)),
                t("Made today").into_owned(),
            ));
        }
    }
    let cell_count = cells.len();
    let stat = |i: usize, (big, small): (String, String)| {
        v_flex()
            .min_w_0()
            .when(!narrow, |d| {
                d.flex_1().px(px(20.)).py(px(16.)).when(i > 0, |d| {
                    if crate::ui::is_rtl() {
                        d.border_r_1()
                    } else {
                        d.border_l_1()
                    }
                })
            })
            .when(narrow, |d| {
                d.p(px(16.))
                    .w(if i + 1 == cell_count && cell_count % 2 == 1 {
                        relative(1.)
                    } else {
                        relative(0.5)
                    })
                    .when(i % 2 == 1, |d| {
                        if crate::ui::is_rtl() {
                            d.border_r_1()
                        } else {
                            d.border_l_1()
                        }
                    })
                    .when(i >= 2, |d| d.border_t_1())
            })
            .border_color(tok::border_subtle())
            // the figures read left to right (`dir="ltr"`) at the start
            .child(
                kit::start(div())
                    .text_size(px(22.))
                    .line_height(px(30.))
                    .font_weight(FontWeight::BOLD)
                    .text_color(tok::fg_primary())
                    .child(big),
            )
            .child(
                kit::start(div())
                    .text_size(px(13.))
                    .line_height(px(20.))
                    .text_color(tok::fg_muted())
                    .child(small),
            )
    };
    let stats = hrow()
        .id("studio-stats")
        .w_full()
        .when(narrow, |d| d.flex_wrap())
        .rounded(px(crate::ui::modals::frame::box_radius()))
        .border_1()
        .border_color(crate::ui::modals::frame::box_border())
        .bg(tok::box_bg())
        .children(cells.into_iter().enumerate().map(|(i, c)| stat(i, c)));

    // ---- what waits for the creator (the first three)
    let attention: Vec<AnyElement> = items
        .iter()
        .filter(|i| parts::filters_of(i).contains(&"attention"))
        .take(3)
        .map(|item| {
            let status = parts::shown_status(item);
            let tone = if status == "ChangesRequested" {
                Tone::Warning
            } else {
                Tone::Error
            };
            let id = s(item, "_id").to_owned();
            let m = me.clone();
            let open_id = id.clone();
            parts::callout(
                tone,
                Some(parts::says(format!(
                    "{} · {}",
                    parts::title(item),
                    parts::status_word(&status)
                ))),
                Some(parts::says(parts::review_note(item).unwrap_or_default())),
                Some(
                    Button::new(sid("studio-attention", &id))
                        .variant(ButtonVariant::Tonal)
                        .size(ButtonSize::Sm)
                        .label(t("Open design").into_owned())
                        .on_click(move |_, _, cx| {
                            let _ = m.update(cx, |v, cx| v.go(Place::Design(open_id.clone()), cx));
                        })
                        .into_any_element(),
                ),
            )
        })
        .collect();

    // ---- tabs, search and types
    let tabs = hrow()
        .w_full()
        .gap(px(4.))
        .border_b_1()
        .border_color(tok::border_subtle())
        .children(FILTERS.iter().map(|id| {
            tab(
                id,
                filter_label(id),
                count_of(&c, id),
                studio.filter == *id,
                me.clone(),
            )
        }));
    let search = hrow()
        .id("studio-search")
        .flex_1()
        .min_w(px(240.))
        .when(narrow, |d| d.w_full().h(px(44.)))
        .when(!narrow, |d| d.h(px(40.)))
        .items_center()
        .gap(px(8.))
        .px(px(12.))
        .rounded(px(10.))
        .border_1()
        .border_color(tok::border_subtle())
        .bg(tok::bg_raised())
        .child(crate::ui::kit::icon(
            "magnifying-glass",
            16.,
            tok::fg_muted(),
        ))
        .child(
            div()
                .flex_1()
                .min_w_0()
                .child(Input::new(&studio.query).appearance(false)),
        );
    let chips = hrow()
        .flex_wrap()
        .gap(px(8.))
        .child(chip(
            "all",
            t("All types").into_owned(),
            studio.kind == "all",
            me.clone(),
        ))
        .children(
            kinds(studio, cx)
                .into_iter()
                .map(|k| chip(k, parts::kind_word(k), studio.kind == k, me.clone())),
        );
    let tools = hrow()
        .w_full()
        .flex_wrap()
        .items_center()
        .gap(px(8.))
        .child(search)
        .child(chips);

    // ---- pick many
    let shown_del: Vec<String> = deletable_shown(studio)
        .into_iter()
        .map(|i| s(i, "_id").to_owned())
        .collect();
    let all_picked = !shown_del.is_empty() && shown_del.iter().all(|id| studio.picked.contains(id));
    let some_picked = shown_del.iter().any(|id| studio.picked.contains(id));
    let picked_count = picked_items(studio).len();
    let removing = studio.removing.is_some();
    let picking = (!read_only && !shown_del.is_empty()).then(|| {
        let active = !studio.picked.is_empty();
        let m = me.clone();
        let ids = shown_del.clone();
        let label: AnyElement = if active {
            div()
                .child(crate::ui::tf(
                    "{0, plural, one {# selected} other {# selected}}",
                    &[kit::n(picked_count as i64)],
                ))
                .into_any_element()
        } else {
            div().child(t("Select all").into_owned()).into_any_element()
        };
        let all = parts::pick_box(
            "studio-pick-all",
            all_picked,
            some_picked && !all_picked,
            removing,
            Some(label),
            move |on, _, cx| {
                let ids = ids.clone();
                let _ = m.update(cx, |v, cx| {
                    for id in ids {
                        if on {
                            v.picked.insert(id);
                        } else {
                            v.picked.remove(&id);
                        }
                    }
                    cx.notify();
                });
            },
        );
        let (clear, del) = (me.clone(), me.clone());
        hrow()
            .w_full()
            .flex_wrap()
            .items_center()
            .justify_between()
            .gap(px(8.))
            .min_h(px(44.))
            .px(px(20.))
            .py(px(4.))
            .rounded(px(14.))
            .border_1()
            .border_color(if active {
                tok::border_subtle()
            } else {
                gpui::transparent_black()
            })
            .when(active, |d| d.bg(tok::bg_raised()))
            .child(all)
            .when(active, |d| {
                d.child(
                    hrow()
                        .gap(px(8.))
                        .items_center()
                        .child(
                            Button::new("studio-clear-picked")
                                .variant(ButtonVariant::Text)
                                .size(ButtonSize::Sm)
                                .label(t("Clear selection").into_owned())
                                .disabled(removing)
                                .on_click(move |_, _, cx| {
                                    let _ = clear.update(cx, |v, cx| {
                                        v.picked.clear();
                                        cx.notify();
                                    });
                                }),
                        )
                        .child(
                            Button::new("studio-delete-picked")
                                .variant(ButtonVariant::Error)
                                .size(ButtonSize::Sm)
                                .icon("trash")
                                .label(t("Delete for good").into_owned())
                                .disabled(picked_count == 0 || removing)
                                .on_click(move |_, window, cx| {
                                    let _ = del.update(cx, |v, cx| {
                                        v.remove_failed = 0;
                                        cx.notify();
                                    });
                                    dialogs::open(
                                        window,
                                        cx,
                                        del.clone(),
                                        dialogs::Ask::DeleteMany,
                                    );
                                }),
                        ),
                )
            })
    });

    // ---- the list, or why there is none
    let shown_list: Vec<Value> = list(studio).into_iter().cloned().collect();
    let total = shown_list.len();
    let body: AnyElement =
        match &studio.mine {
            Load::Idle | Load::Loading => v_flex()
                .id("studio-loading")
                .w_full()
                .rounded(px(14.))
                .border_1()
                .border_color(tok::border_subtle())
                .bg(crate::ui::colors(cx).bg_sidebar)
                .overflow_hidden()
                .children((0..3).map(|i| {
                    hrow()
                        .items_center()
                        .gap(px(16.))
                        .px(px(16.))
                        .py(px(12.))
                        .when(i > 0, |d| d.border_t_1().border_color(tok::border_subtle()))
                        .child(super::bone(px(88.).into(), 56., 10.).flex_none())
                        .child(
                            v_flex()
                                .flex_1()
                                .gap(px(10.))
                                .child(super::bone(relative(0.3), 14., 6.))
                                .child(super::bone(relative(0.18), 10., 6.)),
                        )
                }))
                .into_any_element(),
            Load::Failed(_) => {
                let m = me.clone();
                parts::callout(
                    Tone::Error,
                    Some(
                        div()
                            .child(t("Your designs couldn't be loaded").into_owned())
                            .into_any_element(),
                    ),
                    Some(parts::says(t("Check your connection and try again."))),
                    Some(
                        Button::new("studio-retry")
                            .variant(ButtonVariant::Tonal)
                            .size(ButtonSize::Sm)
                            .label(t("Try again").into_owned())
                            .on_click(move |_, _, cx| {
                                let _ = m.update(cx, |v, cx| v.load_mine(cx));
                            })
                            .into_any_element(),
                    ),
                )
            }
            Load::Done(all) if all.is_empty() => {
                let m = me.clone();
                empty(
                    "sparkle",
                    t("No designs yet").into_owned(),
                    None,
                    (!read_only).then(|| {
                        Button::new("studio-empty-new")
                            .variant(ButtonVariant::Tonal)
                            .label(t("New design").into_owned())
                            .on_click(move |_, _, cx| {
                                let _ = m.update(cx, |v, cx| v.go(Place::New(None), cx));
                            })
                            .into_any_element()
                    }),
                )
            }
            Load::Done(_) if shown_list.is_empty() => empty(
                "magnifying-glass",
                t("Nothing here").into_owned(),
                Some(t("No design matches this tab, type and search.").into_owned()),
                None,
            ),
            Load::Done(_) => {
                let head = (!narrow).then(|| {
                    hrow()
                        .w_full()
                        .gap(px(16.))
                        .items_center()
                        .px(px(16.))
                        .py(px(8.))
                        .text_size(px(12.))
                        .line_height(px(20.))
                        .text_color(tok::fg_muted())
                        .border_b_1()
                        .border_color(tok::border_subtle())
                        .child(col(Some(28.), 0.))
                        .child(col(Some(88.), 0.))
                        .child(kit::start(col(None, 1.6)).child(t("Design").into_owned()))
                        .child(kit::start(col(None, 1.)).child(t("Status").into_owned()))
                        .child(kit::start(col(Some(120.), 0.)).child(t("Worn by").into_owned()))
                        .child(
                            kit::start(col(Some(140.), 0.)).child(t("Published on").into_owned()),
                        )
                        .child(col(Some(64.), 0.))
                });
                let rows: Vec<AnyElement> = shown_list
                    .iter()
                    .take(studio.shown)
                    .enumerate()
                    .map(|(i, item)| row(studio, item, i, narrow, me.clone(), cx))
                    .collect();
                let more =
                    (total > studio.shown).then(|| {
                        let m = me.clone();
                        hrow()
                            .w_full()
                            .items_center()
                            .justify_center()
                            .gap(px(12.))
                            .py(px(8.))
                            .child(
                                Button::new("studio-more")
                                    .variant(ButtonVariant::Tonal)
                                    .label(t("Show more").into_owned())
                                    .on_click(move |_, _, cx| {
                                        let _ = m.update(cx, |v, cx| {
                                            v.shown += PAGE;
                                            cx.notify();
                                        });
                                    }),
                            )
                            .child(div().text_size(px(13.)).text_color(tok::fg_muted()).child(
                                format!("{} / {}", num(studio.shown as i64), num(total as i64)),
                            ))
                    });
                v_flex()
                    .w_full()
                    .gap(px(16.))
                    .child(
                        v_flex()
                            .id("studio-list")
                            .w_full()
                            .rounded(px(14.))
                            .border_1()
                            .border_color(tok::border_subtle())
                            .bg(crate::ui::colors(cx).bg_sidebar)
                            .overflow_hidden()
                            .children(head)
                            .children(rows),
                    )
                    .children(more)
                    .into_any_element()
            }
        };

    let section = v_flex()
        .w_full()
        .min_w_0()
        .gap(px(16.))
        .child(tabs)
        .child(tools)
        .children(picking)
        .child(body);
    let public_name = (studio.creator() == Some("Active")).then(|| studio.render_public_name(cx));

    v_flex()
        .id("studio-home")
        .w_full()
        .gap(px(24.))
        .child(crumbs)
        .child(head)
        .child(stats)
        .children(attention)
        .child(section)
        .children(public_name)
        .into_any_element()
}

/// `Empty`: 48/24 padding, the box look, 32 icon in muted, 18/26 title.
fn empty(
    icon: &str,
    title: String,
    text: Option<String>,
    action: Option<AnyElement>,
) -> AnyElement {
    v_flex()
        .id("studio-empty")
        .w_full()
        .items_center()
        .gap(px(8.))
        .px(px(24.))
        .py(px(48.))
        .rounded(px(crate::ui::modals::frame::box_radius()))
        .border_1()
        .border_color(crate::ui::modals::frame::box_border())
        .bg(tok::box_bg())
        .child(crate::ui::kit::icon(icon, 32., tok::fg_muted()))
        .child(
            div()
                .text_size(px(18.))
                .line_height(px(26.))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(tok::fg_primary())
                .text_center()
                .child(title),
        )
        .children(text.map(|t| {
            div()
                .mb(px(8.))
                .max_w(px(44. * 7.5))
                .text_size(px(14.))
                .line_height(px(22.))
                .text_color(tok::fg_secondary())
                .text_center()
                .child(t)
        }))
        .children(action)
        .into_any_element()
}

/// One row of the list.
fn row(
    studio: &mut Studio,
    item: &Value,
    index: usize,
    narrow: bool,
    me: gpui::WeakEntity<Studio>,
    cx: &mut Context<Studio>,
) -> AnyElement {
    let p = crate::ui::colors(cx);
    let id = s(item, "_id").to_owned();
    let read_only = studio.read_only();
    let can = parts::actions_of(item, read_only);
    let picked = studio.picked.contains(&id);
    let removing = studio.removing.is_some();
    let status = parts::shown_status(item);
    let title = parts::title(item);
    let pick: AnyElement = if !read_only && can.remove {
        let m = me.clone();
        let pid = id.clone();
        parts::pick_box(
            sid("studio-pick", &id),
            picked,
            false,
            removing,
            None,
            move |on, _, cx| {
                let pid = pid.clone();
                let _ = m.update(cx, |v, cx| {
                    if on {
                        v.picked.insert(pid);
                    } else {
                        v.picked.remove(&pid);
                    }
                    cx.notify();
                });
            },
        )
    } else {
        div().into_any_element()
    };
    let thumb = super::home::thumb(studio, item, false, cx);
    let open = me.clone();
    let open_id = id.clone();
    let small = format!(
        "{} · {}",
        parts::kind_word(parts::kind_of(item)),
        crate::ui::tf("Version {0}", &[kit::s(num(parts::revision(item)))])
    );
    let name = v_flex()
        .id(sid("studio-row-name", &id))
        .group("studio-row-name")
        .min_h(px(44.))
        .justify_center()
        .cursor_pointer()
        .on_click(move |_, _, cx| {
            let _ = open.update(cx, |v, cx| v.go(Place::Design(open_id.clone()), cx));
        })
        .child(
            kit::start(div())
                .w_full()
                .overflow_hidden()
                .text_ellipsis()
                .whitespace_nowrap()
                .text_size(px(15.))
                .line_height(px(24.))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(tok::fg_primary())
                .group_hover("studio-row-name", |d| d.underline())
                .child(kit::rtl_line(&title)),
        )
        .child(
            kit::start(div())
                .text_size(px(13.))
                .line_height(px(20.))
                .text_color(tok::fg_muted())
                .child(kit::rtl_line(&small)),
        )
        .when(narrow, |d| d.child(parts::status_mark(&status, &p)));
    let cell = |w: Option<f32>, grow: f32, child: AnyElement| {
        kit::start(col(w, grow))
            .text_size(px(14.))
            .line_height(px(22.))
            .text_color(tok::fg_secondary())
            .child(child)
    };
    let worn = if s(item, "status") == "Published" {
        num(parts::popularity(item))
    } else {
        "—".into()
    };
    let published = parts::date(parts::ms(item.get("published_at")));
    let edit = can.edit.then(|| {
        let m = me.clone();
        let eid = id.clone();
        let mut b = Button::new(sid("studio-row-edit", &id))
            .variant(ButtonVariant::Text)
            .size(ButtonSize::Sm)
            .icon("pencil-simple");
        if !narrow {
            b = b.label(t("Edit").into_owned());
        }
        b.on_click(move |_, _, cx| {
            let _ = m.update(cx, |v, cx| v.go(Place::Edit(eid.clone(), None), cx));
        })
    });
    let note = parts::review_note(item).map(|n| {
        let rtl = crate::ui::is_rtl();
        div()
            .when(!narrow, |d| {
                if rtl {
                    d.mr(px(28. + 16.))
                } else {
                    d.ml(px(28. + 16.))
                }
            })
            .px(px(12.))
            .py(px(8.))
            .rounded(px(crate::ui::modals::frame::box_radius()))
            .border_1()
            .border_color(crate::ui::modals::frame::box_border())
            .bg(tok::box_bg())
            .text_size(px(13.))
            .line_height(px(20.))
            .text_color(tok::fg_secondary())
            .child(parts::says(format!("{} {}", t("Reviewer's note:"), n)))
    });
    let line = hrow()
        .w_full()
        .items_center()
        .gap(px(if narrow { 12. } else { 16. }))
        .child(col(Some(28.), 0.).flex().justify_center().child(pick))
        .child(
            div()
                .flex_none()
                .when(narrow, |d| d.w(px(64.)).h(px(48.)).overflow_hidden())
                .child(thumb),
        )
        .child(col(None, 1.6).child(name))
        .when(!narrow, |d| {
            d.child(col(None, 1.).child(parts::status_mark(&status, &p)))
                .child(cell(Some(120.), 0., div().child(worn).into_any_element()))
                .child(cell(
                    Some(140.),
                    0.,
                    div()
                        .child(if published.is_empty() {
                            "—".to_owned()
                        } else {
                            published
                        })
                        .into_any_element(),
                ))
        })
        .child(
            col(Some(if narrow { 44. } else { 64. }), 0.)
                .flex()
                .when(!crate::ui::is_rtl(), |d| d.justify_end())
                .children(edit),
        );
    v_flex()
        .id(sid("studio-row", &id))
        .w_full()
        .gap(px(8.))
        .px(px(16.))
        .py(px(12.))
        .when(index > 0, |d| {
            d.border_t_1().border_color(tok::border_subtle())
        })
        .when(picked, |d| d.bg(tok::accent_14()))
        .child(line)
        .children(note)
        .into_any_element()
}
