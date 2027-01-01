//! Maths in messages (`$$…$$`), as the web's `rehype-katex`: KaTeX's own
//! layout and fonts (katex-native, a Rust port), drawn as vector shapes so
//! a formula stays sharp at any zoom.
//!
//! A formula is user text: it is capped in length and size, a panic in the
//! layout is caught, and a formula that cannot be laid out stays as its
//! source text (the web shows the source too).

use std::cell::RefCell;
use std::collections::HashMap;
use std::sync::{Arc, OnceLock};

use gpui::{Hsla, Image, ImageFormat};
use katex_native::katex;
use resvg::usvg::{self, fontdb};

/// Longer sources are left as text.
const MAX_TEX: usize = 2000;
/// Formulas kept laid out (per window thread); cleared when full.
const MAX_CACHED: usize = 400;
/// KaTeX's `maxSize`: `\rule` and spacing commands cannot ask for more ems.
const MAX_EMS: f64 = 20.;
/// Wider or taller pictures are left as text (a formula built to cover
/// the screen).
const MAX_PX: f32 = 4000.;

pub struct Formula {
    pub image: Arc<Image>,
    pub width: f32,
    pub height: f32,
}

thread_local! {
    static CONTEXT: katex::KatexContext = katex::KatexContext::default();
    static CACHE: RefCell<HashMap<String, Option<Arc<Formula>>>> = RefCell::new(HashMap::new());
}

/// resvg's options with KaTeX's 20 fonts under their real styles (each
/// file calls itself upright and regular; see katex-native's README).
fn options() -> &'static usvg::Options<'static> {
    static OPTIONS: OnceLock<usvg::Options<'static>> = OnceLock::new();
    OPTIONS.get_or_init(|| {
        let mut db = fontdb::Database::new();
        for file in katex_native::FONTS {
            db.push_face_info(fontdb::FaceInfo {
                id: fontdb::ID::dummy(),
                source: fontdb::Source::Binary(Arc::new(file.data)),
                index: 0,
                families: vec![(
                    file.font.family.name().to_owned(),
                    fontdb::Language::English_UnitedStates,
                )],
                post_script_name: file.postscript_name(),
                style: if file.font.italic {
                    fontdb::Style::Italic
                } else {
                    fontdb::Style::Normal
                },
                weight: if file.font.bold {
                    fontdb::Weight::BOLD
                } else {
                    fontdb::Weight::NORMAL
                },
                stretch: fontdb::Stretch::Normal,
                monospaced: false,
            });
        }
        let mut options = usvg::Options {
            fontdb: Arc::new(db),
            ..usvg::Options::default()
        };
        // a formula never opens a file
        options.image_href_resolver.resolve_string = Box::new(|_, _| None);
        options
    })
}

/// `tex` laid out at `em` pixels per em in `color`; `display` for a block
/// formula. `None`: leave the source as text.
pub fn formula(tex: &str, display: bool, color: Hsla, em: f32) -> Option<Arc<Formula>> {
    let tex = tex.trim();
    if tex.is_empty() || tex.len() > MAX_TEX {
        return None;
    }
    let c = color.to_rgb();
    let css = format!(
        "rgba({},{},{},{:.3})",
        (c.r * 255.).round() as u8,
        (c.g * 255.).round() as u8,
        (c.b * 255.).round() as u8,
        c.a
    );
    let key = format!("{display}|{css}|{em}|{tex}");
    if let Some(hit) = CACHE.with(|c| c.borrow().get(&key).cloned()) {
        return hit;
    }
    let made = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        lay_out(tex, display, &css, em)
    }))
    .ok()
    .flatten();
    CACHE.with(|c| {
        let mut c = c.borrow_mut();
        if c.len() >= MAX_CACHED {
            c.clear();
        }
        c.insert(key, made.clone());
    });
    made
}

fn lay_out(tex: &str, display: bool, css: &str, em: f32) -> Option<Arc<Formula>> {
    let settings = katex::Settings::builder()
        .display_mode(display)
        .max_size(MAX_EMS)
        .build();
    let layout = CONTEXT
        .with(|ctx| katex_native::layout_with(ctx, tex, &settings))
        .ok()?;
    let source = katex_native::svg::to_svg(&layout, em as f64, css);
    let tree = usvg::Tree::from_str(&source, options()).ok()?;
    let (width, height) = (tree.size().width(), tree.size().height());
    if !(width > 0. && height > 0.) || width > MAX_PX || height > MAX_PX {
        return None;
    }
    // the text runs become paths here: the app's own SVG drawing has no
    // KaTeX fonts
    let svg = tree.to_string(&usvg::WriteOptions::default());
    Some(Arc::new(Formula {
        image: Arc::new(Image::from_bytes(ImageFormat::Svg, svg.into_bytes())),
        width,
        height,
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lays_out_a_fraction_as_shapes() {
        let f = formula(r"\frac{a}{b} + x^2", false, gpui::white(), 19.36).expect("laid out");
        assert!(f.width > 20. && f.height > 15.);
        let svg = String::from_utf8_lossy(f.image.bytes());
        assert!(svg.contains("<path") && !svg.contains("<text"), "{svg}");
    }

    /// A drawing somebody posts may name a file; on Windows that can be
    /// another computer. Neither the app's renderer nor ours looks there.
    #[test]
    fn a_drawing_never_opens_a_file() {
        let picture = std::env::temp_dir().join(format!("zrzur-svg-{}.svg", std::process::id()));
        std::fs::write(&picture, r#"<svg xmlns="http://www.w3.org/2000/svg" width="4" height="4"><rect width="4" height="4" fill="red"/></svg>"#).unwrap();
        let svg = format!(
            r#"<svg xmlns="http://www.w3.org/2000/svg" width="4" height="4"><image width="4" height="4" href="{}"/></svg>"#,
            picture.display()
        );
        let seen = |options: &usvg::Options| {
            usvg::Tree::from_data(svg.as_bytes(), options)
                .unwrap()
                .root()
                .children()
                .len()
        };
        // the library alone opens it: the test means something
        assert_eq!(seen(&usvg::Options::default()), 1);
        assert_eq!(seen(options()), 0);
        let app = gpui::SvgRenderer::new(Arc::new(()))
            .render_single_frame(svg.as_bytes(), 1.)
            .unwrap();
        assert!(app.as_bytes(0).unwrap().iter().all(|b| *b == 0));
        std::fs::remove_file(picture).unwrap();
    }

    #[test]
    fn bad_or_huge_input_stays_text() {
        assert!(formula(r"\frac{a}{", false, gpui::white(), 19.).is_none());
        assert!(formula(&"x".repeat(MAX_TEX + 1), false, gpui::white(), 19.).is_none());
        assert!(
            formula(r"\rule{100em}{1em}", false, gpui::white(), 19.)
                .is_none_or(|f| f.width <= MAX_PX)
        );
    }
}
