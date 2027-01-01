//! Under Edit profile: which sections show and in what order, and the links
//! (`settings/user/profile/ProfileExtras.tsx`: `ProfileSectionsEditor`,
//! `ProfileLinksEditor`; the lists in `features/profiles/sections.ts`). Each
//! box has its own save bar and says "Saved" when it is done.

use gpui::{
    App, AppContext, Context, Entity, FontWeight, InteractiveElement, IntoElement, ParentElement,
    Render, SharedString, StatefulInteractiveElement, Styled, Subscription, Window, div,
    prelude::FluentBuilder, px,
};
use gpui_component::checkbox::Checkbox;
use gpui_component::input::{InputEvent, InputState};
use gpui_component::v_flex;
use zrzur_core::models as v0;
use zrzur_i18n::t;

use super::parts::{self, Variant, hrow, section, text};
use crate::state::AppState;
use crate::ui::{api_call, colors, is_rtl, tf};

/// `PROFILE_SECTIONS`, in their default order
pub const PROFILE_SECTIONS: [&str; 7] = [
    "about",
    "links",
    "creations",
    "wearing",
    "member_since",
    "connections",
    "games",
];
/// `CREATOR_SECTIONS`: only a creator is offered these
const CREATOR_SECTIONS: [&str; 2] = ["creations", "wearing"];
/// `MAX_LINKS`
pub const MAX_LINKS: usize = 5;

fn known(id: &str) -> bool {
    PROFILE_SECTIONS.contains(&id)
}

/// `useSectionLabels`
pub fn section_label(id: &str) -> String {
    match id {
        "member_since" => t("Member since"),
        "about" => t("About me"),
        "links" => t("Links"),
        "creations" => t("Your creations"),
        "wearing" => t("Wearing"),
        "connections" => t("Connections"),
        "games" => t("Games"),
        other => return other.to_owned(),
    }
    .into_owned()
}

/// `sectionRows`: shown ones in their order, the rest after
pub fn section_rows(shown: Option<&[String]>, hidden: &[String]) -> Vec<(String, bool)> {
    let mut rows: Vec<(String, bool)> = Vec::new();
    let mut add = |id: &str| {
        if known(id) && !rows.iter().any(|(r, _)| r == id) {
            rows.push((id.to_owned(), !hidden.iter().any(|h| h == id)));
        }
    };
    for id in shown.unwrap_or_default() {
        add(id);
    }
    for id in PROFILE_SECTIONS {
        add(id);
    }
    rows
}

/// `rowsToProfile`: (sections, hidden_sections); a hidden id with no row stays hidden
pub fn rows_to_profile(rows: &[(String, bool)], hidden: &[String]) -> (Vec<String>, Vec<String>) {
    let sections = rows
        .iter()
        .filter(|(_, s)| *s)
        .map(|(id, _)| id.clone())
        .collect();
    let mut hidden_out: Vec<String> = rows
        .iter()
        .filter(|(_, s)| !*s)
        .map(|(id, _)| id.clone())
        .collect();
    hidden_out.extend(hidden.iter().filter(|id| !known(id)).cloned());
    (sections, hidden_out)
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum LinkProblem {
    Https,
    Address,
}

/// `linkProblem`: what the server would refuse
pub fn link_problem(link: &str) -> Option<LinkProblem> {
    let value = link.trim();
    if value.is_empty() {
        return None;
    }
    if !value.to_ascii_lowercase().starts_with("https://") {
        return Some(LinkProblem::Https);
    }
    let Ok(url) = url::Url::parse(value) else {
        return Some(LinkProblem::Address);
    };
    let host = url.host_str().unwrap_or_default();
    let named = host.contains('.') && !host.chars().all(|c| c.is_ascii_digit() || c == '.');
    if named && !value.chars().any(char::is_whitespace) {
        None
    } else {
        Some(LinkProblem::Address)
    }
}

/// `siteAddress`: the host alone
fn site_address(link: &str) -> String {
    url::Url::parse(link)
        .ok()
        .and_then(|u| u.host_str().map(str::to_owned))
        .unwrap_or_else(|| link.to_owned())
}

/// A section row being moved by hand (`createSortList`)
#[derive(Clone)]
struct DraggedSection {
    from: usize,
    label: String,
}

impl Render for DraggedSection {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let p = colors(cx);
        hrow()
            .items_center()
            .gap(px(8.))
            .min_h(px(44.))
            .px(px(8.))
            .w(px(320.))
            .rounded(px(crate::ui::kit::shape::field()))
            .bg(p.bg_input)
            .shadow(parts::card_lift())
            .child(crate::ui::menus::icons::icon(
                "dots-six-vertical",
                16.,
                parts::icon_muted(),
            ))
            .child(text(
                self.label.clone(),
                14.,
                18.,
                FontWeight::NORMAL,
                p.fg_primary,
            ))
    }
}

/// One box's save state (`useBoxSave`)
#[derive(Default)]
struct BoxSave {
    dirty: bool,
    saving: bool,
    error: Option<String>,
}

pub struct ProfileExtras {
    state: Entity<AppState>,
    loaded: bool,
    creator: bool,
    hidden: Vec<String>,
    saved_rows: Vec<(String, bool)>,
    rows: Vec<(String, bool)>,
    sections: BoxSave,
    saved_links: Vec<String>,
    links: Vec<(Entity<InputState>, Subscription)>,
    /// links are checked once a save was tried
    checked: bool,
    link_box: BoxSave,
    /// links to put into fields at the next frame (fields need the window)
    pending_links: Option<Vec<String>>,
}

impl ProfileExtras {
    pub fn new(state: Entity<AppState>, cx: &mut Context<Self>) -> Self {
        let mut this = Self {
            state,
            loaded: false,
            creator: false,
            hidden: vec![],
            saved_rows: section_rows(None, &[]),
            rows: section_rows(None, &[]),
            sections: BoxSave::default(),
            saved_links: vec![],
            links: vec![],
            checked: false,
            link_box: BoxSave::default(),
            pending_links: None,
        };
        this.load(cx);
        this
    }

    fn load(&mut self, cx: &mut Context<Self>) {
        let Some(me) = self.state.read(cx).store.me.clone() else {
            return;
        };
        api_call(
            &self.state,
            cx,
            move |api| async move { api.profile(&me).await },
            |this: &mut Self, r, cx| {
                if let Ok(profile) = r {
                    this.apply(&profile);
                    cx.notify();
                }
            },
        );
    }

    fn apply(&mut self, profile: &v0::UserProfile) {
        self.loaded = true;
        self.creator = profile.creator;
        self.hidden = profile.hidden_sections.clone();
        self.saved_rows = section_rows(profile.sections.as_deref(), &profile.hidden_sections);
        self.rows = self.saved_rows.clone();
        self.sections.dirty = false;
        self.saved_links = profile.links.clone();
        self.pending_links = Some(profile.links.clone());
        self.link_box.dirty = false;
    }

    fn offered(&self, id: &str) -> bool {
        self.creator || !CREATOR_SECTIONS.contains(&id)
    }

    fn listed(&self) -> Vec<(String, bool)> {
        self.rows
            .iter()
            .filter(|(id, _)| self.offered(id))
            .cloned()
            .collect()
    }

    /// A new order of the listed rows; the rows not offered keep their place last
    fn change(&mut self, next: Vec<(String, bool)>, cx: &mut Context<Self>) {
        let rest: Vec<(String, bool)> = self
            .rows
            .iter()
            .filter(|(id, _)| !self.offered(id))
            .cloned()
            .collect();
        self.rows = next.into_iter().chain(rest).collect();
        self.sections.dirty = true;
        cx.notify();
    }

    fn move_row(&mut self, index: usize, up: bool, cx: &mut Context<Self>) {
        let mut list = self.listed();
        let target = if up {
            index.checked_sub(1)
        } else {
            Some(index + 1)
        };
        let Some(target) = target.filter(|t| *t < list.len()) else {
            return;
        };
        let row = list.remove(index);
        list.insert(target, row);
        self.change(list, cx);
    }

    /// A row dropped on another: it takes that place
    fn drop_row(&mut self, from: usize, to: usize, cx: &mut Context<Self>) {
        let mut list = self.listed();
        if from >= list.len() || to >= list.len() || from == to {
            return;
        }
        let row = list.remove(from);
        list.insert(to, row);
        self.change(list, cx);
    }

    fn save_sections(&mut self, cx: &mut Context<Self>) {
        if self.sections.saving {
            return;
        }
        let (sections, hidden) = rows_to_profile(&self.rows, &self.hidden);
        let body =
            serde_json::json!({ "profile": { "sections": sections, "hidden_sections": hidden } });
        let Ok(data) = serde_json::from_value::<v0::DataEditUser>(body) else {
            return;
        };
        self.sections.saving = true;
        self.sections.error = None;
        cx.notify();
        api_call(
            &self.state,
            cx,
            move |api| async move { api.edit_me(&data).await },
            move |this: &mut Self, r, cx| {
                this.sections.saving = false;
                match r {
                    Ok(user) => {
                        this.sections.dirty = false;
                        this.saved_rows = this.rows.clone();
                        this.hidden = hidden.clone();
                        this.state.update(cx, |s, cx| {
                            s.store.upsert_user(user);
                            cx.notify();
                        });
                        saved(cx);
                    }
                    Err(e) => this.sections.error = Some(e),
                }
                cx.notify();
            },
        );
    }

    fn reset_sections(&mut self, cx: &mut Context<Self>) {
        self.rows = self.saved_rows.clone();
        self.sections = BoxSave::default();
        cx.notify();
    }

    fn link_values(&self, cx: &App) -> Vec<String> {
        self.links
            .iter()
            .map(|(i, _)| i.read(cx).value().to_string())
            .collect()
    }

    fn set_links(&mut self, values: Vec<String>, window: &mut Window, cx: &mut Context<Self>) {
        self.links = values
            .into_iter()
            .map(|v| {
                let input = cx.new(|cx| InputState::new(window, cx).placeholder("https://"));
                input.update(cx, |i, cx| i.set_value(v, window, cx));
                let sub = cx.subscribe(&input, |this: &mut Self, _, ev: &InputEvent, cx| {
                    if let InputEvent::Change = ev {
                        this.link_box.dirty = true;
                        cx.notify();
                    }
                });
                (input, sub)
            })
            .collect();
    }

    fn save_links(&mut self, cx: &mut Context<Self>) {
        self.checked = true;
        let values = self.link_values(cx);
        if self.link_box.saving || values.iter().any(|l| link_problem(l).is_some()) {
            cx.notify();
            return;
        }
        let links: Vec<String> = values
            .iter()
            .map(|l| l.trim().to_owned())
            .filter(|l| !l.is_empty())
            .collect();
        let body = serde_json::json!({ "profile": { "links": links } });
        let Ok(data) = serde_json::from_value::<v0::DataEditUser>(body) else {
            return;
        };
        self.link_box.saving = true;
        self.link_box.error = None;
        cx.notify();
        api_call(
            &self.state,
            cx,
            move |api| async move { api.edit_me(&data).await },
            move |this: &mut Self, r, cx| {
                this.link_box.saving = false;
                match r {
                    Ok(user) => {
                        this.link_box.dirty = false;
                        this.saved_links = values.clone();
                        this.state.update(cx, |s, cx| {
                            s.store.upsert_user(user);
                            cx.notify();
                        });
                        saved(cx);
                    }
                    Err(e) => this.link_box.error = Some(e),
                }
                cx.notify();
            },
        );
    }

    fn sections_box(&self, cx: &mut Context<Self>) -> gpui::AnyElement {
        let p = colors(cx);
        let rtl = is_rtl();
        let listed = self.listed();
        let count = listed.len();
        let accent = p.accent;
        let mut list = v_flex().gap(px(8.));
        for (index, (id, shown)) in listed.into_iter().enumerate() {
            let label = section_label(&id);
            let move_button = |up: bool| {
                let disabled = if up { index == 0 } else { index + 1 == count };
                let tip = tf(
                    if up { "Move {0} up" } else { "Move {0} down" },
                    &[crate::ui::arg(label.clone())],
                );
                div()
                    .id(SharedString::from(format!(
                        "sec-{}-{id}",
                        if up { "up" } else { "down" }
                    )))
                    .size(px(32.))
                    .flex()
                    .items_center()
                    .justify_center()
                    .rounded(px(6.))
                    .when(disabled, |d| d.opacity(0.4))
                    .when(!disabled, |d| {
                        d.cursor_pointer().on_click(
                            cx.listener(move |this, _, _, cx| this.move_row(index, up, cx)),
                        )
                    })
                    .tooltip(crate::ui::kit::tooltip::tooltip(tip.clone()))
                    .child(crate::ui::menus::icons::icon(
                        if up { "caret-up" } else { "caret-down" },
                        16.,
                        parts::icon_muted(),
                    ))
            };
            let row_id = id.clone();
            list = list.child(
                hrow()
                    .id(SharedString::from(format!("section-row-{id}")))
                    .items_center()
                    .gap(px(8.))
                    .min_h(px(44.))
                    .px(px(8.))
                    .rounded(px(crate::ui::kit::shape::field()))
                    .bg(p.bg_input)
                    .when(rtl, |d| d.flex_row_reverse())
                    // moved by hand like the role and channel lists: the row
                    // dropped on takes the dragged one's place
                    .cursor_grab()
                    .on_drag(
                        DraggedSection {
                            from: index,
                            label: label.clone(),
                        },
                        |d, _, _, cx| cx.new(|_| d.clone()),
                    )
                    .drag_over::<DraggedSection>(move |d, _, _, _| {
                        d.border_1().border_color(accent)
                    })
                    .on_drop(cx.listener(move |this, dragged: &DraggedSection, _, cx| {
                        this.drop_row(dragged.from, index, cx)
                    }))
                    // `Grip`
                    .child(
                        div()
                            .size(px(24.))
                            .flex()
                            .flex_none()
                            .items_center()
                            .justify_center()
                            .child(crate::ui::menus::icons::icon(
                                "dots-six-vertical",
                                16.,
                                parts::icon_muted(),
                            )),
                    )
                    .child(
                        div().flex_1().min_w_0().child(
                            Checkbox::new(SharedString::from(format!("section-check-{id}")))
                                .checked(shown)
                                .label(label.clone())
                                .on_click(cx.listener(move |this, v: &bool, _, cx| {
                                    let next = this
                                        .listed()
                                        .into_iter()
                                        .map(|(r, s)| if r == row_id { (r, *v) } else { (r, s) })
                                        .collect();
                                    this.change(next, cx);
                                })),
                        ),
                    )
                    .child(
                        hrow()
                            .gap(px(4.))
                            .flex_none()
                            .child(move_button(true))
                            .child(move_button(false)),
                    ),
            );
        }
        let save_bar = save_bar(
            &p,
            "sections",
            &self.sections,
            cx,
            |this, cx| this.reset_sections(cx),
            |this, cx| this.save_sections(cx),
        );
        v_flex()
            .gap(px(8.))
            .child(
                section(t("Profile sections"))
                    .description(t("Hidden sections are not sent to anyone."))
                    .child(div().p(px(16.)).child(list))
                    .render(&p),
            )
            .children(save_bar)
            .into_any_element()
    }

    fn links_box(&self, window: &Window, cx: &mut Context<Self>) -> gpui::AnyElement {
        let p = colors(cx);
        let rtl = is_rtl();
        let values = self.link_values(cx);
        let mut panel = v_flex().gap(px(12.)).p(px(16.));
        if values.is_empty() {
            panel = panel.child(text(
                t("No links yet."),
                12.,
                16.,
                FontWeight::NORMAL,
                p.fg_muted,
            ));
        }
        for (index, ((input, _), value)) in self.links.iter().zip(values.iter()).enumerate() {
            let problem = if self.checked {
                link_problem(value)
            } else {
                None
            };
            let mut field =
                crate::ui::modals::kit::field(SharedString::from(format!("link-{index}")), input);
            if let Some(problem) = problem {
                field = field.invalid(true).helper(match problem {
                    LinkProblem::Https => t("Links must start with https://"),
                    LinkProblem::Address => {
                        t("Use a real site address, such as https://example.com")
                    }
                });
            } else if value.starts_with("https://") {
                field = field.helper(site_address(value));
            }
            let tip = tf(
                "Remove link {0}",
                &[crate::ui::arg((index + 1).to_string())],
            );
            panel = panel.child(
                hrow()
                    .items_start()
                    .gap(px(8.))
                    .when(rtl, |d| d.flex_row_reverse())
                    .child(div().flex_1().min_w_0().child(field.render(window, cx)))
                    .child(
                        div()
                            .id(SharedString::from(format!("link-remove-{index}")))
                            .mt(px(6.))
                            .size(px(32.))
                            .flex()
                            .flex_none()
                            .items_center()
                            .justify_center()
                            .rounded(px(6.))
                            .cursor_pointer()
                            .hover(|d| d.bg(p.bg_input))
                            .tooltip(crate::ui::kit::tooltip::tooltip(tip.clone()))
                            .on_click(cx.listener(move |this, _, _, cx| {
                                if index < this.links.len() {
                                    drop(this.links.remove(index));
                                    this.link_box.dirty = true;
                                    cx.notify();
                                }
                            }))
                            .child(crate::ui::menus::icons::icon("x", 16., parts::icon_muted())),
                    ),
            );
        }
        if values.len() < MAX_LINKS {
            panel = panel.child(div().child(
                parts::button(&p, "add-link", t("Add link"), Variant::Tonal).on_click(cx.listener(
                    |this, _, window, cx| {
                        let mut values = this.link_values(cx);
                        values.push(String::new());
                        this.set_links(values, window, cx);
                        this.link_box.dirty = true;
                        cx.notify();
                    },
                )),
            ));
        }
        let save_bar = save_bar(
            &p,
            "links",
            &self.link_box,
            cx,
            |this, cx| {
                this.pending_links = Some(this.saved_links.clone());
                this.link_box = BoxSave::default();
                this.checked = false;
                cx.notify();
            },
            |this, cx| this.save_links(cx),
        );
        let description = zrzur_i18n::t_args(
            "Up to {MAX_LINKS} links.",
            &[(
                "MAX_LINKS",
                zrzur_i18n::Arg::Str(MAX_LINKS.to_string().into()),
            )],
        );
        v_flex()
            .gap(px(8.))
            .child(
                section(t("Links"))
                    .description(description)
                    .child(panel)
                    .render(&p),
            )
            .children(save_bar)
            .into_any_element()
    }
}

/// "Saved" (`snackbar.show({ message: t\`Saved\`, replaceActive: true })`)
fn saved(cx: &mut App) {
    crate::ui::kit::snackbar::Snackbars::show(
        crate::ui::kit::snackbar::SnackbarItem::new(t("Saved").into_owned()),
        cx,
    );
}

/// `SettingsSaveBar`, as on Edit profile: only with a change, while saving
/// or after an error
fn save_bar(
    p: &crate::theme::Palette,
    key: &'static str,
    state: &BoxSave,
    cx: &mut Context<ProfileExtras>,
    reset: impl Fn(&mut ProfileExtras, &mut Context<ProfileExtras>) + 'static,
    save: impl Fn(&mut ProfileExtras, &mut Context<ProfileExtras>) + 'static,
) -> Option<gpui::AnyElement> {
    // (lane setx) the unsaved-changes guard and its nudge
    super::leave_guard::report(key, state.dirty || state.saving);
    if !(state.dirty || state.saving || state.error.is_some()) {
        return None;
    }
    let rtl = is_rtl();
    let words = match &state.error {
        Some(e) => text(e.clone(), 14., 20., FontWeight::NORMAL, p.error).into_any_element(),
        None if state.saving => text(
            t("Saving… one moment."),
            14.,
            20.,
            FontWeight::NORMAL,
            p.fg_secondary,
        )
        .into_any_element(),
        None => super::leave_guard::nudge_text(p).unwrap_or_else(|| {
            text(
                t("Unsaved changes"),
                14.,
                20.,
                FontWeight::NORMAL,
                p.fg_secondary,
            )
            .into_any_element()
        }),
    };
    Some(super::leave_guard::bar(
        p,
        hrow()
            .items_center()
            .gap(px(8.))
            .py(px(10.))
            .when(!rtl, |d| d.pl(px(16.)).pr(px(10.)))
            .when(rtl, |d| d.pr(px(16.)).pl(px(10.)).flex_row_reverse())
            .rounded(px(10.))
            .border_1()
            .border_color(parts::card_border())
            .bg(crate::ui::menus::look::popover_bg())
            .child(div().flex_1().min_w_0().child(words))
            .child(
                parts::button(
                    p,
                    SharedString::from(format!("reset-{key}")),
                    t("Reset"),
                    Variant::Text,
                )
                .on_click(cx.listener(move |this, _, _, cx| reset(this, cx))),
            )
            .child(
                parts::button(
                    p,
                    SharedString::from(format!("save-{key}")),
                    if state.saving {
                        t("Saving…")
                    } else {
                        t("Save changes")
                    },
                    Variant::Filled,
                )
                .when(state.saving || !state.dirty, |d| d.opacity(0.5))
                .on_click(cx.listener(move |this, _, _, cx| save(this, cx))),
            ),
        key,
    ))
}

impl Render for ProfileExtras {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if let Some(links) = self.pending_links.take() {
            self.set_links(links, window, cx);
        }
        v_flex()
            .gap(px(32.))
            .child(self.sections_box(cx))
            .child(self.links_box(window, cx))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rows_keep_order_and_hidden() {
        let shown = vec!["links".to_owned(), "about".to_owned(), "nope".to_owned()];
        let hidden = vec!["games".to_owned(), "old".to_owned()];
        let rows = section_rows(Some(&shown), &hidden);
        assert_eq!(rows[0], ("links".into(), true));
        assert_eq!(rows[1], ("about".into(), true));
        assert!(rows.contains(&("games".into(), false)));
        let (s, h) = rows_to_profile(&rows, &hidden);
        assert_eq!(&s[..2], &["links".to_owned(), "about".to_owned()]);
        assert!(h.contains(&"games".to_owned()) && h.contains(&"old".to_owned()));
    }

    #[test]
    fn link_rules() {
        assert_eq!(link_problem(""), None);
        assert_eq!(link_problem("http://a.com"), Some(LinkProblem::Https));
        assert_eq!(
            link_problem("https://localhost"),
            Some(LinkProblem::Address)
        );
        assert_eq!(link_problem("https://1.2.3.4"), Some(LinkProblem::Address));
        assert_eq!(link_problem("https://example.com/x"), None);
    }
}
