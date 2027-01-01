//! (lane studio) `studio/StudioPack.tsx` with `packModel.ts` and `zip.ts`:
//! many designs from one ZIP file, as drafts or published.
//!
//! Not here (inv/studio.md): WebM videos (the web turns them into WebP in
//! the page; here a WebM row says it can't be read), the flash check of
//! moving files, the per-row live preview places (the aside shows the
//! picture on the art ground).

use std::collections::BTreeSet;
use std::io::Read;
use std::sync::Arc;

use gpui::{
    AnyElement, App, AppContext, Context, Entity, FontWeight, Image, InteractiveElement,
    IntoElement, ObjectFit, ParentElement, PathPromptOptions, Render, StatefulInteractiveElement,
    Styled, StyledImage, WeakEntity, Window, div, img, prelude::FluentBuilder, px,
};
use gpui_component::{
    input::{InputEvent, InputState},
    v_flex,
};
use serde_json::{Value, json};
use zrzur_i18n::t;

use super::parts::{self, Tone, num};
use super::{KINDS, Place, Studio, sid};
use crate::ui::home_kit::{self as kit, hrow, tok};
use crate::ui::kit::{Button, ButtonVariant};
use crate::ui::settings::parts as sp;

/// `PACK_MAX_ITEMS`
pub const PACK_MAX_ITEMS: usize = 1000;
const NAME_MIN: usize = 2;
const NAME_MAX: usize = 32;

// ------------------------------------------------------------- zip.ts

/// `ZipEntry`, `listZip`, `readZipEntry`: in `zrzur_logic::common::zip_read`
/// (read straight from the file, sizes checked, unpacking capped, CRC).
pub use zrzur_logic::common::zip_read::ZipEntry;
use zrzur_logic::common::zip_read::{list_zip, read_entry};

/// Most bytes all of a pack's pictures may take in memory together
const PACK_MAX_BYTES: u64 = 1 << 30;

/// A pack read off the UI thread: each design's entry, type, bytes,
/// picture size and picture
struct Read1 {
    entry: ZipEntry,
    mime: &'static str,
    data: Option<Vec<u8>>,
    size: Option<(u32, u32)>,
    picture: Option<Arc<Image>>,
}

/// `Err(true)`: a ZIP that cannot be read; `Err(false)`: not a ZIP
fn read_pack(path: &std::path::Path) -> Result<(Vec<Read1>, bool), bool> {
    let Ok(mut file) = std::fs::File::open(path) else {
        return Err(false);
    };
    let mut magic = [0u8; 2];
    let zip = file.read_exact(&mut magic).is_ok() && &magic == b"PK";
    let mut file = std::io::BufReader::new(file);
    let Some(entries) = list_zip(&mut file) else {
        return Err(zip);
    };
    let wanted: Vec<ZipEntry> = entries
        .into_iter()
        .filter(|e| !is_junk(&e.path) && type_of_path(&e.path).is_some())
        .collect();
    let cut = wanted.len() > PACK_MAX_ITEMS;
    let mut left = PACK_MAX_BYTES;
    let mut out = vec![];
    for entry in wanted.into_iter().take(PACK_MAX_ITEMS) {
        let mime = type_of_path(&entry.path).unwrap_or("image/png");
        let data = (mime != "video/webm")
            .then(|| read_entry(&mut file, &entry, left))
            .flatten();
        left = left.saturating_sub(data.as_ref().map_or(0, |d| d.len() as u64));
        let size = data.as_ref().map(|d| {
            image::ImageReader::new(std::io::Cursor::new(d))
                .with_guessed_format()
                .ok()
                .and_then(|r| r.into_dimensions().ok())
                .unwrap_or((0, 0))
        });
        let picture = data.as_ref().and_then(|d| {
            super::picture_format(d).map(|f| Arc::new(Image::from_bytes(f, d.clone())))
        });
        out.push(Read1 {
            entry,
            mime,
            data,
            size,
            picture,
        });
    }
    Ok((out, cut))
}

// ------------------------------------------------------------- packModel.ts

/// `typeOfPath`
pub fn type_of_path(path: &str) -> Option<&'static str> {
    match path.rsplit('.').next()?.to_lowercase().as_str() {
        "png" => Some("image/png"),
        "apng" => Some("image/apng"),
        "gif" => Some("image/gif"),
        "webp" => Some("image/webp"),
        "webm" => Some("video/webm"),
        _ => None,
    }
}

/// `isJunk`
pub fn is_junk(path: &str) -> bool {
    let file = path.rsplit('/').next().unwrap_or(path).to_lowercase();
    path.split('/')
        .any(|p| p == "__MACOSX" || p.starts_with('.'))
        || file == "thumbs.db"
        || file == "desktop.ini"
}

/// `kindOfPath`: the nearest folder naming a type.
pub fn kind_of_path(path: &str) -> Option<&'static str> {
    let parts: Vec<&str> = path.split('/').collect();
    for folder in parts[..parts.len().saturating_sub(1)].iter().rev() {
        let word: String = folder
            .to_lowercase()
            .chars()
            .filter(char::is_ascii_lowercase)
            .collect();
        for (part, kind) in [
            ("nameplate", "nameplates"),
            ("effect", "effects"),
            ("frame", "frames"),
            ("decoration", "decorations"),
        ] {
            if word.contains(part) {
                return Some(kind);
            }
        }
    }
    None
}

/// `artFit` (as the editor's)
fn art_fits(kind: &str, w: u32, h: u32) -> bool {
    let ratio = w as f64 / h.max(1) as f64;
    match kind {
        "decorations" => (ratio - 1.).abs() <= 0.02,
        "effects" => (ratio - 9. / 16.).abs() <= 0.012,
        "frames" => w == 800 && h == 1020,
        _ => (4.0..=7.0).contains(&ratio),
    }
}

/// `kindOfShape`
pub fn kind_of_shape(w: u32, h: u32) -> Option<&'static str> {
    ["frames", "effects", "decorations", "nameplates"]
        .into_iter()
        .find(|k| art_fits(k, w, h))
}

/// `nameOfPath`
pub fn name_of_path(path: &str) -> String {
    let file = path.rsplit('/').next().unwrap_or(path);
    let base = match file.rfind('.') {
        Some(i) => &file[..i],
        None => file,
    };
    let words = base
        .split(['_', '-', '.', ' '])
        .filter(|w| !w.is_empty())
        .collect::<Vec<_>>()
        .join(" ");
    let mut chars = words.chars();
    let named = match chars.next() {
        Some(c) => c.to_uppercase().chain(chars).collect::<String>(),
        None => String::new(),
    };
    named
        .chars()
        .take(NAME_MAX)
        .collect::<String>()
        .trim()
        .to_owned()
}

/// `PackProblem` (the ones a native read can find)
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Problem {
    Name,
    Type,
    Size,
    Dimension,
    Shape,
    FrameSize,
    Unreadable,
    Video,
    Closed,
}

fn problem_words(p: Problem, dimension: i64) -> String {
    match p {
        Problem::Name => t("Name needs 2 to 32 characters").into_owned(),
        Problem::Type => t("Format not allowed").into_owned(),
        Problem::Size => t("File too large").into_owned(),
        Problem::Dimension => zrzur_i18n::t_args(
            "Larger than {COMMUNITY_MAX_DIMENSION} px",
            &[("COMMUNITY_MAX_DIMENSION", zrzur_i18n::Arg::Int(dimension))],
        ),
        Problem::Shape => t("Must be 9:16").into_owned(),
        Problem::FrameSize => t("Must be 800 × 1020 px").into_owned(),
        Problem::Unreadable => t("Can't be read").into_owned(),
        Problem::Video => {
            t("This video can't be read. Export it again as a VP8 or VP9 WebM.").into_owned()
        }
        Problem::Closed => t("This type isn't open yet").into_owned(),
    }
}

/// One file of the pack.
pub struct Row {
    pub entry: ZipEntry,
    pub mime: &'static str,
    pub name: Entity<InputState>,
    pub folder_kind: Option<&'static str>,
    pub kind: Option<&'static str>,
    pub include: bool,
    pub size: Option<(u32, u32)>,
    pub picture: Option<Arc<Image>>,
    pub bytes: Option<Vec<u8>>,
    /// waiting, sending, sent, limit, failed
    pub sent: Option<&'static str>,
    pub error: Option<String>,
}

pub struct Pack {
    studio: WeakEntity<Studio>,
    state: Entity<crate::state::AppState>,
    archive: Option<String>,
    rows: Vec<Row>,
    cut: bool,
    reading: bool,
    failure: Option<String>,
    pack_kind: &'static str,
    publish: bool,
    shown: Option<usize>,
    sending: bool,
    finished: bool,
    own: Option<&'static str>,
    others: Option<bool>,
    ai: Option<bool>,
    confirmed: bool,
    others_text: Entity<InputState>,
    ai_text: Entity<InputState>,
    _subs: Vec<gpui::Subscription>,
}

impl Pack {
    pub fn new(
        studio: &Studio,
        weak: WeakEntity<Studio>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let others_text = cx.new(|cx| InputState::new(window, cx));
        let ai_text = cx.new(|cx| InputState::new(window, cx));
        let subs = vec![
            cx.subscribe_in(
                &others_text,
                window,
                |_: &mut Self, _, _: &InputEvent, _, cx| cx.notify(),
            ),
            cx.subscribe_in(
                &ai_text,
                window,
                |_: &mut Self, _, _: &InputEvent, _, cx| cx.notify(),
            ),
        ];
        Self {
            studio: weak,
            state: studio.state.clone(),
            archive: None,
            rows: vec![],
            cut: false,
            reading: false,
            failure: None,
            pack_kind: "decorations",
            publish: false,
            shown: None,
            sending: false,
            finished: false,
            own: None,
            others: None,
            ai: None,
            confirmed: false,
            others_text,
            ai_text,
            _subs: subs,
        }
    }

    fn kinds(&self, cx: &App) -> Vec<&'static str> {
        let (effects, frames) = self
            .studio
            .upgrade()
            .map(|s| (s.read(cx).effects(cx), s.read(cx).frames(cx)))
            .unwrap_or((false, false));
        KINDS
            .into_iter()
            .filter(|k| (*k != "effects" || effects) && (*k != "frames" || frames))
            .collect()
    }

    fn limits(&self, cx: &App) -> Option<Value> {
        self.studio.upgrade().and_then(|s| s.read(cx).limits())
    }

    /// `kindOfItem`
    fn kind_of(&self, row: &Row) -> &'static str {
        row.kind
            .or(row.folder_kind)
            .or_else(|| row.size.and_then(|(w, h)| kind_of_shape(w, h)))
            .unwrap_or(self.pack_kind)
    }

    /// `packProblem`
    fn problem(&self, row: &Row, cx: &App) -> Option<Problem> {
        let name = row.name.read(cx).value().trim().chars().count();
        if !(NAME_MIN..=NAME_MAX).contains(&name) {
            return Some(Problem::Name);
        }
        let kind = self.kind_of(row);
        if !self.kinds(cx).contains(&kind) {
            return Some(Problem::Closed);
        }
        if row.mime == "video/webm" {
            return Some(Problem::Video);
        }
        let limits = self.limits(cx);
        let lim = |k: &str, d: u64| {
            limits
                .as_ref()
                .and_then(|l| l.get(k))
                .and_then(Value::as_u64)
                .unwrap_or(d)
        };
        let most = if kind == "effects" {
            lim("effect_max_bytes", 2_000_000)
        } else {
            lim("max_bytes", 2_500_000)
        };
        if row.entry.size > most {
            return Some(Problem::Size);
        }
        let (w, h) = row.size?;
        if w == 0 || h == 0 {
            return Some(Problem::Unreadable);
        }
        if kind == "frames" && !(w == 800 && h == 1020) {
            return Some(Problem::FrameSize);
        }
        if kind == "effects" && !art_fits("effects", w, h) {
            return Some(Problem::Shape);
        }
        if kind != "frames" && w.max(h) as u64 > lim("max_dimension", 1024) {
            return Some(Problem::Dimension);
        }
        None
    }

    /// `designsLeft`
    fn left(&self, cx: &App) -> Option<i64> {
        let st = self.studio.upgrade()?;
        let st = st.read(cx);
        let p = st.perms()?;
        if p.get("unlimited_designs").and_then(Value::as_bool) == Some(true) {
            return None;
        }
        let kept = st.items().len() as i64;
        let total = p
            .get("max_designs")
            .and_then(Value::as_i64)
            .map(|m| (m - kept).max(0));
        let today = p
            .get("max_designs_per_day")
            .and_then(Value::as_i64)
            .map(|m| (m - p.get("designs_today").and_then(Value::as_i64).unwrap_or(0)).max(0));
        match (total, today) {
            (Some(a), Some(b)) => Some(a.min(b)),
            (a, b) => a.or(b),
        }
    }

    /// The rows that go when sent (`going`)
    fn going(&self, cx: &App) -> Vec<usize> {
        let ok: Vec<usize> = (0..self.rows.len())
            .filter(|&i| {
                self.rows[i].include
                    && self.rows[i].sent != Some("sent")
                    && self.problem(&self.rows[i], cx).is_none()
            })
            .collect();
        match self.left(cx) {
            Some(n) => ok.into_iter().take(n.max(0) as usize).collect(),
            None => ok,
        }
    }

    /// `promise`: the rights, when every question is answered
    fn promise(&self, cx: &App) -> Option<Value> {
        let source = self.own == Some("licensed") || self.others == Some(true);
        let others_text = self.others_text.read(cx).value().trim().to_owned();
        let ai_text = self.ai_text.read(cx).value().trim().to_owned();
        if self.own.is_none()
            || (self.own != Some("licensed") && self.others.is_none())
            || self.ai.is_none()
            || !self.confirmed
        {
            return None;
        }
        if (source && others_text.chars().count() < 3)
            || (self.ai == Some(true) && ai_text.chars().count() < 2)
        {
            return None;
        }
        let mut r = json!({ "confirmed": true, "terms_version": super::design::TERMS });
        if source {
            r["third_party"] = Value::String(others_text.chars().take(280).collect());
        }
        if self.ai == Some(true) {
            r["ai_parts"] = Value::String(ai_text.chars().take(280).collect());
        }
        Some(r)
    }

    fn choose(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let rx = cx.prompt_for_paths(PathPromptOptions {
            files: true,
            directories: false,
            multiple: false,
            prompt: Some(t("Choose a file").into_owned().into()),
        });
        cx.spawn_in(window, async move |this, cx| {
            if let Ok(Ok(Some(paths))) = rx.await
                && let Some(path) = paths.into_iter().next()
            {
                let _ = this.update_in(cx, |this, window, cx| this.open(path, window, cx));
            }
        })
        .detach();
    }

    /// `open`: read the ZIP, list its designs, read each picture's size
    /// (off the UI thread; only the designs' own bytes are held).
    pub fn open(&mut self, path: std::path::PathBuf, window: &mut Window, cx: &mut Context<Self>) {
        if self.sending || self.reading {
            return;
        }
        self.failure = None;
        self.finished = false;
        self.shown = None;
        self.reading = true;
        cx.notify();
        let name = path
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default();
        let task = cx.background_spawn(async move { read_pack(&path) });
        cx.spawn_in(window, async move |this, cx| {
            let read = task.await;
            let _ = this.update_in(cx, |this, window, cx| this.opened(name, read, window, cx));
        })
        .detach();
    }

    fn opened(
        &mut self,
        name: String,
        read: Result<(Vec<Read1>, bool), bool>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.reading = false;
        let (designs, cut) = match read {
            Ok(r) => r,
            Err(zip) => {
                self.rows.clear();
                self.archive = None;
                self.failure = Some(
                    if zip {
                        t("This ZIP can't be read. It may be damaged.")
                    } else {
                        t("That isn't a ZIP file.")
                    }
                    .into_owned(),
                );
                cx.notify();
                return;
            }
        };
        self.cut = cut;
        self.archive = Some(name);
        let mut rows = vec![];
        for Read1 {
            entry,
            mime,
            data,
            size,
            picture,
        } in designs
        {
            let title = name_of_path(&entry.path);
            let input = cx.new(|cx| InputState::new(window, cx).default_value(title));
            self._subs.push(cx.subscribe_in(
                &input,
                window,
                |_: &mut Self, st, ev: &InputEvent, window, cx| {
                    if let InputEvent::Change = ev {
                        let v = st.read(cx).value().to_string();
                        if v.chars().count() > NAME_MAX {
                            let cut: String = v.chars().take(NAME_MAX).collect();
                            st.update(cx, |s, cx| s.set_value(cut, window, cx));
                        }
                        cx.notify();
                    }
                },
            ));
            rows.push(Row {
                folder_kind: kind_of_path(&entry.path),
                entry,
                mime,
                name: input,
                kind: None,
                include: true,
                size,
                picture,
                bytes: data,
                sent: None,
                error: None,
            });
        }
        self.rows = rows;
        if self.rows.is_empty() {
            self.failure =
                Some(t("No designs in this ZIP. Use PNG, GIF, WebP or WebM files.").into_owned());
        }
        cx.notify();
    }

    /// `send`: one after another: upload, then create (as a draft or published).
    fn send(&mut self, cx: &mut Context<Self>) {
        let list = self.going(cx);
        if self.sending || list.is_empty() {
            return;
        }
        let promise = self.promise(cx);
        if self.publish && promise.is_none() {
            return;
        }
        let Some(api) = self.state.read(cx).api.clone() else {
            return;
        };
        let files = self
            .state
            .read(cx)
            .config
            .as_ref()
            .and_then(|c| c.files_url())
            .unwrap_or_default();
        self.sending = true;
        self.finished = false;
        let chosen: BTreeSet<usize> = list.iter().copied().collect();
        for (i, row) in self.rows.iter_mut().enumerate() {
            row.error = None;
            row.sent = chosen.contains(&i).then_some("waiting");
        }
        let jobs: Vec<(usize, &'static str, String, String, Vec<u8>, &'static str)> = list
            .iter()
            .map(|&i| {
                let row = &self.rows[i];
                let file = row
                    .entry
                    .path
                    .rsplit('/')
                    .next()
                    .unwrap_or("design")
                    .to_owned();
                let mime = if row.mime == "image/apng" {
                    "image/png"
                } else {
                    row.mime
                };
                (
                    i,
                    self.kind_of(row),
                    row.name.read(cx).value().trim().to_owned(),
                    file,
                    row.bytes.clone().unwrap_or_default(),
                    mime,
                )
            })
            .collect();
        let publish = self.publish;
        cx.notify();
        cx.spawn(async move |this: WeakEntity<Self>, cx: &mut gpui::AsyncApp| {
            let mut stopped = false;
            for (i, kind, name, file, bytes, mime) in jobs {
                if stopped {
                    let _ = this.update(cx, |p, cx| {
                        p.rows[i].sent = Some("limit");
                        cx.notify();
                    });
                    continue;
                }
                let _ = this.update(cx, |p, cx| {
                    p.rows[i].sent = Some("sending");
                    cx.notify();
                });
                let (api, files, promise) = (api.clone(), files.clone(), promise.clone());
                let tag = if kind == "effects" { "effects" } else { "decorations" };
                let result = crate::runtime::run(async move {
                    let id = api.upload(&files, tag, &file, &bytes, mime).await?;
                    let mut body = json!({ "name": name, "file": id, "submit": publish });
                    if publish && let Some(p) = promise {
                        body["rights"] = p;
                    }
                    api.publish_community_item(kind, body).await
                })
                .await;
                let limit = matches!(&result, Ok(Err(e)) if matches!(e.kind().as_deref(), Some("TooManyCommunityItems") | Some("DailyLimitReached")) || e.status() == Some(429));
                stopped |= limit;
                let _ = this.update(cx, |p, cx| {
                    match result {
                        Ok(Ok(_)) => p.rows[i].sent = Some("sent"),
                        _ if limit => p.rows[i].sent = Some("limit"),
                        Ok(Err(e)) => {
                            p.rows[i].sent = Some("failed");
                            p.rows[i].error = Some(crate::ui::modals::error_message(&e));
                        }
                        Err(e) => {
                            p.rows[i].sent = Some("failed");
                            p.rows[i].error = Some(e.to_string());
                        }
                    }
                    cx.notify();
                });
            }
            let _ = this.update(cx, |p, cx| {
                p.sending = false;
                p.finished = true;
                if let Some(st) = p.studio.upgrade() {
                    st.update(cx, |st, cx| {
                        st.load_mine(cx);
                        st.refresh_perms(cx);
                    });
                }
                cx.notify();
            });
        })
        .detach();
    }

    /// Debug builds: `studio-pack-open <zip>`, `studio-pack-publish [off]`,
    /// `studio-pack-look <n>`, `studio-pack-send`, and the rights as the editor's.
    pub fn dev(&mut self, name: &str, arg: &str, window: &mut Window, cx: &mut Context<Self>) {
        let arg = arg.trim();
        match name {
            "studio-pack-open" => self.open(arg.into(), window, cx),
            "studio-pack-publish" => self.publish = arg != "off",
            "studio-pack-look" => {
                self.shown = arg.parse().ok().filter(|n: &usize| *n < self.rows.len())
            }
            "studio-pack-send" => self.send(cx),
            "studio-own" => {
                self.own = Some(if arg == "licensed" {
                    "licensed"
                } else {
                    "mine"
                })
            }
            "studio-others" => self.others = Some(arg == "yes"),
            "studio-ai" => self.ai = Some(arg == "yes"),
            "studio-confirm" => self.confirmed = arg != "off",
            _ => {}
        }
        cx.notify();
    }
}

fn option(
    id: impl Into<gpui::ElementId>,
    label: String,
    on: bool,
    set: impl Fn(&mut Pack) + 'static,
    me: WeakEntity<Pack>,
) -> AnyElement {
    hrow()
        .id(id.into())
        .min_h(px(36.))
        .px(px(12.))
        .items_center()
        .rounded(px(8.))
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
        .text_size(px(14.))
        .text_color(tok::fg_primary())
        .cursor_pointer()
        .on_click(move |_, _, cx| {
            let _ = me.update(cx, |p, cx| {
                set(p);
                cx.notify();
            });
        })
        .child(label)
        .into_any_element()
}

/// (lane inputs) the app's one field look, 280 wide and 36 high
fn field_box(
    id: &'static str,
    state: &gpui::Entity<gpui_component::input::InputState>,
    window: &mut Window,
    cx: &mut gpui::App,
) -> AnyElement {
    use crate::ui::kit::text_field::{FieldLook, field_box, field_radius};
    field_box(id, state, FieldLook::default(), false, window, cx)
        .w(px(280.))
        .min_h(px(36.))
        .rounded(px(field_radius(36.)))
        .text_size(px(14.))
        .into_any_element()
}

impl Render for Pack {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let p = crate::ui::colors(cx);
        let me = cx.entity().downgrade();
        let narrow = f32::from(window.viewport_size().width) - 72. - 64. < 900.;
        let limits = self.limits(cx);
        let dimension = limits
            .as_ref()
            .and_then(|l| l.get("max_dimension"))
            .and_then(Value::as_i64)
            .unwrap_or(1024);
        let kinds = self.kinds(cx);
        let (st1, st2) = (self.studio.clone(), self.studio.clone());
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
                    "studio-back".into(),
                    t("Creator Studio").into_owned(),
                    Box::new(move |_: &mut Window, cx: &mut App| {
                        if let Some(s) = st2.upgrade() {
                            s.update(cx, |s, cx| s.go(Place::Home, cx));
                        }
                    }),
                ),
            ],
            t("Upload pack").into_owned(),
        );
        let head = parts::page_head(t("Upload pack"), None, vec![]);

        // ---- the pack section
        let cm = me.clone();
        let file_row = sp::row(
            "pack-file",
            self.archive
                .clone()
                .unwrap_or_else(|| t("Drop your ZIP file here").into_owned()),
        )
        .icon_el(crate::ui::kit::icon("archive", 20., tok::fg_secondary()))
        .description(
            (if self.reading {
                t("Reading…")
            } else {
                t("PNG, animated PNG, GIF, WebP or WebM (video)")
            })
            .into_owned(),
        )
        .control(
            Button::new("pack-choose")
                .variant(if self.archive.is_some() {
                    ButtonVariant::Tonal
                } else {
                    ButtonVariant::Filled
                })
                .label(
                    (if self.archive.is_some() {
                        t("Choose another")
                    } else {
                        t("Choose a file")
                    })
                    .into_owned(),
                )
                .disabled(self.sending)
                .on_click(move |_, window, cx| {
                    let _ = cm.update(cx, |p, cx| p.choose(window, cx));
                }),
        );
        let km = me.clone();
        let type_row = sp::row("pack-type", t("Type").into_owned())
            .description(t("For files outside a type folder").into_owned())
            .control(sp::segmented(
                &p,
                "pack-kind",
                &self.pack_kind,
                kinds
                    .iter()
                    .map(|k| (*k, parts::kind_word(k).into(), None))
                    .collect(),
                move |v, _, cx| {
                    let _ = km.update(cx, |p, cx| {
                        p.pack_kind = v;
                        cx.notify();
                    });
                },
            ));
        let send_as = {
            let card = |id: &'static str,
                        icon: &'static str,
                        title: String,
                        text: String,
                        on: bool,
                        publish: bool| {
                let m = me.clone();
                hrow()
                    .id(id)
                    .flex_1()
                    .min_w(px(220.))
                    .items_start()
                    .gap(px(12.))
                    .p(px(14.))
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
                        let _ = m.update(cx, |p, cx| {
                            if !p.sending {
                                p.publish = publish;
                                cx.notify();
                            }
                        });
                    })
                    .child(crate::ui::kit::icon(
                        icon,
                        20.,
                        if on {
                            tok::accent_text()
                        } else {
                            tok::fg_secondary()
                        },
                    ))
                    .child(
                        v_flex()
                            .flex_1()
                            .min_w_0()
                            .gap(px(2.))
                            .child(
                                div()
                                    .text_size(px(14.))
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_color(tok::fg_primary())
                                    .child(title),
                            )
                            .child(
                                div()
                                    .text_size(px(13.))
                                    .line_height(px(20.))
                                    .text_color(tok::fg_secondary())
                                    .child(parts::says(text)),
                            ),
                    )
            };
            v_flex()
                .w_full()
                .gap(px(10.))
                .px(px(16.))
                .py(px(12.))
                .child(
                    kit::start(div())
                        .text_size(px(14.))
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(tok::fg_primary())
                        .child(t("What happens to these designs?").into_owned()),
                )
                .child(
                    hrow()
                        .w_full()
                        .flex_wrap()
                        .gap(px(10.))
                        .child(card(
                            "pack-send-drafts",
                            "file-text",
                            t("Keep as drafts").into_owned(),
                            t("Only you see them. Publish them later from the studio.")
                                .into_owned(),
                            !self.publish,
                            false,
                        ))
                        .child(card(
                            "pack-send-publish",
                            "paper-plane-tilt",
                            t("Publish").into_owned(),
                            t("For everyone to use. You confirm your rights below.").into_owned(),
                            self.publish,
                            true,
                        )),
                )
        };
        let left = self.left(cx);
        let limit_row = sp::row("pack-limit", t("Of your design limit").into_owned())
            .icon_el(crate::ui::kit::icon(
                if left.is_none() { "crown" } else { "clock" },
                20.,
                tok::fg_secondary(),
            ))
            .control(
                div()
                    .text_size(px(15.))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(tok::fg_primary())
                    .child(match left {
                        None => "∞".to_owned(),
                        Some(n) => num(n),
                    }),
            );
        let pack_section = sp::section(t("Pack").into_owned())
            .row(file_row)
            .row(type_row)
            .child(send_as)
            .row(limit_row)
            .render(&p);

        // ---- the designs
        let total = self.rows.len();
        let sent = self.rows.iter().filter(|r| r.sent == Some("sent")).count();
        let failed = self
            .rows
            .iter()
            .filter(|r| r.sent == Some("failed"))
            .count();
        let going = self.going(cx);
        let all_on = total > 0 && self.rows.iter().all(|r| r.include);
        let some_on = self.rows.iter().any(|r| r.include);
        let am = me.clone();
        let sending = self.sending;
        let aside = hrow()
            .items_center()
            .gap(px(12.))
            .child(
                div()
                    .text_size(px(13.))
                    .text_color(tok::fg_muted())
                    .child(format!(
                        "{} / {}",
                        num((going.len() + sent) as i64),
                        num(total as i64)
                    )),
            )
            .child(parts::pick_box(
                "pack-all",
                all_on,
                some_on && !all_on,
                sending,
                Some(div().child(t("Select all").into_owned()).into_any_element()),
                move |on, _, cx| {
                    let _ = am.update(cx, |p, cx| {
                        for r in p.rows.iter_mut().filter(|r| r.sent != Some("sent")) {
                            r.include = on;
                        }
                        cx.notify();
                    });
                },
            ));
        let cards: Vec<AnyElement> = self
            .rows
            .iter()
            .enumerate()
            .map(|(i, row)| {
                let problem = row.include.then(|| self.problem(row, cx)).flatten();
                let kind = self.kind_of(row);
                let (lm, pm, km) = (me.clone(), me.clone(), me.clone());
                let looking = self.shown == Some(i);
                let picture = div()
                    .id(sid("pack-look", &i.to_string()))
                    .relative()
                    .w_full()
                    .h(px(120.))
                    .flex()
                    .items_center()
                    .justify_center()
                    .rounded(px(8.))
                    .overflow_hidden()
                    .bg(super::home::art_ground())
                    .when(looking, |d| d.border_2().border_color(tok::focus()))
                    .cursor_pointer()
                    .on_click(move |_, _, cx| {
                        let _ = lm.update(cx, |p, cx| {
                            p.shown = Some(i);
                            cx.notify();
                        });
                    })
                    .child(match &row.picture {
                        Some(pic) => img(pic.clone())
                            .size_full()
                            .object_fit(ObjectFit::Contain)
                            .into_any_element(),
                        None => crate::ui::kit::icon("image", 24., tok::fg_muted()),
                    })
                    .child(
                        div()
                            .absolute()
                            .top(px(6.))
                            .when(crate::ui::is_rtl(), |d| d.right(px(6.)))
                            .when(!crate::ui::is_rtl(), |d| d.left(px(6.)))
                            .child(parts::pick_box(
                                sid("pack-pick", &i.to_string()),
                                row.include,
                                false,
                                sending || row.sent == Some("sent"),
                                None,
                                move |on, _, cx| {
                                    let _ = pm.update(cx, |p, cx| {
                                        p.rows[i].include = on;
                                        cx.notify();
                                    });
                                },
                            )),
                    );
                let kinds2 = kinds.clone();
                // the type: the web's select (lane controls: the app's one select)
                let kind_chip = crate::ui::kit::Select::new(
                    sid("pack-kind", &i.to_string()),
                    Some(kind),
                    kinds
                        .iter()
                        .map(|k| crate::ui::kit::SelectOption::new(*k, parts::kind_word(k)))
                        .collect(),
                )
                .compact()
                .menu_min_w(160.)
                .on_change(move |v, _, cx| {
                    let picked = kinds2.iter().copied().find(|k| *k == &*v);
                    let _ = km.update(cx, |p, cx| {
                        p.rows[i].kind = picked;
                        cx.notify();
                    });
                });
                let state: AnyElement = match row.sent {
                    Some("waiting") => div().child(t("Waiting").into_owned()).into_any_element(),
                    Some("sending") => div().child(t("Sending…").into_owned()).into_any_element(),
                    Some("sent") => hrow()
                        .gap(px(4.))
                        .items_center()
                        .text_color(tok::success())
                        .child(crate::ui::kit::icon("check", 14., tok::success()))
                        .child(t("Sent").into_owned())
                        .into_any_element(),
                    Some("limit") => div()
                        .text_color(tok::danger())
                        .child(t("Limit reached").into_owned())
                        .into_any_element(),
                    Some("failed") => div()
                        .text_color(tok::danger())
                        .child(
                            row.error
                                .clone()
                                .unwrap_or_else(|| t("Failed").into_owned()),
                        )
                        .into_any_element(),
                    _ => match problem {
                        Some(pr) => div()
                            .text_color(tok::danger())
                            .child(problem_words(pr, dimension))
                            .into_any_element(),
                        None => div()
                            .child(match row.size {
                                Some((w, h)) if w > 0 => format!("{w} × {h}"),
                                _ => t("Ready").into_owned(),
                            })
                            .into_any_element(),
                    },
                };
                v_flex()
                    .w(px(200.))
                    .gap(px(8.))
                    .p(px(10.))
                    .rounded(px(12.))
                    .border_1()
                    .border_color(if problem.is_some() {
                        tok::danger()
                    } else {
                        tok::border_subtle()
                    })
                    .bg(tok::box_bg())
                    .when(!row.include, |d| d.opacity(0.55))
                    .child(picture)
                    .child(crate::ui::kit::text_field::input_field(
                        ("pack-row-name", row.name.entity_id()),
                        &row.name,
                        crate::ui::kit::text_field::FieldLook::default()
                            .height(32.)
                            .text_size(13.),
                        false,
                        window,
                        cx,
                    ))
                    .child(kind_chip)
                    .child(
                        div()
                            .min_h(px(20.))
                            .text_size(px(12.))
                            .text_color(tok::fg_muted())
                            .child(state),
                    )
                    .into_any_element()
            })
            .collect();
        let designs = (total > 0).then(|| {
            sp::section(t("Designs").into_owned())
                .aside(aside)
                .child(
                    hrow()
                        .w_full()
                        .flex_wrap()
                        .gap(px(12.))
                        .p(px(12.))
                        .children(cards),
                )
                .render(&p)
        });

        // ---- the rights (publishing only)
        let rights = (self.publish && total > 0).then(|| {
            let yes_no = |id: &'static str, value: Option<bool>, set: fn(&mut Pack, bool)| {
                let (a, b) = (me.clone(), me.clone());
                hrow()
                    .gap(px(8.))
                    .child(option(sid(id, "no"), t("No").into_owned(), value == Some(false), move |p| set(p, false), a))
                    .child(option(sid(id, "yes"), t("Yes").into_owned(), value == Some(true), move |p| set(p, true), b))
            };
            let (a, b) = (me.clone(), me.clone());
            let mut sec = sp::section(t("Rights").into_owned()).row(
                sp::row("pack-own", t("Did you make this work?").into_owned()).control(
                    hrow()
                        .gap(px(8.))
                        .child(option("pack-own-mine", t("Yes, I made it myself").into_owned(), self.own == Some("mine"), |p| p.own = Some("mine"), a))
                        .child(option("pack-own-licensed", t("I hold a licence to share it").into_owned(), self.own == Some("licensed"), |p| {
                            p.own = Some("licensed");
                            p.others = None;
                        }, b)),
                ),
            );
            if self.own != Some("licensed") {
                sec = sec.row(sp::row("pack-others", t("Does it include parts made by others?").into_owned()).control(yes_no("pack-others", self.others, |p, v| p.others = Some(v))));
            }
            if self.own == Some("licensed") || self.others == Some(true) {
                sec = sec.row(sp::row("pack-others-text", t("Source and licence").into_owned()).control(field_box("pack-others-text-field", &self.others_text, window, cx)));
            }
            sec = sec.row(sp::row("pack-ai", t("Does it include parts made with AI tools?").into_owned()).control(yes_no("pack-ai", self.ai, |p, v| p.ai = Some(v))));
            if self.ai == Some(true) {
                sec = sec.row(sp::row("pack-ai-text", t("Which parts and which tool").into_owned()).control(field_box("pack-ai-text-field", &self.ai_text, window, cx)));
            }
            let has_effect = self.rows.iter().any(|r| r.include && self.kind_of(r) == "effects");
            let words = if has_effect {
                "I confirm this is true, the work shows no real person, and I accept the <0>Creator Terms</0> (version {CREATOR_TERMS_VERSION})."
            } else {
                "I confirm this is true, the work shows no real person without their consent, and I accept the <0>Creator Terms</0> (version {CREATOR_TERMS_VERSION})."
            };
            let sentence = zrzur_i18n::t_args(words, &[("CREATOR_TERMS_VERSION", zrzur_i18n::Arg::Str(super::design::TERMS.into()))]).replace("<0>", "").replace("</0>", "");
            let cfm = me.clone();
            sec = sec.child(div().px(px(16.)).py(px(12.)).child(parts::pick_box("pack-confirm", self.confirmed, false, false, Some(div().text_size(px(14.)).line_height(px(22.)).child(sentence).into_any_element()), move |on, _, cx| {
                let _ = cfm.update(cx, |p, cx| {
                    p.confirmed = on;
                    cx.notify();
                });
            })));
            sec.render(&p)
        });

        // ---- the bar
        let blocked = self
            .rows
            .iter()
            .filter(|r| r.include && r.sent != Some("sent") && self.problem(r, cx).is_some())
            .count();
        let ok = self
            .rows
            .iter()
            .filter(|r| r.include && r.sent != Some("sent") && self.problem(r, cx).is_none())
            .count();
        let over = ok.saturating_sub(going.len());
        let mut summary: Vec<String> = vec![];
        if blocked > 0 {
            summary.push(crate::ui::tf(
                "{0, plural, one {# needs fixing} other {# need fixing}}",
                &[kit::n(blocked as i64)],
            ));
        }
        if over > 0 {
            summary.push(crate::ui::tf(
                "{0, plural, one {# over your limit} other {# over your limit}}",
                &[kit::n(over as i64)],
            ));
        }
        if self.finished {
            summary.push(crate::ui::tf(
                "{0} sent, {1} failed",
                &[kit::n(sent as i64), kit::n(failed as i64)],
            ));
        }
        let (bm, sm) = (self.studio.clone(), me.clone());
        let label = if sending {
            crate::ui::tf(
                "Sending {0} of {1}…",
                &[
                    kit::n((sent + failed + 1) as i64),
                    kit::n(going.len().max(sent + failed + 1) as i64),
                ],
            )
        } else if self.publish {
            crate::ui::tf(
                "{0, plural, one {Publish # design} other {Publish # designs}}",
                &[kit::n(going.len() as i64)],
            )
        } else {
            crate::ui::tf(
                "{0, plural, one {Save # draft} other {Save # drafts}}",
                &[kit::n(going.len() as i64)],
            )
        };
        let bar = hrow()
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
            .child(
                div()
                    .text_size(px(13.))
                    .text_color(tok::fg_muted())
                    .child(summary.join(" · ")),
            )
            .child(
                hrow()
                    .gap(px(8.))
                    .child(
                        Button::new("pack-back")
                            .variant(ButtonVariant::Text)
                            .label(t("Back").into_owned())
                            .disabled(sending)
                            .on_click(move |_, _, cx| {
                                if let Some(s) = bm.upgrade() {
                                    s.update(cx, |s, cx| s.go(Place::Home, cx));
                                }
                            }),
                    )
                    .child(
                        Button::new("pack-send")
                            .variant(ButtonVariant::Filled)
                            .label(label)
                            .disabled(
                                sending
                                    || self.reading
                                    || going.is_empty()
                                    || (self.publish && self.promise(cx).is_none()),
                            )
                            .on_click(move |_, _, cx| {
                                let _ = sm.update(cx, |p, cx| p.send(cx));
                            }),
                    ),
            );

        let mut body = v_flex()
            .id("studio-pack-body")
            .flex_1()
            .min_w_0()
            .gap(px(16.))
            .on_drop(
                cx.listener(|this, paths: &gpui::ExternalPaths, window, cx| {
                    if let Some(path) = paths.paths().first() {
                        this.open(path.clone(), window, cx);
                    }
                }),
            )
            .child(pack_section);
        if let Some(f) = self.failure.clone() {
            body = body.child(parts::callout(
                Tone::Error,
                None,
                Some(parts::says(f)),
                None,
            ));
        }
        if self.cut {
            body = body.child(parts::callout(
                Tone::Warning,
                None,
                Some(parts::says(zrzur_i18n::t_args(
                    "Only the first {PACK_MAX_ITEMS} designs are listed.",
                    &[(
                        "PACK_MAX_ITEMS",
                        zrzur_i18n::Arg::Str(num(PACK_MAX_ITEMS as i64).into()),
                    )],
                ))),
                None,
            ));
        }
        let body = body.children(designs).children(rights).child(bar);

        // ---- the preview aside
        let shown = self.shown.and_then(|i| self.rows.get(i));
        let preview = v_flex()
            .when(narrow, |d| d.w_full())
            .when(!narrow, |d| d.w(px(340.)).flex_none())
            .gap(px(12.))
            .child(
                kit::start(div())
                    .text_size(px(15.))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(tok::fg_primary())
                    .child(t("Preview").into_owned()),
            )
            .child(match shown.and_then(|r| r.picture.clone()) {
                Some(pic) => div()
                    .w_full()
                    .h(px(320.))
                    .p(px(24.))
                    .rounded(px(14.))
                    .bg(super::home::art_ground())
                    .child(img(pic).size_full().object_fit(ObjectFit::Contain))
                    .into_any_element(),
                None => v_flex()
                    .w_full()
                    .min_h(px(240.))
                    .items_center()
                    .justify_center()
                    .gap(px(8.))
                    .rounded(px(14.))
                    .border_1()
                    .border_color(tok::border_subtle())
                    .text_color(tok::fg_muted())
                    .child(crate::ui::kit::icon("sparkle", 28., tok::fg_muted()))
                    .child(
                        div()
                            .text_size(px(14.))
                            .child(t("Your designs show up here").into_owned()),
                    )
                    .into_any_element(),
            });
        let layout = if narrow {
            v_flex()
                .w_full()
                .gap(px(24.))
                .child(body)
                .child(preview)
                .into_any_element()
        } else {
            hrow()
                .w_full()
                .items_start()
                .gap(px(24.))
                .child(body)
                .child(preview)
                .into_any_element()
        };
        v_flex()
            .id("studio-pack")
            .w_full()
            .gap(px(24.))
            .child(crumbs)
            .child(head)
            .child(layout)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn model() {
        assert_eq!(kind_of_path("pack/Nameplates/a.png"), Some("nameplates"));
        assert_eq!(kind_of_path("a.png"), None);
        assert!(is_junk("__MACOSX/x.png"));
        assert!(is_junk("a/.hidden.png"));
        assert_eq!(name_of_path("dir/night_glow-2.png"), "Night glow 2");
        assert_eq!(type_of_path("x.WEBP"), Some("image/webp"));
        assert_eq!(kind_of_shape(1024, 192), Some("nameplates"));
        assert_eq!(kind_of_shape(1024, 1024), Some("decorations"));
    }

    // the ZIP reader's tests (stored, deflated, CRC, caps): zrzur_logic::common::zip_read
}
