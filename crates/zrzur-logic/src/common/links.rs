//! Port of `components/common/lib/links.ts`: the app's outside links.

/// Google Play listing: off until Zrzur Android exists. Empty disables Play
/// Store upsells that would send users to Revolt/Stoat apps.
pub const PLAY_STORE_URL: &str = "";

/// Public download page (desktop and later mobile), the rail's Get-app button.
pub const DOWNLOAD_PAGE_URL: &str = "https://zrzur.com/download";

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn download_page_is_on_the_website() {
        // zrzur.cc only carries invite and share links
        let url = url::Url::parse(DOWNLOAD_PAGE_URL).unwrap();
        assert_eq!(url.origin().ascii_serialization(), "https://zrzur.com");
        assert_eq!(url.path(), "/download");
        assert!(PLAY_STORE_URL.is_empty());
    }
}
