//! (lane studio) `studio/StudioEditor.tsx`: a new design, or a new version
//! of one, in six steps (type, file, preview and fit, details, rights,
//! send), with `fileCheck.ts`, `fit.ts`, `studioModel.ts` (steps, rights)
//! and `LivePreview.tsx` (the web's own drawn previews: profile card,
//! member list, chat message, all sizes; the guides).
//!
//! Not here yet (written for Maher in `native-test/inv/studio.md`): the
//! flash check (`flashCheck.ts`, a worker), the frame cover check of every
//! picture (`frameCheck.ts`), drag and drop onto the stage, the template
//! pictures (`studioTemplates.ts`, the Specs dialog shows none) and
//! `StudioPack.tsx`.

use std::sync::Arc;

use gpui::{
    AnyElement, App, AppContext, Context, Entity, FontWeight, Image, ImageFormat,
    InteractiveElement, IntoElement, ObjectFit, ParentElement, PathPromptOptions, Render,
    SharedString, StatefulInteractiveElement, Styled, StyledImage, Subscription, WeakEntity,
    Window, div, img, prelude::FluentBuilder, px, relative,
};
use gpui_component::{
    input::{InputEvent, InputState, TextareaState},
    v_flex,
};
use serde_json::{Value, json};
use zrzur_i18n::t;

use super::parts::{self, Tone, num, s};
use super::{Place, Studio, sid};
use crate::ui::home_kit::{self as kit, hrow, tok};
use crate::ui::kit::{Button, ButtonSize, ButtonVariant};
use crate::ui::modals::frame::{self, Action, ActionVariant, Frame, Size};

const CREATOR_TERMS_URL: &str = "https://zrzur.com/legal/creator-terms";
const TERMS: &str = super::design::TERMS;
/// side of the small picture the pixels are measured on
const MEASURE: u32 = 160;

pub const STEPS: [&str; 6] = ["type", "file", "preview", "details", "rights", "send"];

fn step_label(id: &str) -> String {
    match id {
        "type" => t("Type"),
        "file" => t("File"),
        "preview" => t("Preview and fit"),
        "details" => t("Details"),
        "rights" => t("Rights"),
        _ => t("Send"),
    }
    .into_owned()
}

/// `STUDIO_SPECS`: width, height, base bytes, must move, seconds
fn spec(kind: &str) -> (u32, u32, u64, bool) {
    match kind {
        "nameplates" => (1024, 192, 2_500_000, false),
        "effects" => (576, 1024, 2_000_000, true),
        "frames" => (800, 1020, 2_500_000, false),
        _ => (1024, 1024, 2_500_000, false),
    }
}

/// `PREVIEW_PLACES`
fn places(kind: &str) -> &'static [&'static str] {
    match kind {
        "decorations" => &["profile", "members", "message", "sizes"],
        "nameplates" => &["members", "sizes"],
        _ => &["profile"],
    }
}

fn place_label(id: &str) -> String {
    match id {
        "profile" => t("Profile card"),
        "members" => t("Member list"),
        "message" => t("Chat message"),
        _ => t("All sizes"),
    }
    .into_owned()
}

// ------------------------------------------------------------- fit

/// `Fit`
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Fit {
    pub scale: i32,
    pub x: i32,
    pub y: i32,
}

pub const FIT_DEFAULT: Fit = Fit {
    scale: 100,
    x: 0,
    y: 0,
};

impl Fit {
    fn changed(self) -> bool {
        self != FIT_DEFAULT
    }
    /// `clampFit`
    fn clamped(self) -> Fit {
        Fit {
            scale: self.scale.clamp(40, 160),
            x: self.x.clamp(-30, 30),
            y: self.y.clamp(-30, 30),
        }
    }
}

/// `fitRect`: where the picture lands in its frame.
pub fn fit_rect(kind: &str, width: u32, height: u32, fit: Fit) -> (u32, u32, f64, f64, f64, f64) {
    let (fw, fh, ..) = spec(kind);
    let cover = (fw as f64 / width as f64).max(fh as f64 / height as f64);
    let scale = cover * (fit.scale as f64 / 100.);
    let (w, h) = (width as f64 * scale, height as f64 * scale);
    let x = (fw as f64 - w) / 2. + (fit.x as f64 / 100.) * fw as f64;
    let y = (fh as f64 - h) / 2. + (fit.y as f64 / 100.) * fh as f64;
    (fw, fh, x, y, w, h)
}

/// `needsRedraw`
fn needs_redraw(kind: &str, width: u32, height: u32, fit: Fit) -> bool {
    let (fw, fh, ..) = spec(kind);
    fit.changed() || width != fw || height != fh
}

/// `renderFit`: the still picture drawn into its frame, as a PNG.
fn render_fit(src: &image::RgbaImage, kind: &str, fit: Fit) -> Option<(image::RgbaImage, Vec<u8>)> {
    let (fw, fh, x, y, w, h) = fit_rect(kind, src.width(), src.height(), fit);
    let resized = image::imageops::resize(
        src,
        (w.round() as u32).max(1),
        (h.round() as u32).max(1),
        image::imageops::FilterType::CatmullRom,
    );
    let mut canvas = image::RgbaImage::new(fw, fh);
    image::imageops::overlay(&mut canvas, &resized, x.round() as i64, y.round() as i64);
    let mut png = Vec::new();
    image::DynamicImage::ImageRgba8(canvas.clone())
        .write_to(&mut std::io::Cursor::new(&mut png), image::ImageFormat::Png)
        .ok()?;
    Some((canvas, png))
}

// ------------------------------------------------------------- file check

/// `FileFacts`
#[derive(Clone)]
pub struct Facts {
    pub name: String,
    pub mime: &'static str,
    pub bytes: usize,
    pub width: u32,
    pub height: u32,
    pub animated: bool,
    pub clear: Option<f64>,
    pub over_face: Option<f64>,
}

/// `FileCheck`
#[derive(Clone, Debug, PartialEq)]
pub struct Check {
    pub id: &'static str,
    pub state: &'static str,
    pub reason: Option<&'static str>,
}

fn check(id: &'static str, state: &'static str, reason: Option<&'static str>) -> Check {
    Check { id, state, reason }
}

/// `artFit`
fn art_fit(kind: &str, width: u32, height: u32) -> Option<&'static str> {
    let ratio = width as f64 / height.max(1) as f64;
    match kind {
        "decorations" => ((ratio - 1.).abs() > 0.02).then_some("square"),
        "effects" => ((ratio - 9. / 16.).abs() > 0.012).then_some("tall"),
        "frames" => (!(width == 800 && height == 1020)).then_some("frame-size"),
        _ => (!(4.0..=7.0).contains(&ratio)).then_some("wide"),
    }
}

/// `fileChecks`
pub fn file_checks(kind: &str, f: &Facts) -> Vec<Check> {
    if kind == "frames" {
        let sized = f.width == 800 && f.height == 1020;
        return vec![
            check(
                "size",
                if sized { "ok" } else { "fail" },
                (!sized).then_some("frame-size"),
            ),
            check("format", "ok", None),
            check("weight", "ok", None),
            check("motion", "ok", f.animated.then_some("frame-moves")),
        ];
    }
    let (sw, sh, _, must_move) = spec(kind);
    let mut checks = vec![];
    let shape = art_fit(kind, f.width, f.height);
    let small = f.width < sw / 2 || f.height < sh / 2;
    checks.push(check(
        "size",
        if shape.is_some() {
            if kind == "effects" { "fail" } else { "warn" }
        } else if small {
            "warn"
        } else {
            "ok"
        },
        shape.or(small.then_some("small")),
    ));
    checks.push(check("format", "ok", None));
    checks.push(check("weight", "ok", None));
    if kind != "nameplates"
        && let Some(clear) = f.clear
    {
        if kind == "effects" {
            let solid = 1. - clear > 0.5;
            checks.push(check(
                "transparent",
                if solid { "fail" } else { "ok" },
                solid.then_some("too-solid"),
            ));
        } else {
            let none = clear < 0.05;
            checks.push(check(
                "transparent",
                if none { "warn" } else { "ok" },
                none.then_some("no-clear"),
            ));
        }
    }
    if kind == "decorations"
        && let Some(over) = f.over_face
    {
        let over = over > 0.08;
        checks.push(check(
            "safe",
            if over { "warn" } else { "ok" },
            over.then_some("over-face"),
        ));
    }
    if must_move || f.animated {
        let still = must_move && !f.animated;
        checks.push(check(
            "motion",
            if still { "fail" } else { "ok" },
            still.then_some("still"),
        ));
    }
    checks
}

fn refused(checks: &[Check]) -> bool {
    checks.iter().any(|c| c.state == "fail")
}

/// `isAnimated`: an APNG's `acTL`, a WebP's `ANIM`, a GIF's second image.
pub fn is_animated(b: &[u8], mime: &str) -> bool {
    let word = |at: usize, w: &[u8]| b.get(at..at + w.len()) == Some(w);
    match mime {
        "image/png" => {
            let mut at = 8usize;
            while at + 8 <= b.len() {
                let len = u32::from_be_bytes([b[at], b[at + 1], b[at + 2], b[at + 3]]) as usize;
                if word(at + 4, b"acTL") {
                    return true;
                }
                if word(at + 4, b"IDAT") || word(at + 4, b"IEND") {
                    return false;
                }
                at += 12 + len;
            }
            false
        }
        "image/webp" => {
            let mut at = 12usize;
            while at + 8 <= b.len() {
                if word(at, b"ANIM") {
                    return true;
                }
                let len = u32::from_le_bytes([b[at + 4], b[at + 5], b[at + 6], b[at + 7]]) as usize;
                at += 8 + len + (len & 1);
            }
            false
        }
        "image/gif" => {
            if b.len() < 13 {
                return false;
            }
            let mut at = 13usize;
            if b[10] & 0x80 != 0 {
                at += 3 * (1 << ((b[10] & 7) + 1));
            }
            let mut frames = 0;
            let skip = |at: &mut usize| {
                while *at < b.len() && b[*at] != 0 {
                    *at += b[*at] as usize + 1;
                }
                *at += 1;
            };
            while at < b.len() {
                match b[at] {
                    0x2c => {
                        frames += 1;
                        if frames > 1 {
                            return true;
                        }
                        let packed = *b.get(at + 9).unwrap_or(&0);
                        at += 10;
                        if packed & 0x80 != 0 {
                            at += 3 * (1 << ((packed & 7) + 1));
                        }
                        at += 1;
                        skip(&mut at);
                    }
                    0x21 => {
                        at += 2;
                        skip(&mut at);
                    }
                    _ => break,
                }
            }
            false
        }
        _ => false,
    }
}

/// `pixelFacts`: how much is clear, and how much covers the face.
pub fn pixel_facts(img: &image::RgbaImage, kind: &str) -> (f64, Option<f64>) {
    let (w, h) = (img.width(), img.height());
    let (mut clear, mut in_face, mut over_face) = (0u64, 0u64, 0u64);
    let radius = (w.min(h) as f64 / 3.) * 0.86;
    let (cx, cy) = (w as f64 / 2., h as f64 / 2.);
    let face = kind == "decorations";
    for (x, y, p) in img.enumerate_pixels() {
        let a = p.0[3];
        if a < 16 {
            clear += 1;
        }
        if face {
            let (dx, dy) = (x as f64 + 0.5 - cx, y as f64 + 0.5 - cy);
            if dx * dx + dy * dy <= radius * radius {
                in_face += 1;
                if a >= 128 {
                    over_face += 1;
                }
            }
        }
    }
    let total = (w as u64 * h as u64).max(1);
    (
        clear as f64 / total as f64,
        (face && in_face > 0).then(|| over_face as f64 / in_face as f64),
    )
}

/// `measure`: the pixels of what will be uploaded, small.
fn measure(
    src: &image::RgbaImage,
    kind: &str,
    can_fit: bool,
    fit: Fit,
) -> (Option<f64>, Option<f64>) {
    if kind == "frames" {
        return (None, None);
    }
    let small = if can_fit {
        let (fw, fh, x, y, w, h) = fit_rect(kind, src.width(), src.height(), fit);
        let scale = MEASURE as f64 / fw.max(fh) as f64;
        let cw = ((fw as f64 * scale).round() as u32).max(1);
        let ch = ((fh as f64 * scale).round() as u32).max(1);
        let resized = image::imageops::resize(
            src,
            ((w * scale).round() as u32).max(1),
            ((h * scale).round() as u32).max(1),
            image::imageops::FilterType::Triangle,
        );
        let mut canvas = image::RgbaImage::new(cw, ch);
        image::imageops::overlay(
            &mut canvas,
            &resized,
            (x * scale).round() as i64,
            (y * scale).round() as i64,
        );
        canvas
    } else {
        let scale = MEASURE as f64 / src.width().max(src.height()) as f64;
        image::imageops::resize(
            src,
            ((src.width() as f64 * scale).round() as u32).max(1),
            ((src.height() as f64 * scale).round() as u32).max(1),
            image::imageops::FilterType::Triangle,
        )
    };
    let (clear, over) = pixel_facts(&small, kind);
    (Some(clear), over)
}

fn sniff(b: &[u8]) -> Option<(&'static str, ImageFormat)> {
    match super::picture_format(b)? {
        ImageFormat::Png => Some(("image/png", ImageFormat::Png)),
        ImageFormat::Gif => Some(("image/gif", ImageFormat::Gif)),
        ImageFormat::Webp => Some(("image/webp", ImageFormat::Webp)),
        _ => None,
    }
}

// ------------------------------------------------------------- rights

/// `RightsAnswers`
#[derive(Clone, Default)]
pub struct Rights {
    pub own: Option<&'static str>,
    pub others: Option<bool>,
    pub ai: Option<bool>,
    pub confirmed: bool,
}

/// `rightsMissing`
fn rights_missing(r: &Rights, others_text: &str, ai_text: &str) -> Vec<&'static str> {
    let mut m = vec![];
    let needs_source = r.own == Some("licensed") || r.others == Some(true);
    if r.own.is_none() {
        m.push("own");
    }
    if r.own != Some("licensed") && r.others.is_none() {
        m.push("others");
    }
    if needs_source && others_text.trim().chars().count() < 3 {
        m.push("othersText");
    }
    if r.ai.is_none() {
        m.push("ai");
    }
    if r.ai == Some(true) && ai_text.trim().chars().count() < 2 {
        m.push("aiText");
    }
    if !r.confirmed {
        m.push("confirmed");
    }
    m
}

/// `parseTags`
pub fn parse_tags(text: &str) -> Vec<String> {
    let mut out: Vec<String> = vec![];
    for tag in text.split(|c: char| c == ',' || c == '،' || c.is_whitespace()) {
        let tag = tag.trim().to_lowercase();
        if !tag.is_empty() && !out.contains(&tag) {
            out.push(tag);
        }
    }
    out.truncate(8);
    out
}

// ------------------------------------------------------------- the editor

/// The picked file and what it says.
pub struct Picked {
    pub facts: Facts,
    pub bytes: Vec<u8>,
    /// the first picture, to fit and measure (a still only can be fitted)
    pub still: Option<image::RgbaImage>,
    pub original: Arc<Image>,
    pub fitted: Option<(Arc<Image>, Vec<u8>)>,
}

pub struct Editor {
    state: Entity<crate::state::AppState>,
    studio: WeakEntity<Studio>,
    item: Option<Value>,
    kind: Option<String>,
    saved: Option<Value>,
    name: Entity<InputState>,
    name_typed: bool,
    /// the name is being filled in from the file's name
    filling: bool,
    description: Entity<TextareaState>,
    tags: Entity<InputState>,
    others_text: Entity<InputState>,
    ai_text: Entity<InputState>,
    rights: Rights,
    picked: Option<Picked>,
    fit: Fit,
    problem: Option<String>,
    busy: Option<&'static str>,
    dirty: bool,
    saved_at: bool,
    ground: &'static str,
    guides: bool,
    place: &'static str,
    step: &'static str,
    uploaded: Option<(String, String)>,
    /// G and D on the preview, Ctrl+Enter for Next (the web listens on the window)
    focus: gpui::FocusHandle,
    _subs: Vec<Subscription>,
}

impl Editor {
    fn new(
        studio: &Studio,
        studio_weak: WeakEntity<Studio>,
        place: &Place,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let (item, kind, step) = match place {
            Place::Edit(id, step) => {
                let item = studio.find(id).cloned();
                let kind = item.as_ref().map(|i| parts::kind_of(i).to_owned());
                (item, kind, step.clone())
            }
            Place::New(kind) => (None, kind.clone(), None),
            _ => (None, None, None),
        };
        let source = item.as_ref().map(|i| {
            i.get("pending")
                .filter(|p| p.is_object())
                .unwrap_or(i)
                .clone()
        });
        let src = |k: &str| {
            source
                .as_ref()
                .and_then(|s| s.get(k))
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_owned()
        };
        let tags_text = source
            .as_ref()
            .and_then(|s| s.get("tags"))
            .and_then(Value::as_array)
            .map(|a| {
                a.iter()
                    .filter_map(Value::as_str)
                    .collect::<Vec<_>>()
                    .join(", ")
            })
            .unwrap_or_default();
        let (name_v, desc_v) = (src("name"), src("description"));
        let name = cx.new(|cx| InputState::new(window, cx).default_value(name_v.clone()));
        let description = cx.new(|cx| {
            TextareaState::new(window, cx)
                .rows(3)
                .default_value(desc_v.clone())
        });
        let tags = cx.new(|cx| InputState::new(window, cx).default_value(tags_text.clone()));
        // `rightsFromStored`: never answered for them, a box never ticked
        let stored = item
            .as_ref()
            .and_then(|i| i.get("rights"))
            .filter(|r| r.is_object());
        let third = stored
            .and_then(|r| r.get("third_party"))
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_owned();
        let ai_parts = stored
            .and_then(|r| r.get("ai_parts"))
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_owned();
        let rights = match stored {
            Some(_) => Rights {
                own: None,
                others: Some(!third.is_empty()),
                ai: Some(!ai_parts.is_empty()),
                confirmed: false,
            },
            None => Rights::default(),
        };
        let others_text = cx.new(|cx| InputState::new(window, cx).default_value(third.clone()));
        let ai_text = cx.new(|cx| InputState::new(window, cx).default_value(ai_parts.clone()));
        let mut subs = vec![];
        for (input, limit, is_name) in [
            (&name, 32usize, true),
            (&tags, 0, false),
            (&others_text, 280, false),
            (&ai_text, 280, false),
        ] {
            subs.push(cx.subscribe_in(
                input,
                window,
                move |this: &mut Self, st, ev: &InputEvent, window, cx| {
                    if let InputEvent::Change = ev {
                        // `maxLength`
                        let v = st.read(cx).value().to_string();
                        if limit > 0 && v.chars().count() > limit {
                            let cut: String = v.chars().take(limit).collect();
                            st.update(cx, |s, cx| s.set_value(cut, window, cx));
                        }
                        if is_name && !this.filling {
                            this.name_typed = true;
                        }
                        this.dirty = true;
                        cx.notify();
                    }
                },
            ));
        }
        subs.push(cx.subscribe_in(
            &description,
            window,
            |this: &mut Self, st, ev: &InputEvent, window, cx| {
                if let InputEvent::Change = ev {
                    let v = st.read(cx).value().to_string();
                    if v.chars().count() > 280 {
                        let cut: String = v.chars().take(280).collect();
                        st.update(cx, |s, cx| s.set_value(cut, window, cx));
                    }
                    this.dirty = true;
                    cx.notify();
                }
            },
        ));
        let state = studio.state.clone();
        let mut me = Self {
            state,
            studio: studio_weak,
            saved: item.clone(),
            item: item.clone(),
            kind,
            name,
            name_typed: !name_v.is_empty(),
            filling: false,
            description,
            tags,
            others_text,
            ai_text,
            rights,
            picked: None,
            fit: FIT_DEFAULT,
            problem: None,
            busy: None,
            dirty: false,
            saved_at: false,
            ground: "dark",
            guides: false,
            place: "profile",
            step: "type",
            uploaded: None,
            focus: cx.focus_handle(),
            _subs: subs,
        };
        me.fix_place();
        // open at the step asked for when the ones before it are done
        let facts_ok = |me: &Self, st: &str, cx: &App| me.step_open(st, cx);
        me.step = match step.as_deref() {
            Some("rights") if facts_ok(&me, "rights", cx) => "rights",
            _ if item.is_some() => "preview",
            _ => me.first_open(cx),
        };
        me
    }

    fn app_state(&self, _cx: &App) -> Entity<crate::state::AppState> {
        self.state.clone()
    }

    fn fix_place(&mut self) {
        if let Some(k) = &self.kind {
            let list = places(k);
            if !list.contains(&self.place) {
                self.place = list[0];
            }
        }
    }

    fn kind(&self) -> &str {
        self.kind.as_deref().unwrap_or("")
    }

    fn is_effect(&self) -> bool {
        self.kind() == "effects"
    }

    fn is_frame(&self) -> bool {
        self.kind() == "frames"
    }

    fn animated(&self) -> bool {
        self.picked.as_ref().is_some_and(|p| p.facts.animated)
    }

    /// `canFit`: a still image the creator just picked
    fn can_fit(&self) -> bool {
        self.picked.is_some() && !self.animated() && !self.is_effect() && !self.is_frame()
    }

    fn redraw(&self) -> bool {
        match &self.picked {
            Some(p) if self.can_fit() => {
                needs_redraw(self.kind(), p.facts.width, p.facts.height, self.fit)
            }
            _ => false,
        }
    }

    fn checks(&self) -> Vec<Check> {
        match (&self.picked, self.kind.as_deref()) {
            (Some(p), Some(k)) => file_checks(k, &p.facts),
            _ => vec![],
        }
    }

    /// `rightsKept`: the stored promise still covers this version
    fn rights_kept(&self) -> bool {
        self.picked.is_none()
            && self
                .saved
                .as_ref()
                .and_then(|s| s.get("rights"))
                .and_then(|r| r.get("terms_version"))
                .and_then(Value::as_str)
                == Some(TERMS)
    }

    fn missing(&self, cx: &App) -> Vec<&'static str> {
        rights_missing(
            &self.rights,
            &self.others_text.read(cx).value(),
            &self.ai_text.read(cx).value(),
        )
    }

    /// `stepDone`
    fn step_done(&self, step: &str, cx: &App) -> bool {
        match step {
            "type" => self.kind.is_some(),
            "file" | "preview" => {
                (self.picked.is_some() || self.saved.is_some()) && !refused(&self.checks())
            }
            "details" => self.name.read(cx).value().trim().chars().count() >= 2,
            "rights" => self.rights_kept() || self.missing(cx).is_empty(),
            _ => false,
        }
    }

    /// `stepOpen`
    fn step_open(&self, step: &str, cx: &App) -> bool {
        let at = STEPS.iter().position(|s| *s == step).unwrap_or(0);
        STEPS[..at].iter().all(|s| self.step_done(s, cx))
    }

    fn first_open(&self, cx: &App) -> &'static str {
        STEPS
            .into_iter()
            .find(|s| !self.step_done(s, cx))
            .unwrap_or("send")
    }

    fn go(&mut self, to: &'static str, cx: &mut Context<Self>) {
        if !self.step_open(to, cx) {
            return;
        }
        self.problem = None;
        self.step = to;
        cx.notify();
    }

    fn index(&self) -> usize {
        STEPS.iter().position(|s| *s == self.step).unwrap_or(0)
    }

    fn next(&mut self, cx: &mut Context<Self>) {
        if self.step == "send" {
            self.save(true, cx);
            return;
        }
        if !self.step_done(self.step, cx) {
            return;
        }
        let at = self.index();
        self.go(STEPS[at + 1], cx);
    }

    fn back(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let at = self.index();
        if at > 0 {
            self.go(STEPS[at - 1], cx);
        } else {
            self.leave(window, cx);
        }
    }

    /// `leave`: ask first when something is not saved.
    fn leave(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.dirty {
            let me = cx.entity().downgrade();
            let view = cx.new(|_| Leaving { editor: me });
            frame::open(window, cx, Size::Sm, false, view);
        } else {
            self.on_back(cx);
        }
    }

    fn on_back(&self, cx: &mut App) {
        let target = match &self.item {
            Some(i) => Place::Design(s(i, "_id").to_owned()),
            None => Place::Home,
        };
        if let Some(st) = self.studio.upgrade() {
            st.update(cx, |st, cx| st.go(target, cx));
        }
    }

    // ------------------------------------------------------- the file

    fn limits(&self, cx: &App) -> Option<Value> {
        self.studio.upgrade().and_then(|s| s.read(cx).limits())
    }

    fn choose(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let rx = cx.prompt_for_paths(PathPromptOptions {
            files: true,
            directories: false,
            multiple: false,
            prompt: Some(t("Upload a picture").into_owned().into()),
        });
        cx.spawn_in(window, async move |this, cx| {
            if let Ok(Ok(Some(paths))) = rx.await
                && let Some(path) = paths.into_iter().next()
            {
                let name = path
                    .file_name()
                    .map(|n| n.to_string_lossy().into_owned())
                    .unwrap_or_default();
                let bytes = std::fs::read(&path).unwrap_or_default();
                let _ = this.update_in(cx, |this, window, cx| this.pick(name, bytes, window, cx));
            }
        })
        .detach();
    }

    /// `pick`: check the file, read it, accept it.
    fn pick(&mut self, name: String, bytes: Vec<u8>, window: &mut Window, cx: &mut Context<Self>) {
        self.problem = None;
        let Some(kind) = self.kind.clone() else {
            return;
        };
        let Some((mime, format)) = sniff(&bytes) else {
            self.problem = Some(t("Use a PNG, animated PNG, WebP or GIF file.").into_owned());
            cx.notify();
            return;
        };
        let limits = self.limits(cx);
        let effect = kind == "effects";
        let limit = limits
            .as_ref()
            .and_then(|l| {
                l.get(if effect {
                    "effect_max_bytes"
                } else {
                    "max_bytes"
                })
            })
            .and_then(Value::as_u64)
            .unwrap_or(if effect { 2_000_000 } else { 2_500_000 });
        if bytes.len() as u64 > limit {
            self.problem = Some(if limits.is_some() {
                let mb = (limit as f64 / 100_000.).round() / 10.;
                let mb = if mb.fract() == 0. {
                    num(mb as i64)
                } else {
                    zrzur_i18n::current().format_number(zrzur_i18n::Arg::Float(mb))
                };
                zrzur_i18n::t_args(
                    "That file is too big. The limit is {size} MB.",
                    &[("size", zrzur_i18n::Arg::Str(mb.into()))],
                )
            } else if effect {
                t("That effect is too big. The limit is 2 MB.").into_owned()
            } else {
                t("That image is too big. The limit is 2.5 MB.").into_owned()
            });
            cx.notify();
            return;
        }
        let Ok(decoded) = image::load_from_memory(&bytes) else {
            self.problem = Some(t("That file isn't an image we can read.").into_owned());
            cx.notify();
            return;
        };
        let dimension = limits
            .as_ref()
            .and_then(|l| l.get("max_dimension"))
            .and_then(Value::as_u64)
            .unwrap_or(1024) as u32;
        let (w, h) = (decoded.width(), decoded.height());
        if w > dimension || h > dimension {
            self.problem = Some(zrzur_i18n::t_args(
                "That image is too large. Keep it within {COMMUNITY_MAX_DIMENSION} × {COMMUNITY_MAX_DIMENSION} pixels.",
                &[(
                    "COMMUNITY_MAX_DIMENSION",
                    zrzur_i18n::Arg::Int(dimension as i64),
                )],
            ));
            cx.notify();
            return;
        }
        let animated = is_animated(&bytes, mime);
        let still = decoded.to_rgba8();
        let original = Arc::new(Image::from_bytes(format, bytes.clone()));
        let facts = Facts {
            name: name.clone(),
            mime,
            bytes: bytes.len(),
            width: w,
            height: h,
            animated,
            clear: None,
            over_face: None,
        };
        // `accept`
        self.fit = FIT_DEFAULT;
        self.picked = Some(Picked {
            facts,
            bytes,
            still: Some(still),
            original,
            fitted: None,
        });
        self.dirty = true;
        self.uploaded = None;
        if !self.name_typed {
            let base = name.rsplit_once('.').map(|(b, _)| b).unwrap_or(&name);
            let clean: String = base
                .split(['-', '_'])
                .filter(|p| !p.is_empty())
                .collect::<Vec<_>>()
                .join(" ")
                .trim()
                .chars()
                .take(32)
                .collect();
            self.filling = true;
            self.name.update(cx, |s, cx| s.set_value(clean, window, cx));
            self.filling = false;
        }
        // a new image needs a new promise
        self.rights.confirmed = false;
        self.refit(cx);
        self.step = if refused(&self.checks()) {
            "file"
        } else {
            "preview"
        };
        cx.notify();
    }

    /// The still redrawn into its frame and measured again.
    fn refit(&mut self, cx: &mut Context<Self>) {
        let kind = self.kind().to_owned();
        let can_fit = self.can_fit();
        let redraw = self.redraw();
        let fit = self.fit;
        let Some(p) = self.picked.as_mut() else {
            return;
        };
        let Some(still) = p.still.as_ref() else {
            return;
        };
        let (clear, over) = measure(still, &kind, can_fit, fit);
        p.facts.clear = clear;
        p.facts.over_face = over;
        p.fitted = if redraw {
            render_fit(still, &kind, fit).map(|(_, png)| {
                (
                    Arc::new(Image::from_bytes(ImageFormat::Png, png.clone())),
                    png,
                )
            })
        } else {
            None
        };
        if refused(&file_checks(&kind, &p.facts)) {
            self.step = "file";
        }
        cx.notify();
    }

    fn change_fit(&mut self, f: impl FnOnce(&mut Fit), cx: &mut Context<Self>) {
        let mut next = self.fit;
        f(&mut next);
        self.fit = next.clamped();
        self.dirty = true;
        self.uploaded = None;
        self.refit(cx);
    }

    /// The picture on the stage: the fitted one, the picked one, or the
    /// stored one (fetched with the session when it is not public).
    fn art(&self, cx: &mut Context<Self>) -> Option<gpui::ImageSource> {
        if let Some(p) = &self.picked {
            return Some(
                p.fitted
                    .as_ref()
                    .map(|f| f.0.clone())
                    .unwrap_or_else(|| p.original.clone())
                    .into(),
            );
        }
        let saved = self.saved.as_ref()?;
        let file = saved
            .get("pending")
            .and_then(|p| p.get("file"))
            .filter(|f| f.is_object())
            .or_else(|| saved.get("file"))?
            .clone();
        let id = s(&file, "_id").to_owned();
        let studio = self.studio.upgrade()?;
        let base = self
            .app_state(cx)
            .read(cx)
            .config
            .as_ref()
            .and_then(|c| c.files_url())?
            .trim_end_matches('/')
            .to_owned();
        let bucket = if s(saved, "kind") == "Effect" {
            "effects"
        } else {
            "decorations"
        };
        let public = s(saved, "status") == "Published"
            && saved.get("pending").is_none_or(|p| !p.is_object());
        if public {
            return Some(format!("{base}/{bucket}/{id}").into());
        }
        let url = format!("{base}/{bucket}/{id}/original");
        studio
            .update(cx, |st, cx| st.private_image(&url, cx))
            .map(Into::into)
    }

    // ------------------------------------------------------- saving

    /// `save`: upload what is on the canvas (once per image and fit), then
    /// create or change the design; `send` publishes it.
    fn save(&mut self, send: bool, cx: &mut Context<Self>) {
        let Some(kind) = self.kind.clone() else {
            return;
        };
        if self.busy.is_some() || !self.step_done("details", cx) || !self.step_done("file", cx) {
            return;
        }
        let kept = self.rights_kept();
        let promise = (!kept && self.missing(cx).is_empty()).then(|| {
            let needs_source =
                self.rights.own == Some("licensed") || self.rights.others == Some(true);
            let cut = |s: String| s.trim().chars().take(280).collect::<String>();
            let mut r = json!({ "confirmed": true, "terms_version": TERMS });
            if needs_source {
                r["third_party"] =
                    Value::String(cut(self.others_text.read(cx).value().to_string()));
            }
            if self.rights.ai == Some(true) {
                r["ai_parts"] = Value::String(cut(self.ai_text.read(cx).value().to_string()));
            }
            r
        });
        if send && promise.is_none() && !kept {
            self.go("rights", cx);
            self.problem = Some(t("Answer the questions about your rights first.").into_owned());
            cx.notify();
            return;
        }
        self.busy = Some(if send { "send" } else { "draft" });
        self.problem = None;
        cx.notify();
        let app = self.app_state(cx);
        let Some(api) = app.read(cx).api.clone() else {
            return;
        };
        let files = app
            .read(cx)
            .config
            .as_ref()
            .and_then(|c| c.files_url())
            .unwrap_or_default();
        // what goes up: the fitted PNG, or the file as picked
        let upload = self.picked.as_ref().map(|p| {
            let key = format!("{}:{}:{:?}", p.facts.name, p.facts.bytes, self.fit);
            let (bytes, mime, name) = match &p.fitted {
                Some((_, png)) => (
                    png.clone(),
                    "image/png",
                    format!(
                        "{}.png",
                        p.facts
                            .name
                            .rsplit_once('.')
                            .map(|(b, _)| b)
                            .unwrap_or("design")
                    ),
                ),
                None => (p.bytes.clone(), p.facts.mime, p.facts.name.clone()),
            };
            (key, bytes, mime, name)
        });
        let already = self.uploaded.clone();
        let existing = self.saved.as_ref().map(|s| s_id(s));
        let mut body = json!({
            "name": self.name.read(cx).value().trim(),
            "description": self.description.read(cx).value().trim(),
            "tags": parse_tags(&self.tags.read(cx).value()),
            "submit": send,
        });
        if let Some(p) = promise {
            body["rights"] = p;
        }
        let tag = if kind == "effects" {
            "effects"
        } else {
            "decorations"
        };
        let kind2 = kind.clone();
        cx.spawn(
            async move |this: WeakEntity<Self>, cx: &mut gpui::AsyncApp| {
                let result = crate::runtime::run(async move {
                    let mut uploaded = None;
                    if let Some((key, bytes, mime, name)) = upload {
                        let id = match already {
                            Some((k, id)) if k == key => id,
                            _ => api.upload(&files, tag, &name, &bytes, mime).await?,
                        };
                        body["file"] = Value::String(id.clone());
                        uploaded = Some((key, id));
                    }
                    let item = match existing {
                        Some(id) => api.edit_community_item(&id, body).await?,
                        None => api.publish_community_item(&kind2, body).await?,
                    };
                    Ok::<_, zrzur_core::ApiError>((item, uploaded))
                })
                .await;
                let _ = this.update(cx, |this, cx| {
                    this.busy = None;
                    match result {
                        Ok(Ok((item, uploaded))) => {
                            if uploaded.is_some() {
                                // what was on the canvas is now the stored image
                                this.picked = None;
                                this.uploaded = None;
                                this.fit = FIT_DEFAULT;
                            }
                            this.saved = Some(item.clone());
                            this.dirty = false;
                            this.saved_at = true;
                            let id = s_id(&item);
                            if let Some(st) = this.studio.upgrade() {
                                st.update(cx, |st, cx| {
                                    st.changed(Some(item.clone()), &id, cx);
                                    if send {
                                        st.go(Place::Design(id.clone()), cx);
                                    } else if !matches!(st.place(), Place::Edit(..)) {
                                        // a new design saved as a draft: its address is its own now
                                        st.go(Place::Edit(id.clone(), None), cx);
                                    }
                                    st.refresh_perms(cx);
                                });
                            }
                        }
                        Ok(Err(e)) => this.failed(&e, &kind, cx),
                        Err(e) => this.problem = Some(e.to_string()),
                    }
                    cx.notify();
                });
            },
        )
        .detach();
    }

    /// The server said no: the rights, a refused file, or anything else.
    fn failed(&mut self, e: &zrzur_core::ApiError, kind: &str, cx: &mut Context<Self>) {
        let body = error_json(e);
        let fields = body
            .get("fields")
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default();
        if fields.iter().any(|f| s(f, "field") == "rights") {
            self.step = "rights";
            self.problem = Some(t("Answer the questions about your rights first.").into_owned());
            return;
        }
        // `fields[].rule`, or a `FailedValidation` whose error names the rule
        let rule = fields
            .iter()
            .map(|f| s(f, "rule"))
            .find(|r| !r.is_empty())
            .unwrap_or_else(|| s(&body, "error"));
        match refusal_words(rule, kind, self.limits(cx).as_ref()) {
            Some(words) => {
                self.step = "file";
                self.problem = Some(words);
            }
            None => self.problem = Some(crate::ui::modals::error_message(e)),
        }
        if e.kind().as_deref() == Some("MissingPlatformPermission")
            && let Some(st) = self.studio.upgrade()
        {
            st.update(cx, |st, cx| st.refresh_perms(cx));
        }
    }

    /// Debug builds only: `studio-step <id>`, `studio-kind-pick <kind>`,
    /// `studio-file <path>`, `studio-ground <dark|light>`, `studio-guides [off]`,
    /// `studio-place <id>`, `studio-fit <scale> <x> <y>`, `studio-own <mine|licensed>`,
    /// `studio-others <yes|no>`, `studio-ai <yes|no>`, `studio-confirm [off]` (absolute: the
    /// command may reach the studio twice).
    pub fn dev(&mut self, name: &str, arg: &str, window: &mut Window, cx: &mut Context<Self>) {
        let arg = arg.trim();
        match name {
            "studio-step" => {
                if let Some(st) = STEPS.into_iter().find(|s| *s == arg) {
                    self.go(st, cx);
                }
            }
            "studio-kind-pick" => {
                if super::KINDS.contains(&arg) && self.saved.is_none() {
                    self.kind = Some(arg.to_owned());
                    self.dirty = true;
                    self.fix_place();
                }
            }
            "studio-file" => {
                let path = std::path::Path::new(arg);
                let name = path
                    .file_name()
                    .map(|n| n.to_string_lossy().into_owned())
                    .unwrap_or_default();
                if let Ok(bytes) = std::fs::read(path) {
                    self.pick(name, bytes, window, cx);
                }
            }
            "studio-ground" => self.ground = if arg == "light" { "light" } else { "dark" },
            "studio-guides" => self.guides = arg != "off",
            "studio-place" => {
                if let Some(p) = places(self.kind()).iter().find(|p| **p == arg) {
                    self.place = p;
                }
            }
            "studio-fit" => {
                let v: Vec<i32> = arg
                    .split_whitespace()
                    .filter_map(|x| x.parse().ok())
                    .collect();
                if v.len() == 3 {
                    self.change_fit(
                        |f| {
                            *f = Fit {
                                scale: v[0],
                                x: v[1],
                                y: v[2],
                            }
                        },
                        cx,
                    );
                }
            }
            // `studio-name <text>`, `studio-description <text>`, `studio-tags <text>`
            "studio-name" | "studio-description" | "studio-tags" => {
                let text = arg.to_owned();
                match name {
                    "studio-name" => self.name.update(cx, |s, cx| s.set_value(text, window, cx)),
                    "studio-description" => self
                        .description
                        .update(cx, |s, cx| s.set_value(text, window, cx)),
                    _ => self.tags.update(cx, |s, cx| s.set_value(text, window, cx)),
                }
            }
            // `studio-save draft|send`: Save draft, or Publish on the last step
            "studio-save" => self.save(arg == "send", cx),
            "studio-own" => {
                self.rights.own = if arg == "licensed" {
                    Some("licensed")
                } else {
                    Some("mine")
                }
            }
            "studio-others" => self.rights.others = Some(arg == "yes"),
            "studio-ai" => self.rights.ai = Some(arg == "yes"),
            "studio-confirm" => self.rights.confirmed = arg != "off",
            _ => {}
        }
        cx.notify();
    }
}

fn s_id(v: &Value) -> String {
    s(v, "_id").to_owned()
}

/// The error's body as JSON (`fields`, `type`).
fn error_json(e: &zrzur_core::ApiError) -> Value {
    match e {
        zrzur_core::ApiError::Server { error, .. } => {
            serde_json::to_value(error.as_ref()).unwrap_or(Value::Null)
        }
        zrzur_core::ApiError::Status { body, .. } => {
            serde_json::from_str(body).unwrap_or(Value::Null)
        }
        _ => Value::Null,
    }
}

/// `useRefusalWords`: plain words for what the machine check found.
fn refusal_words(rule: &str, kind: &str, limits: Option<&Value>) -> Option<String> {
    let lim = |k: &str| limits.and_then(|l| l.get(k)).and_then(Value::as_f64);
    let effect = kind == "effects";
    let frame = kind == "frames";
    let dimension = lim("max_dimension").unwrap_or(1024.) as i64;
    if limits.is_some() && rule == "too_long" {
        let secs = if effect {
            lim("effect_max_duration_ms").unwrap_or(4000.)
        } else {
            lim("max_duration_ms").unwrap_or(12_000.)
        } / 1000.;
        return Some(zrzur_i18n::t_args(
            "This design is too long. The limit is {seconds} seconds.",
            &[("seconds", zrzur_i18n::Arg::Str(num(secs as i64).into()))],
        ));
    }
    if limits.is_some()
        && rule == "too_many_frames"
        && !frame
        && let Some(frames) = lim("max_frames")
    {
        return Some(zrzur_i18n::t_args(
            "This design has too many frames. The limit is {frames}.",
            &[("frames", zrzur_i18n::Arg::Int(frames as i64))],
        ));
    }
    Some(
        match rule {
            "flashing" => t("This effect flashes too much to be safe for people with photosensitive epilepsy. Keep to 3 flashes a second or fewer, or make the flashing part smaller."),
            "too_solid" => t("This effect covers too much of the profile. Keep at least half of each frame transparent so text stays readable."),
            "blank" => t("There's nothing to see in this file. Every frame is transparent."),
            "unreadable" => t("This file couldn't be checked, so it can't be used. Export it again and try once more."),
            "not_animated" => t("An effect has to move. This file has only one frame."),
            "repeats" => t("This file is set to repeat. Export it to play once."),
            "too_fast" => t("Some frames are too short. Each frame must show for at least 33 ms."),
            "shape" => t("An effect has the shape of a profile: 9 by 16, such as 576 × 1024 px."),
            "too_many_frames" if frame => {
                return Some(crate::ui::tf("This frame has too many pictures. The limit is {0}.", &[kit::s(num(240))]));
            }
            "too_many_frames" => t("This effect has too many frames. The limit is 120."),
            "too_long" => t("This effect is too long. The limit is 4 seconds."),
            "too_many_pixels" => {
                return Some(zrzur_i18n::t_args(
                    "That image is too large. Keep it within {COMMUNITY_MAX_DIMENSION} × {COMMUNITY_MAX_DIMENSION} pixels.",
                    &[("COMMUNITY_MAX_DIMENSION", zrzur_i18n::Arg::Int(dimension))],
                ));
            }
            "covers_content" => t("The art covers the card's content. Keep the card clear 20 px in from its edge; only the crest window over the middle of the banner may be drawn on."),
            "frame_size" => t("A frame file is exactly 800 × 1020 px. Start from the template in the frame kit."),
            "frame_still" => t("Moving frames are not open yet. Export one picture as PNG or WebP."),
            _ => return None,
        }
        .into_owned(),
    )
}

trait Pipe: Sized {
    fn pipe<R>(self, f: impl FnOnce(Self) -> R) -> R {
        f(self)
    }
}
impl<T> Pipe for T {}

// ------------------------------------------------------------- leaving

struct Leaving {
    editor: WeakEntity<Editor>,
}

impl Render for Leaving {
    fn render(&mut self, _window: &mut Window, _cx: &mut Context<Self>) -> impl IntoElement {
        let ed = self.editor.clone();
        Frame::new("studio-leaving")
            .title(t("Leave without saving?").into_owned())
            .action(
                Action::new(t("Keep working").into_owned())
                    .variant(ActionVariant::Secondary)
                    .on_click(|window, cx| frame::close(window, cx)),
            )
            .action(
                Action::new(t("Leave").into_owned())
                    .variant(ActionVariant::Primary)
                    .on_click(move |window, cx| {
                        frame::close(window, cx);
                        if let Some(ed) = ed.upgrade() {
                            let e = ed.read(cx);
                            let target = match &e.item {
                                Some(i) => Place::Design(s(i, "_id").to_owned()),
                                None => Place::Home,
                            };
                            if let Some(st) = e.studio.upgrade() {
                                st.update(cx, |st, cx| st.go(target, cx));
                            }
                        }
                    }),
            )
            .child(
                div()
                    .text_size(px(14.))
                    .text_color(tok::fg_secondary())
                    .child(parts::says(t(
                        "What you changed since the last saved draft will be lost.",
                    ))),
            )
    }
}

// ------------------------------------------------------------- drawing

/// The editor of the place on screen (kept while the place stays).
pub fn render(
    studio: &mut Studio,
    place: &Place,
    window: &mut Window,
    cx: &mut Context<Studio>,
) -> AnyElement {
    let fresh = !matches!(&studio.editor, Some((p, _)) if p == place);
    if fresh {
        let weak = cx.entity().downgrade();
        let ed = cx.new(|cx| Editor::new(studio, weak, place, window, cx));
        studio.editor = Some((place.clone(), ed));
    }
    studio
        .editor
        .as_ref()
        .map(|(_, e)| e.clone().into_any_element())
        .unwrap_or_else(|| div().into_any_element())
}

/// `StudioPack`: the head only so far (see the module's note).
#[allow(dead_code)] // replaced by `pack.rs`
pub fn render_pack(
    studio: &mut Studio,
    _window: &mut Window,
    cx: &mut Context<Studio>,
) -> AnyElement {
    let me = cx.entity().downgrade();
    let (leave, back) = (me.clone(), me.clone());
    let _ = studio;
    v_flex()
        .id("studio-pack-page")
        .w_full()
        .gap(px(24.))
        .child(parts::crumbs(
            vec![
                (
                    "studio-crumb-designs".into(),
                    t("Designs").into_owned(),
                    Box::new(move |_: &mut Window, cx: &mut App| {
                        let _ = leave.update(cx, |v, cx| v.leave(cx));
                    }),
                ),
                (
                    "studio-back".into(),
                    t("Creator Studio").into_owned(),
                    Box::new(move |_: &mut Window, cx: &mut App| {
                        let _ = back.update(cx, |v, cx| v.go(Place::Home, cx));
                    }),
                ),
            ],
            t("Upload pack").into_owned(),
        ))
        .child(parts::page_head(t("Upload pack"), None, vec![]))
        .into_any_element()
}

/// `Field`: a label, the control, a hint under it.
fn field(label: String, control: AnyElement, hint: Option<AnyElement>) -> AnyElement {
    v_flex()
        .w_full()
        .gap(px(6.))
        .child(
            kit::start(div())
                .text_size(px(13.))
                .font_weight(FontWeight::MEDIUM)
                .text_color(tok::fg_primary())
                .child(label),
        )
        .child(control)
        .children(hint.map(|h| {
            kit::start(div())
                .text_size(px(12.))
                .text_color(tok::fg_muted())
                .child(h)
        }))
        .into_any_element()
}

/// `Counter`: "12 / 32", amber near the limit.
fn counter(value: &str, limit: usize) -> AnyElement {
    let n = value.chars().count();
    div()
        .text_color(if n + 4 >= limit {
            tok::warning()
        } else {
            tok::fg_muted()
        })
        .child(format!("{n} / {limit}"))
        .into_any_element()
}

/// (lane inputs) the app's one field look, 40 high
fn field_box(
    id: &'static str,
    state: &gpui::Entity<gpui_component::input::InputState>,
    window: &mut gpui::Window,
    cx: &mut gpui::App,
) -> AnyElement {
    use crate::ui::kit::text_field::{FieldLook, field_box};
    field_box(id, state, FieldLook::default(), false, window, cx)
        .min_h(px(40.))
        .into_any_element()
}

impl Editor {
    fn title(&self, cx: &App) -> String {
        if let Some(item) = &self.item {
            let n = self.name.read(cx).value().to_string();
            return if n.is_empty() {
                s(item, "name").to_owned()
            } else {
                n
            };
        }
        match &self.kind {
            Some(k) => zrzur_i18n::t_args(
                "New design: {0}",
                &[("0", zrzur_i18n::Arg::Str(parts::kind_word(k).into()))],
            ),
            None => t("New design").into_owned(),
        }
    }

    fn steps_bar(&self, narrow: bool, cx: &mut Context<Self>) -> AnyElement {
        let me = cx.entity().downgrade();
        hrow()
            .w_full()
            .gap(px(4.))
            .rounded(px(crate::ui::modals::frame::box_radius()))
            .border_1()
            .border_color(crate::ui::modals::frame::box_border())
            .bg(tok::box_bg())
            .children(STEPS.into_iter().enumerate().map(|(i, id)| {
                let now = self.step == id;
                let done = !now && self.step_done(id, cx) && id != "send";
                let disabled = !self.step_open(id, cx) || (id == "type" && self.saved.is_some());
                let m = me.clone();
                let (fg, weight) = if now {
                    (tok::fg_primary(), FontWeight::SEMIBOLD)
                } else if done {
                    (tok::fg_secondary(), FontWeight::NORMAL)
                } else {
                    (tok::fg_muted(), FontWeight::NORMAL)
                };
                let badge = div()
                    .flex_none()
                    .size(px(24.))
                    .rounded_full()
                    .flex()
                    .items_center()
                    .justify_center()
                    .text_size(px(12.))
                    .font_weight(FontWeight::SEMIBOLD)
                    .when(now, |d| d.bg(tok::accent()).text_color(gpui::white()))
                    // a finished step: its number on a filled success circle, no check glyph (Maher 2026-12-15)
                    .when(done, |d| d.bg(tok::success()).text_color(gpui::white()))
                    .when(!now && !done, |d| {
                        d.bg(tok::bg_raised()).text_color(tok::fg_secondary())
                    })
                    .child(num(i as i64 + 1));
                hrow()
                    .id(sid("studio-step", id))
                    .when(!narrow, |d| d.flex_1())
                    .flex_none()
                    .items_center()
                    .gap(px(8.))
                    .h(px(44.))
                    .px(px(12.))
                    .rounded(px(10.))
                    .text_size(px(14.))
                    .font_weight(weight)
                    .text_color(fg)
                    .whitespace_nowrap()
                    .when(now, |d| d.bg(tok::bg_raised()))
                    .when(!disabled, |d| {
                        d.cursor_pointer().on_click(move |_, _, cx| {
                            let _ = m.update(cx, |v, cx| v.go(id, cx));
                        })
                    })
                    .child(badge)
                    .when(!narrow || now, |d| d.child(step_label(id)))
            }))
            .into_any_element()
    }

    /// `LivePreview`
    fn preview(&self, fixed: Option<&'static str>, cx: &mut Context<Self>) -> AnyElement {
        let p = crate::ui::colors(cx);
        let kind = self.kind().to_owned();
        let place = fixed.unwrap_or(self.place);
        let guides = fixed.is_none() && self.guides;
        let light = self.ground == "light";
        // solid grounds and the theme's real card surface; the banner in the
        // accent colour, never a faded grey (Maher 2026-12-15)
        let (ground, on, soft, card) = if light {
            (
                tok::hex(0xEEF0F6),
                tok::hex(0x171925),
                tok::hex(0x4A4E63),
                tok::hex(0xFFFFFF),
            )
        } else {
            (
                tok::bg_page(),
                tok::fg_primary(),
                tok::fg_secondary(),
                tok::bg_modal(),
            )
        };
        let accent = tok::accent();
        let deep = gpui::Hsla {
            l: accent.l * 0.55,
            ..accent
        };
        let banner = gpui::linear_gradient(
            160.,
            gpui::linear_color_stop(accent, 0.),
            gpui::linear_color_stop(deep, 1.),
        );
        let Some(art) = self.art(cx) else {
            return div()
                .p(px(16.))
                .child(div().w_full().min_h(px(400.)).rounded(px(12.)).bg(ground))
                .into_any_element();
        };
        let (avatar, name) = self
            .studio
            .upgrade()
            .map(|s| s.read(cx).wearer(cx))
            .unwrap_or_default();
        let decorated = |size: f32| {
            div()
                .relative()
                .flex_none()
                .size(px(size))
                .child(crate::ui::avatar::avatar(avatar.clone(), size, &p, None))
                .child(
                    img(art.clone())
                        .absolute()
                        .size(px(size * 1.5))
                        .left(px(-size * 0.25))
                        .top(px(-size * 0.25))
                        .object_fit(ObjectFit::Contain),
                )
        };
        let sample = |n: &str| {
            crate::ui::avatar::avatar(None, 32., &p, None).pipe(|a| {
                hrow()
                    .items_center()
                    .gap(px(12.))
                    .min_h(px(48.))
                    .px(px(10.))
                    .text_size(px(14.))
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(a)
                    .child(n.to_owned())
            })
        };
        let plate = |n: String, small: bool, rtl: bool| {
            let fade = gpui::linear_gradient(
                if rtl { 270. } else { 90. },
                gpui::linear_color_stop(p.bg_sidebar, 0.),
                gpui::linear_color_stop(p.bg_sidebar.opacity(0.), 0.65),
            );
            let row = if rtl {
                gpui_component::h_flex().flex_row_reverse() // ltr-ok: mirrored by hand from the preview side (rtl flag)
            } else {
                gpui_component::h_flex() // ltr-ok: mirrored by hand from the preview side (rtl flag)
            };
            row.relative()
                .w_full()
                .h(px(48.))
                .px(px(10.))
                .gap(px(10.))
                .items_center()
                .rounded(px(10.))
                .overflow_hidden()
                .bg(p.bg_sidebar)
                .child(
                    img(art.clone())
                        .absolute()
                        .inset_0()
                        .size_full()
                        .object_fit(ObjectFit::Cover),
                )
                .child(div().absolute().inset_0().bg(fade))
                .child(crate::ui::avatar::avatar(
                    avatar.clone(),
                    if small { 22. } else { 30. },
                    &p,
                    None,
                ))
                .child(
                    div()
                        .text_size(px(if small { 12. } else { 14. }))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(gpui::white())
                        .child(n),
                )
        };
        let inner: AnyElement = if kind == "frames" {
            // a frame round a profile card (`ProfilePreview` with its frame)
            div()
                .relative()
                .w(px(400.))
                .h(px(510.))
                .child(
                    div()
                        .absolute()
                        .left(px(30.))
                        .top(px(70.))
                        .w(px(340.))
                        .h(px(400.))
                        .rounded(px(14.))
                        .bg(card)
                        .child(div().h(px(84.)).bg(banner)),
                )
                .child(
                    img(art.clone())
                        .absolute()
                        .inset_0()
                        .size_full()
                        .object_fit(ObjectFit::Fill),
                )
                .when(guides, |d| {
                    d.child(
                        div()
                            .absolute()
                            .left(px(50.))
                            .top(px(90.))
                            .w(px(300.))
                            .h(px(360.))
                            .border_2()
                            .border_color(tok::focus())
                            .bg(tok::focus().opacity(0.22)),
                    )
                })
                .into_any_element()
        } else if guides && kind == "decorations" {
            div()
                .relative()
                .size(px(320.))
                .border_1()
                .border_color(on)
                .child(img(art.clone()).absolute().inset_0().size_full())
                .child(
                    div()
                        .absolute()
                        .left(relative(0.1667))
                        .top(relative(0.1667))
                        .size(relative(0.6666))
                        .rounded_full()
                        .border_2()
                        .border_color(tok::focus()),
                )
                .into_any_element()
        } else if guides && kind == "nameplates" {
            v_flex()
                .relative()
                .w_full()
                .h(px(120.))
                .border_1()
                .border_color(on)
                .child(img(art.clone()).absolute().inset_0().size_full())
                .child(
                    div()
                        .absolute()
                        .top_0()
                        .left_0()
                        .right_0()
                        .h(relative(16. / 192.))
                        .bg(tok::rgba(0, 0, 0, 0.5)),
                )
                .child(
                    div()
                        .absolute()
                        .bottom_0()
                        .left_0()
                        .right_0()
                        .h(relative(16. / 192.))
                        .bg(tok::rgba(0, 0, 0, 0.5)),
                )
                .into_any_element()
        } else if kind == "effects" {
            // `ProfileCard` with the effect laid over it
            div()
                .relative()
                .w(px(300.))
                .rounded(px(14.))
                .overflow_hidden()
                .border_1()
                .border_color(crate::ui::modals::frame::box_border())
                .bg(card)
                .child(div().h(px(84.)).bg(banner))
                .child(
                    v_flex()
                        .px(px(20.))
                        .pb(px(20.))
                        .mt(px(-32.))
                        // `CardBody` aligns to the start: the right in Arabic
                        .when(crate::ui::is_rtl(), |d| d.items_end())
                        .gap(px(4.))
                        .child(crate::ui::avatar::avatar(avatar.clone(), 64., &p, None))
                        .child(
                            div()
                                .mt(px(20.))
                                .text_size(px(18.))
                                .line_height(px(26.))
                                .font_weight(FontWeight::BOLD)
                                .text_color(on)
                                .child(kit::rtl_line(&name)),
                        )
                        .child(
                            div()
                                .text_size(px(13.))
                                .line_height(px(20.))
                                .text_color(soft)
                                .child(parts::says(t(
                                    "The effect plays once when this profile opens.",
                                ))),
                        ),
                )
                .child(
                    img(art.clone())
                        .absolute()
                        .inset_0()
                        .size_full()
                        .object_fit(ObjectFit::Cover),
                )
                .into_any_element()
        } else {
            match (place, kind.as_str()) {
                ("members", "nameplates") => v_flex()
                    .w(px(280.))
                    .gap(px(4.))
                    .child(plate(name.clone(), false, crate::ui::is_rtl()))
                    .child(plate("سارة الحسن".into(), false, true))
                    .child(plate("Sara Hassan".into(), false, false))
                    .child(sample(&t("Yusuf")))
                    .into_any_element(),
                ("sizes", "nameplates") => v_flex()
                    .w(px(280.))
                    .gap(px(4.))
                    .child(plate(name.clone(), false, crate::ui::is_rtl()))
                    .child(plate(name.clone(), true, crate::ui::is_rtl()))
                    .into_any_element(),
                ("members", _) => v_flex()
                    .w(px(280.))
                    .gap(px(4.))
                    .text_color(on)
                    .child(
                        hrow()
                            .items_center()
                            .gap(px(12.))
                            .min_h(px(48.))
                            .px(px(10.))
                            .text_size(px(14.))
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(decorated(32.))
                            .child(kit::rtl_line(&name)),
                    )
                    .child(sample(&t("Yusuf")))
                    .child(sample(&t("Sara")))
                    .into_any_element(),
                ("message", _) => {
                    let now = chrono::Local::now();
                    let time = |m: i64| {
                        (now - chrono::Duration::minutes(m))
                            .format("%H:%M")
                            .to_string()
                    };
                    let msg = |avatar_el: AnyElement, who: String, at: String, text: String| {
                        hrow().items_start().gap(px(16.)).child(avatar_el).child(
                            v_flex()
                                .child(
                                    hrow()
                                        .items_baseline()
                                        .gap(px(8.))
                                        .child(
                                            div()
                                                .text_size(px(15.))
                                                .line_height(px(22.))
                                                .font_weight(FontWeight::SEMIBOLD)
                                                .child(who),
                                        )
                                        .child(div().text_size(px(12.)).text_color(soft).child(at)),
                                )
                                .child(
                                    div()
                                        .text_size(px(15.))
                                        .line_height(px(22.))
                                        .child(parts::says(text)),
                                ),
                        )
                    };
                    v_flex()
                        .w(px(360.))
                        .gap(px(20.))
                        .text_color(on)
                        .child(msg(
                            decorated(40.).into_any_element(),
                            kit::rtl_line(&name),
                            time(2),
                            t("Good evening, everyone.").into_owned(),
                        ))
                        .child(msg(
                            crate::ui::avatar::avatar(None, 40., &p, None),
                            t("Yusuf").into_owned(),
                            time(1),
                            t("That decoration suits you. Is it new?").into_owned(),
                        ))
                        .into_any_element()
                }
                ("sizes", _) => hrow()
                    .flex_wrap()
                    .items_end()
                    .justify_center()
                    .gap(px(32.))
                    .children([24., 32., 40., 64., 96.].into_iter().map(|size| {
                        v_flex()
                            .items_center()
                            .gap(px(20.))
                            .child(decorated(size))
                            .child(
                                div()
                                    .text_size(px(12.))
                                    .text_color(soft)
                                    .child(format!("{}", size as i32)),
                            )
                    }))
                    .into_any_element(),
                // `ProfileCard`: the decoration on a profile
                _ => div()
                    .relative()
                    .w(px(300.))
                    .rounded(px(14.))
                    .overflow_hidden()
                    .border_1()
                    .border_color(crate::ui::modals::frame::box_border())
                    .bg(card)
                    .child(div().h(px(84.)).bg(banner))
                    .child(
                        v_flex()
                            .px(px(20.))
                            .pb(px(20.))
                            .mt(px(-32.))
                            // `CardBody` aligns to the start: the right in Arabic
                            .when(crate::ui::is_rtl(), |d| d.items_end())
                            .gap(px(4.))
                            .child(decorated(64.))
                            .child(
                                div()
                                    .mt(px(20.))
                                    .text_size(px(18.))
                                    .line_height(px(26.))
                                    .font_weight(FontWeight::BOLD)
                                    .text_color(on)
                                    .child(kit::rtl_line(&name)),
                            )
                            .child(
                                div()
                                    .text_size(px(13.))
                                    .line_height(px(20.))
                                    .text_color(soft)
                                    .child(parts::says(t(
                                        "This is how your decoration looks on a profile.",
                                    ))),
                            ),
                    )
                    .into_any_element(),
            }
        };
        div()
            .p(px(16.))
            .child(
                div()
                    .id("studio-preview")
                    .w_full()
                    .min_h(px(400.))
                    .px(px(24.))
                    .py(px(40.))
                    .flex()
                    .items_center()
                    .justify_center()
                    .rounded(px(12.))
                    .bg(ground)
                    .text_color(on)
                    .child(inner),
            )
            .into_any_element()
    }

    /// `checkPanel`
    fn check_panel(&self, cx: &App) -> Option<AnyElement> {
        let checks = self.checks();
        let picked = self.picked.as_ref()?;
        if checks.is_empty() {
            return None;
        }
        let f = &picked.facts;
        let frame = self.is_frame();
        let weight = |b: usize| {
            if b >= 1_000_000 {
                let mb = (b as f64 / 100_000.).round() / 10.;
                crate::ui::tf(
                    "{0} MB",
                    &[kit::s(if mb.fract() == 0. {
                        num(mb as i64)
                    } else {
                        zrzur_i18n::current().format_number(zrzur_i18n::Arg::Float(mb))
                    })],
                )
            } else {
                crate::ui::tf(
                    "{0} KB",
                    &[kit::s(num(((b as f64 / 1000.).round() as i64).max(1)))],
                )
            }
        };
        let rows = checks
            .iter()
            .map(|c| {
                let label = match c.id {
                    "size" => t("Size"),
                    "format" => t("Format"),
                    "weight" => t("File size"),
                    "transparent" => t("Transparent background"),
                    "safe" => t("Safe area"),
                    "motion" => t("Animation"),
                    _ => t("Flashing"),
                }
                .into_owned();
                let words: String = match c.id {
                    "size" => format!("{} × {}", f.width, f.height),
                    "format" => f.mime.split('/').nth(1).unwrap_or("").to_uppercase(),
                    "weight" => weight(f.bytes),
                    "transparent" => match (c.state, c.reason) {
                        ("ok", _) => t("Yes").into_owned(),
                        (_, Some("too-solid")) => t("Covers too much").into_owned(),
                        _ => t("No clear area").into_owned(),
                    },
                    "safe" => match c.reason {
                        Some("covers-banner") => t("Covers the banner").into_owned(),
                        Some("covers-name") => t("Covers the name area").into_owned(),
                        Some("covers-text") => t("Covers the text area").into_owned(),
                        _ if frame => t("Card content clear").into_owned(),
                        _ if c.state == "ok" => t("Clear of the face").into_owned(),
                        _ => t("Part covers the face").into_owned(),
                    },
                    "motion" if frame => if c.reason == Some("frame-moves") {
                        t("Moves, allowed")
                    } else {
                        t("Still picture")
                    }
                    .into_owned(),
                    "motion" => if c.state == "ok" {
                        t("Animated")
                    } else {
                        t("Does not move")
                    }
                    .into_owned(),
                    _ => match c.state {
                        "fail" => t("Flashes too much").into_owned(),
                        "warn" => t("Close to the limit").into_owned(),
                        _ => t("Safe").into_owned(),
                    },
                };
                let info = c.reason == Some("frame-moves");
                // a small status dot before the value, not a circled icon (Maher 2026-12-15)
                let (color, dot) = match c.state {
                    _ if info => (tok::fg_primary(), tok::fg_muted()),
                    "ok" => (tok::fg_primary(), tok::success()),
                    "warn" => (tok::fg_primary(), tok::warning()),
                    _ => (tok::danger(), tok::danger()),
                };
                let value = hrow()
                    .items_center()
                    .gap(px(8.))
                    .child(div().flex_none().size(px(6.)).rounded_full().bg(dot))
                    .child(div().child(words))
                    .into_any_element();
                (label, value, Some(color))
            })
            .collect();
        let advice = self.advice(&checks);
        let _ = cx;
        Some(
            parts::panel(t("File check").into_owned())
                .id("studio-checks")
                .child(parts::spec_list(rows))
                .children(advice.map(parts::panel_text))
                .into_any_element(),
        )
    }

    /// `advice`: what to do about the first check that is not ok.
    fn advice(&self, checks: &[Check]) -> Option<String> {
        let first = checks.iter().find(|c| c.state != "ok");
        if first.is_none() && checks.iter().any(|c| c.reason == Some("frame-moves")) {
            return Some(t("People who turn motion off see it as a still picture.").into_owned());
        }
        Some(
            match first?.reason? {
                "square" => t("This image is not square. It is cropped to the frame; move it with the fit controls, or use 1024 × 1024 px."),
                "wide" => t("This image is not wide enough for a nameplate. It is cropped to the frame; 1024 × 192 px fits best."),
                "tall" => t("An effect has the shape of a profile: 9 by 16, such as 576 × 1024 px."),
                "small" => t("This image is small and may look soft. The full size is best."),
                "no-clear" => t("The background is filled, so it will hide the avatar. Export with a transparent background."),
                "over-face" => t("The avatar fills the middle two thirds. Scale the art, or show the guide marks to see the circle."),
                "too-solid" => t("This effect covers too much of the profile. Keep at least half of each frame transparent so text stays readable."),
                "still" => t("An effect has to move. This file has only one frame."),
                "frame-size" => t("A frame file is exactly 800 × 1020 px. Start from the template in the frame kit."),
                "covers-banner" => t("The art covers the banner. Keep the card clear 20 px in from its edge; only the crest window over the middle of the banner may be drawn on."),
                "covers-name" => t("The art covers the name area. Keep the card clear 20 px in from its edge, where the avatar and the name sit."),
                "covers-text" => t("The art covers the text area. Keep the card clear 20 px in from its edge, down to its foot."),
                _ => return None,
            }
            .into_owned(),
        )
    }

    /// `summary`
    fn summary(&self, cx: &App) -> AnyElement {
        let name = self.name.read(cx).value().trim().to_owned();
        let tags = parse_tags(&self.tags.read(cx).value());
        let mut rows = vec![
            (
                t("Name").into_owned(),
                parts::says(if name.is_empty() {
                    "—".to_owned()
                } else {
                    name
                }),
                None,
            ),
            (
                t("Type").into_owned(),
                div()
                    .child(parts::kind_word(self.kind()))
                    .into_any_element(),
                None,
            ),
        ];
        if !tags.is_empty() {
            rows.push((t("Tags").into_owned(), parts::says(tags.join(", ")), None));
        }
        if self.step == "send" {
            let stored = self
                .rights_kept()
                .then(|| self.saved.as_ref().and_then(|s| s.get("rights")).cloned())
                .flatten();
            let needs_source =
                self.rights.own == Some("licensed") || self.rights.others == Some(true);
            let third = stored
                .as_ref()
                .and_then(|r| r.get("third_party"))
                .and_then(Value::as_str)
                .map(str::to_owned)
                .or_else(|| {
                    needs_source.then(|| self.others_text.read(cx).value().trim().to_owned())
                })
                .filter(|s| !s.is_empty())
                .unwrap_or_else(|| t("None").into_owned());
            let ai = stored
                .as_ref()
                .and_then(|r| r.get("ai_parts"))
                .and_then(Value::as_str)
                .map(str::to_owned)
                .or_else(|| {
                    (self.rights.ai == Some(true))
                        .then(|| self.ai_text.read(cx).value().trim().to_owned())
                })
                .filter(|s| !s.is_empty())
                .unwrap_or_else(|| t("None").into_owned());
            rows.push((
                t("Parts made by others").into_owned(),
                parts::says(third),
                None,
            ));
            rows.push((
                t("Parts made with AI tools").into_owned(),
                parts::says(ai),
                None,
            ));
        }
        rows.push((
            t("After sending").into_owned(),
            div()
                .child(t("Goes live at once").into_owned())
                .into_any_element(),
            None,
        ));
        let ask = self.step == "rights" && !self.rights_kept() && !self.missing(cx).is_empty();
        parts::panel(t("Design summary").into_owned())
            .id("studio-summary")
            .child(parts::spec_list(rows))
            .when(ask, |d| {
                d.child(parts::panel_text(t("Answer every question to go on.")))
            })
            .into_any_element()
    }

    /// `dropZone`: a file dropped on the stage is picked (border in the
    /// focus colour while one is held over it)
    fn drop_box(&self, cx: &mut Context<Self>) -> gpui::Div {
        self.stage_box()
            .on_drop(
                cx.listener(|this, paths: &gpui::ExternalPaths, window, cx| {
                    if let Some(path) = paths.paths().first() {
                        let name = path
                            .file_name()
                            .map(|n| n.to_string_lossy().into_owned())
                            .unwrap_or_default();
                        if let Ok(bytes) = std::fs::read(path) {
                            this.pick(name, bytes, window, cx);
                        }
                    }
                }),
            )
            .drag_over::<gpui::ExternalPaths>(|style, _, _, _| style.border_color(tok::focus()))
    }

    /// `onKey`: Ctrl+Enter goes on; on the preview G shows the guide marks
    /// (not for effects) and D swaps dark and light. Not while typing.
    fn key(&mut self, ev: &gpui::KeyDownEvent, cx: &mut Context<Self>) {
        let k = &ev.keystroke;
        if (k.modifiers.control || k.modifiers.platform) && k.key == "enter" {
            self.next(cx);
            return;
        }
        if k.modifiers.control || k.modifiers.platform || k.modifiers.alt || self.step != "preview"
        {
            return;
        }
        match k.key.as_str() {
            "g" if !self.is_effect() => self.guides = !self.guides,
            "d" => {
                self.ground = if self.ground == "dark" {
                    "light"
                } else {
                    "dark"
                }
            }
            _ => return,
        }
        cx.notify();
    }

    fn stage_box(&self) -> gpui::Div {
        // the same card as the side panels ("File check", "Adjust"): Maher 2026-12-15
        v_flex()
            .w_full()
            .min_w_0()
            .rounded(px(crate::ui::modals::frame::box_radius()))
            .border_1()
            .border_color(crate::ui::modals::frame::box_border())
            .bg(tok::box_bg())
            .overflow_hidden()
    }

    fn option(
        &self,
        id: impl Into<SharedString>,
        label: String,
        on: bool,
        pick: impl Fn(&mut Self, &mut Context<Self>) + 'static,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let me = cx.entity().downgrade();
        let pick = std::rc::Rc::new(pick);
        hrow()
            .id(id.into())
            .flex_1()
            .min_w(px(200.))
            .min_h(px(44.))
            .px(px(12.))
            .items_center()
            .gap(px(10.))
            .rounded(px(10.))
            .border_1()
            .border_color(if on {
                tok::accent()
            } else {
                tok::border_subtle()
            })
            .bg(if on {
                tok::accent_14()
            } else {
                tok::bg_raised()
            })
            .cursor_pointer()
            .on_click(move |_, _, cx| {
                let pick = pick.clone();
                let _ = me.update(cx, |v, cx| {
                    pick(v, cx);
                    cx.notify();
                });
            })
            .child(radio(on))
            .child(
                div()
                    .text_size(px(14.))
                    .text_color(tok::fg_primary())
                    .child(label),
            )
            .into_any_element()
    }
}

/// `Radio2` dot
fn radio(on: bool) -> AnyElement {
    div()
        .flex_none()
        .size(px(20.))
        .rounded_full()
        .border_2()
        .border_color(if on { tok::accent() } else { tok::fg_muted() })
        .flex()
        .items_center()
        .justify_center()
        .when(on, |d| {
            d.child(div().size(px(10.)).rounded_full().bg(tok::accent()))
        })
        .into_any_element()
}

fn question(title: String, text: Option<String>) -> gpui::Div {
    v_flex()
        .w_full()
        .gap(px(8.))
        .p(px(20.))
        .rounded(px(crate::ui::modals::frame::box_radius()))
        .border_1()
        .border_color(crate::ui::modals::frame::box_border())
        .bg(tok::box_bg())
        .when(!title.is_empty(), |d| {
            d.child(
                kit::start(div())
                    .text_size(px(15.))
                    .line_height(px(24.))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(tok::fg_primary())
                    .child(title),
            )
        })
        .children(text.map(|t| {
            div()
                .text_size(px(14.))
                .line_height(px(22.))
                .text_color(tok::fg_secondary())
                .child(parts::says(t))
        }))
}

impl Render for Editor {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let p = crate::ui::colors(cx);
        let me = cx.entity().downgrade();
        let narrow = f32::from(window.viewport_size().width) - 72. - 64. < 900.;
        let steps_narrow = f32::from(window.viewport_size().width) - 72. - 64. < 760.;
        let title = self.title(cx);
        let kind = self.kind().to_owned();
        let studio = self.studio.upgrade();
        let (effects, frames, limits) = studio
            .as_ref()
            .map(|s| {
                (
                    s.read(cx).effects(cx),
                    s.read(cx).frames(cx),
                    s.read(cx).limits(),
                )
            })
            .unwrap_or((false, false, None));

        // ---- crumbs and head
        let st1 = self.studio.clone();
        let back = me.clone();
        let crumbs = parts::crumbs(
            vec![
                (
                    "studio-crumb-designs".into(),
                    t("Designs").into_owned(),
                    Box::new(move |_: &mut Window, cx: &mut App| {
                        if let Some(s) = st1.upgrade() {
                            s.update(cx, |s, cx| s.leave(cx));
                        }
                    }),
                ),
                (
                    "studio-crumb-studio".into(),
                    t("Creator Studio").into_owned(),
                    Box::new(move |window: &mut Window, cx: &mut App| {
                        let _ = back.update(cx, |v, cx| v.leave(window, cx));
                    }),
                ),
            ],
            title.clone(),
        );
        let head = parts::page_head(&title, None, vec![]);
        let steps = self.steps_bar(steps_narrow, cx);
        let problem = self
            .problem
            .clone()
            .map(|e| parts::callout(Tone::Error, None, Some(parts::says(e)), None));

        // two columns: the stage and the side (`Split`)
        let split = |main: AnyElement, side: AnyElement| -> AnyElement {
            if narrow {
                v_flex()
                    .w_full()
                    .gap(px(24.))
                    .child(main)
                    .child(side)
                    .into_any_element()
            } else {
                hrow()
                    .w_full()
                    .items_start()
                    .gap(px(24.))
                    .child(div().flex_1().min_w_0().child(main))
                    .child(div().w(px(380.)).flex_none().child(side))
                    .into_any_element()
            }
        };
        let side = |children: Vec<AnyElement>| {
            v_flex()
                .w_full()
                .gap(px(16.))
                .min_w_0()
                .children(children)
                .into_any_element()
        };
        let guide_link = |id: &'static str, me: WeakEntity<Self>| {
            Button::new(id)
                .variant(ButtonVariant::Tonal)
                .size(ButtonSize::Sm)
                .icon("books")
                .label(t("How to design a frame").into_owned())
                .on_click(move |_, _, cx| {
                    if let Some(e) = me.upgrade()
                        && let Some(s) = e.read(cx).studio.upgrade()
                    {
                        s.update(cx, |s, cx| s.frame_guide(cx));
                    }
                })
        };

        let body: AnyElement = match self.step {
            "type" => {
                let kinds: Vec<&str> = super::KINDS
                    .into_iter()
                    .filter(|k| (*k != "effects" || effects) && (*k != "frames" || frames))
                    .collect();
                let cards = kinds.into_iter().map(|entry| {
                    let on = self.kind.as_deref() == Some(entry);
                    let m = me.clone();
                    let text = match entry {
                        "decorations" => t("A frame drawn over the avatar, everywhere it shows."),
                        "nameplates" => t("Art behind the name in the member list."),
                        "frames" => t("Art round the whole profile card, drawn on our template."),
                        _ => t("A transparent animation that plays once over a profile. A reviewer looks at it first."),
                    };
                    let gm = me.clone();
                    v_flex()
                        .id(sid("studio-type", entry))
                        .flex_1()
                        .min_w(px(280.))
                        .gap(px(12.))
                        .p(px(20.))
                        .rounded(px(crate::ui::modals::frame::box_radius()))
                        .border_1()
                        .border_color(if on { tok::accent() } else { crate::ui::modals::frame::box_border() })
                        .bg(if on { tok::accent_14() } else { tok::box_bg() })
                        .cursor_pointer()
                        .on_click(move |_, _, cx| {
                            let _ = m.update(cx, |v, cx| {
                                v.kind = Some(entry.to_owned());
                                v.dirty = true;
                                v.fix_place();
                                cx.notify();
                            });
                        })
                        .child(hrow().min_h(px(32.)).items_center().gap(px(10.)).child(radio(on)).child(div().text_size(px(18.)).line_height(px(26.)).font_weight(FontWeight::SEMIBOLD).text_color(tok::fg_primary()).child(parts::kind_word(entry))))
                        .child(div().text_size(px(14.)).line_height(px(22.)).text_color(tok::fg_secondary()).child(parts::says(text)))
                        .child(super::dialogs::spec_facts(entry, limits.as_ref()))
                        .when(entry == "frames", |d| {
                            d.child(
                                hrow()
                                    .id("studio-frame-guide")
                                    .min_h(px(32.))
                                    .px(px(4.))
                                    .gap(px(8.))
                                    .items_center()
                                    .text_size(px(14.))
                                    .font_weight(FontWeight::MEDIUM)
                                    .text_color(tok::accent_text())
                                    .cursor_pointer()
                                    .hover(|d| d.underline())
                                    .on_click(move |_, _, cx| {
                                        if let Some(e) = gm.upgrade()
                                            && let Some(s) = e.read(cx).studio.upgrade()
                                        {
                                            s.update(cx, |s, cx| s.frame_guide(cx));
                                        }
                                    })
                                    .child(crate::ui::kit::icon("books", 16., tok::accent_text()))
                                    .child(t("How to design a frame").into_owned()),
                            )
                        })
                });
                hrow()
                    .w_full()
                    .flex_wrap()
                    .gap(px(16.))
                    .items_start()
                    .children(cards)
                    .into_any_element()
            }
            "file" => {
                let m = me.clone();
                let drop = v_flex()
                    .id("studio-drop")
                    .m(px(16.))
                    .min_h(px(360.))
                    .p(px(24.))
                    .gap(px(4.))
                    .items_center()
                    .justify_center()
                    .rounded(px(10.))
                    .border_1()
                    .border_dashed()
                    .border_color(tok::border_strong())
                    .cursor_pointer()
                    .hover(|d| d.border_color(tok::focus()))
                    .on_click(move |_, window, cx| {
                        let _ = m.update(cx, |v, cx| v.choose(window, cx));
                    })
                    .child(crate::ui::kit::icon(
                        "upload-simple",
                        24.,
                        tok::fg_secondary(),
                    ))
                    .child(
                        div()
                            .mt(px(8.))
                            .text_size(px(18.))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(tok::fg_primary())
                            .child(t("Drop your file here").into_owned()),
                    )
                    .child(
                        div()
                            .text_size(px(14.))
                            .text_color(tok::accent_text())
                            .child(t("or choose a file").into_owned()),
                    );
                let foot = self.picked.as_ref().map(|pk| {
                    hrow()
                        .min_h(px(48.))
                        .px(px(16.))
                        .py(px(8.))
                        .items_center()
                        .border_t_1()
                        .border_color(tok::border_subtle())
                        .text_size(px(13.))
                        .text_color(tok::fg_muted())
                        .child(parts::says(pk.facts.name.clone()))
                });
                let stage = self
                    .drop_box(cx)
                    .child(drop)
                    .children(foot)
                    .into_any_element();
                let st = self.studio.clone();
                let needs = parts::panel(t("What this type needs").into_owned())
                    .child(super::dialogs::spec_facts(&kind, limits.as_ref()))
                    .when(kind == "frames", |d| {
                        d.child(
                            hrow()
                                .flex_wrap()
                                .gap(px(8.))
                                .child(guide_link("studio-file-frame-guide", me.clone()))
                                .child(
                                    Button::new("studio-frame-kit")
                                        .variant(ButtonVariant::Tonal)
                                        .size(ButtonSize::Sm)
                                        .icon("download-simple")
                                        .label(t("Frame kit").into_owned())
                                        .on_click(move |_, _, cx| {
                                            if let Some(s) = st.upgrade() {
                                                let base = s
                                                    .read(cx)
                                                    .state
                                                    .read(cx)
                                                    .config
                                                    .as_ref()
                                                    .map(|c| c.app.trim_end_matches('/').to_owned())
                                                    .unwrap_or_default();
                                                if base.starts_with("http") {
                                                    cx.open_url(&format!(
                                                        "{base}/frame-kit/zrzur-frame-kit.zip"
                                                    ));
                                                }
                                            }
                                        }),
                                ),
                        )
                    });
                let mut list = vec![needs.into_any_element()];
                list.extend(self.check_panel(cx));
                split(stage, side(list))
            }
            "preview" => {
                let m = me.clone();
                let options: Vec<(
                    &'static str,
                    SharedString,
                    Option<gpui_kit_assets::IconName>,
                )> = places(&kind)
                    .iter()
                    .map(|id| (*id, place_label(id).into(), None))
                    .collect();
                let pm = me.clone();
                let place_seg = (places(&kind).len() > 1).then(|| {
                    crate::ui::settings::parts::segmented(
                        &p,
                        "studio-place",
                        &self.place,
                        options,
                        move |v, _, cx| {
                            let _ = pm.update(cx, |e, cx| {
                                e.place = v;
                                e.guides = false;
                                cx.notify();
                            });
                        },
                    )
                });
                let gm = me.clone();
                let ground_seg = crate::ui::settings::parts::segmented(
                    &p,
                    "studio-ground",
                    &self.ground,
                    vec![
                        ("dark", t("Dark").into_owned().into(), None),
                        ("light", t("Light").into_owned().into(), None),
                    ],
                    move |v, _, cx| {
                        let _ = gm.update(cx, |e, cx| {
                            e.ground = v;
                            cx.notify();
                        });
                    },
                );
                let bar = hrow()
                    .w_full()
                    .flex_wrap()
                    .items_center()
                    .justify_between()
                    .gap(px(12.))
                    .px(px(16.))
                    .py(px(12.))
                    .border_b_1()
                    .border_color(tok::border_subtle())
                    .children(place_seg)
                    .child(ground_seg);
                let size = self
                    .picked
                    .as_ref()
                    .map(|pk| format!("{} × {}", pk.facts.width, pk.facts.height))
                    .unwrap_or_default();
                let tm = me.clone();
                let guide_switch = (!self.is_effect()).then(|| {
                    hrow()
                        .items_center()
                        .gap(px(8.))
                        .min_h(px(32.))
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(tok::fg_secondary())
                        .child(
                            if self.is_frame() {
                                t("Show guides")
                            } else {
                                t("Guide marks")
                            }
                            .into_owned(),
                        )
                        .child(crate::ui::settings::parts::toggle(
                            &p,
                            "studio-guides",
                            self.guides,
                            move |_, _, cx| {
                                let _ = tm.update(cx, |e, cx| {
                                    e.guides = !e.guides;
                                    cx.notify();
                                });
                            },
                        ))
                });
                let foot = hrow()
                    .w_full()
                    .flex_wrap()
                    .items_center()
                    .justify_between()
                    .gap(px(12.))
                    .min_h(px(48.))
                    .px(px(16.))
                    .py(px(8.))
                    .border_t_1()
                    .border_color(tok::border_subtle())
                    .text_size(px(13.))
                    .text_color(tok::fg_muted())
                    .child(div().child(size))
                    .children(guide_switch);
                let preview = self.preview(None, cx);
                let stage = self
                    .drop_box(cx)
                    .child(bar)
                    .child(preview)
                    .child(foot)
                    .into_any_element();
                // the fit panel
                let fit = self.fit;
                let slider = |id: &'static str,
                              label: String,
                              min: i32,
                              max: i32,
                              value: i32,
                              unit: &'static str,
                              set: fn(&mut Fit, i32)| {
                    let sm = m.clone();
                    let frac = (value - min) as f32 / (max - min) as f32;
                    field(
                        label,
                        hrow()
                            .w_full()
                            .items_center()
                            .gap(px(12.))
                            .child(crate::ui::settings::parts::slider(
                                &p,
                                id,
                                frac,
                                240.,
                                move |f, _, cx| {
                                    let v = min + ((max - min) as f32 * f).round() as i32;
                                    let _ =
                                        sm.update(cx, |e, cx| e.change_fit(|fit| set(fit, v), cx));
                                },
                            ))
                            .child(crate::ui::settings::parts::slider_value(
                                &p,
                                format!("{}{unit}", num(value as i64)),
                            ))
                            .into_any_element(),
                        None,
                    )
                };
                let fit_body: Vec<AnyElement> = if self.can_fit() {
                    vec![
                        slider(
                            "studio-fit-scale",
                            t("Scale").into_owned(),
                            40,
                            160,
                            fit.scale,
                            "%",
                            |f, v| f.scale = v,
                        ),
                        slider(
                            "studio-fit-x",
                            t("Left and right").into_owned(),
                            -30,
                            30,
                            fit.x,
                            "",
                            |f, v| f.x = v,
                        ),
                        slider(
                            "studio-fit-y",
                            t("Up and down").into_owned(),
                            -30,
                            30,
                            fit.y,
                            "",
                            |f, v| f.y = v,
                        ),
                    ]
                } else {
                    vec![parts::panel_text(if self.is_frame() {
                        t(
                            "A frame is laid round the card exactly as you drew it, so there is nothing to fit.",
                        )
                    } else if self.picked.is_some() {
                        t("Fit works on still images. Animated files are shown as they are.")
                    } else {
                        t("Replace the image to move or scale it in its frame.")
                    })]
                };
                let (rm, cm) = (me.clone(), me.clone());
                let actions = hrow()
                    .flex_wrap()
                    .gap(px(8.))
                    .when(self.can_fit() && fit.changed(), |d| {
                        d.child(
                            Button::new("studio-fit-reset")
                                .variant(ButtonVariant::Tonal)
                                .size(ButtonSize::Sm)
                                .label(t("Reset").into_owned())
                                .on_click(move |_, _, cx| {
                                    let _ = rm
                                        .update(cx, |e, cx| e.change_fit(|f| *f = FIT_DEFAULT, cx));
                                }),
                        )
                    })
                    .child(
                        Button::new("studio-replace")
                            .variant(ButtonVariant::Tonal)
                            .size(ButtonSize::Sm)
                            .icon("upload-simple")
                            .label(t("Replace the image").into_owned())
                            .on_click(move |_, window, cx| {
                                let _ = cm.update(cx, |e, cx| e.choose(window, cx));
                            }),
                    );
                let fit_panel = parts::panel(t("Fit").into_owned())
                    .children(fit_body)
                    .child(actions);
                let kbd = |k: &str| {
                    div()
                        .px(px(6.))
                        .rounded(px(6.))
                        .border_1()
                        .border_color(tok::border_subtle())
                        .bg(tok::bg_raised())
                        .text_size(px(12.))
                        .text_color(tok::fg_secondary())
                        .child(k.to_owned())
                };
                let keys = hrow()
                    .flex_wrap()
                    .gap_x(px(20.))
                    .gap_y(px(8.))
                    .text_size(px(13.))
                    .line_height(px(24.))
                    .text_color(tok::fg_muted())
                    .child(
                        hrow().gap(px(6.)).items_center().child(kbd("G")).child(
                            if self.is_frame() {
                                t("Show guides")
                            } else {
                                t("Guide marks")
                            }
                            .into_owned(),
                        ),
                    )
                    .child(
                        hrow()
                            .gap(px(6.))
                            .items_center()
                            .child(kbd("D"))
                            .child(t("Dark or light").into_owned()),
                    );
                let mut list = vec![];
                list.extend(self.check_panel(cx));
                list.push(fit_panel.into_any_element());
                list.push(keys.into_any_element());
                split(stage, side(list))
            }
            "details" => {
                let name_v = self.name.read(cx).value().to_string();
                let desc_v = self.description.read(cx).value().to_string();
                let words = parts::panel(t("Name and words").into_owned())
                    .child(parts::panel_text(t(
                        "Write them in your own language. They show on the design's public page.",
                    )))
                    .child(field(
                        t("Name").into_owned(),
                        field_box("design-name", &self.name, window, cx),
                        Some(counter(&name_v, 32)),
                    ))
                    .child(field(
                        t("Description").into_owned(),
                        crate::ui::kit::text_field::textarea_field(
                            "design-description",
                            &self.description,
                            crate::ui::kit::text_field::FieldLook::default(),
                            window,
                            cx,
                        ),
                        Some(counter(&desc_v, 280)),
                    ))
                    .child(field(
                        t("Tags").into_owned(),
                        field_box("design-tags", &self.tags, window, cx),
                        Some(
                            div()
                                .child(t("Up to 8, separated by commas").into_owned())
                                .into_any_element(),
                        ),
                    ));
                let first = places(&kind)[0];
                let stage = self
                    .stage_box()
                    .child(self.preview(Some(first), cx))
                    .into_any_element();
                split(words.into_any_element(), side(vec![stage]))
            }
            "rights" => {
                let kept = self.rights_kept();
                let qs: Vec<AnyElement> = if kept {
                    vec![parts::callout(
                        Tone::Info,
                        Some(
                            div()
                                .child(t("Already confirmed").into_owned())
                                .into_any_element(),
                        ),
                        Some(parts::says(t(
                            "You confirmed your rights to this image. Replacing the image asks again.",
                        ))),
                        None,
                    )]
                } else {
                    let r = self.rights.clone();
                    let own = question(t("1. Did you make this work?").into_owned(), Some(t("Publish only what you made yourself or hold a clear licence to share.").into_owned())).child(
                        hrow()
                            .mt(px(4.))
                            .flex_wrap()
                            .gap(px(8.))
                            .child(self.option("rights-own-mine", t("Yes, I made it myself").into_owned(), r.own == Some("mine"), |e, _| e.rights.own = Some("mine"), cx))
                            .child(self.option("rights-own-licensed", t("I hold a licence to share it").into_owned(), r.own == Some("licensed"), |e, _| e.rights.own = Some("licensed"), cx)),
                    );
                    let others_text = self.others_text.read(cx).value().to_string();
                    let others = question(
                        t("2. Does it include parts made by others?").into_owned(),
                        Some(t("Such as a font or a drawing under an open licence. Name the source and the licence.").into_owned()),
                    )
                    .when(r.own != Some("licensed"), |d| {
                        d.child(
                            hrow()
                                .mt(px(4.))
                                .flex_wrap()
                                .gap(px(8.))
                                .child(self.option("rights-others-no", t("No").into_owned(), r.others == Some(false), |e, _| e.rights.others = Some(false), cx))
                                .child(self.option("rights-others-yes", t("Yes").into_owned(), r.others == Some(true), |e, _| e.rights.others = Some(true), cx)),
                        )
                    })
                    .when(r.own == Some("licensed") || r.others == Some(true), |d| {
                        d.child(field(t("Source and licence").into_owned(), field_box("design-others-text", &self.others_text, window, cx), Some(counter(&others_text, 280))))
                    });
                    let ai_text = self.ai_text.read(cx).value().to_string();
                    let ai = question(
                        t("3. Does it include parts made with AI tools?").into_owned(),
                        Some(
                            t("Allowed if you have the right to use them and say so here.")
                                .into_owned(),
                        ),
                    )
                    .child(
                        hrow()
                            .mt(px(4.))
                            .flex_wrap()
                            .gap(px(8.))
                            .child(self.option(
                                "rights-ai-no",
                                t("No").into_owned(),
                                r.ai == Some(false),
                                |e, _| e.rights.ai = Some(false),
                                cx,
                            ))
                            .child(self.option(
                                "rights-ai-yes",
                                t("Yes").into_owned(),
                                r.ai == Some(true),
                                |e, _| e.rights.ai = Some(true),
                                cx,
                            )),
                    )
                    .when(r.ai == Some(true), |d| {
                        d.child(field(
                            t("Which parts and which tool").into_owned(),
                            field_box("design-ai-text", &self.ai_text, window, cx),
                            Some(counter(&ai_text, 280)),
                        ))
                    });
                    // the Creator Terms: no real person in an effect; elsewhere only with consent
                    let words = if self.is_effect() {
                        "I confirm this is true, the work shows no real person, and I accept the <0>Creator Terms</0> (version {CREATOR_TERMS_VERSION})."
                    } else {
                        "I confirm this is true, the work shows no real person without their consent, and I accept the <0>Creator Terms</0> (version {CREATOR_TERMS_VERSION})."
                    };
                    let sentence = zrzur_i18n::t_args(
                        words,
                        &[("CREATOR_TERMS_VERSION", zrzur_i18n::Arg::Str(TERMS.into()))],
                    );
                    let (before, rest) = sentence.split_once("<0>").unwrap_or((&sentence, ""));
                    let (link, after) = rest.split_once("</0>").unwrap_or(("", rest));
                    let cm = me.clone();
                    let confirmed = r.confirmed;
                    let confirm = question(String::new(), None).child(
                        hrow()
                            .id("rights-confirm")
                            .items_start()
                            .gap(px(10.))
                            .cursor_pointer()
                            .on_click(move |_, _, cx| {
                                let _ = cm.update(cx, |e, cx| {
                                    e.rights.confirmed = !e.rights.confirmed;
                                    cx.notify();
                                });
                            })
                            .child(parts::pick_box(
                                "rights-confirm-box",
                                confirmed,
                                false,
                                false,
                                None,
                                |_, _, _| {},
                            ))
                            .child(
                                kit::start(div())
                                    .flex_1()
                                    .min_w_0()
                                    .text_size(px(14.))
                                    .line_height(px(22.))
                                    .text_color(tok::fg_primary())
                                    .child(before.to_owned())
                                    .child(
                                        div()
                                            .id("rights-terms")
                                            .text_color(p.link)
                                            .cursor_pointer()
                                            .on_click(|_, _, cx| {
                                                cx.stop_propagation();
                                                cx.open_url(CREATOR_TERMS_URL);
                                            })
                                            .child(link.to_owned()),
                                    )
                                    .child(after.to_owned()),
                            ),
                    );
                    vec![
                        own.into_any_element(),
                        others.into_any_element(),
                        ai.into_any_element(),
                        confirm.into_any_element(),
                    ]
                };
                let main = v_flex()
                    .id("studio-rights")
                    .w_full()
                    .gap(px(12.))
                    .children(qs)
                    .into_any_element();
                split(main, side(vec![self.summary(cx)]))
            }
            _ => {
                let first = places(&kind)[0];
                let stage = self
                    .stage_box()
                    .child(self.preview(Some(first), cx))
                    .into_any_element();
                let after = if self
                    .item
                    .as_ref()
                    .is_some_and(|i| s(i, "status") == "Published")
                {
                    t("It replaces the live version at once, also for people wearing it.")
                } else {
                    t("It goes live at once, with your name on it.")
                };
                let next = parts::callout(
                    Tone::Info,
                    Some(
                        div()
                            .child(t("What happens next").into_owned())
                            .into_any_element(),
                    ),
                    Some(parts::says(after)),
                    None,
                );
                split(stage, side(vec![self.summary(cx), next]))
            }
        };

        // ---- the bar along the foot
        let busy = self.busy;
        let saved_line: Option<AnyElement> = if busy == Some("draft") {
            Some(
                div()
                    .child(t("Saving the draft…").into_owned())
                    .into_any_element(),
            )
        } else if self.dirty {
            Some(
                div()
                    .child(t("Changes not saved yet").into_owned())
                    .into_any_element(),
            )
        } else if self.saved_at {
            Some(
                hrow()
                    .items_center()
                    .gap(px(6.))
                    .child(
                        div()
                            .flex_none()
                            .size(px(6.))
                            .rounded_full()
                            .bg(tok::success()),
                    )
                    .child(t("Draft saved").into_owned())
                    .into_any_element(),
            )
        } else {
            None
        };
        let (bm, dm, nm) = (me.clone(), me.clone(), me.clone());
        let can_save = self.step_done("file", cx) && self.step_done("details", cx);
        let next_ok = self.step_done(
            if self.step == "send" {
                "rights"
            } else {
                self.step
            },
            cx,
        );
        let next_label = if busy == Some("send") {
            t("Publishing…").into_owned()
        } else if self.step == "send" {
            t("Publish").into_owned()
        } else {
            zrzur_i18n::t_args(
                "Next: {0}",
                &[(
                    "0",
                    zrzur_i18n::Arg::Str(step_label(STEPS[self.index() + 1]).into()),
                )],
            )
        };
        let bar = hrow()
            .id("studio-bar")
            .w_full()
            .flex_wrap()
            .items_center()
            .justify_between()
            .gap(px(12.))
            .px(px(16.))
            .py(px(12.))
            .rounded(px(14.))
            .border_1()
            .border_color(tok::border_subtle())
            .bg(tok::bg_raised())
            .shadow(kit::popover_lift())
            .child(
                div()
                    .min_h(px(20.))
                    .text_size(px(13.))
                    .line_height(px(20.))
                    .text_color(tok::fg_muted())
                    .children(saved_line),
            )
            .child(
                hrow()
                    .flex_wrap()
                    .items_center()
                    .gap(px(8.))
                    .child(
                        Button::new("studio-prev")
                            .variant(ButtonVariant::Text)
                            .label(
                                if self.index() > 0 {
                                    t("Back")
                                } else {
                                    t("Cancel")
                                }
                                .into_owned(),
                            )
                            .disabled(busy.is_some())
                            .on_click(move |_, window, cx| {
                                let _ = bm.update(cx, |e, cx| e.back(window, cx));
                            }),
                    )
                    .when(can_save && self.step != "type", |d| {
                        d.child(
                            Button::new("studio-save-draft")
                                .variant(ButtonVariant::Tonal)
                                .label(t("Save draft").into_owned())
                                .disabled(busy.is_some() || (!self.dirty && self.saved.is_some()))
                                .on_click(move |_, _, cx| {
                                    let _ = dm.update(cx, |e, cx| e.save(false, cx));
                                }),
                        )
                    })
                    .child(
                        Button::new("studio-next")
                            .variant(ButtonVariant::Filled)
                            .label(next_label)
                            .disabled(busy.is_some() || !next_ok)
                            .on_click(move |_, _, cx| {
                                let _ = nm.update(cx, |e, cx| e.next(cx));
                            }),
                    ),
            );

        // the preview has no field to type in: its keys work without a click
        if self.step == "preview" && window.focused(cx).is_none() {
            window.focus(&self.focus, cx);
        }
        v_flex()
            .id("studio-editor")
            .track_focus(&self.focus)
            .on_key_down(cx.listener(|this, ev: &gpui::KeyDownEvent, _, cx| this.key(ev, cx)))
            .w_full()
            .gap(px(24.))
            .child(crumbs)
            .child(head)
            .child(steps)
            .children(problem)
            .child(body)
            .child(bar)
            .into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tags() {
        assert_eq!(
            parse_tags("Fire, ice  glow،fire"),
            vec!["fire", "ice", "glow"]
        );
        assert_eq!(parse_tags("a b c d e f g h i j").len(), 8);
    }

    #[test]
    fn shapes() {
        assert_eq!(art_fit("decorations", 1024, 1024), None);
        assert_eq!(art_fit("decorations", 1024, 900), Some("square"));
        assert_eq!(art_fit("nameplates", 1024, 192), None);
        assert_eq!(art_fit("nameplates", 1024, 1024), Some("wide"));
        assert_eq!(art_fit("effects", 576, 1024), None);
        assert_eq!(art_fit("frames", 800, 1020), None);
    }

    #[test]
    fn rights() {
        let r = Rights {
            own: Some("mine"),
            others: Some(false),
            ai: Some(false),
            confirmed: true,
        };
        assert!(rights_missing(&r, "", "").is_empty());
        let r = Rights {
            own: Some("licensed"),
            others: None,
            ai: Some(true),
            confirmed: false,
        };
        assert_eq!(
            rights_missing(&r, "x", ""),
            vec!["othersText", "aiText", "confirmed"]
        );
    }

    #[test]
    fn fit() {
        let (fw, fh, x, y, w, h) = fit_rect("decorations", 512, 512, FIT_DEFAULT);
        assert_eq!((fw, fh), (1024, 1024));
        assert_eq!((x, y, w, h), (0., 0., 1024., 1024.));
        assert!(!needs_redraw("decorations", 1024, 1024, FIT_DEFAULT));
        assert!(needs_redraw("decorations", 512, 512, FIT_DEFAULT));
    }
}
