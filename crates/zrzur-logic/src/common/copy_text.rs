//! Port of `components/common/lib/copyText.ts` (the pure part): putting text
//! on the clipboard is a yes or no answer, never an error. A caller shows
//! "Copied!" only on `true`.

/// `copyText`: `clipboard` is the platform's write (GPUI's
/// `cx.write_to_clipboard` cannot fail; a fallible one may); `None` when
/// there is no clipboard at all.
pub fn copy_text<E>(text: &str, clipboard: Option<&mut dyn FnMut(&str) -> Result<(), E>>) -> bool {
    match clipboard {
        Some(write) => write(text).is_ok(),
        None => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn yes_when_taken() {
        let mut taken = Vec::new();
        let mut write = |t: &str| -> Result<(), ()> {
            taken.push(t.to_string());
            Ok(())
        };
        assert!(copy_text("sara#4321", Some(&mut write)));
        assert_eq!(taken, ["sara#4321"]);
    }

    #[test]
    fn no_when_refused() {
        let mut write = |_: &str| -> Result<(), &str> { Err("NotAllowedError") };
        assert!(!copy_text("sara#4321", Some(&mut write)));
    }

    #[test]
    fn no_without_clipboard() {
        assert!(!copy_text::<()>("sara#4321", None));
    }
}
