//! (lane rtlfix) Rows mirror in Arabic, as every `display: flex` row does
//! in a `dir="rtl"` page on the web. `kit::hrow()` is that row; a raw
//! `h_flex()` stays left to right. This test fails on a new raw `h_flex()`
//! outside `ui/kit`, unless the line says why it must not mirror
//! (`// ltr-ok: <reason>`: a left-to-right string, a code block, a row
//! that mirrors by its own `dir="auto"`, a scrolling strip, …).

#[cfg(test)]
mod tests {
    use std::path::{Path, PathBuf};

    fn sources(dir: &Path, out: &mut Vec<PathBuf>) {
        let Ok(entries) = std::fs::read_dir(dir) else { return };
        for e in entries.flatten() {
            let p = e.path();
            if p.is_dir() {
                sources(&p, out);
            } else if p.extension().is_some_and(|x| x == "rs") {
                out.push(p);
            }
        }
    }

    /// `path:line` of every raw `h_flex()` that is not marked `ltr-ok`
    fn unmarked(root: &Path) -> Vec<String> {
        let mut files = Vec::new();
        sources(root, &mut files);
        files.sort();
        let mut found = Vec::new();
        for f in files {
            let rel = f.strip_prefix(root).unwrap_or(&f).to_string_lossy().replace('\\', "/");
            // the kit builds `hrow` from it; this file names it
            if rel.starts_with("ui/kit/") || rel == "ui/rtl_rows.rs" {
                continue;
            }
            let Ok(text) = std::fs::read_to_string(&f) else { continue };
            for (i, line) in text.lines().enumerate() {
                let code = line.trim_start();
                if code.starts_with("//") {
                    continue;
                }
                if line.contains("h_flex()") && !line.contains("ltr-ok") {
                    found.push(format!("{rel}:{}", i + 1));
                }
            }
        }
        found
    }

    #[test]
    fn rows_mirror_in_arabic() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
        let found = unmarked(&root);
        assert!(
            found.is_empty(),
            "raw h_flex() rows do not mirror in Arabic: use crate::ui::kit::hrow(), or add `// ltr-ok: <reason>` \
             on the line when the web keeps it left to right:\n{}",
            found.join("\n")
        );
    }
}
