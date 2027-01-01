//! The desktop bridge's part of Settings → Connections → Activity, ported
//! from the web's `settings/user/activity/ActivitySettings.tsx`: "Games and
//! apps on this computer" (detection on/off, find, each entry on/off, Show
//! all / Show fewer) and the "On this device" status line. The "Share your
//! activity" section is lane setx's `ui/settings/activity.rs`; it adds this
//! view with `crate::overlay::activity_page::view(&state, window, cx)` and
//! its status line with `status_line(cx)`.
//!
//! Left out until the native app has them: adding a program, renaming,
//! connected apps (local RPC), the browser extension, games made for other
//! chat apps.

use crate::ui::side::Side as _;
use gpui::{
    AppContext, Context, Entity, InteractiveElement, IntoElement, ParentElement, Render,
    SharedString, StatefulInteractiveElement as _, Styled, Window, div, prelude::FluentBuilder, px,
};
use gpui_component::input::{InputEvent, InputState};
use gpui_kit_assets::IconName as L;
use zrzur_i18n::{Arg, t, t_args};

use super::activity::{self, Activity, Detectable, full_list, is_off};
use crate::state::AppState;
use crate::ui::colors;
use crate::ui::settings::parts::{self, Variant, row, section, toggle};

/// Entries shown before "Show all"
const FIRST: usize = 12;

pub struct ActivityPage {
    activity: Entity<Activity>,
    filter: Entity<InputState>,
    all: bool,
    /// "Rename": the entry being renamed and its field
    editing: Option<(String, Entity<InputState>)>,
    /// "Add a program": open, the program picked, the name, the kind
    adding: bool,
    pick: Option<String>,
    pick_name: Entity<InputState>,
    pick_kind: &'static str,
    _subs: Vec<gpui::Subscription>,
}

/// "Playing X", "Using X" (`useActivityLabel`)
pub fn label(kind: &str, name: &str) -> String {
    let key = match kind {
        "Listening" => "Listening to {name}",
        "Watching" => "Watching {name}",
        "Using" => "Using {name}",
        _ => "Playing {name}",
    };
    t_args(key, &[("name", Arg::Str(name.to_owned().into()))])
}

fn kind_label(e: &Detectable) -> String {
    if e.browser == Some(true) {
        t("Browser")
    } else if e.kind == "Listening" {
        t("Music")
    } else if e.kind == "Watching" {
        t("Video")
    } else if e.category == "game" {
        t("Game")
    } else {
        t("App")
    }
    .into_owned()
}

impl ActivityPage {
    pub fn new(state: Entity<AppState>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let activity = activity::init(state, cx);
        // the server's answer, if the page opens before it came
        if activity.read(cx).sharing.is_none() {
            activity.update(cx, |a, cx| a.on_ready(cx));
        }
        let filter = cx.new(|cx| {
            InputState::new(window, cx).placeholder(t("Find a game or app").into_owned())
        });
        let subs = vec![
            cx.observe(&activity, |_, _, cx| cx.notify()),
            cx.subscribe(&filter, |_, _, ev: &InputEvent, cx| {
                if matches!(ev, InputEvent::Change) {
                    cx.notify();
                }
            }),
        ];
        let pick_name =
            cx.new(|cx| InputState::new(window, cx).placeholder(t("Name others see").into_owned()));
        Self {
            activity,
            filter,
            all: false,
            editing: None,
            adding: false,
            pick: None,
            pick_name,
            pick_kind: "Playing",
            _subs: subs,
        }
    }
}

/// The section as a view (`None` where the instance has rich presence off
/// in release builds)
pub fn view(
    state: &Entity<AppState>,
    window: &mut Window,
    cx: &mut gpui::App,
) -> Entity<ActivityPage> {
    let state = state.clone();
    cx.new(|cx| ActivityPage::new(state, window, cx))
}

/// "On this device" as the web words it when the desktop bridge is there:
/// sharing off, or what is detected now
pub fn status_line(cx: &gpui::App) -> Option<String> {
    let a = activity::get(cx)?;
    let a = a.read(cx);
    Some(if a.sharing != Some(true) {
        t("Sharing is off, so the desktop app detects nothing.").into_owned()
    } else {
        match &a.detected {
            Some(e) => crate::ui::tf(
                "Detecting now: {0}",
                &[crate::ui::arg(label(&e.kind, &e.name))],
            ),
            None => t("Detecting now: nothing running").into_owned(),
        }
    })
}

impl Render for ActivityPage {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let p = colors(cx);
        let _ = window;
        let addable = self.activity.read(cx).addable.clone();
        let add_box = self.adding.then(|| self.add_box(&addable, &p, window, cx));
        let a = self.activity.read(cx);
        let shares = a.sharing == Some(true);
        let detection = a.choices.detection;
        let det = {
            let act = self.activity.clone();
            move |_: &mut Window, cx: &mut gpui::App| {
                act.update(cx, |a, cx| a.set_detection(!detection, cx))
            }
        };
        let det2 = {
            let act = self.activity.clone();
            move |on: bool, _: &mut Window, cx: &mut gpui::App| {
                act.update(cx, |a, cx| a.set_detection(on, cx))
            }
        };
        let mut games = section(t("Games and apps on this computer")).row(
            row("act-detect", t("Detect games and apps"))
                .icon(L::Monitor)
                .description(t("Program names only, never window titles, tabs or files."))
                .disabled(!shares)
                .on_click(det)
                .control(toggle(&p, "act-detect-t", detection, det2)),
        );
        let me_add = cx.entity().downgrade();
        let phone = crate::ui::screens::phone();
        games = games.child(
            div()
                .w_full()
                .px(px(16.))
                .py(px(8.))
                .flex()
                .flex_row()
                .gap(px(8.))
                .items_center()
                .when(crate::ui::is_rtl(), |d| d.flex_row_reverse())
                // a narrow window: the button on the line below
                .when(phone, |d| {
                    if crate::ui::is_rtl() {
                        d.flex_col().items_start()
                    } else {
                        d.flex_col().items_end()
                    }
                })
                .child(
                    div()
                        .map(|d| if phone { d.w_full() } else { d.w(px(280.)) })
                        .child(crate::ui::kit::text_field::input_field(
                            "act-filter",
                            &self.filter,
                            crate::ui::kit::text_field::FieldLook::default()
                                .height(36.)
                                .text_size(14.),
                            false,
                            window,
                            cx,
                        )),
                )
                .child(
                    parts::button(&p, "act-add-open", t("Add a program"), Variant::Tonal).on_click(
                        move |_, _, cx| {
                            let _ = me_add.update(cx, |this, cx| {
                                this.adding = !this.adding;
                                cx.notify();
                            });
                        },
                    ),
                ),
        );
        if let Some(b) = add_box {
            games = games.child(b);
        }

        // running first, then games, then the list's order (`entryIds`)
        let filter = self.filter.read(cx).value().to_lowercase();
        let full = full_list(&a.choices);
        let added: std::collections::HashSet<String> =
            a.choices.added.iter().map(|x| x.id.clone()).collect();
        let mut entries: Vec<&Detectable> = full
            .iter()
            .filter(|e| filter.is_empty() || e.name.to_lowercase().contains(&filter))
            .collect();
        entries.sort_by_key(|e| (!a.running.contains(&e.id), e.category != "game"));
        let total = entries.len();
        let shown = if self.all || !filter.is_empty() {
            total
        } else {
            total.min(FIRST)
        };
        for e in entries.into_iter().take(shown) {
            let o = a.choices.overrides.get(&e.id);
            let off = is_off(e, o);
            let name = o
                .and_then(|o| o.name.clone())
                .unwrap_or_else(|| e.name.clone());
            let mut desc = if e.browser == Some(true) && off {
                t("Browser · off until you turn it on").into_owned()
            } else {
                kind_label(e)
            };
            if a.running.contains(&e.id) {
                desc = format!("{desc} · {}", t("Running now"));
            }
            if name != e.name {
                desc = format!("{desc} · \u{2068}{}\u{2069}", e.name);
            }
            let id = e.id.clone();
            let act = self.activity.clone();
            let editing = self
                .editing
                .as_ref()
                .filter(|(i, _)| *i == e.id)
                .map(|(_, f)| f.clone());
            let me = cx.entity().downgrade();
            // Rename / Save, Remove (added by hand), then the switch
            let mut tools = div()
                .flex()
                .flex_row()
                .gap(px(6.))
                .items_center()
                .when(crate::ui::is_rtl(), |d| d.flex_row_reverse());
            if let Some(field) = editing.clone() {
                let (id2, act2, me2) = (id.clone(), act.clone(), me.clone());
                tools = tools
                    .child(
                        div()
                            .w(px(200.))
                            .child(crate::ui::kit::text_field::input_field(
                                ("act-rename", field.entity_id()),
                                &field,
                                crate::ui::kit::text_field::FieldLook::default()
                                    .height(32.)
                                    .text_size(14.),
                                false,
                                window,
                                cx,
                            )),
                    )
                    .child(
                        parts::button(
                            &p,
                            SharedString::from(format!("act-{}-save", e.id)),
                            t("Save"),
                            Variant::Tonal,
                        )
                        .on_click(move |_, _, cx| {
                            let text = field.read(cx).value().trim().to_owned();
                            act2.update(cx, |a, cx| a.set_entry(&id2, Some(&text), None, cx));
                            let _ = me2.update(cx, |this, cx| {
                                this.editing = None;
                                cx.notify();
                            });
                        }),
                    );
            } else {
                let (id2, name2, me2) = (id.clone(), name.clone(), me.clone());
                tools = tools.child(
                    parts::button(
                        &p,
                        SharedString::from(format!("act-{}-rename", e.id)),
                        t("Rename"),
                        Variant::Text,
                    )
                    .on_click(move |_, window, cx| {
                        let (id3, name3) = (id2.clone(), name2.clone());
                        let _ = me2.update(cx, |this, cx| {
                            let field = cx.new(|cx| InputState::new(window, cx));
                            field.update(cx, |f, cx| f.set_value(name3, window, cx));
                            this.editing = Some((id3, field));
                            cx.notify();
                        });
                    }),
                );
                if added.contains(&e.id) {
                    let (id2, act2) = (id.clone(), act.clone());
                    tools = tools.child(
                        parts::button(
                            &p,
                            SharedString::from(format!("act-{}-remove", e.id)),
                            t("Remove"),
                            Variant::Text,
                        )
                        .on_click(move |_, _, cx| {
                            act2.update(cx, |a, cx| a.remove_added(&id2, cx))
                        }),
                    );
                }
            }
            tools = tools.child(toggle(
                &p,
                SharedString::from(format!("act-{}-t", e.id)),
                !off,
                move |on, _, cx| act.update(cx, |a, cx| a.set_entry(&id, None, Some(!on), cx)),
            ));
            games = games.row(
                row(SharedString::from(format!("act-{}", e.id)), name)
                    .icon(if e.category == "game" {
                        L::Gamepad2
                    } else {
                        L::AppWindow
                    })
                    .description(desc)
                    .control(tools),
            );
        }
        if filter.is_empty() && total > FIRST {
            let all = self.all;
            let me = cx.entity().downgrade();
            games = games.child(
                div().px(px(8.)).child(
                    parts::button(
                        &p,
                        "act-all",
                        if all { t("Show fewer") } else { t("Show all") },
                        Variant::Text,
                    )
                    .on_click(move |_, _, cx| {
                        let _ = me.update(cx, |this, cx| {
                            this.all = !this.all;
                            cx.notify();
                        });
                    }),
                ),
            );
        }
        // "Connected apps": what reported over the local RPC (Windows)
        let mut apps = section(t("Connected apps"))
            .description(t("Apps that report what you do. Block one to hide it."));
        if a.choices.apps.is_empty() {
            apps =
                apps.row(row("act-apps-none", t("No app has connected yet.")).icon(L::AppWindow));
        }
        for app in &a.choices.apps {
            let status = if !app.decided {
                crate::ui::tf(
                    "{0} wants to show what you are doing on Zrzur.",
                    &[crate::ui::arg(&app.name)],
                )
            } else if app.blocked {
                t("Blocked: never shown").into_owned()
            } else if a.app_active(&app.id) {
                t("Showing your activity now").into_owned()
            } else {
                t("Allowed").into_owned()
            };
            let mut tools = div()
                .flex()
                .flex_row()
                .gap(px(6.))
                .items_center()
                .when(crate::ui::is_rtl(), |d| d.flex_row_reverse());
            let (id1, id2, id3) = (app.id.clone(), app.id.clone(), app.id.clone());
            let (a1, a2, a3) = (
                self.activity.clone(),
                self.activity.clone(),
                self.activity.clone(),
            );
            if app.decided {
                let blocked = app.blocked;
                tools = tools
                    .child(
                        parts::button(
                            &p,
                            SharedString::from(format!("app-{}-forget", app.id)),
                            t("Forget"),
                            Variant::Text,
                        )
                        .on_click(move |_, _, cx| a1.update(cx, |a, cx| a.forget_app(&id1, cx))),
                    )
                    .child(toggle(
                        &p,
                        SharedString::from(format!("app-{}-t", app.id)),
                        !blocked,
                        move |on, _, cx| a2.update(cx, |a, cx| a.decide_app(&id2, on, cx)),
                    ));
            } else {
                let (id4, a4) = (app.id.clone(), self.activity.clone());
                tools = tools
                    .child(
                        parts::button(
                            &p,
                            SharedString::from(format!("app-{}-block", app.id)),
                            zrzur_i18n::t_ctx("activity", "Block"),
                            Variant::Text,
                        )
                        .on_click(move |_, _, cx| {
                            a3.update(cx, |a, cx| a.decide_app(&id3, false, cx))
                        }),
                    )
                    .child(
                        parts::button(
                            &p,
                            SharedString::from(format!("app-{}-show", app.id)),
                            zrzur_i18n::t_ctx("activity", "Show"),
                            Variant::Tonal,
                        )
                        .on_click(move |_, _, cx| {
                            a4.update(cx, |a, cx| a.decide_app(&id4, true, cx))
                        }),
                    );
            }
            apps = apps.row(
                row(
                    SharedString::from(format!("app-{}", app.id)),
                    app.name.clone(),
                )
                .icon(if app.id == super::ws::EXTENSION_ID {
                    L::Globe
                } else {
                    L::AppWindow
                })
                .description(status)
                .control(tools),
            );
        }
        // "Browser extension": pair with a code shown here (`websocket.rs`)
        let code = a.pairing_code();
        let paired = !a.choices.paired_origins.is_empty();
        let shares = a.sharing == Some(true) && a.ext_port().is_some();
        let ext_desc: gpui::AnyElement = match &code {
            Some(code) => div()
                .flex()
                .flex_row()
                .flex_wrap()
                .gap(px(6.))
                .items_center()
                .when(crate::ui::is_rtl(), |d| d.flex_row_reverse())
                .child(crate::ui::dir_text::says(t(
                    "Type this code in the extension:",
                )))
                .child(
                    div()
                        .id("activity-pairing-code")
                        .px(px(6.))
                        .rounded(px(4.))
                        .bg(p.field)
                        .text_color(p.fg_primary)
                        .font_family(crate::ui::reading::code_font())
                        .child(code.clone()),
                )
                .into_any_element(),
            None => div()
                .child(
                    if paired {
                        t("Paired.")
                    } else {
                        t("Shows the site you choose, never the page or its title.")
                    }
                    .into_owned(),
                )
                .into_any_element(),
        };
        let a5 = self.activity.clone();
        let ext_ctl = if code.is_some() {
            parts::button(&p, "activity-pair-stop", t("Cancel"), Variant::Text)
                .on_click(move |_, _, cx| a5.update(cx, |a, cx| a.stop_pairing(cx)))
        } else {
            let b = parts::button(&p, "activity-pair", t("Pair"), Variant::Tonal);
            if shares {
                b.on_click(move |_, _, cx| a5.update(cx, |a, cx| a.start_pairing(cx)))
            } else {
                b.opacity(0.5)
            }
        };
        apps = apps.row(
            row("activity-extension", t("Browser extension"))
                .icon(L::Globe)
                .description_el(ext_desc)
                .control(ext_ctl),
        );
        div()
            .w_full()
            .flex()
            .flex_col()
            .gap(px(24.))
            .when(a.enabled || cfg!(debug_assertions), |d| {
                d.child(games.render(&p))
                    .when(cfg!(windows), |d| d.child(apps.render(&p)))
            })
            .id("activity-games")
    }
}

impl ActivityPage {
    /// "Add a program" (`AddBox`): a running program, the name others see,
    /// the kind, Cancel / Add
    fn add_box(
        &self,
        addable: &[String],
        p: &crate::theme::Palette,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> gpui::AnyElement {
        let me = cx.entity().downgrade();
        let pick = self.pick.clone();
        let programs = addable.iter().take(40).map(|n| {
            let chosen = pick.as_deref() == Some(n.as_str());
            let (me, n2) = (me.clone(), n.clone());
            div()
                .id(SharedString::from(format!("act-pick-{n}")))
                .px(px(8.))
                .py(px(3.))
                .rounded(px(6.))
                .text_size(px(12.))
                .bg(if chosen { p.accent } else { p.field })
                .text_color(if chosen {
                    gpui::white()
                } else {
                    p.fg_secondary
                })
                .cursor_pointer()
                .on_click(move |_, window, cx| {
                    let n3 = n2.clone();
                    let _ = me.update(cx, |this, cx| {
                        if this.pick_name.read(cx).value().trim().is_empty() {
                            let plain = n3
                                .trim_end_matches(".exe")
                                .trim_end_matches(".EXE")
                                .to_owned();
                            this.pick_name
                                .update(cx, |f, cx| f.set_value(plain, window, cx));
                        }
                        this.pick = Some(n3);
                        cx.notify();
                    });
                })
                .child(n.clone())
        });
        let kinds = [
            ("Playing", t("Game")),
            ("Using", t("App")),
            ("Listening", t("Music")),
            ("Watching", t("Video")),
        ];
        let kind_now = self.pick_kind;
        let kind_row = crate::ui::kit::hrow()
            .gap(px(6.))
            .children(kinds.into_iter().map(|(k, label)| {
                let me = me.clone();
                div()
                    .id(SharedString::from(format!("act-kind-{k}")))
                    .px(px(10.))
                    .py(px(4.))
                    .rounded(px(6.))
                    .text_size(px(12.))
                    .bg(if k == kind_now { p.accent } else { p.field })
                    .text_color(if k == kind_now {
                        gpui::white()
                    } else {
                        p.fg_secondary
                    })
                    .cursor_pointer()
                    .on_click(move |_, _, cx| {
                        let _ = me.update(cx, |this, cx| {
                            this.pick_kind = k;
                            cx.notify();
                        });
                    })
                    .child(label.into_owned())
            }));
        let (me_c, me_a, act) = (me.clone(), me.clone(), self.activity.clone());
        let can = self.pick.is_some();
        div()
            .mx(px(16.))
            .mb(px(8.))
            .p(px(12.))
            .rounded(px(10.))
            .border_1()
            .border_color(p.border_soft)
            .flex()
            .flex_col()
            .gap(px(10.))
            .child(
                div()
                    .text_size(px(12.))
                    .text_color(p.fg_muted)
                    .child(t("Running program").into_owned()),
            )
            .child(
                crate::ui::kit::hrow()
                    .flex_wrap()
                    .gap(px(6.))
                    .children(programs),
            )
            .child(
                div()
                    .w(px(280.))
                    .self_on_start()
                    .child(crate::ui::kit::text_field::input_field(
                        "act-pick-name",
                        &self.pick_name,
                        crate::ui::kit::text_field::FieldLook::default()
                            .height(36.)
                            .text_size(14.),
                        false,
                        window,
                        cx,
                    )),
            )
            .child(
                div()
                    .text_size(px(12.))
                    .text_color(p.fg_muted)
                    .child(t("Kind").into_owned()),
            )
            .child(kind_row)
            .child(
                crate::ui::kit::justify_row_end(crate::ui::kit::hrow())
                    .gap(px(8.))
                    .child(
                        parts::button(p, "act-add-cancel", t("Cancel"), Variant::Text).on_click(
                            move |_, _, cx| {
                                let _ = me_c.update(cx, |this, cx| {
                                    this.adding = false;
                                    cx.notify();
                                });
                            },
                        ),
                    )
                    .child(
                        parts::button(p, "act-add", t("Add"), Variant::Filled).when(can, |b| {
                            b.on_click(move |_, window, cx| {
                                let _ = me_a.update(cx, |this, cx| {
                                    let Some(exe) = this.pick.take() else { return };
                                    let name = this.pick_name.read(cx).value().to_string();
                                    let kind = this.pick_kind;
                                    act.update(cx, |a, cx| a.add_program(&exe, &name, kind, cx));
                                    this.pick_name
                                        .update(cx, |f, cx| f.set_value("", window, cx));
                                    this.adding = false;
                                    cx.notify();
                                });
                            })
                        }),
                    ),
            )
            .into_any_element()
    }
}
