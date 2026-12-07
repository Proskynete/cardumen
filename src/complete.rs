//! Folder completion for `cd`: the request read from the cursor row, the ranked
//! candidates, and the bytes that fill one in. Pure; the popup itself lives in main.

use std::cmp::Reverse;

use crate::{fuzzy, input};

/// Rows the popup shows at most (same as the quick switcher).
pub const ROWS: usize = 8;

/// Directory names matching `prefix`, best first, at most `ROWS`. Hidden names only
/// when the prefix itself starts with `.`. An empty prefix keeps name order.
pub fn candidates(prefix: &str, entries: impl IntoIterator<Item = String>) -> Vec<String> {
    let hidden = prefix.starts_with('.');
    let mut ranked: Vec<(i32, String)> = entries
        .into_iter()
        .filter(|name| name.starts_with('.') == hidden)
        .filter_map(|name| Some((if prefix.is_empty() { 0 } else { fuzzy::score(prefix, &name)? }, name)))
        .collect();
    ranked.sort_by(|a, b| (Reverse(a.0), &a.1).cmp(&(Reverse(b.0), &b.1)));
    ranked.into_iter().map(|(_, name)| name).take(ROWS).collect()
}

/// What to type so the shell's partial word becomes `name/`: erase the prefix, then the name.
pub fn type_bytes(prefix: &str, name: &str) -> Vec<u8> {
    let mut out = vec![0x7f; prefix.chars().count()];
    out.extend_from_slice(input::shell_escape(name).as_bytes());
    out.push(b'/');
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn names(v: &[&str]) -> Vec<String> {
        v.iter().map(|s| s.to_string()).collect()
    }

    #[test]
    fn empty_prefix_lists_visible_in_order() {
        let got = candidates("", names(&["Music", ".ssh", "Desktop", "Applications"]));
        assert_eq!(got, names(&["Applications", "Desktop", "Music"]));
    }

    #[test]
    fn dot_prefix_lists_only_hidden() {
        let got = candidates(".c", names(&["Claude", ".config", ".cache", ".ssh"]));
        assert_eq!(got, names(&[".cache", ".config"]));
    }

    #[test]
    fn fuzzy_ranks_prefix_first_and_caps_rows() {
        let all: Vec<String> = (0..12).map(|i| format!("dir{i}")).chain(names(&["Desktop", "dsk-notes"])).collect();
        let got = candidates("dsk", all);
        assert_eq!(got[0], "dsk-notes");
        assert_eq!(got[1], "Desktop");
        assert_eq!(got.len(), 2);
        assert_eq!(candidates("", (0..12).map(|i| format!("d{i:02}"))).len(), ROWS);
    }

    #[test]
    fn type_bytes_backspaces_prefix_chars_and_escapes() {
        assert_eq!(type_bytes("dsk", "Desktop"), b"\x7f\x7f\x7fDesktop/".to_vec());
        assert_eq!(type_bytes("My\\ Fo", "My Folder"), b"\x7f\x7f\x7f\x7f\x7f\x7fMy\\ Folder/".to_vec());
        assert_eq!(type_bytes("日本", "日本語"), "\u{7f}\u{7f}日本語/".as_bytes().to_vec());
        assert_eq!(type_bytes("", "a"), b"a/".to_vec());
    }
}
