//! The web's `components/ui/themes/typeScale.test.ts` (brand.md section 5):
//! one type scale for the whole app. Every `text_size(px(N))` in the
//! desktop sources uses a size of [`TYPE_SCALE`] (review item 14).
//!
//! The web's test checks only `fontSize: "Npx"` literals; sizes that its CSS
//! gets from `em`/`rem`, `clamp()` or plain CSS files are outside that rule,
//! and the native ports of those keep the computed number. They are listed
//! in [`PORTED`] with the web source they come from, one entry per file and
//! size; [`TO_CHECK`] holds the ones nobody has traced to the web yet (their
//! owners: map them to the scale or move them to `PORTED` with the source).
//! A new size anywhere else fails the test.

/// `TYPE_SCALE` of typeScale.test.ts.
pub const TYPE_SCALE: [f32; 12] = [10., 11., 12., 13., 14., 15., 16., 18., 20., 22., 24., 28.];

/// Sizes the web computes outside its `fontSize: "Npx"` rule:
/// (file under `src/`, size, web source).
pub const PORTED: &[(&str, f32, &str)] = &[
    (
        "ui/modals/moderation.rs",
        13.5,
        "TimeoutMember.tsx:110 0.9em of 15",
    ),
    (
        "ui/messages/folds.rs",
        12.8,
        "markdown/elements.ts:146 0.8em of 16",
    ),
    (
        "ui/messages/autocomplete.rs",
        14.4,
        "AutoComplete 0.9em of 16",
    ),
    (
        "ui/messages/autocomplete.rs",
        22.4,
        "AutoComplete emoji 1.4em of 16",
    ),
    (
        "ui/messages/media.rs",
        13.5,
        "messaging/elements/voice.css:242",
    ),
    (
        "ui/messages/media.rs",
        11.5,
        "messaging/elements/voice.css:247",
    ),
    (
        "ui/modals/plus_wings.rs",
        17.,
        "voice/dmCall/dmCall.css:543 (check)",
    ),
    (
        "ui/modals/plus_wings.rs",
        52.,
        "SuperchargeServer.tsx:1431 headline clamp(30px, 5vw, 52px)",
    ),
    (
        "ui/modals/plus_wings.rs",
        30.,
        "SuperchargeServer.tsx:1596 section h2 clamp(22px, 3vw, 30px)",
    ),
    (
        "ui/settings/plus_page.rs",
        32.,
        "PlusPage.tsx:590 clamp(26px, 3vw, 34px)",
    ),
    (
        "ui/discover.rs",
        36.,
        "discover/Hero.tsx:114 clamp(30px, 3.8cqw, 48px)",
    ),
];

/// Not traced to the web source yet (review item 14, 2026-12-15).
pub const TO_CHECK: &[(&str, f32)] = &[
    ("overlay/view.rs", 12.5),
    ("overlay/view.rs", 13.5),
    ("ui/discover_tournaments.rs", 36.),
    ("ui/teams.rs", 36.),
    // the team card's name (teams page); added 2026-12-20, no web source found
    ("ui/teams.rs", 17.),
    ("ui/modals/plus_wings.rs", 26.),
    ("ui/pages/lobby.rs", 26.),
    ("ui/pages/tournaments/bracket.rs", 9.),
    ("ui/pages/tournaments/match_view.rs", 32.),
    ("ui/pages/designs/guide.rs", 32.),
    ("ui/pages/designs/flock_stage.rs", 40.),
    ("ui/profile/designs.rs", 8.),
];

/// Whether `size` in `file` is allowed.
pub fn allowed(file: &str, size: f32) -> bool {
    let same = |a: f32, b: f32| (a - b).abs() < 0.01;
    TYPE_SCALE.iter().any(|s| same(*s, size))
        || PORTED.iter().any(|(f, s, _)| *f == file && same(*s, size))
        || TO_CHECK.iter().any(|(f, s)| *f == file && same(*s, size))
}

/// Every `text_size(px(N))` of a source text: the numbers.
pub fn sizes_in(text: &str) -> Vec<f32> {
    const NEEDLE: &str = "text_size(px(";
    let mut out = Vec::new();
    let mut rest = text;
    while let Some(i) = rest.find(NEEDLE) {
        rest = &rest[i + NEEDLE.len()..];
        let num: String = rest
            .chars()
            .take_while(|c| c.is_ascii_digit() || *c == '.')
            .collect();
        // only a literal closes right after the number (`px(13.)`)
        if !num.is_empty() && rest[num.len()..].starts_with("))") {
            if let Ok(v) = num.trim_end_matches('.').parse::<f32>() {
                out.push(v);
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::{Path, PathBuf};

    fn sources(dir: &Path, out: &mut Vec<PathBuf>) {
        for entry in std::fs::read_dir(dir).expect("src dir") {
            let path = entry.expect("entry").path();
            if path.is_dir() {
                sources(&path, out);
            } else if path.extension().is_some_and(|e| e == "rs") {
                out.push(path);
            }
        }
    }

    #[test]
    fn reads_literals_only() {
        assert_eq!(
            sizes_in(".text_size(px(13.)).x.text_size(px(12.8))"),
            vec![13., 12.8]
        );
        assert!(sizes_in(".text_size(px(size))").is_empty());
        assert!(sizes_in(".text_size(px(13. * k))").is_empty());
    }

    /// typeScale.test.ts "uses only sizes from the scale"
    #[test]
    fn uses_only_sizes_from_the_scale() {
        // the desktop crate's sources, also when this file is compiled into
        // the zrzur-logic test `desktop_type_scale` (which the build loop can't skip)
        let here = Path::new(env!("CARGO_MANIFEST_DIR"));
        let root = if here.join("src/ui/kit/type_scale.rs").exists() {
            here.join("src")
        } else {
            here.join("../../apps/desktop/src")
        };
        let mut files = Vec::new();
        sources(&root, &mut files);
        let mut off = Vec::new();
        for file in files {
            let rel = file
                .strip_prefix(&root)
                .expect("under src")
                .to_string_lossy()
                .replace('\\', "/");
            if rel == "ui/kit/type_scale.rs" {
                continue;
            }
            let text = std::fs::read_to_string(&file).expect("read");
            for size in sizes_in(&text) {
                if !allowed(&rel, size) {
                    off.push(format!("{rel}: {size}px"));
                }
            }
        }
        assert_eq!(off, Vec::<String>::new());
    }
}
