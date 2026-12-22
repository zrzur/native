//! (G-004) Flag emoji as pictures, as the web's `unicodeEmojiUrl`: "Flags
//! are always images: Windows has no flag emoji" (its emoji font draws two
//! letters). The 194 Twemoji 14.0.2 flags (CC BY 4.0) the web ships in
//! `public/emoji/flags-twemoji-14.0.2` (`bundledFlags.json`); a flag that is
//! not among them stays text, as there.

use std::collections::HashMap;
use std::sync::Arc;

/// `bundledFlags.json`: each flag's file, by its code points (sorted).
static FLAGS: &[(&str, &[u8])] = &[
    ("1f1e6-1f1e9", include_bytes!("../../assets/flags/1f1e6-1f1e9.svg")),
    ("1f1e6-1f1ea", include_bytes!("../../assets/flags/1f1e6-1f1ea.svg")),
    ("1f1e6-1f1eb", include_bytes!("../../assets/flags/1f1e6-1f1eb.svg")),
    ("1f1e6-1f1ec", include_bytes!("../../assets/flags/1f1e6-1f1ec.svg")),
    ("1f1e6-1f1f1", include_bytes!("../../assets/flags/1f1e6-1f1f1.svg")),
    ("1f1e6-1f1f2", include_bytes!("../../assets/flags/1f1e6-1f1f2.svg")),
    ("1f1e6-1f1f4", include_bytes!("../../assets/flags/1f1e6-1f1f4.svg")),
    ("1f1e6-1f1f7", include_bytes!("../../assets/flags/1f1e6-1f1f7.svg")),
    ("1f1e6-1f1f9", include_bytes!("../../assets/flags/1f1e6-1f1f9.svg")),
    ("1f1e6-1f1fa", include_bytes!("../../assets/flags/1f1e6-1f1fa.svg")),
    ("1f1e6-1f1ff", include_bytes!("../../assets/flags/1f1e6-1f1ff.svg")),
    ("1f1e7-1f1e6", include_bytes!("../../assets/flags/1f1e7-1f1e6.svg")),
    ("1f1e7-1f1e7", include_bytes!("../../assets/flags/1f1e7-1f1e7.svg")),
    ("1f1e7-1f1e9", include_bytes!("../../assets/flags/1f1e7-1f1e9.svg")),
    ("1f1e7-1f1ea", include_bytes!("../../assets/flags/1f1e7-1f1ea.svg")),
    ("1f1e7-1f1eb", include_bytes!("../../assets/flags/1f1e7-1f1eb.svg")),
    ("1f1e7-1f1ec", include_bytes!("../../assets/flags/1f1e7-1f1ec.svg")),
    ("1f1e7-1f1ed", include_bytes!("../../assets/flags/1f1e7-1f1ed.svg")),
    ("1f1e7-1f1ee", include_bytes!("../../assets/flags/1f1e7-1f1ee.svg")),
    ("1f1e7-1f1ef", include_bytes!("../../assets/flags/1f1e7-1f1ef.svg")),
    ("1f1e7-1f1f3", include_bytes!("../../assets/flags/1f1e7-1f1f3.svg")),
    ("1f1e7-1f1f4", include_bytes!("../../assets/flags/1f1e7-1f1f4.svg")),
    ("1f1e7-1f1f7", include_bytes!("../../assets/flags/1f1e7-1f1f7.svg")),
    ("1f1e7-1f1f8", include_bytes!("../../assets/flags/1f1e7-1f1f8.svg")),
    ("1f1e7-1f1f9", include_bytes!("../../assets/flags/1f1e7-1f1f9.svg")),
    ("1f1e7-1f1fc", include_bytes!("../../assets/flags/1f1e7-1f1fc.svg")),
    ("1f1e7-1f1fe", include_bytes!("../../assets/flags/1f1e7-1f1fe.svg")),
    ("1f1e7-1f1ff", include_bytes!("../../assets/flags/1f1e7-1f1ff.svg")),
    ("1f1e8-1f1e6", include_bytes!("../../assets/flags/1f1e8-1f1e6.svg")),
    ("1f1e8-1f1e9", include_bytes!("../../assets/flags/1f1e8-1f1e9.svg")),
    ("1f1e8-1f1eb", include_bytes!("../../assets/flags/1f1e8-1f1eb.svg")),
    ("1f1e8-1f1ec", include_bytes!("../../assets/flags/1f1e8-1f1ec.svg")),
    ("1f1e8-1f1ed", include_bytes!("../../assets/flags/1f1e8-1f1ed.svg")),
    ("1f1e8-1f1ee", include_bytes!("../../assets/flags/1f1e8-1f1ee.svg")),
    ("1f1e8-1f1f1", include_bytes!("../../assets/flags/1f1e8-1f1f1.svg")),
    ("1f1e8-1f1f2", include_bytes!("../../assets/flags/1f1e8-1f1f2.svg")),
    ("1f1e8-1f1f3", include_bytes!("../../assets/flags/1f1e8-1f1f3.svg")),
    ("1f1e8-1f1f4", include_bytes!("../../assets/flags/1f1e8-1f1f4.svg")),
    ("1f1e8-1f1f7", include_bytes!("../../assets/flags/1f1e8-1f1f7.svg")),
    ("1f1e8-1f1fa", include_bytes!("../../assets/flags/1f1e8-1f1fa.svg")),
    ("1f1e8-1f1fb", include_bytes!("../../assets/flags/1f1e8-1f1fb.svg")),
    ("1f1e8-1f1fe", include_bytes!("../../assets/flags/1f1e8-1f1fe.svg")),
    ("1f1e8-1f1ff", include_bytes!("../../assets/flags/1f1e8-1f1ff.svg")),
    ("1f1e9-1f1ea", include_bytes!("../../assets/flags/1f1e9-1f1ea.svg")),
    ("1f1e9-1f1ef", include_bytes!("../../assets/flags/1f1e9-1f1ef.svg")),
    ("1f1e9-1f1f0", include_bytes!("../../assets/flags/1f1e9-1f1f0.svg")),
    ("1f1e9-1f1f2", include_bytes!("../../assets/flags/1f1e9-1f1f2.svg")),
    ("1f1e9-1f1f4", include_bytes!("../../assets/flags/1f1e9-1f1f4.svg")),
    ("1f1e9-1f1ff", include_bytes!("../../assets/flags/1f1e9-1f1ff.svg")),
    ("1f1ea-1f1e8", include_bytes!("../../assets/flags/1f1ea-1f1e8.svg")),
    ("1f1ea-1f1ea", include_bytes!("../../assets/flags/1f1ea-1f1ea.svg")),
    ("1f1ea-1f1ec", include_bytes!("../../assets/flags/1f1ea-1f1ec.svg")),
    ("1f1ea-1f1f7", include_bytes!("../../assets/flags/1f1ea-1f1f7.svg")),
    ("1f1ea-1f1f8", include_bytes!("../../assets/flags/1f1ea-1f1f8.svg")),
    ("1f1ea-1f1f9", include_bytes!("../../assets/flags/1f1ea-1f1f9.svg")),
    ("1f1eb-1f1ee", include_bytes!("../../assets/flags/1f1eb-1f1ee.svg")),
    ("1f1eb-1f1ef", include_bytes!("../../assets/flags/1f1eb-1f1ef.svg")),
    ("1f1eb-1f1f2", include_bytes!("../../assets/flags/1f1eb-1f1f2.svg")),
    ("1f1eb-1f1f7", include_bytes!("../../assets/flags/1f1eb-1f1f7.svg")),
    ("1f1ec-1f1e6", include_bytes!("../../assets/flags/1f1ec-1f1e6.svg")),
    ("1f1ec-1f1e7", include_bytes!("../../assets/flags/1f1ec-1f1e7.svg")),
    ("1f1ec-1f1e9", include_bytes!("../../assets/flags/1f1ec-1f1e9.svg")),
    ("1f1ec-1f1ea", include_bytes!("../../assets/flags/1f1ec-1f1ea.svg")),
    ("1f1ec-1f1ed", include_bytes!("../../assets/flags/1f1ec-1f1ed.svg")),
    ("1f1ec-1f1f2", include_bytes!("../../assets/flags/1f1ec-1f1f2.svg")),
    ("1f1ec-1f1f3", include_bytes!("../../assets/flags/1f1ec-1f1f3.svg")),
    ("1f1ec-1f1f6", include_bytes!("../../assets/flags/1f1ec-1f1f6.svg")),
    ("1f1ec-1f1f7", include_bytes!("../../assets/flags/1f1ec-1f1f7.svg")),
    ("1f1ec-1f1f9", include_bytes!("../../assets/flags/1f1ec-1f1f9.svg")),
    ("1f1ec-1f1fc", include_bytes!("../../assets/flags/1f1ec-1f1fc.svg")),
    ("1f1ec-1f1fe", include_bytes!("../../assets/flags/1f1ec-1f1fe.svg")),
    ("1f1ed-1f1f3", include_bytes!("../../assets/flags/1f1ed-1f1f3.svg")),
    ("1f1ed-1f1f7", include_bytes!("../../assets/flags/1f1ed-1f1f7.svg")),
    ("1f1ed-1f1f9", include_bytes!("../../assets/flags/1f1ed-1f1f9.svg")),
    ("1f1ed-1f1fa", include_bytes!("../../assets/flags/1f1ed-1f1fa.svg")),
    ("1f1ee-1f1e9", include_bytes!("../../assets/flags/1f1ee-1f1e9.svg")),
    ("1f1ee-1f1ea", include_bytes!("../../assets/flags/1f1ee-1f1ea.svg")),
    ("1f1ee-1f1f3", include_bytes!("../../assets/flags/1f1ee-1f1f3.svg")),
    ("1f1ee-1f1f6", include_bytes!("../../assets/flags/1f1ee-1f1f6.svg")),
    ("1f1ee-1f1f7", include_bytes!("../../assets/flags/1f1ee-1f1f7.svg")),
    ("1f1ee-1f1f8", include_bytes!("../../assets/flags/1f1ee-1f1f8.svg")),
    ("1f1ee-1f1f9", include_bytes!("../../assets/flags/1f1ee-1f1f9.svg")),
    ("1f1ef-1f1f2", include_bytes!("../../assets/flags/1f1ef-1f1f2.svg")),
    ("1f1ef-1f1f4", include_bytes!("../../assets/flags/1f1ef-1f1f4.svg")),
    ("1f1ef-1f1f5", include_bytes!("../../assets/flags/1f1ef-1f1f5.svg")),
    ("1f1f0-1f1ea", include_bytes!("../../assets/flags/1f1f0-1f1ea.svg")),
    ("1f1f0-1f1ec", include_bytes!("../../assets/flags/1f1f0-1f1ec.svg")),
    ("1f1f0-1f1ed", include_bytes!("../../assets/flags/1f1f0-1f1ed.svg")),
    ("1f1f0-1f1ee", include_bytes!("../../assets/flags/1f1f0-1f1ee.svg")),
    ("1f1f0-1f1f2", include_bytes!("../../assets/flags/1f1f0-1f1f2.svg")),
    ("1f1f0-1f1f3", include_bytes!("../../assets/flags/1f1f0-1f1f3.svg")),
    ("1f1f0-1f1f5", include_bytes!("../../assets/flags/1f1f0-1f1f5.svg")),
    ("1f1f0-1f1f7", include_bytes!("../../assets/flags/1f1f0-1f1f7.svg")),
    ("1f1f0-1f1fc", include_bytes!("../../assets/flags/1f1f0-1f1fc.svg")),
    ("1f1f0-1f1ff", include_bytes!("../../assets/flags/1f1f0-1f1ff.svg")),
    ("1f1f1-1f1e6", include_bytes!("../../assets/flags/1f1f1-1f1e6.svg")),
    ("1f1f1-1f1e7", include_bytes!("../../assets/flags/1f1f1-1f1e7.svg")),
    ("1f1f1-1f1e8", include_bytes!("../../assets/flags/1f1f1-1f1e8.svg")),
    ("1f1f1-1f1ee", include_bytes!("../../assets/flags/1f1f1-1f1ee.svg")),
    ("1f1f1-1f1f0", include_bytes!("../../assets/flags/1f1f1-1f1f0.svg")),
    ("1f1f1-1f1f7", include_bytes!("../../assets/flags/1f1f1-1f1f7.svg")),
    ("1f1f1-1f1f8", include_bytes!("../../assets/flags/1f1f1-1f1f8.svg")),
    ("1f1f1-1f1f9", include_bytes!("../../assets/flags/1f1f1-1f1f9.svg")),
    ("1f1f1-1f1fa", include_bytes!("../../assets/flags/1f1f1-1f1fa.svg")),
    ("1f1f1-1f1fb", include_bytes!("../../assets/flags/1f1f1-1f1fb.svg")),
    ("1f1f1-1f1fe", include_bytes!("../../assets/flags/1f1f1-1f1fe.svg")),
    ("1f1f2-1f1e6", include_bytes!("../../assets/flags/1f1f2-1f1e6.svg")),
    ("1f1f2-1f1e8", include_bytes!("../../assets/flags/1f1f2-1f1e8.svg")),
    ("1f1f2-1f1e9", include_bytes!("../../assets/flags/1f1f2-1f1e9.svg")),
    ("1f1f2-1f1ea", include_bytes!("../../assets/flags/1f1f2-1f1ea.svg")),
    ("1f1f2-1f1ec", include_bytes!("../../assets/flags/1f1f2-1f1ec.svg")),
    ("1f1f2-1f1ed", include_bytes!("../../assets/flags/1f1f2-1f1ed.svg")),
    ("1f1f2-1f1f0", include_bytes!("../../assets/flags/1f1f2-1f1f0.svg")),
    ("1f1f2-1f1f1", include_bytes!("../../assets/flags/1f1f2-1f1f1.svg")),
    ("1f1f2-1f1f2", include_bytes!("../../assets/flags/1f1f2-1f1f2.svg")),
    ("1f1f2-1f1f3", include_bytes!("../../assets/flags/1f1f2-1f1f3.svg")),
    ("1f1f2-1f1f7", include_bytes!("../../assets/flags/1f1f2-1f1f7.svg")),
    ("1f1f2-1f1f9", include_bytes!("../../assets/flags/1f1f2-1f1f9.svg")),
    ("1f1f2-1f1fa", include_bytes!("../../assets/flags/1f1f2-1f1fa.svg")),
    ("1f1f2-1f1fb", include_bytes!("../../assets/flags/1f1f2-1f1fb.svg")),
    ("1f1f2-1f1fc", include_bytes!("../../assets/flags/1f1f2-1f1fc.svg")),
    ("1f1f2-1f1fd", include_bytes!("../../assets/flags/1f1f2-1f1fd.svg")),
    ("1f1f2-1f1fe", include_bytes!("../../assets/flags/1f1f2-1f1fe.svg")),
    ("1f1f2-1f1ff", include_bytes!("../../assets/flags/1f1f2-1f1ff.svg")),
    ("1f1f3-1f1e6", include_bytes!("../../assets/flags/1f1f3-1f1e6.svg")),
    ("1f1f3-1f1ea", include_bytes!("../../assets/flags/1f1f3-1f1ea.svg")),
    ("1f1f3-1f1ec", include_bytes!("../../assets/flags/1f1f3-1f1ec.svg")),
    ("1f1f3-1f1ee", include_bytes!("../../assets/flags/1f1f3-1f1ee.svg")),
    ("1f1f3-1f1f1", include_bytes!("../../assets/flags/1f1f3-1f1f1.svg")),
    ("1f1f3-1f1f4", include_bytes!("../../assets/flags/1f1f3-1f1f4.svg")),
    ("1f1f3-1f1f5", include_bytes!("../../assets/flags/1f1f3-1f1f5.svg")),
    ("1f1f3-1f1f7", include_bytes!("../../assets/flags/1f1f3-1f1f7.svg")),
    ("1f1f3-1f1ff", include_bytes!("../../assets/flags/1f1f3-1f1ff.svg")),
    ("1f1f4-1f1f2", include_bytes!("../../assets/flags/1f1f4-1f1f2.svg")),
    ("1f1f5-1f1e6", include_bytes!("../../assets/flags/1f1f5-1f1e6.svg")),
    ("1f1f5-1f1ea", include_bytes!("../../assets/flags/1f1f5-1f1ea.svg")),
    ("1f1f5-1f1ec", include_bytes!("../../assets/flags/1f1f5-1f1ec.svg")),
    ("1f1f5-1f1ed", include_bytes!("../../assets/flags/1f1f5-1f1ed.svg")),
    ("1f1f5-1f1f0", include_bytes!("../../assets/flags/1f1f5-1f1f0.svg")),
    ("1f1f5-1f1f1", include_bytes!("../../assets/flags/1f1f5-1f1f1.svg")),
    ("1f1f5-1f1f8", include_bytes!("../../assets/flags/1f1f5-1f1f8.svg")),
    ("1f1f5-1f1f9", include_bytes!("../../assets/flags/1f1f5-1f1f9.svg")),
    ("1f1f5-1f1fc", include_bytes!("../../assets/flags/1f1f5-1f1fc.svg")),
    ("1f1f5-1f1fe", include_bytes!("../../assets/flags/1f1f5-1f1fe.svg")),
    ("1f1f6-1f1e6", include_bytes!("../../assets/flags/1f1f6-1f1e6.svg")),
    ("1f1f7-1f1f4", include_bytes!("../../assets/flags/1f1f7-1f1f4.svg")),
    ("1f1f7-1f1f8", include_bytes!("../../assets/flags/1f1f7-1f1f8.svg")),
    ("1f1f7-1f1fa", include_bytes!("../../assets/flags/1f1f7-1f1fa.svg")),
    ("1f1f7-1f1fc", include_bytes!("../../assets/flags/1f1f7-1f1fc.svg")),
    ("1f1f8-1f1e6", include_bytes!("../../assets/flags/1f1f8-1f1e6.svg")),
    ("1f1f8-1f1e7", include_bytes!("../../assets/flags/1f1f8-1f1e7.svg")),
    ("1f1f8-1f1e8", include_bytes!("../../assets/flags/1f1f8-1f1e8.svg")),
    ("1f1f8-1f1e9", include_bytes!("../../assets/flags/1f1f8-1f1e9.svg")),
    ("1f1f8-1f1ea", include_bytes!("../../assets/flags/1f1f8-1f1ea.svg")),
    ("1f1f8-1f1ec", include_bytes!("../../assets/flags/1f1f8-1f1ec.svg")),
    ("1f1f8-1f1ee", include_bytes!("../../assets/flags/1f1f8-1f1ee.svg")),
    ("1f1f8-1f1f0", include_bytes!("../../assets/flags/1f1f8-1f1f0.svg")),
    ("1f1f8-1f1f1", include_bytes!("../../assets/flags/1f1f8-1f1f1.svg")),
    ("1f1f8-1f1f2", include_bytes!("../../assets/flags/1f1f8-1f1f2.svg")),
    ("1f1f8-1f1f3", include_bytes!("../../assets/flags/1f1f8-1f1f3.svg")),
    ("1f1f8-1f1f4", include_bytes!("../../assets/flags/1f1f8-1f1f4.svg")),
    ("1f1f8-1f1f7", include_bytes!("../../assets/flags/1f1f8-1f1f7.svg")),
    ("1f1f8-1f1f8", include_bytes!("../../assets/flags/1f1f8-1f1f8.svg")),
    ("1f1f8-1f1f9", include_bytes!("../../assets/flags/1f1f8-1f1f9.svg")),
    ("1f1f8-1f1fb", include_bytes!("../../assets/flags/1f1f8-1f1fb.svg")),
    ("1f1f8-1f1fe", include_bytes!("../../assets/flags/1f1f8-1f1fe.svg")),
    ("1f1f8-1f1ff", include_bytes!("../../assets/flags/1f1f8-1f1ff.svg")),
    ("1f1f9-1f1e9", include_bytes!("../../assets/flags/1f1f9-1f1e9.svg")),
    ("1f1f9-1f1ec", include_bytes!("../../assets/flags/1f1f9-1f1ec.svg")),
    ("1f1f9-1f1ed", include_bytes!("../../assets/flags/1f1f9-1f1ed.svg")),
    ("1f1f9-1f1ef", include_bytes!("../../assets/flags/1f1f9-1f1ef.svg")),
    ("1f1f9-1f1f1", include_bytes!("../../assets/flags/1f1f9-1f1f1.svg")),
    ("1f1f9-1f1f2", include_bytes!("../../assets/flags/1f1f9-1f1f2.svg")),
    ("1f1f9-1f1f3", include_bytes!("../../assets/flags/1f1f9-1f1f3.svg")),
    ("1f1f9-1f1f4", include_bytes!("../../assets/flags/1f1f9-1f1f4.svg")),
    ("1f1f9-1f1f7", include_bytes!("../../assets/flags/1f1f9-1f1f7.svg")),
    ("1f1f9-1f1f9", include_bytes!("../../assets/flags/1f1f9-1f1f9.svg")),
    ("1f1f9-1f1fb", include_bytes!("../../assets/flags/1f1f9-1f1fb.svg")),
    ("1f1f9-1f1ff", include_bytes!("../../assets/flags/1f1f9-1f1ff.svg")),
    ("1f1fa-1f1e6", include_bytes!("../../assets/flags/1f1fa-1f1e6.svg")),
    ("1f1fa-1f1ec", include_bytes!("../../assets/flags/1f1fa-1f1ec.svg")),
    ("1f1fa-1f1f8", include_bytes!("../../assets/flags/1f1fa-1f1f8.svg")),
    ("1f1fa-1f1fe", include_bytes!("../../assets/flags/1f1fa-1f1fe.svg")),
    ("1f1fa-1f1ff", include_bytes!("../../assets/flags/1f1fa-1f1ff.svg")),
    ("1f1fb-1f1e6", include_bytes!("../../assets/flags/1f1fb-1f1e6.svg")),
    ("1f1fb-1f1e8", include_bytes!("../../assets/flags/1f1fb-1f1e8.svg")),
    ("1f1fb-1f1ea", include_bytes!("../../assets/flags/1f1fb-1f1ea.svg")),
    ("1f1fb-1f1f3", include_bytes!("../../assets/flags/1f1fb-1f1f3.svg")),
    ("1f1fb-1f1fa", include_bytes!("../../assets/flags/1f1fb-1f1fa.svg")),
    ("1f1fc-1f1f8", include_bytes!("../../assets/flags/1f1fc-1f1f8.svg")),
    ("1f1fe-1f1ea", include_bytes!("../../assets/flags/1f1fe-1f1ea.svg")),
    ("1f1ff-1f1e6", include_bytes!("../../assets/flags/1f1ff-1f1e6.svg")),
    ("1f1ff-1f1f2", include_bytes!("../../assets/flags/1f1ff-1f1f2.svg")),
    ("1f1ff-1f1fc", include_bytes!("../../assets/flags/1f1ff-1f1fc.svg")),
];

/// `flagAssetKey`: the file of a flag emoji (an old style mark or a ZWNJ in
/// front and variation selectors are left out), `None` for anything else.
pub fn key(text: &str) -> Option<&'static str> {
    let text = text.trim_start_matches(|c| ('\u{E0E0}'..='\u{E0E6}').contains(&c)).trim_start_matches('\u{200C}');
    let key = text
        .chars()
        .filter(|c| *c != '\u{FE0F}')
        .map(|c| format!("{:x}", c as u32))
        .collect::<Vec<_>>()
        .join("-");
    FLAGS.binary_search_by(|(k, _)| (*k).cmp(key.as_str())).ok().map(|i| FLAGS[i].0)
}

thread_local! {
    static IMAGES: std::cell::RefCell<HashMap<&'static str, Arc<gpui::Image>>> = Default::default();
}

/// The flag's picture, made once.
pub fn image(key: &'static str) -> Option<Arc<gpui::Image>> {
    let i = FLAGS.binary_search_by(|(k, _)| (*k).cmp(key)).ok()?;
    Some(IMAGES.with(|m| {
        m.borrow_mut()
            .entry(key)
            .or_insert_with(|| Arc::new(gpui::Image::from_bytes(gpui::ImageFormat::Svg, FLAGS[i].1.to_vec())))
            .clone()
    }))
}

/// The flag's SVG text (a team's crest cuts it to its frame).
pub fn svg(key: &str) -> Option<&'static str> {
    let i = FLAGS.binary_search_by(|(k, _)| (*k).cmp(key)).ok()?;
    std::str::from_utf8(FLAGS[i].1).ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn flags_resolve_and_letters_do_not() {
        assert_eq!(FLAGS.len(), 194);
        assert!(FLAGS.windows(2).all(|w| w[0].0 < w[1].0));
        assert_eq!(key("🇻🇳"), Some("1f1fb-1f1f3"));
        assert_eq!(key("\u{E0E2}🇸🇾"), Some("1f1f8-1f1fe"));
        assert_eq!(key("\u{200C}🇦"), None);
        assert_eq!(key("🇨🇶"), None);
        for text in ["VN", "A", "hello", "😀"] {
            assert_eq!(key(text), None, "{text}");
        }
        assert!(image("1f1f8-1f1fe").is_some());
    }
}
