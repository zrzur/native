//! The kit gallery: every part in its variants, sizes and states, in the
//! theme in effect. Dev commands (`ZRZUR_DEV_COMMANDS`):
//! `kit [controls|inputs|display|nav|icons]` opens it on a section,
//! `kit-theme <preset id>` switches the whole app's theme, `kit-motion
//! on|off|reduced`. Right to left: `lang ar` first. Variant names are the
//! code's own names (a developer view, not product text).

use gpui::{
    AnyElement, App, AppContext, Context, Entity, FontWeight, InteractiveElement, IntoElement,
    ParentElement, Render, SharedString, StatefulInteractiveElement, Styled, Window, div,
    prelude::FluentBuilder, px,
};
use gpui_component::{input::InputState, v_flex};
use zrzur_i18n::t;

use super::*;
use crate::theme::library::{THEME_LIBRARY, appearance_preset, appearance_presets};

#[derive(Clone, Copy, PartialEq, Eq)]
enum Section {
    Controls,
    Inputs,
    Display,
    Nav,
    Icons,
}

const SECTIONS: [(Section, &str); 5] = [
    (Section::Controls, "controls"),
    (Section::Inputs, "inputs"),
    (Section::Display, "display"),
    (Section::Nav, "nav"),
    (Section::Icons, "icons"),
];

pub struct Gallery {
    section: Section,
    name: Entity<InputState>,
    password: Entity<InputState>,
    search: Entity<InputState>,
    broken: Entity<InputState>,
    check: bool,
    toggle: bool,
    over: OverrideState,
    radio: SharedString,
    slider: f32,
    seg: SharedString,
    select: Option<SharedString>,
    tab: SharedString,
    choice: SharedString,
}

fn tr(s: &str) -> SharedString {
    t(s).into_owned().into()
}

impl Gallery {
    fn new(section: Section, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let name = cx.new(|cx| InputState::new(window, cx).default_value("Maher"));
        let password = cx.new(|cx| {
            InputState::new(window, cx)
                .masked(true)
                .default_value("zrzur-kit")
        });
        let search = cx.new(|cx| InputState::new(window, cx).placeholder(tr("Search")));
        let broken = cx.new(|cx| InputState::new(window, cx).default_value("m@"));
        // the first field has focus so its ring shows
        name.update(cx, |s, cx| s.focus(window, cx));
        Self {
            section,
            name,
            password,
            search,
            broken,
            check: true,
            toggle: false,
            over: OverrideState::Allow,
            radio: "a".into(),
            slider: 40.,
            seg: "light".into(),
            select: Some("dark".into()),
            tab: "friends".into(),
            choice: "comfortable".into(),
        }
    }
}

fn label(s: impl Into<SharedString>, cx: &App) -> gpui::Div {
    let t = tokens(cx);
    div()
        .text_size(px(11.))
        .font_weight(weight(650))
        .text_color(t.fg_muted)
        .child(s.into())
}

fn block(title: &str, cx: &App) -> gpui::Div {
    let t = tokens(cx);
    v_flex()
        .gap(px(10.))
        .p(px(14.))
        .rounded(px(t.shape_card()))
        .border_1()
        .border_color(t.border_subtle)
        .child(
            div()
                .text_size(px(13.))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(t.fg_secondary)
                .child(title.to_owned()),
        )
}

impl Render for Gallery {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let t = tokens(cx);
        let me = cx.entity();
        let tabs = hrow().gap(px(4.)).children(SECTIONS.iter().map(|(s, n)| {
            let me = me.clone();
            let s = *s;
            Button::new(SharedString::from(format!("kit-sec-{n}")))
                .variant(if s == self.section {
                    ButtonVariant::Filled
                } else {
                    ButtonVariant::Tonal
                })
                .size(ButtonSize::Xs)
                .label(*n)
                .on_click(move |_, _, cx| {
                    me.update(cx, |g, cx| {
                        g.section = s;
                        cx.notify();
                    })
                })
        }));
        let body: AnyElement = match self.section {
            Section::Controls => self.controls(cx),
            Section::Inputs => self.inputs(window, cx),
            Section::Display => self.display(cx),
            Section::Nav => self.nav(cx),
            Section::Icons => self.icons(cx),
        };
        div()
            .relative()
            .size_full()
            .bg(t.bg_chat)
            .text_color(t.fg_primary)
            .font_family(crate::ui::reading::ui_font())
            .child(
                v_flex()
                    .id("kit-gallery")
                    .size_full()
                    .overflow_y_scroll()
                    .p(px(20.))
                    .gap(px(14.))
                    .child(
                        hrow()
                            .gap(px(12.))
                            .items_center()
                            .child(
                                div()
                                    .text_size(px(18.))
                                    .font_weight(FontWeight::BOLD)
                                    .child(format!("kit · {}", theme_settings(cx).preset)),
                            )
                            .child(tabs),
                    )
                    .child(body),
            )
            .children(snackbar::snackbar_host(cx))
    }
}

impl Gallery {
    fn controls(&mut self, cx: &mut Context<Self>) -> AnyElement {
        use ButtonVariant::*;
        let variants = [Filled, Tonal, Outlined, Text, Elevated, Error, Success];
        let sizes = [
            ButtonSize::Xs,
            ButtonSize::Sm,
            ButtonSize::Md,
            ButtonSize::Lg,
            ButtonSize::Xl,
        ];
        let save = tr("Save");
        let rows = variants.iter().map(|v| {
            hrow()
                .gap(px(10.))
                .items_center()
                .child(div().w(px(80.)).child(label(format!("{v:?}"), cx)))
                .child(
                    Button::new(("b", *v as usize))
                        .variant(*v)
                        .label(save.clone()),
                )
                .child(
                    Button::new(("bi", *v as usize))
                        .variant(*v)
                        .icon("check")
                        .label(save.clone()),
                )
                .child(
                    Button::new(("bp", *v as usize))
                        .variant(*v)
                        .label(save.clone())
                        .selected(true),
                )
                .child(
                    Button::new(("bd", *v as usize))
                        .variant(*v)
                        .label(save.clone())
                        .disabled(true),
                )
                .child(
                    Button::new(("bl", *v as usize))
                        .variant(*v)
                        .label(save.clone())
                        .loading(true),
                )
                .child(
                    Button::new(("bx", *v as usize))
                        .variant(*v)
                        .size(ButtonSize::Icon)
                        .icon("plus"),
                )
        });
        let size_row = hrow().gap(px(10.)).items_end().children(
            sizes
                .iter()
                .enumerate()
                .map(|(i, s)| Button::new(("bs", i)).size(*s).label(format!("{s:?}"))),
        );
        let group = hrow()
            .gap(px(0.))
            .child(
                Button::new("g1")
                    .group(ButtonGroup::ConnectedStart, true)
                    .label(tr("Light")),
            )
            .child(
                Button::new("g2")
                    .group(ButtonGroup::Connected, false)
                    .label(tr("Dark")),
            )
            .child(
                Button::new("g3")
                    .group(ButtonGroup::ConnectedEnd, false)
                    .label(tr("Default")),
            );
        let ibv = [
            IconButtonVariant::Standard,
            IconButtonVariant::Filled,
            IconButtonVariant::Tonal,
            IconButtonVariant::Outlined,
            IconButtonVariant::Toolbar,
        ];
        let ib_rows = ibv.iter().enumerate().map(|(i, v)| {
            hrow()
                .gap(px(10.))
                .items_center()
                .child(div().w(px(80.)).child(label(format!("{v:?}"), cx)))
                .child(
                    IconButton::new(("ib", i), "gear-six")
                        .variant(*v)
                        .size(IconButtonSize::Xs)
                        .tooltip(tr("Settings")),
                )
                .child(
                    IconButton::new(("ib2", i), "gear-six")
                        .variant(*v)
                        .tooltip(tr("Settings")),
                )
                .child(
                    IconButton::new(("ib3", i), "gear-six")
                        .variant(*v)
                        .pressed(true),
                )
                .child(
                    IconButton::new(("ib4", i), "gear-six")
                        .variant(*v)
                        .disabled(true),
                )
                .child(
                    IconButton::new(("ib5", i), "gear-six")
                        .variant(*v)
                        .shape(IconButtonShape::Square),
                )
                .child(
                    IconButton::new(("ib6", i), "gear-six")
                        .variant(*v)
                        .size(IconButtonSize::Md)
                        .shape(IconButtonShape::Square),
                )
        });
        v_flex()
            .gap(px(14.))
            .child(
                block("Button", cx)
                    .children(rows)
                    .child(size_row)
                    .child(group),
            )
            .child(block("IconButton", cx).children(ib_rows))
            .child(
                block("Fab · Badge · Unreads", cx).child(
                    hrow()
                        .gap(px(16.))
                        .items_center()
                        .child(Fab::new("fab").icon("plus").label(tr("Next")))
                        .child(Fab::new("fab2").icon("pencil-simple"))
                        .child(Badge::large("3", cx))
                        .child(Badge::large("NEW", cx))
                        .child(Badge::small(cx))
                        .children(Unreads::new(1, true, 16., cx))
                        .children(Unreads::with_id(Some("gallery"), 42, true, 16., cx))
                        .children(Unreads::new(150, true, 16., cx))
                        .children(Unreads::new(0, true, 10., cx)),
                ),
            )
            .into_any_element()
    }

    fn inputs(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let me = cx.entity();
        let set = |f: fn(&mut Gallery, SharedString)| {
            let me = me.clone();
            move |v: SharedString, _: &mut Window, cx: &mut App| {
                me.update(cx, |g, cx| {
                    f(g, v);
                    cx.notify();
                })
            }
        };
        let me2 = me.clone();
        let me3 = me.clone();
        let me4 = me.clone();
        let me5 = me.clone();
        v_flex()
            .gap(px(14.))
            .child(
                block("TextField", cx).child(
                    hrow()
                        .gap(px(16.))
                        .items_start()
                        .child(
                            div().flex_1().child(
                                TextField::new("tf1", &self.name)
                                    .label(tr("Display name"))
                                    .counter(32)
                                    .helper(tr("Username")),
                            ),
                        )
                        .child(
                            div().flex_1().child(
                                TextField::new("tf2", &self.password)
                                    .label(tr("Password"))
                                    .password(),
                            ),
                        )
                        .child(div().flex_1().child(
                            TextField::new("tf3", &self.search).start_icon("magnifying-glass"),
                        ))
                        .child(
                            div().flex_1().child(
                                TextField::new("tf4", &self.broken)
                                    .label(tr("Username"))
                                    .error(Some(tr("Something went wrong"))),
                            ),
                        )
                        .child(
                            div().flex_1().child(
                                TextField::new("tf5", &self.search)
                                    .label(tr("Search"))
                                    .disabled(true),
                            ),
                        ),
                ),
            )
            .child(
                block("Checkbox · Toggle · Override · Radio", cx).child(
                    hrow()
                        .gap(px(28.))
                        .items_start()
                        .child(
                            v_flex()
                                .gap(px(10.))
                                .child(
                                    Checkbox::new("c1", self.check)
                                        .label(tr("Notifications"))
                                        .on_change(move |v, _, cx| {
                                            me2.update(cx, |g, cx| {
                                                g.check = v;
                                                cx.notify();
                                            })
                                        }),
                                )
                                .child(Checkbox::new("c2", false).label(tr("Compact")))
                                .child(
                                    Checkbox::new("c3", true)
                                        .label(tr("Default"))
                                        .disabled(true),
                                ),
                        )
                        .child(
                            v_flex()
                                .gap(px(10.))
                                .child(Toggle::new("t1", self.toggle).on_change(move |v, _, cx| {
                                    me3.update(cx, |g, cx| {
                                        g.toggle = v;
                                        cx.notify();
                                    })
                                }))
                                .child(Toggle::new("t2", true))
                                .child(Toggle::new("t3", false).disabled(true)),
                        )
                        .child(
                            v_flex()
                                .gap(px(10.))
                                .child(OverrideSwitch::new("o1", self.over).on_change(
                                    move |v, _, cx| {
                                        me4.update(cx, |g, cx| {
                                            g.over = v;
                                            cx.notify();
                                        })
                                    },
                                ))
                                .child(OverrideSwitch::new("o2", OverrideState::Neutral))
                                .child(OverrideSwitch::new("o3", OverrideState::Deny)),
                        )
                        .child(
                            Radio::new(
                                "r",
                                self.radio.clone(),
                                vec![
                                    RadioOption::new("a", tr("Comfortable"))
                                        .description(tr("Default")),
                                    RadioOption::new("b", tr("Compact")),
                                    RadioOption::new("c", tr("Spacious")).disabled(true),
                                ],
                            )
                            .on_change(set(|g, v| g.radio = v)),
                        ),
                ),
            )
            .child(
                block("Slider · Segmented · LineTabs · Select", cx)
                    .child(
                        hrow()
                            .gap(px(20.))
                            .child(
                                div().w(px(320.)).child(
                                    Slider::new("s1", self.slider)
                                        .mark(50.)
                                        .value_label(format!("{}%", self.slider as i32))
                                        .on_change(move |v, _, cx| {
                                            me5.update(cx, |g, cx| {
                                                g.slider = v;
                                                cx.notify();
                                            })
                                        }),
                                ),
                            )
                            .child(
                                div()
                                    .w(px(240.))
                                    .child(Slider::new("s2", 70.).disabled(true).value_label("70")),
                            ),
                    )
                    .child(
                        hrow()
                            .gap(px(20.))
                            .items_center()
                            .child(
                                Segmented::new("seg", self.seg.clone())
                                    .item_icon("light", tr("Light"), "sun")
                                    .item_icon("dark", tr("Dark"), "moon")
                                    .item("system", tr("Default"))
                                    .on_change(set(|g, v| g.seg = v)),
                            )
                            .child(
                                LineTabs::new("lt", self.tab.clone())
                                    .tab("friends", tr("Friends"))
                                    .tab_count("online", tr("Online"), "4")
                                    .tab("members", tr("Members"))
                                    .ruled()
                                    .on_change(set(|g, v| g.tab = v)),
                            ),
                    )
                    .child(
                        hrow()
                            .gap(px(16.))
                            .items_start()
                            .child(
                                div().w(px(260.)).child(
                                    Select::new(
                                        "sel",
                                        self.select.clone(),
                                        vec![
                                            SelectOption::new("light", tr("Light")).icon("sun"),
                                            SelectOption::new("dark", tr("Dark")).icon("moon"),
                                            SelectOption::new("system", tr("Default")),
                                        ],
                                    )
                                    .label(tr("Theme"))
                                    .on_change(set(|g, v| g.select = Some(v))),
                                ),
                            )
                            .child(
                                div().w(px(260.)).child(
                                    Select::new("sel2", None::<SharedString>, vec![])
                                        .label(tr("Theme"))
                                        .placeholder(tr("Default"))
                                        .disabled(true),
                                ),
                            ),
                    ),
            )
            .child(
                block("ChoiceCards", cx).child(
                    ChoiceCards::new(
                        "cc",
                        self.choice.clone(),
                        vec![
                            Choice::new("compact", tr("Compact")).detail(tr("Default")),
                            Choice::new("comfortable", tr("Comfortable")).detail(tr("Default")),
                            Choice::new("spacious", tr("Spacious"))
                                .detail(tr("Default"))
                                .disabled(true),
                        ],
                    )
                    .columns(3)
                    .on_change(set(|g, v| g.choice = v)),
                ),
            )
            .into_any_element()
    }

    fn display(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let presences = [
            Presence::Online,
            Presence::Idle,
            Presence::Busy,
            Presence::Focus,
            Presence::Offline,
        ];
        let avatars = hrow().gap(px(14.)).items_end().children(
            [24., 32., 40., 56., 80.].iter().enumerate().map(|(i, s)| {
                Avatar::new(None::<SharedString>, "Maher Zrzur", *s)
                    .presence(Some(presences[i % presences.len()]))
            }),
        );
        let shapes = hrow().gap(px(14.)).items_end().children(
            [
                AvatarShape::Circle,
                AvatarShape::Square,
                AvatarShape::RoundedSquare,
                AvatarShape::Squircle,
            ]
            .iter()
            .map(|s| {
                Avatar::new(None::<SharedString>, "زرزور", 48.)
                    .shape(*s)
                    .primary_contrast()
            }),
        );
        let status = hrow()
            .gap(px(12.))
            .items_center()
            .children(presences.iter().map(|p| {
                hrow()
                    .gap(px(6.))
                    .items_center()
                    .child(user_status(*p, 12., cx))
                    .child(label(tr(p.label()), cx))
            }));
        let me = cx.entity();
        let menu = menu::menu_surface(cx)
            .w(px(240.))
            .child(MenuItem::new("m1", tr("Edit")).icon("pencil-simple"))
            .child(MenuItem::new("m2", tr("Copy")).icon("copy").selected(true))
            .child(
                MenuItem::new("m3", tr("Settings"))
                    .icon("gear-six")
                    .disabled(true),
            )
            .child(menu::menu_divider(cx))
            .child(MenuItem::new("m4", tr("Delete")).icon("trash").danger());
        let mbs = v_flex()
            .w(px(260.))
            .gap(px(2.))
            .child(MenuButton::new("mb1", "general").icon("hash"))
            .child(
                MenuButton::new("mb2", "announcements")
                    .icon("hash")
                    .attention(MenuButtonAttention::Active)
                    .alert(Unreads::new(3, true, 16., cx).unwrap()),
            )
            .child(
                MenuButton::new("mb3", "off-topic")
                    .icon("hash")
                    .attention(MenuButtonAttention::Selected),
            )
            .child(
                MenuButton::new("mb4", "archive")
                    .icon("hash")
                    .attention(MenuButtonAttention::Muted),
            )
            .child(
                MenuButton::new("mb5", "thin")
                    .icon("hash")
                    .size(MenuButtonSize::Thin),
            );
        let lst = list()
            .w(px(280.))
            .child(list_subheader(tr("Friends"), cx))
            .child(
                ListItem::new("li1")
                    .leading(
                        Avatar::new(None::<SharedString>, "Sara", 32.)
                            .presence(Some(Presence::Online)),
                    )
                    .child(tr("Online")),
            )
            .child(
                ListItem::new("li2")
                    .selected(true)
                    .leading(Avatar::new(None::<SharedString>, "Omar", 32.))
                    .child(tr("Offline")),
            );
        let cats = v_flex()
            .w(px(420.))
            .gap(px(8.))
            .child(
                CategoryButton::new("cb1", tr("Appearance"))
                    .icon("palette")
                    .description(tr("Theme"))
                    .action(CategoryAction::Chevron)
                    .on_click(|_, _, _| {}),
            )
            .child(
                CategoryButton::new("cb2", tr("Notifications"))
                    .icon("bell")
                    .action(CategoryAction::External)
                    .filled(),
            )
            .child(
                CategoryButton::new("cb3", tr("Settings"))
                    .icon("gear-six")
                    .variant(CategoryVariant::TertiaryAlt),
            )
            .child(category_group(
                vec![
                    CategoryButton::new("cg1", tr("Friends"))
                        .icon("users")
                        .grouped()
                        .action(CategoryAction::Chevron)
                        .into_any_element(),
                    CategoryButton::new("cg2", tr("Members"))
                        .icon("user")
                        .grouped()
                        .action(CategoryAction::Copy)
                        .into_any_element(),
                ],
                cx,
            ));
        let snack_open = me.clone();
        let _ = snack_open;
        let toast = snackbar::snackbar_toast(
            &SnackbarItem::new(tr("Something went wrong"))
                .action(tr("Retry"), |_, _| {})
                .closeable(),
            cx,
        );
        v_flex()
            .gap(px(14.))
            .child(
                block("Avatar · UserStatus", cx)
                    .child(avatars)
                    .child(shapes)
                    .child(status),
            )
            .child(
                hrow()
                    .gap(px(14.))
                    .items_start()
                    .child(block("Menu", cx).child(menu))
                    .child(block("MenuButton", cx).child(mbs))
                    .child(block("List", cx).child(lst)),
            )
            .child(
                hrow()
                    .gap(px(14.))
                    .items_start()
                    .child(block("CategoryButton", cx).child(cats))
                    .child(
                        block("Tooltip · Snackbar · Progress", cx)
                            .w(px(440.))
                            .child(tooltip_box(tr("Settings"), cx))
                            .child(toast)
                            .child(
                                hrow()
                                    .gap(px(16.))
                                    .items_center()
                                    .child(
                                        progress::circular_progress("cp", cx).w(px(40.)).h(px(40.)),
                                    )
                                    .child(
                                        Button::new("snack")
                                            .variant(ButtonVariant::Tonal)
                                            .label(tr("Retry"))
                                            .on_click(|_, _, cx| {
                                                Snackbars::show(
                                                    SnackbarItem::new(tr("Something went wrong"))
                                                        .closeable(),
                                                    cx,
                                                );
                                            }),
                                    ),
                            ),
                    ),
            )
            .child(
                block("EmptyState", cx).child(
                    hrow()
                        .gap(px(14.))
                        .child(
                            EmptyState::new(EmptyArt::Friends, tr("Friends"))
                                .description(tr("Online"))
                                .action(Button::new("es").label(tr("Next"))),
                        )
                        .child(EmptyState::new(EmptyArt::Search, tr("Search")).compact())
                        .child(
                            EmptyState::new(EmptyArt::Offline, tr("Something went wrong"))
                                .compact(),
                        ),
                ),
            )
            .into_any_element()
    }

    fn nav(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let rail = navigation::navigation_rail(cx)
            .bg(tokens(cx).bg_rail)
            .rounded(px(12.))
            .child(navigation::rail_item(
                "n1",
                "house",
                tr("Home"),
                true,
                |_, _, _| {},
                cx,
            ))
            .child(navigation::rail_item(
                "n2",
                "users",
                tr("Friends"),
                false,
                |_, _, _| {},
                cx,
            ))
            .child(navigation::rail_item(
                "n3",
                "bell",
                tr("Notifications"),
                false,
                |_, _, _| {},
                cx,
            ));
        let sec = navigation::section_nav(cx)
            .h(px(320.))
            .child(
                navigation::SectionItem::new("si0", tr("Next"))
                    .icon("plus")
                    .primary()
                    .render(cx),
            )
            .child(navigation::section_label(tr("Settings"), cx))
            .child(
                navigation::SectionItem::new("si1", tr("Appearance"))
                    .icon("palette")
                    .active(true)
                    .render(cx),
            )
            .child(
                navigation::SectionItem::new("si2", tr("Notifications"))
                    .icon("bell")
                    .count(4)
                    .render(cx),
            )
            .child(
                navigation::SectionItem::new("si3", tr("Friends"))
                    .icon("users")
                    .render(cx),
            );
        let me = cx.entity();
        let _ = me;
        let presets =
            hrow()
                .flex_wrap()
                .gap(px(8.))
                .children(appearance_presets().into_iter().map(|p| {
                    let id = p.id;
                    let sw = p.swatches;
                    hrow()
                        .id(SharedString::from(format!("preset-{id}")))
                        .gap(px(6.))
                        .p(px(6.))
                        .items_center()
                        .rounded(px(8.))
                        .border_1()
                        .border_color(tokens(cx).border_subtle)
                        .cursor_pointer()
                        .children(sw.iter().map(|c| {
                            div()
                                .size(px(14.))
                                .rounded(px(4.))
                                .bg(crate::theme::tokens::hex(*c))
                        }))
                        .child(
                            div()
                                .size(px(14.))
                                .rounded_full()
                                .bg(crate::theme::tokens::hex(p.accent)),
                        )
                        .child(label(tr(p.name), cx))
                        .on_click(move |_, _, cx| apply_preset(id, cx))
                }));
        v_flex()
            .gap(px(14.))
            .child(
                hrow()
                    .gap(px(14.))
                    .items_start()
                    .child(block("NavigationRail", cx).child(rail))
                    .child(block("SectionNav", cx).child(sec))
                    .child(
                        block("Header · Breadcrumbs", cx)
                            .w(px(520.))
                            .child(
                                layout::header(false, cx)
                                    .child(icon::icon("hash", 20., tokens(cx).icon_muted))
                                    .child("general"),
                            )
                            .child(layout::header(true, cx).child(tr("Settings")))
                            .child(navigation::breadcrumbs(
                                vec![tr("Settings"), tr("Appearance"), tr("Theme")],
                                cx,
                            )),
                    ),
            )
            .child(block("Appearance presets (click to switch the app)", cx).child(presets))
            .child(
                block("Library themes", cx).child(label(
                    THEME_LIBRARY
                        .iter()
                        .map(|t| t.id)
                        .collect::<Vec<_>>()
                        .join(" · "),
                    cx,
                )),
            )
            .into_any_element()
    }

    fn icons(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let t = tokens(cx);
        let names: Vec<&'static str> = icon::names().collect();
        let grid = hrow()
            .flex_wrap()
            .gap(px(6.))
            .children(names.iter().map(|n| {
                div()
                    .id(SharedString::from(format!("icon-{n}")))
                    .size(px(32.))
                    .flex()
                    .items_center()
                    .justify_center()
                    .rounded(px(6.))
                    .hover(|s| s.bg(gpui::white().opacity(0.06)))
                    .child(icon::icon(n, 20., t.icon_neutral))
                    .tooltip(tooltip(SharedString::from(*n)))
            }));
        let (ink, accent) = (t.icon_neutral, t.accent);
        let styles = hrow().gap(px(12.)).items_center().children(
            ["house", "bell", "users", "gear-six", "chat-circle"]
                .iter()
                .flat_map(move |n| {
                    [
                        icon::IconStyle::Outline,
                        icon::IconStyle::Expressive,
                        icon::IconStyle::Filled,
                    ]
                    .into_iter()
                    .map(move |s| icon::styled_icon(n, 24., ink, s, accent).into_any_element())
                }),
        );
        let art = hrow()
            .gap(px(16.))
            .items_center()
            .child(icon::bot_icon(32., t.fg_primary))
            .child(icon::rules_icon(32., t.fg_primary))
            .child(icon::feather_icon(
                32.,
                icon::FeatherTone::Color,
                t.fg_primary,
                t.fg_muted,
            ))
            .child(icon::feather_icon(
                32.,
                icon::FeatherTone::Plain,
                t.premium,
                t.fg_muted,
            ))
            .child(icon::feather_icon(
                32.,
                icon::FeatherTone::Dim,
                t.premium,
                t.fg_muted,
            ))
            .child(icon::drawn_feather(icon::DrawnTone::White, 48., true))
            .child(icon::drawn_feather(icon::DrawnTone::Gold, 48., true))
            .child(icon::drawn_feather(icon::DrawnTone::Crimson, 48., true))
            .children(
                [
                    "plus", "plus_3m", "plus_6m", "plus_12m", "plus_24m", "plus_36m",
                ]
                .iter()
                .map(|a| icon::drawn_feather_art(a, 48., false)),
            )
            .children(
                [
                    "relaxed",
                    "sleepy",
                    "look-up",
                    "focused",
                    "cheerful",
                    "look-down",
                    "alert",
                ]
                .iter()
                .map(|m| icon::mood(m, 40., t.header_primary)),
            );
        let premium = div()
            .relative()
            .w_full()
            .h(px(140.))
            .rounded(px(t.shape_card()))
            .overflow_hidden()
            .bg(t.premium_deep)
            .child(icon::feather_field(icon::DrawnTone::White, false))
            .child(icon::wave_edge(t.bg_chat, 34., 0.9));
        v_flex()
            .gap(px(14.))
            .child(block("Icons (registry)", cx).child(grid))
            .child(block("Icon styles: outline · expressive · filled", cx).child(styles))
            .child(block("BotIcon · RulesIcon · Feather · DrawnFeather · moods", cx).child(art))
            .child(block("PremiumArt: FeatherField + WaveEdge", cx).child(premium))
            .into_any_element()
    }
}

fn apply_preset(id: &str, cx: &mut App) {
    if let Some(p) = appearance_preset(id) {
        let mut s = theme_settings(cx);
        s.apply_preset(&p);
        set_theme(s, cx);
        // and gpui-component's colours, as the Appearance page does
        crate::ui::apply_theme(
            crate::ui::is_rtl(),
            crate::session::load_text_size().unwrap_or(16.),
            cx,
        );
    }
}

/// Open the gallery in its own window on a section.
pub fn open(section: &str, cx: &mut App) {
    let section = SECTIONS
        .iter()
        .find(|(_, n)| *n == section)
        .map(|(s, _)| *s)
        .unwrap_or(Section::Controls);
    let bounds = gpui::Bounds::centered(None, gpui::size(px(1360.), px(900.)), cx);
    let options = gpui::WindowOptions {
        window_bounds: Some(gpui::WindowBounds::Windowed(bounds)),
        titlebar: Some(gpui::TitlebarOptions {
            title: Some("Zrzur kit".into()),
            ..Default::default()
        }),
        ..Default::default()
    };
    cx.open_window(options, move |window, cx| {
        let view = cx.new(|cx| Gallery::new(section, window, cx));
        cx.new(|cx| gpui_component::Root::new(view, window, cx))
    })
    .detach();
}

/// The dev commands `kit [section]`, `kit-theme <preset>`,
/// `kit-motion on|off|reduced`.
pub fn dev(cmd: &str, arg: &str, cx: &mut App) {
    match cmd {
        "kit" => open(arg, cx),
        "kit-theme" => apply_preset(arg, cx),
        // (lane motion) replay one animation: presence::dev
        c if c.starts_with("kit-motion-") => super::presence::dev(c, cx),
        // (lane motion) toasts: `kit-snack [text]`, `kit-snack-many`, `kit-snack-clear`
        c if c.starts_with("kit-snack") => super::snackbar::dev(c, arg, cx),
        "kit-motion" => {
            let mut m = motion::settings(cx);
            match arg {
                "on" => {
                    m.mode = motion::MotionMode::On;
                    m.reduce = motion::ReduceMotion::Off;
                }
                "reduced" => {
                    m.mode = motion::MotionMode::On;
                    m.reduce = motion::ReduceMotion::On;
                }
                _ => m.mode = motion::MotionMode::Off,
            }
            motion::set_settings(m, cx);
        }
        _ => {}
    }
}

/// The `kit-motion-…` dev commands that play the app's own parts (the
/// kit's `presence::dev` asks here through `host::dev`): `kit-motion-members`
/// toggles the member list, `-area-`/`-play` drive the Animations editor,
/// `-part-` the rail's drag parting, `-tab-` the tab glide; `-flash`,
/// `-arrive`, `-leave` play on the newest message of the open channel.
/// False when the command is not one of them (nothing redraws).
pub fn motion_dev(cmd: &str, cx: &mut App) -> bool {
    match cmd {
        "kit-motion-members" => {
            let shown = crate::ui::chat::members_shown(cx);
            cx.set_global(crate::ui::chat::MembersShown(!shown));
        }
        c if c.starts_with("kit-motion-area-") => {
            crate::ui::settings::animation_areas::dev_select(&c["kit-motion-area-".len()..])
        }
        "kit-motion-play" => crate::ui::settings::animation_areas::dev_play(),
        // rail drag parting without a pointer: the line above an entry (`end`, `off`)
        c if c.starts_with("kit-motion-part-") => {
            let at = &c["kit-motion-part-".len()..];
            crate::ui::rail::dev_part((at != "off").then_some(at));
            cx.refresh_windows();
        }
        c if c.starts_with("kit-motion-tab-") => crate::ui::tabs::glide::dev_switch(
            c["kit-motion-tab-".len()..].parse().unwrap_or(0),
            cx,
        ),
        "kit-motion-flash" | "kit-motion-arrive" | "kit-motion-leave" => {
            let Some(state) = crate::ui::link_open::app_state(cx) else {
                return false;
            };
            let s = state.read(cx);
            let newest = s
                .current_channel()
                .and_then(|c| s.store.messages.get(c.as_str()))
                .and_then(|l| l.by_id.keys().next_back().cloned());
            if let Some(id) = newest {
                match cmd {
                    "kit-motion-flash" => super::presence::flash(&id),
                    // the newest message fades as if removed (back after 10 s; nothing is deleted)
                    "kit-motion-leave" => super::presence::dev_leave(&id),
                    _ => super::presence::mark_arrival(&id),
                }
            }
        }
        _ => return false,
    }
    true
}
