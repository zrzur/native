//! Which links may be followed, and masked-link detection (`anchors.tsx`).

use url::Url;

/// Whether a link target may be followed: an absolute URL with `http`,
/// `https`, `mailto` or `tel` (`RenderAnchor` shows any other link, relative
/// ones and `javascript:` included, as its text only).
pub fn is_allowed_link(href: &str) -> bool {
    if href.is_empty() {
        return false;
    }
    Url::parse(href).is_ok_and(|url| matches!(url.scheme(), "http" | "https" | "mailto" | "tel"))
}

/// Whether the text of a link names a site (`example.com`,
/// `https://example.com/…`) other than the one it goes to: the UI should
/// warn before opening it (`namesOtherSite`).
pub fn names_other_site(text: &str, url: &str) -> bool {
    let shown = text.trim();
    if shown.is_empty() || shown.chars().any(char::is_whitespace) || !shown.contains('.') {
        return false;
    }
    let Ok(target) = Url::parse(url) else {
        return false;
    };
    let with_scheme = if has_scheme(shown) {
        shown.to_string()
    } else {
        format!("https://{shown}")
    };
    let Ok(named) = Url::parse(&with_scheme) else {
        return false;
    };
    bare_host(named.host_str().unwrap_or("")) != bare_host(target.host_str().unwrap_or(""))
}

/// `^[a-z][a-z0-9+.-]*://` (case-insensitive)
fn has_scheme(text: &str) -> bool {
    let Some((scheme, _)) = text.split_once("://") else {
        return false;
    };
    let mut chars = scheme.chars();
    chars.next().is_some_and(|c| c.is_ascii_alphabetic())
        && chars.all(|c| c.is_ascii_alphanumeric() || matches!(c, '+' | '.' | '-'))
}

fn bare_host(host: &str) -> String {
    let host = host.to_lowercase();
    let host = host.strip_prefix("www.").unwrap_or(&host);
    host.strip_suffix('.').unwrap_or(host).to_string()
}
