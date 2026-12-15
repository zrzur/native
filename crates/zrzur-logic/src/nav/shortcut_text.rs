//! Port of `src/interface/navigation/channels/shortcutText.ts`: the keys of a
//! shortcut as one text, e.g. "Ctrl+Shift+M" (on a Mac "⌃⇧M", no joiner).
//!
//! The web reads the combo from the active keymap (`activeKeymap().byId[id]`,
//! `comboKeys`) and labels it with `comboLabel`; those live in the keybinds
//! port. This takes the labels `comboLabel` gave and joins them as the web.

/// `shortcutText`: the labelled keys joined, with "+" except on a Mac.
pub fn shortcut_text<S: AsRef<str>>(labels: &[S], mac: bool) -> String {
    let parts: Vec<&str> = labels.iter().map(AsRef::as_ref).collect();
    parts.join(if mac { "" } else { "+" })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn joins_like_the_web() {
        assert_eq!(
            shortcut_text(&["Ctrl", "Shift", "M"], false),
            "Ctrl+Shift+M"
        );
        assert_eq!(shortcut_text(&["⌃", "⇧", "M"], true), "⌃⇧M");
        assert_eq!(shortcut_text::<&str>(&[], false), "");
    }
}
