//! The web's dialog shell (`components/ui/components/design/Dialog.tsx`):
//!
//! ```text
//! [title ............ x]
//! [description]
//! [body, scrolls on its own when tall]
//! [inline error]
//! [            secondary  primary]
//! ```
//!
//! Every dialog of `components/modal/modals` draws itself with [`Frame`]
//! inside a gpui-component dialog that [`open`] strips to a bare surface
//! (`--z-dialog-surface`, 1px `--z-popover-border`, radius 16, the popover
//! lift). Widths are the web's `size` variants: sm 380, md 440, lg 520,
//! xl 680. Shared parts of dialog bodies live here too: the web's
//! `TextField` ([`text_field`]), `DialogSubject` ([`subject`]), `Column`.
//!
//! The API is used by both dialog lanes (dlgmsg, dlgsrv); keep it stable.

use std::rc::Rc;

use gpui::{
    AnimationExt as _, AnyElement, App, BoxShadow, ElementId, Entity, Focusable as _, FontWeight, Hsla, InteractiveElement,
    IntoElement, ParentElement, Render, RenderOnce, SharedString, StatefulInteractiveElement, Styled, Window, div,
    prelude::FluentBuilder, px,
};
use gpui_component::{
    Icon, WindowExt as _,
    input::InputState,
    v_flex,
};
use gpui_kit_assets::IconName as L;
use zrzur_i18n::t;

use crate::theme::Palette;
use crate::ui::colors;
use crate::ui::settings::parts::{self, Variant};

// ------------------------------------------------------------ tokens

// (lane kit, review item 5) every token reads the theme in effect
// (`ui::frame::tok::current()`); the comments give the Night values.
fn tk() -> std::sync::Arc<crate::theme::Tokens> {
    crate::ui::frame::tok::current()
}

/// `--z-dialog-surface` in Night (brand shell): `bgFloating` #11121C.
pub fn surface() -> Hsla {
    tk().dialog_surface.flat()
}
/// `--z-popover-border` in Night: `floatBorder` #212335.
pub fn border() -> Hsla {
    tk().popover_border
}
/// `--z-dialog-card` in Night: `floatCard` #191B2A.
pub fn card() -> Hsla {
    tk().dialog_card
}
/// `--z-box-bg` #141522.
pub fn box_bg() -> Hsla {
    tk().box_solid()
}
/// `--z-box-border`: 1px rgb(160 170 255 / 0.08).
pub fn box_border() -> Hsla {
    tk().box_border()
}
/// `--z-float-hover` #1F2234.
pub fn float_hover() -> Hsla {
    tk().float_hover
}
/// `--z-float-button` #20233A.
pub fn float_button() -> Hsla {
    tk().float_button
}
/// `--z-float-button-hover` #292D45.
pub fn float_button_hover() -> Hsla {
    tk().float_button_hover
}
/// `--z-float-warning` #F07A9A.
pub fn float_warning() -> Hsla {
    tk().float_warning
}
/// `--z-box-radius`: 16 at the default corner setting (see [`box_radius`]).
pub const BOX_RADIUS: f32 = 16.;
/// `--z-shape-dialog`: 16 at the default corner setting (see [`dialog_radius`]).
pub const DIALOG_RADIUS: f32 = 16.;

/// `--z-box-radius` of the corner setting in effect (radius + 6).
pub fn box_radius() -> f32 {
    tk().box_radius()
}
/// `--z-shape-dialog` of the corner setting in effect (radius + 6).
pub fn dialog_radius() -> f32 {
    tk().shape_dialog()
}

/// `--z-popover-lift`: 0 12px 32px rgb(0 0 0 / 0.45).
pub fn lift() -> Vec<BoxShadow> {
    tk().popover_lift()
}

/// The web Dialog's surface on a gpui-component dialog: `--z-dialog-surface`,
/// 1px `--z-popover-border`, `--z-shape-dialog` corners and the popover lift.
/// Every dialog opened here and through `modals::show` wears it.
pub fn shell(dialog: gpui_component::dialog::Dialog, _cx: &App) -> gpui_component::dialog::Dialog {
    // Dialog.tsx `place-items: center`: every dialog sits in the middle of
    // the window, never pinned near the top (Maher, round 5)
    dialog
        .centered()
        .bg(surface())
        .border_1()
        .border_color(border())
        .rounded(px(dialog_radius()))
        .shadow(lift())
}

// ------------------------------------------------------------- open

/// The web's `size` variants.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum Size {
    Sm,
    #[default]
    Md,
    Lg,
    Xl,
    /// An explicit width in px (the web's `width` prop).
    Px(u32),
}

impl Size {
    pub fn width(self) -> f32 {
        match self {
            Size::Sm => 380.,
            Size::Md => 440.,
            Size::Lg => 520.,
            Size::Xl => 680.,
            Size::Px(w) => w as f32,
        }
    }
}

/// The tallest a card of [`Frame::creation`] gets.
pub const CREATION_HEIGHT: f32 = 708.;

/// What a creation card needs around the content of a step: its margins, the
/// line of steps, the heading (either line on two rows in some languages) and
/// the buttons.
const CREATION_AROUND: f32 = 240.;

/// The height the content of a step has in a window this tall. A step is made
/// to fit it, so nobody scrolls a card to see the rest of it (Maher
/// 2026-12-22); only a list without end scrolls, inside its own box
/// (`event_parts::own_list`).
pub fn creation_room(viewport: f32) -> f32 {
    ((viewport - 96.).min(CREATION_HEIGHT) - CREATION_AROUND).max(200.)
}

/// The width of every dialog that makes something ([`Frame::creation`]).
pub const CARD: Size = Size::Px(super::event_parts::DIALOG);

/// Opens `view` (which renders a [`Frame`]) as a dialog. `persistent`: a
/// click on the backdrop does not close it (Escape and the X still do).
pub fn open<V: Render>(window: &mut Window, cx: &mut App, size: Size, persistent: bool, view: Entity<V>) {
    // (lane features) the tooltip of the control that opened it goes
    crate::ui::kit::tooltip::note_overlay(window);
    let width = size.width();
    // Dialog.tsx: MotionPresence area "modals" (off unless Animations are on)
    let entrance = crate::ui::kit::presence::dialog_entrance(cx);
    window.open_dialog(cx, move |dialog, window, _| {
        dialog
            .entrance(entrance)
            .centered()
            // (lane screens) never wider than the window less 16 px a side
            .w(px(crate::ui::screens::dialog_width(width, window)))
            .p_0()
            .close_button(false)
            .overlay_closable(!persistent)
            .bg(surface())
            .border_1()
            .border_color(border())
            .rounded(px(dialog_radius()))
            .shadow(lift())
            .child(view.clone())
    });
}

/// [`open`], and `on_dismiss` runs when Escape closes it (the web
/// Dialog's `onClose`, e.g. `ActivityIntro`'s "Not now").
pub fn open_dismissable<V: Render>(
    window: &mut Window,
    cx: &mut App,
    size: Size,
    persistent: bool,
    view: Entity<V>,
    on_dismiss: impl Fn(&mut Window, &mut App) + 'static,
) {
    // (lane features) the tooltip of the control that opened it goes
    crate::ui::kit::tooltip::note_overlay(window);
    let width = size.width();
    let entrance = crate::ui::kit::presence::dialog_entrance(cx);
    let on_dismiss = std::rc::Rc::new(on_dismiss);
    window.open_dialog(cx, move |dialog, window, _| {
        let on_dismiss = on_dismiss.clone();
        dialog
            .entrance(entrance)
            .centered()
            .w(px(crate::ui::screens::dialog_width(width, window)))
            .p_0()
            .close_button(false)
            .overlay_closable(!persistent)
            .bg(surface())
            .border_1()
            .border_color(border())
            .rounded(px(dialog_radius()))
            .shadow(lift())
            .on_cancel(move |_, window, cx| {
                on_dismiss(window, cx);
                true
            })
            .child(view.clone())
    });
}

/// Closes the dialog on top.
pub fn close(window: &mut Window, cx: &mut App) {
    window.close_dialog(cx);
}

// ------------------------------------------------------------ actions

/// `DialogAction.variant`.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum ActionVariant {
    Primary,
    Secondary,
    Destructive,
    Success,
    Text,
    /// a secondary button with a warning label (Report)
    Warning,
}

type Handler = Rc<dyn Fn(&mut Window, &mut App)>;

/// One button of the footer (`DialogAction`). Without a handler it closes
/// the dialog (Cancel). A handler runs instead and closes nothing itself:
/// an async action closes the dialog when its call succeeds.
#[derive(Clone)]
pub struct Action {
    pub text: SharedString,
    pub icon: Option<L>,
    pub variant: Option<ActionVariant>,
    pub disabled: bool,
    pub loading: bool,
    pub start: bool,
    pub on_click: Option<Handler>,
}

impl Action {
    pub fn new(text: impl Into<SharedString>) -> Self {
        Self { text: text.into(), icon: None, variant: None, disabled: false, loading: false, start: false, on_click: None }
    }
    /// "Cancel": closes the dialog.
    pub fn cancel() -> Self {
        Self::new(t("Cancel").into_owned())
    }
    /// "Close": closes the dialog.
    pub fn close() -> Self {
        Self::new(t("Close").into_owned())
    }
    pub fn icon(mut self, icon: L) -> Self {
        self.icon = Some(icon);
        self
    }
    pub fn variant(mut self, v: ActionVariant) -> Self {
        self.variant = Some(v);
        self
    }
    pub fn disabled(mut self, on: bool) -> Self {
        self.disabled = on;
        self
    }
    pub fn loading(mut self, on: bool) -> Self {
        self.loading = on;
        self
    }
    /// The action stands apart at the row's start.
    pub fn start(mut self) -> Self {
        self.start = true;
        self
    }
    pub fn on_click(mut self, f: impl Fn(&mut Window, &mut App) + 'static) -> Self {
        self.on_click = Some(Rc::new(f));
        self
    }
}

/// `DialogTone`: only `danger` changes anything (the main action is red).
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum Tone {
    #[default]
    Neutral,
    Danger,
}

// -------------------------------------------------------------- frame

/// The dialog's chrome and layout. Render it from a dialog view.
#[derive(IntoElement)]
pub struct Frame {
    id: ElementId,
    title: Option<AnyElement>,
    description: Option<AnyElement>,
    /// the words of both, for the large heading of a creation card
    heading: (SharedString, SharedString),
    tone: Tone,
    show_close: bool,
    creation: bool,
    children: Vec<AnyElement>,
    actions: Vec<Action>,
    actions_at_end: bool,
    disabled: bool,
    error: Option<SharedString>,
    bare: bool,
    max_height: f32,
    /// (lane infra) the title as text, the dialog's name for screen readers
    a11y_title: Option<SharedString>,
    /// (lane events) the body's scroll, when the dialog wants to move it
    scroll: Option<gpui::ScrollHandle>,
    /// a dialog of steps: their line stays over the scrolling body
    steps: Option<AnyElement>,
}

impl Frame {
    /// (lane events) let the dialog's own code scroll its body
    pub fn track_scroll(mut self, handle: &gpui::ScrollHandle) -> Self {
        self.scroll = Some(handle.clone());
        self
    }

    /// A dialog of steps (`event_parts::steps_line`): 16 px in, the steps
    /// over the body, the buttons under it 40 high and at least 100 wide
    pub fn steps(mut self, line: impl IntoElement) -> Self {
        self.steps = Some(line.into_any_element());
        self.actions_at_end = true;
        self
    }

    pub fn new(id: impl Into<ElementId>) -> Self {
        Self {
            id: id.into(),
            title: None,
            description: None,
            heading: Default::default(),
            tone: Tone::Neutral,
            show_close: true,
            creation: false,
            children: Vec::new(),
            actions: Vec::new(),
            actions_at_end: false,
            disabled: false,
            error: None,
            bare: false,
            max_height: 640.,
            a11y_title: None,
            scroll: None,
            steps: None,
        }
    }
    pub fn title(mut self, title: impl Into<SharedString>) -> Self {
        let s: SharedString = title.into();
        self.a11y_title = Some(s.clone());
        self.heading.0 = s.clone();
        // (lane sweep) "حذف General؟", "Leave Native زرزور?": a name in the
        // title and the question mark at the sentence's end
        self.title = Some(crate::ui::dir_text::says_wrap(s));
        self
    }
    pub fn title_el(mut self, title: impl IntoElement) -> Self {
        self.title = Some(title.into_any_element());
        self
    }
    pub fn description(mut self, d: impl Into<SharedString>) -> Self {
        let s: SharedString = d.into();
        self.heading.1 = s.clone();
        // (lane rtlfix) an Arabic sentence keeps its full stop at its end
        self.description = Some(crate::ui::dir_text::says(s));
        self
    }
    pub fn description_el(mut self, d: impl IntoElement) -> Self {
        self.description = Some(d.into_any_element());
        self
    }
    pub fn tone(mut self, tone: Tone) -> Self {
        self.tone = tone;
        self
    }
    pub fn danger(self) -> Self {
        self.tone(Tone::Danger)
    }
    pub fn show_close(mut self, on: bool) -> Self {
        self.show_close = on;
        self
    }
    /// The one card of everything people make (Maher 2026-12-22): the look of
    /// the event steps, floating over the app. The title is a large question
    /// with one line under it, 16 px in, no X, and the buttons sit together at
    /// the end, 40 high and at least 100 wide. Open it [`CARD`] wide; with
    /// several parts give it [`Frame::steps`] too.
    pub fn creation(mut self) -> Self {
        self.creation = true;
        self.show_close = false;
        self.actions_at_end = true;
        self.max_height = CREATION_HEIGHT;
        self
    }
    pub fn action(mut self, a: Action) -> Self {
        self.actions.push(a);
        self
    }
    pub fn actions(mut self, a: impl IntoIterator<Item = Action>) -> Self {
        self.actions.extend(a);
        self
    }
    pub fn actions_at_end(mut self) -> Self {
        self.actions_at_end = true;
        self
    }
    /// `isDisabled`: every action is disabled (a call is running).
    pub fn disabled(mut self, on: bool) -> Self {
        self.disabled = on;
        self
    }
    pub fn error(mut self, e: Option<impl Into<SharedString>>) -> Self {
        self.error = e.map(Into::into);
        self
    }
    /// No padding: the body lays itself out edge to edge.
    pub fn bare(mut self) -> Self {
        self.bare = true;
        self
    }
    /// The tallest the dialog gets (640 by default; 680 for a body that fills).
    pub fn max_height(mut self, h: f32) -> Self {
        self.max_height = h;
        self
    }
}

impl ParentElement for Frame {
    fn extend(&mut self, elements: impl IntoIterator<Item = AnyElement>) {
        self.children.extend(elements);
    }
}

fn button_variant(v: ActionVariant) -> Variant {
    match v {
        ActionVariant::Primary => Variant::Filled,
        ActionVariant::Destructive => Variant::Danger,
        ActionVariant::Success => Variant::Filled,
        ActionVariant::Secondary | ActionVariant::Warning => Variant::Tonal,
        ActionVariant::Text => Variant::Text,
    }
}

/// The spinning circle of a loading button.
/// (lane icons) Dialog.tsx `Spinner`: a 14px ring in the text colour, its
/// inline-end quarter open, a turn every 0.7s (assets_icons.rs draws it).
pub fn spinner(color: Hsla, id: impl Into<ElementId>) -> impl IntoElement {
    let path = if crate::ui::is_rtl() { "frame/spinner-rtl.svg" } else { "frame/spinner.svg" };
    let ring = gpui::svg().path(path).size(px(14.)).flex_none().text_color(color);
    // (lane motion) still with reduced motion, as the web's global CSS rule
    if crate::ui::kit::presence::css_still() {
        return ring.into_any_element();
    }
    ring.with_animation(
        id,
        gpui::Animation::new(std::time::Duration::from_millis(700)).repeat(),
        |ring, d| ring.with_transformation(gpui::Transformation::rotate(gpui::percentage(d))),
    )
    .into_any_element()
}

fn action_buttons(p: &Palette, actions: Vec<Action>, tone: Tone, all_disabled: bool, pair: bool, stepped: bool) -> Vec<AnyElement> {
    let n = actions.len();
    actions
        .into_iter()
        .enumerate()
        .map(|(i, a)| {
            // a card's Cancel is a filled button beside the main one
            let given = a.variant.filter(|v| !(stepped && *v == ActionVariant::Text && !a.start));
            let v = given.unwrap_or(if i + 1 == n {
                if tone == Tone::Danger { ActionVariant::Destructive } else { ActionVariant::Primary }
            } else {
                ActionVariant::Secondary
            });
            let disabled = a.disabled || a.loading || all_disabled;
            let fg = match v {
                ActionVariant::Primary | ActionVariant::Destructive | ActionVariant::Success => gpui::white(),
                ActionVariant::Warning => float_warning(),
                ActionVariant::Text => p.fg_secondary,
                ActionVariant::Secondary => p.fg_primary,
            };
            let mut b = parts::button(p, ("dialog-action", i), "", button_variant(v)).h(px(36.)).px(px(16.));
            if v == ActionVariant::Success {
                b = b.bg(p.success).text_color(tk().on_success);
            }
            if stepped {
                b = b.h(px(40.)).text_size(px(16.)).when(!a.start, |b| b.min_w(px(100.)));
            }
            if pair {
                b = b.flex_1().min_w_0().h(px(40.));
            }
            if a.loading {
                b = b.child(spinner(fg, ("dialog-spin", i)));
            } else if let Some(icon) = a.icon {
                b = b.child(Icon::new(icon).size(px(16.)).text_color(fg));
            }
            b = b.child(div().text_color(fg).child(a.text.clone()));
            if a.start {
                // to the start of the row: the left, the right in Arabic
                b = if crate::ui::is_rtl() { b.ml_auto() } else { b.mr_auto() };
            }
            if disabled {
                b.opacity(0.5).cursor_default().into_any_element()
            } else {
                let f = a.on_click.clone();
                b.on_click(move |_, window, cx| match &f {
                    Some(f) => f(window, cx),
                    None => window.close_dialog(cx),
                })
                .into_any_element()
            }
        })
        .collect()
}

impl RenderOnce for Frame {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let p = colors(cx);
        let viewport = f32::from(window.viewport_size().height);
        let max_h = (viewport - 96.).min(self.max_height).max(160.);
        let creation = self.creation;
        let has_header = !creation && (self.title.is_some() || self.description.is_some());
        let has_title = self.title.is_some();
        let n = self.actions.len();
        let stepped = creation || self.steps.is_some();
        let pair = n == 2 && !self.actions.iter().any(|a| a.start) && !self.actions_at_end;
        let buttons = if n > 0 { action_buttons(&p, self.actions, self.tone, self.disabled, pair, stepped) } else { vec![] };
        let (end_buttons, bottom_buttons) =
            if n == 0 { (None, None) } else if self.actions_at_end { (Some(buttons), None) } else { (None, Some(buttons)) };
        let heading = (creation && !self.heading.0.is_empty())
            .then(|| div().w_full().mb(px(24.)).child(super::event_parts::heading(&p, self.heading.0.to_string(), self.heading.1.to_string())));
        // a card says what went wrong over its buttons, not under them
        let (card_error, error) = if creation { (self.error, None) } else { (None, self.error) };
        let error_line = |e: SharedString| {
            parts::hrow()
                .flex_none()
                .items_start()
                .gap(px(8.))
                .mt(px(16.))
                .px(px(12.))
                .py(px(8.))
                .rounded(px(box_radius()))
                .bg(box_bg())
                .border_1()
                .border_color(box_border())
                .text_size(px(13.))
                .line_height(px(20.))
                .text_color(p.fg_primary)
                .child(Icon::new(L::CircleAlert).size(px(18.)).text_color(p.error))
                .child(div().flex_1().min_w_0().child(crate::ui::dir_text::says(e)))
        };
        let actions_row = move |buttons: Vec<AnyElement>| {
            parts::hrow()
                .w_full()
                .mt(px(20.))
                .map(crate::ui::kit::justify_row_end)
                .items_center()
                .gap(px(if pair { 12. } else { 8. }))
                .children(buttons)
        };
        let close_hover = p.fg_primary;
        let rtl = crate::ui::is_rtl();
        #[cfg(debug_assertions)]
        let (body_scroll, fits) = {
            let own = window.use_keyed_state("dialog-body-scroll", cx, |_, _| gpui::ScrollHandle::new()).read(cx).clone();
            let handle = self.scroll.clone().unwrap_or(own);
            (Some(handle.clone()), stepped.then(|| fit_check(format!("{:?}", self.id), self.heading.0.clone(), handle)))
        };
        #[cfg(not(debug_assertions))]
        let (body_scroll, fits) = (self.scroll.clone(), None::<AnyElement>);
        v_flex()
            .id(self.id)
            // (lane infra) a dialog to screen readers, named by its title
            .role(gpui::Role::Dialog)
            .when_some(self.a11y_title.clone(), |d, l| d.aria_label(l))
            .relative()
            .w_full()
            .max_h(px(max_h))
            .when(!self.bare, |d| d.p(px(if stepped { 16. } else { 20. })))
            .text_color(p.fg_primary)
            // Arabic: title, description and body text start on the right
            // (inherited by every text inside; inputs keep their own)
            .when(rtl, |d| d.text_right())
            .when(has_header, |d| {
                d.child(
                    parts::hrow()
                        .flex_none()
                        .items_center()
                        .gap(px(14.))
                        .when(rtl, |d| d.pl(px(36.)))
                        .when(!rtl, |d| d.pr(px(36.)))
                        .mb(px(20.))
                        .child(
                        v_flex()
                            .flex_1()
                            .min_w_0()
                            .gap(px(4.))
                            .when_some(self.title, |d, title| {
                                d.child(
                                    div()
                                        .text_size(px(18.))
                                        .font_weight(FontWeight::BOLD)
                                        .line_height(px(26.))
                                        .text_color(p.header_primary)
                                        .child(title),
                                )
                            })
                            .when_some(self.description, |d, desc| {
                                d.child(div().text_size(px(15.)).line_height(px(24.)).text_color(p.fg_secondary).child(desc))
                            }),
                    ),
                )
            })
            .when(self.show_close && has_title, |d| {
                d.child(
                    div()
                        .id("dialog-close")
                        .role(gpui::Role::Button) // (lane infra)
                        .aria_label(t("Close").into_owned())
                        .absolute()
                        .top(px(16.))
                        .when(rtl, |d| d.left(px(16.)))
                        .when(!rtl, |d| d.right(px(16.)))
                        .size(px(32.))
                        .rounded(px(crate::ui::kit::shape::button())) // (lane buttons) no icon in a circle
                        .flex()
                        .items_center()
                        .justify_center()
                        .cursor_pointer()
                        .text_color(p.fg_muted)
                        .hover(move |d| d.bg(float_hover()).text_color(close_hover))
                        .active(|d| d.bg(float_button_hover()))
                        .on_click(|_, window, cx| window.close_dialog(cx))
                        // (lane fixJ) the X gives in on a press
                        .child(crate::ui::kit::alive::layer("dialog-close", crate::ui::kit::alive::Feel::press(), |pose| {
                            Icon::new(L::X).size(px(18.)).transform(pose.transformation()).into_any_element()
                        }))
                        .child(crate::ui::kit::alive::sensor("dialog-close")),
                )
            })
            .children(self.steps)
            .child(
                div()
                    .id("dialog-body")
                    .flex_shrink(1.)
                    .min_h_0()
                    .overflow_y_scroll()
                    .when_some(body_scroll, |d, h| d.track_scroll(&h))
                    .text_size(px(15.))
                    .line_height(px(24.))
                    .text_color(p.fg_secondary)
                    .children(heading)
                    .children(self.children),
            )
            .children(fits)
            .when_some(card_error, |d, e| d.child(error_line(e)))
            // (lane detailA) the footer stays pinned under the scrolling body
            // (it scrolled away with it in a short window: event editor)
            .when_some(end_buttons, |d, b| d.child(actions_row(b).flex_none()))
            .when_some(error, |d, e| d.child(error_line(e)))
            .when_some(bottom_buttons, |d, b| d.child(actions_row(b).flex_none()))
    }
}

/// Development builds say in the log how tall the body of each step came out,
/// and warn when it does not fit its card ([`creation_room`]).
#[cfg(debug_assertions)]
fn fit_check(id: String, title: SharedString, scroll: gpui::ScrollHandle) -> AnyElement {
    thread_local! {
        static LAST: std::cell::RefCell<String> = const { std::cell::RefCell::new(String::new()) };
    }
    gpui::canvas(
        move |_, window, _| {
            let (tall, over) = (f32::from(scroll.bounds().size.height), f32::from(scroll.max_offset().y));
            let said = format!("card {id} \"{title}\": body {tall:.0}, too tall by {over:.0}, window {:.0}", f32::from(window.viewport_size().height));
            LAST.with_borrow_mut(|last| {
                if *last != said {
                    if over > 0.5 {
                        log::warn!("{said}");
                    } else {
                        log::info!("{said}");
                    }
                    *last = said;
                }
            });
        },
        |_, _, _, _| {},
    )
    .absolute()
    .size_0()
    .into_any_element()
}

// ------------------------------------------------------- body parts

/// `Column align`: a centred column, gap 8.
pub fn column_align() -> gpui::Div {
    v_flex().w_full().items_center().gap(px(8.))
}

/// `Column`: a column with gap 8.
pub fn column() -> gpui::Div {
    v_flex().w_full().gap(px(8.))
}

/// `Text` (body): 15/24 in `--z-fg-secondary`, inherited from the body.
pub fn text(s: impl Into<SharedString>) -> gpui::Div {
    div().child(s.into())
}

/// `DialogSubject`: a small card of what an action touches.
pub fn subject(p: &Palette, icon: impl IntoElement, name: impl Into<SharedString>, small: Option<SharedString>) -> gpui::Div {
    parts::hrow()
        .w_full()
        .items_center()
        .gap(px(12.))
        .p(px(12.))
        .rounded(px(box_radius()))
        .bg(box_bg())
        .border_1()
        .border_color(box_border())
        .text_color(p.fg_muted)
        .child(icon)
        .child(
            v_flex()
                .min_w_0()
                .gap(px(2.))
                .when(crate::ui::is_rtl(), |d| d.items_end().text_right())
                .child(div().text_size(px(15.)).font_weight(FontWeight::SEMIBOLD).text_color(p.fg_primary).truncate().child(name.into()))
                .when_some(small, |d, s| d.child(div().text_size(px(13.)).line_height(px(18.)).text_color(p.fg_muted).child(s))),
        )
}

/// The web's `TextField`: the label row (13px `--z-fg-secondary`, a counter
/// on the far side), then the control (44 high, 0 14 padding, radius 10,
/// `--z-field-bg`, 1px `--z-field-border`, the accent border on focus).
/// More options: `kit::field`.
pub fn text_field(
    window: &Window,
    cx: &App,
    label: Option<SharedString>,
    input: &Entity<InputState>,
    counter: Option<usize>,
) -> gpui::Div {
    text_field_dir(window, cx, label, input, counter, false)
}

/// A text of a creation card: the large name, the field, the count only when
/// the end is near.
pub fn card_field(window: &Window, cx: &App, label: impl Into<SharedString>, input: &Entity<InputState>, max: usize) -> AnyElement {
    super::kit::field(("card-field", input.entity_id()), input).label(label).card().counter(max).render(window, cx)
}

/// [`text_field`] for links and codes: left to right in Arabic too.
pub fn text_field_ltr(
    window: &Window,
    cx: &App,
    label: Option<SharedString>,
    input: &Entity<InputState>,
    counter: Option<usize>,
) -> gpui::Div {
    text_field_dir(window, cx, label, input, counter, true)
}

fn text_field_dir(
    window: &Window,
    cx: &App,
    label: Option<SharedString>,
    input: &Entity<InputState>,
    counter: Option<usize>,
    ltr: bool,
) -> gpui::Div {
    use crate::ui::kit::text_field::{FieldLook, ease_focus, field_frame_still, field_input};
    let p = colors(cx);
    let focused = input.read(cx).focus_handle(cx).is_focused(window);
    let len = input.read(cx).value().chars().count();
    // (lane inputs) the one field look
    let look = FieldLook::focused(focused);
    let frame = field_frame_still(("field", input.entity_id()), look).child(field_input(input, ltr));
    let frame = ease_focus(frame, ("field", input.entity_id()), look);
    v_flex()
        .w_full()
        .gap(px(8.))
        .when(label.is_some() || counter.is_some(), |d| {
            d.child(
                parts::hrow()
                    .w_full()
                    .justify_between()
                    .gap(px(12.))
                    .child(
                        div()
                            .text_size(px(13.))
                            .line_height(px(18.))
                            .font_weight(FontWeight::MEDIUM)
                            .text_color(if focused { p.fg_primary } else { p.fg_secondary })
                            .children(label),
                    )
                    .when_some(counter, |d, max| {
                        let near = len * 10 >= max * 9;
                        d.child(
                            div()
                                .text_size(px(12.))
                                .text_color(if near { p.warning } else { p.fg_muted })
                                .child(format!("{len}/{max}")),
                        )
                    }),
            )
        })
        .child(frame)
}

/// The helper line under a field (12px muted).
pub fn helper(p: &Palette, s: impl Into<SharedString>) -> gpui::Div {
    div().when(crate::ui::is_rtl(), |d| d.text_right()).text_size(px(12.)).line_height(px(16.)).text_color(p.fg_muted).child(crate::ui::dir_text::says(s.into()))
}

/// A field label as the web's `Form2.Select` / `TextField` draw it.
pub fn field_label(p: &Palette, s: impl Into<SharedString>) -> gpui::Div {
    div().when(crate::ui::is_rtl(), |d| d.text_right()).text_size(px(13.)).line_height(px(18.)).font_weight(FontWeight::MEDIUM).text_color(p.fg_secondary).child(s.into())
}

/// A labelled select (`Form2.Select`): the label above the settings select.
pub fn select_field(
    p: &Palette,
    id: impl Into<ElementId>,
    label: Option<SharedString>,
    value: impl Into<SharedString>,
    width: f32,
    // (lane controls) the rows are `kit::select::SelectItem`s now
    menu: impl Fn(crate::ui::kit::select::SelectMenu, &mut Window, &mut gpui::App) -> crate::ui::kit::select::SelectMenu + 'static,
) -> gpui::Div {
    // Arabic: the label and the select sit on the right
    v_flex()
        .w_full()
        .gap(px(8.))
        .when(crate::ui::is_rtl(), |d| d.items_end())
        .when_some(label, |d, l| d.child(field_label(p, l)))
        .child(parts::select(p, id, value, width, menu))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A step's content and what is around it are never taller than the card.
    #[test]
    fn a_step_fits_its_card() {
        for viewport in [600., 700., 768., 808., 860., 1080., 1440.] {
            let card = f32::min(viewport - 96., CREATION_HEIGHT);
            let room = creation_room(viewport);
            assert!(room + CREATION_AROUND <= card + 0.1, "{viewport}");
        }
        // Maher's window
        assert!(creation_room(800.) >= 460.);
    }
}
