//! (K38 split) One colour helper each. `hex` (a `0xRRGGBB` colour) and
//! `mix` / `mix_straight` (CSS `color-mix`) live in `zrzur_design::tokens`
//! (`crate::theme::tokens`); screens use those instead of writing their
//! own. The copies below came before this rule and mean something else
//! (bytes to hex text, a theme file's field, a hue mix in another colour
//! space, a mix of rectangles); no new `fn hex` / `fn mix` may join them in
//! the app or a UI crate. The same check runs without cargo as
//! `tools/check-ui-copies.sh`.

#[cfg(test)]
mod tests {
    use std::path::{Path, PathBuf};

    /// Files that may define their own `fn hex` / `fn mix`, and how many.
    const KNOWN: &[(&str, usize)] = &[
        ("apps/desktop/src/platform/update.rs", 1),
        ("apps/desktop/src/platform/update/sig.rs", 1),
        ("apps/desktop/src/ui/pages/designs/data.rs", 1),
        ("apps/desktop/src/ui/pages/designs/dock.rs", 1),
        ("apps/desktop/src/ui/profile/avatar_tone.rs", 2),
        ("apps/desktop/src/ui/profile/tone.rs", 1),
        ("apps/desktop/src/ui/settings/server/server_tag.rs", 1),
        ("apps/desktop/src/ui/tabs/glide.rs", 1),
        // the home of both, and a theme file's "#RRGGBB" field
        ("crates/zrzur-design/src/tokens.rs", 2),
        ("crates/zrzur-design/src/saved.rs", 1),
    ];

    fn sources(dir: &Path, out: &mut Vec<PathBuf>) {
        let Ok(entries) = std::fs::read_dir(dir) else {
            return;
        };
        for e in entries.flatten() {
            let p = e.path();
            if p.is_dir() {
                sources(&p, out);
            } else if p.extension().is_some_and(|x| x == "rs") {
                out.push(p);
            }
        }
    }

    /// `fn hex` / `fn mix` definitions in one file's code.
    fn defs(text: &str) -> usize {
        text.lines()
            .map(str::trim_start)
            .filter(|l| !l.starts_with("//"))
            .filter(|l| {
                ["fn hex(", "fn hex<", "fn mix(", "fn mix<"]
                    .iter()
                    .any(|d| l.contains(d))
            })
            .count()
    }

    #[test]
    fn no_new_colour_helper_copies() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
        let mut dirs = vec![root.join("apps/desktop/src")];
        if let Ok(entries) = std::fs::read_dir(root.join("crates")) {
            for e in entries.flatten() {
                let name = e.file_name().to_string_lossy().into_owned();
                if name.starts_with("zrzur-ui-") || name == "zrzur-design" {
                    dirs.push(e.path().join("src"));
                }
            }
        }
        let mut files = Vec::new();
        for d in &dirs {
            sources(d, &mut files);
        }
        let mut bad = Vec::new();
        for f in files {
            let rel = f
                .strip_prefix(&root)
                .unwrap_or(&f)
                .to_string_lossy()
                .replace('\\', "/");
            if rel.ends_with("ui/no_copies.rs") {
                continue;
            }
            let n = defs(&std::fs::read_to_string(&f).unwrap_or_default());
            let allowed = KNOWN.iter().find(|(p, _)| *p == rel).map_or(0, |(_, n)| *n);
            if n > allowed {
                bad.push(format!("{rel}: {n} fn hex/mix (allowed {allowed})"));
            }
        }
        assert!(
            bad.is_empty(),
            "a new colour helper copy: use crate::theme::tokens::{{hex, mix, mix_straight}} (zrzur-design):\n{}",
            bad.join("\n")
        );
    }
}
