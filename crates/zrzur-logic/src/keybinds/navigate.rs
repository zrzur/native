//! `components/keybinds/navigate.ts`: moving through a list with a shortcut
//! (channels, unread channels): the next item in one direction that
//! matches, wrapping around the ends, never the item you are on.

/// `nextIndex`: index of the next matching item, or `None` (-1) when nothing
/// else matches.
/// - `from`: index of the current item (`None` when it is not in the list)
/// - `step`: 1 = down, -1 = up
pub fn next_index(
    length: usize,
    from: Option<usize>,
    step: i32,
    matches: impl Fn(usize) -> bool,
) -> Option<usize> {
    if length == 0 {
        return None;
    }
    let len = length as i64;
    let step = if step >= 0 { 1i64 } else { -1 };
    let from_i = from.map(|f| f as i64).unwrap_or(-1);
    // not in the list: down starts at the top, up at the bottom
    let start = if from.is_none() {
        if step == 1 { -1 } else { len }
    } else {
        from_i
    };
    for n in 1..=len {
        let index = ((start + step * n) % len + len) % len;
        if index == from_i {
            break;
        }
        if matches(index as usize) {
            return Some(index as usize);
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    // platformKeys.test.ts "nextIndex"
    #[test]
    fn steps_and_wraps_around() {
        assert_eq!(next_index(4, Some(3), 1, |_| true), Some(0));
        assert_eq!(next_index(4, Some(0), -1, |_| true), Some(3));
    }

    #[test]
    fn finds_the_next_match_and_skips_the_current_item() {
        let unread = [false, true, false, false, true];
        assert_eq!(next_index(5, Some(1), 1, |i| unread[i]), Some(4));
        assert_eq!(next_index(5, Some(4), 1, |i| unread[i]), Some(1));
        assert_eq!(next_index(5, Some(2), -1, |i| unread[i]), Some(1));
    }

    #[test]
    fn finds_nothing_when_only_the_current_item_matches() {
        assert_eq!(next_index(3, Some(1), 1, |i| i == 1), None);
        assert_eq!(next_index(0, None, 1, |_| true), None);
    }

    #[test]
    fn starts_at_an_end_when_not_in_the_list() {
        assert_eq!(next_index(3, None, 1, |_| true), Some(0));
        assert_eq!(next_index(3, None, -1, |_| true), Some(2));
    }
}
