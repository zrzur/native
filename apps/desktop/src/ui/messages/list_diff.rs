//! (scrolling) What changed between two builds of the conversation's rows,
//! told to the list item by item so it keeps the place being read and the
//! heights it measured. Before, anything but "rows added at the end" or "an
//! older page at the top" reset the list: a message deleted by someone else
//! (or the "New" line moving) dropped every measured height and the anchor,
//! and the view jumped to the newest message while history was being read;
//! and every rebuild (a reaction, a bot editing its card) re-measured every
//! row.

use std::collections::HashSet;

/// Old items `at..at + remove` become `insert` new ones. Indices are in the
/// old list; apply the splices from the last one back to the first, so each
/// one's indices are still right when it is applied.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Splice {
    pub at: usize,
    pub remove: usize,
    pub insert: usize,
}

/// The splices that turn `old` into `new` (each key once in a list), or
/// `None` when rows that stay changed their order (then the list is reset).
pub fn diff(old: &[String], new: &[String]) -> Option<Vec<Splice>> {
    let in_old: HashSet<&str> = old.iter().map(String::as_str).collect();
    let in_new: HashSet<&str> = new.iter().map(String::as_str).collect();
    let mut ops: Vec<Splice> = Vec::new();
    let (mut i, mut j) = (0, 0);
    let grow = |ops: &mut Vec<Splice>, at: usize, removed: bool| match ops.last_mut() {
        Some(last) if last.at + last.remove == at => {
            if removed {
                last.remove += 1;
            } else {
                last.insert += 1;
            }
        }
        _ => ops.push(Splice {
            at,
            remove: removed as usize,
            insert: (!removed) as usize,
        }),
    };
    while i < old.len() || j < new.len() {
        if i < old.len() && j < new.len() && old[i] == new[j] {
            i += 1;
            j += 1;
        } else if i < old.len() && !in_new.contains(old[i].as_str()) {
            grow(&mut ops, i, true);
            i += 1;
        } else if j < new.len() && !in_old.contains(new[j].as_str()) {
            grow(&mut ops, i, false);
            j += 1;
        } else {
            return None;
        }
    }
    Some(ops)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn keys(s: &str) -> Vec<String> {
        s.split_whitespace().map(str::to_owned).collect()
    }

    /// Applies the splices to `old` the way the list does, with `+` for new rows.
    fn apply(old: &[String], ops: &[Splice]) -> Vec<String> {
        let mut out = old.to_vec();
        for op in ops.iter().rev() {
            out.splice(
                op.at..op.at + op.remove,
                std::iter::repeat_n("+".to_owned(), op.insert),
            );
        }
        out
    }

    #[test]
    fn nothing_changed() {
        assert_eq!(diff(&keys("a b c"), &keys("a b c")), Some(vec![]));
    }

    #[test]
    fn appended_and_prepended() {
        assert_eq!(
            diff(&keys("a b"), &keys("a b c d")),
            Some(vec![Splice {
                at: 2,
                remove: 0,
                insert: 2
            }])
        );
        // an older page above, with its own day line
        let ops = diff(&keys("day:b b c"), &keys("start day:x x y day:b b c")).unwrap();
        assert_eq!(
            ops,
            vec![Splice {
                at: 0,
                remove: 0,
                insert: 4
            }]
        );
    }

    #[test]
    fn a_deletion_in_the_middle_is_one_splice() {
        let ops = diff(&keys("a b c d e"), &keys("a b d e")).unwrap();
        assert_eq!(
            ops,
            vec![Splice {
                at: 2,
                remove: 1,
                insert: 0
            }]
        );
    }

    #[test]
    fn several_places_at_once() {
        // the "New" line moves while a message arrives and one is deleted
        let old = keys("a unread:b b c d");
        let new = keys("a b c unread:d d e");
        let ops = diff(&old, &new).unwrap();
        assert_eq!(
            ops,
            vec![
                Splice {
                    at: 1,
                    remove: 1,
                    insert: 0
                },
                Splice {
                    at: 4,
                    remove: 0,
                    insert: 1
                },
                Splice {
                    at: 5,
                    remove: 0,
                    insert: 1
                },
            ]
        );
        assert_eq!(apply(&old, &ops), keys("a b c + d +"));
    }

    #[test]
    fn replaced_in_place() {
        // a sent message's pending row becomes the message
        let ops = diff(&keys("a b pending:1"), &keys("a b m")).unwrap();
        assert_eq!(
            ops,
            vec![Splice {
                at: 2,
                remove: 1,
                insert: 1
            }]
        );
    }

    #[test]
    fn a_new_order_resets() {
        assert_eq!(diff(&keys("a b c"), &keys("a c b")), None);
    }
}
