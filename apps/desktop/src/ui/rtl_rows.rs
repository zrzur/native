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

    /// `path:line` of every raw `h_flex()` that is not marked `ltr-ok`
    fn unmarked(root: &Path) -> Vec<String> {
        let mut files = Vec::new();
        sources(root, &mut files);
        files.sort();
        let mut found = Vec::new();
        for f in files {
            let rel = f
                .strip_prefix(root)
                .unwrap_or(&f)
                .to_string_lossy()
                .replace('\\', "/");
            // the kit builds `hrow` from it; this file names it
            if rel.starts_with("ui/kit/") || rel == "ui/rtl_rows.rs" {
                continue;
            }
            let Ok(text) = std::fs::read_to_string(&f) else {
                continue;
            };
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

    /// `path:line` of every `hrow()` packed with GPUI's own `justify_end()`
    /// or `justify_start()`: those are physical sides and stay where they
    /// are when the row turns around.
    fn packed_by_side(root: &Path) -> Vec<String> {
        let mut files = Vec::new();
        sources(root, &mut files);
        files.sort();
        let mut found = Vec::new();
        for f in files {
            let rel = f
                .strip_prefix(root)
                .unwrap_or(&f)
                .to_string_lossy()
                .replace('\\', "/");
            let Ok(text) = std::fs::read_to_string(&f) else {
                continue;
            };
            if rel == "ui/rtl_rows.rs" {
                continue;
            }
            for (at, call) in text.match_indices("hrow()") {
                if let Some(off) = side_call(&text[at + call.len()..]) {
                    let line = text[..at + call.len() + off].matches('\n').count() + 1;
                    found.push(format!("{rel}:{line}"));
                }
            }
        }
        found
    }

    /// Where the calls chained on a row (not those inside its children)
    /// name a physical side
    fn side_call(chain: &str) -> Option<usize> {
        let b = chain.as_bytes();
        let (mut depth, mut i) = (0i32, 0usize);
        while i < b.len() {
            match b[i] {
                b'/' if b.get(i + 1) == Some(&b'/') => {
                    while i < b.len() && b[i] != b'\n' {
                        i += 1;
                    }
                }
                b'"' => {
                    i += 1;
                    while i < b.len() && b[i] != b'"' {
                        i += if b[i] == b'\\' { 2 } else { 1 };
                    }
                }
                b'(' | b'[' | b'{' => depth += 1,
                b')' | b']' | b'}' => {
                    depth -= 1;
                    if depth < 0 {
                        return None;
                    }
                }
                b';' | b',' if depth == 0 => return None,
                b'.' if depth == 0
                    && (b[i..].starts_with(b".justify_end()")
                        || b[i..].starts_with(b".justify_start()")) =>
                {
                    return Some(i);
                }
                _ => {}
            }
            i += 1;
        }
        None
    }

    #[test]
    fn rows_are_packed_by_their_own_end() {
        assert!(side_call(".gap(px(8.)).justify_end()").is_some());
        assert!(side_call(".child(div().justify_end()).gap(px(8.))").is_none());
        let found = packed_by_side(&Path::new(env!("CARGO_MANIFEST_DIR")).join("src"));
        assert!(
            found.is_empty(),
            "these rows sit on the wrong side in Arabic: use .map(crate::ui::kit::justify_row_end) (or justify_row_start):\n{}",
            found.join("\n")
        );
    }
}
