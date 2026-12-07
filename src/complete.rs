//! Folder completion for `cd`: the request read from the cursor row, the ranked
//! candidates, and the bytes that fill one in. Pure; the popup itself lives in main.

use std::cmp::Reverse;
use std::path::{Path, PathBuf};

use crate::{fuzzy, input};

/// Commands whose argument is a directory.
const COMMANDS: [&str; 3] = ["cd", "z", "pushd"];

/// A `cd` being typed: the directory part of the partial path (up to and including
/// its last `/`), the name typed after it, and the column where that name starts.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Request {
    pub dir: String,
    pub prefix: String,
    pub start_col: usize,
}

/// The request in a cursor row (text from column 0 to the cursor), if the row ends in
/// `cd <partial>` or `cd `. A `\ ` keeps a word together.
pub fn parse_line(row: &str) -> Option<Request> {
    let chars: Vec<char> = row.chars().collect();
    let word_start = |end: usize| {
        let mut i = end;
        while i > 0 && !(chars[i - 1] == ' ' && (i < 2 || chars[i - 2] != '\\')) {
            i -= 1;
        }
        i
    };
    let word = |s: usize, e: usize| chars[s..e].iter().collect::<String>();
    let (cmd_end, partial_start) = if chars.last() == Some(&' ') {
        (chars.len() - 1, chars.len())
    } else {
        let s = word_start(chars.len());
        if s == 0 {
            return None;
        }
        (s - 1, s)
    };
    let cmd = word(word_start(cmd_end), cmd_end);
    if !COMMANDS.contains(&cmd.as_str()) {
        return None;
    }
    let partial = word(partial_start, chars.len());
    let split = partial.rfind('/').map_or(0, |i| i + 1);
    Some(Request { dir: partial[..split].to_string(), prefix: partial[split..].to_string(), start_col: partial_start + partial[..split].chars().count() })
}

/// The folder a typed directory part names: `~` is `home`, a relative part is inside `cwd`.
pub fn resolve(dir: &str, cwd: &Path, home: &Path) -> PathBuf {
    match dir.strip_prefix('~') {
        Some(rest) if rest.is_empty() || rest.starts_with('/') => home.join(rest.trim_start_matches('/')),
        _ => cwd.join(dir),
    }
}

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

    #[test]
    fn parse_cd_with_prompt() {
        let r = parse_line("~ ❯ cd Des").unwrap();
        assert_eq!(r, Request { dir: "".into(), prefix: "Des".into(), start_col: 7 });
        assert_eq!(parse_line("~ ❯ cd ").unwrap(), Request { dir: "".into(), prefix: "".into(), start_col: 7 });
        assert_eq!(parse_line("cd src/re").unwrap(), Request { dir: "src/".into(), prefix: "re".into(), start_col: 7 });
        assert_eq!(parse_line("❯ z ~/pro").unwrap(), Request { dir: "~/".into(), prefix: "pro".into(), start_col: 6 });
        assert_eq!(parse_line("pushd /usr/lo").unwrap().dir, "/usr/");
    }

    #[test]
    fn parse_rejects_other_lines() {
        assert!(parse_line("~ ❯ ls Des").is_none());
        assert!(parse_line("~ ❯ cd").is_none());
        assert!(parse_line("~ ❯ cd a b").is_none());
        assert!(parse_line("Desktop").is_none());
        assert!(parse_line("").is_none());
        assert!(parse_line("echo cd ").is_some_and(|r| r.prefix.is_empty()), "the word before the space decides");
    }

    #[test]
    fn parse_keeps_escaped_spaces() {
        let r = parse_line("cd My\\ Fo").unwrap();
        assert_eq!(r.prefix, "My\\ Fo");
        assert_eq!(r.start_col, 3);
    }

    #[test]
    fn resolve_dirs() {
        use std::path::{Path, PathBuf};
        let (cwd, home) = (Path::new("/w"), Path::new("/Users/me"));
        assert_eq!(resolve("", cwd, home), PathBuf::from("/w"));
        assert_eq!(resolve("src/", cwd, home), PathBuf::from("/w/src/"));
        assert_eq!(resolve("~/", cwd, home), PathBuf::from("/Users/me/"));
        assert_eq!(resolve("/usr/", cwd, home), PathBuf::from("/usr/"));
    }
}
