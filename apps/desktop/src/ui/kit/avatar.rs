//! `components/design/Avatar.tsx`: a picture (lazy, from the media
//! server) or the initials (semibold, 12px at 32 scaled with the size, on
//! `--md-sys-color-surface-container-low`, or primary / on-primary with
//! `primary_contrast`), in a circle, square, rounded square (radius 10 at
//! 32) or squircle (34%). The presence dot sits at the bottom end:
//! `size ≤ 32 ? size×0.27 : 8.6 + (size−32)×0.16` across, in a ring
//! `min(4, max(2, size×0.05))` wide. The web cuts that ring out of the
//! picture with a mask; GPUI paints it in the surface colour behind the
//! avatar instead (`ring`, `--z-bg-sidebar` by default).

use gpui::{
    App, Hsla, InteractiveElement, IntoElement, ParentElement, RenderOnce, SharedString,
    StatefulInteractiveElement, Styled, StyledImage, Window, div, img, prelude::FluentBuilder, px,
};

use super::{
    badge::{Presence, user_status},
    tokens,
};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum AvatarShape {
    #[default]
    Circle,
    Square,
    RoundedSquare,
    Squircle,
}

/// `holepunch`: where the presence or overlay goes.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum Holepunch {
    #[default]
    None,
    BottomRight,
    TopRight,
    Right,
}

#[derive(IntoElement)]
pub struct Avatar {
    src: Option<SharedString>,
    fallback: SharedString,
    size: f32,
    shape: AvatarShape,
    presence: Option<Presence>,
    ring: Option<Hsla>,
    primary_contrast: bool,
    fallback_background: bool,
    interactive: bool,
}

impl Avatar {
    /// `src`: a picture URL (None draws the initials of `name`).
    pub fn new(
        src: Option<impl Into<SharedString>>,
        name: impl Into<SharedString>,
        size: f32,
    ) -> Self {
        Self {
            src: src.map(Into::into),
            fallback: name.into(),
            size,
            shape: AvatarShape::Circle,
            presence: None,
            ring: None,
            primary_contrast: false,
            fallback_background: true,
            interactive: false,
        }
    }
    pub fn shape(mut self, s: AvatarShape) -> Self {
        self.shape = s;
        self
    }
    /// The presence dot (`holepunch="bottom-right"` + `<UserStatus>`).
    pub fn presence(mut self, p: Option<Presence>) -> Self {
        self.presence = p;
        self
    }
    /// The colour of the surface under the avatar (the dot's ring).
    pub fn ring(mut self, c: Hsla) -> Self {
        self.ring = Some(c);
        self
    }
    pub fn primary_contrast(mut self) -> Self {
        self.primary_contrast = true;
        self
    }
    /// `fallbackBackground={false}`
    pub fn bare(mut self) -> Self {
        self.fallback_background = false;
        self
    }
    /// A pointer cursor and the 4% / 8% press feedback.
    pub fn interactive(mut self) -> Self {
        self.interactive = true;
        self
    }
}

/// (dot diameter, ring width) for an avatar size.
pub fn status_dot(size: f32) -> (f32, f32) {
    let d = if size <= 32. {
        size * 0.27
    } else {
        8.6 + (size - 32.) * 0.16
    };
    let d = d.min(size * 10. / 32.);
    (d, (size * 0.05).clamp(2., 4.))
}

impl RenderOnce for Avatar {
    fn render(self, _window: &mut Window, cx: &mut App) -> impl IntoElement {
        let t = tokens(cx);
        let size = self.size;
        let k = size / 32.;
        let radius = match self.shape {
            AvatarShape::Circle => size / 2.,
            AvatarShape::Square => 0.,
            AvatarShape::RoundedSquare => 10. * k,
            AvatarShape::Squircle => size * 0.34,
        };
        let (bg, fg) = if self.primary_contrast {
            (t.md_primary, t.md_on_primary)
        } else {
            (t.md_surface_container_low, t.md_on_surface)
        };
        let face = match self.src {
            Some(u) => img(SharedString::from(crate::ui::avatar::at_display_size(&u, size)))
                .size_full()
                .rounded(px(radius))
                .object_fit(gpui::ObjectFit::Cover)
                .into_any_element(),
            None => div()
                .size_full()
                .rounded(px(radius))
                .flex()
                .items_center()
                .justify_center()
                .when(self.fallback_background, |d| d.bg(bg))
                .text_color(fg)
                .text_size(px(12. * k))
                .font_weight(gpui::FontWeight::SEMIBOLD)
                .child(crate::ui::dir_text::says_line(crate::ui::frame::initials(&self.fallback)))
                .into_any_element(),
        };
        let ring = self.ring.unwrap_or(t.bg_sidebar);
        let fb = t.fg_primary;
        div()
            .relative()
            .flex_none()
            .size(px(size))
            .child(
                div()
                    .size_full()
                    .rounded(px(radius))
                    .overflow_hidden()
                    .child(face)
                    .when(self.interactive, |d| {
                        d.child(
                            div()
                                .id("kit-avatar-feedback")
                                .absolute()
                                .inset_0()
                                .rounded(px(radius))
                                .cursor_pointer()
                                .hover(move |s| s.bg(fb.opacity(0.04)))
                                .active(move |s| s.bg(fb.opacity(0.08))),
                        )
                    }),
            )
            .when_some(self.presence, |d, p| {
                let (dot, gap) = status_dot(size);
                let outer = dot + gap * 2.;
                d.child(
                    div()
                        .absolute()
                        .bottom(px(-gap))
                        // the web keeps the dot at the bottom right in both
                        // directions (the avatar's SVG is not mirrored)
                        .right(px(-gap))
                        .size(px(outer))
                        .rounded_full()
                        .bg(ring)
                        .flex()
                        .items_center()
                        .justify_center()
                        .child(user_status(p, dot, cx)),
                )
            })
    }
}
