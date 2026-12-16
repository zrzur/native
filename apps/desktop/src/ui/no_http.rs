//! (lane infra) Screens hold no HTTP. Code under `ui/` says *what* it does
//! through named `zrzur-core` methods (`api.server_listing(id, Op::Read, …)`,
//! `zrzur_core::routes_ui::*`) or `crate::runtime`; it never names
//! `reqwest`, an HTTP verb (`Method::GET`, `"POST"`), or builds or borrows
//! an HTTP client (`Client::builder`, `api.http()`, `cx.http_client()`).
//! Stack research 2026-12-15 §3.3 / item 8 (Maher: K38). The same check
//! runs without cargo as `tools/check-ui-http.sh`.

#[cfg(test)]
mod tests {
    use std::path::{Path, PathBuf};

    /// What a screen must not contain (checked on code, not comments).
    const BANNED: &[&str] = &[
        "reqwest",
        "hyper::",
        "ureq::",
        "isahc",
        "http::Method",
        "Method::GET",
        "Method::POST",
        "Method::PUT",
        "Method::PATCH",
        "Method::DELETE",
        "Method::HEAD",
        "Method::OPTIONS",
        "\"GET\"",
        "\"POST\"",
        "\"PUT\"",
        "\"PATCH\"",
        "\"DELETE\"",
        "Client::builder",
        "Client::new(",
        ".http()",
        "http_client()",
        "bearer_auth(",
    ];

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

    /// `path:line: pattern` of every HTTP detail in a screen
    fn found(ui: &Path) -> Vec<String> {
        let mut files = Vec::new();
        sources(ui, &mut files);
        files.sort();
        let mut out = Vec::new();
        for f in files {
            let rel = f.strip_prefix(ui).unwrap_or(&f).to_string_lossy().replace('\\', "/");
            // this file names the patterns
            if rel == "no_http.rs" {
                continue;
            }
            let Ok(text) = std::fs::read_to_string(&f) else { continue };
            for (i, line) in text.lines().enumerate() {
                let code = line.trim_start();
                if code.starts_with("//") {
                    continue;
                }
                // a trailing `// …` comment is not code
                let code = code.split(" //").next().unwrap_or(code);
                for p in BANNED {
                    if code.contains(p) {
                        out.push(format!("ui/{rel}:{}: {p}", i + 1));
                    }
                }
            }
        }
        out
    }

    #[test]
    fn screens_hold_no_http() {
        let ui = Path::new(env!("CARGO_MANIFEST_DIR")).join("src").join("ui");
        let found = found(&ui);
        assert!(
            found.is_empty(),
            "HTTP details in ui/: add a named zrzur-core method (crates/zrzur-core/src/routes_ui.rs, `Op` \
             for the verb) or a crate::runtime helper and call that instead:\n{}",
            found.join("\n")
        );
    }
}
