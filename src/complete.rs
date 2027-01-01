//! Path completion for `cd`, `ls`, `code` and `open`: the request read from the cursor row, the ranked
//! candidates, and the bytes that fill one in. The popup itself lives in main.

use std::cmp::Reverse;
use std::path::{Path, PathBuf};

use alacritty_terminal::event::EventListener;
use alacritty_terminal::term::cell::Flags;
use alacritty_terminal::term::{Term, TermMode};

use crate::{fuzzy, input};

/// Commands whose argument is a directory.
const FOLDERS: [&str; 3] = ["cd", "z", "pushd"];
/// Commands that take files too.
const FILES: [&str; 3] = ["ls", "code", "open"];

/// A path being typed, as it reads on screen: the directory part of the partial path
/// (up to and including its last `/`) and the name typed after it.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Request {
    pub dir: String,
    pub prefix: String,
    /// The command takes files too, not only folders.
    pub files: bool,
}

/// The request in a cursor row (text from column 0 to the cursor), if the row ends in
/// `cd <partial>` or `cd `, or the same with another known command. Only `ls` may have
/// options before the path: none of them takes a value. A `\ ` keeps a word together.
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
    let (mut cmd_end, partial_start) = if chars.last() == Some(&' ') {
        (chars.len() - 1, chars.len())
    } else {
        let s = word_start(chars.len());
        if s == 0 {
            return None;
        }
        (s - 1, s)
    };
    let partial = word(partial_start, chars.len());
    let mut cmd = word(word_start(cmd_end), cmd_end);
    let mut options = partial.starts_with('-');
    while cmd.starts_with('-') && word_start(cmd_end) > 0 {
        options = true;
        cmd_end = word_start(cmd_end) - 1;
        cmd = word(word_start(cmd_end), cmd_end);
    }
    let files = FILES.contains(&cmd.as_str());
    if !files && !FOLDERS.contains(&cmd.as_str()) || partial.starts_with('-') || options && cmd != "ls" {
        return None;
    }
    let split = partial.rfind('/').map_or(0, |i| i + 1);
    Some(Request { dir: partial[..split].to_string(), prefix: partial[split..].to_string(), files })
}

/// A typed word without the shell's backslashes: `My\ Folder` is `My Folder`.
fn unescape(word: &str) -> String {
    let mut chars = word.chars();
    std::iter::from_fn(|| match chars.next()? {
        '\\' => chars.next(),
        c => Some(c),
    })
    .collect()
}

/// The folder a typed directory part names: `~` is `home`, a relative part is inside `cwd`.
pub fn resolve(dir: &str, cwd: &Path, home: &Path) -> PathBuf {
    let dir = unescape(dir);
    match dir.strip_prefix('~') {
        Some(rest) if rest.is_empty() || rest.starts_with('/') => home.join(rest.trim_start_matches('/')),
        _ => cwd.join(dir),
    }
}

/// The cursor row from column 0 to the cursor, or `None` when a full-screen program is
/// up or the pane is scrolled back. Wide-char spacer cells are skipped.
pub fn cursor_row<L: EventListener>(term: &Term<L>) -> Option<String> {
    let grid = term.grid();
    if term.mode().contains(TermMode::ALT_SCREEN) || grid.display_offset() != 0 {
        return None;
    }
    let cursor = grid.cursor.point;
    let row = &grid[cursor.line];
    Some((0..cursor.column.0).map(|c| &row[alacritty_terminal::index::Column(c)]).filter(|cell| !cell.flags.intersects(Flags::WIDE_CHAR_SPACER | Flags::LEADING_WIDE_CHAR_SPACER)).map(|cell| cell.c).collect())
}

/// A key pressed while the popup shows.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum PopupKey {
    Up,
    Down,
    Enter,
    Tab,
    Esc,
    Other,
}

/// What the popup does with a key: change the selection, fill in a row, hide until
/// the word changes, or let the key through to the shell.
#[derive(PartialEq, Eq, Debug)]
pub enum SelStep {
    Select(Option<usize>),
    Fill(usize),
    Dismiss,
    Pass,
}

/// The key table: with no row selected only Tab and ↓ act; once one is, the arrows,
/// Enter, Tab and Esc belong to the popup.
pub fn next_sel(sel: Option<usize>, n: usize, key: PopupKey) -> SelStep {
    use PopupKey::*;
    use SelStep::*;
    match (sel, key) {
        (None, Tab) => Fill(0),
        (None, Down) => Select(Some(0)),
        (None, _) => Pass,
        (Some(i), Up) => Select(i.checked_sub(1)),
        (Some(i), Down) => Select(Some((i + 1).min(n.saturating_sub(1)))),
        (Some(i), Enter | Tab) => Fill(i),
        (Some(_), Esc) => Dismiss,
        (Some(_), Other) => Pass,
    }
}

/// Rows the popup shows at most (same as the quick switcher).
pub const ROWS: usize = 8;

/// Names of the folders in `dir`, links to folders included, each with a final `/`; with
/// `files`, the other entries too. A name with a control character is left out: typed into
/// the shell, it would act as a key.
pub fn entries(dir: &Path, files: bool) -> Vec<String> {
    let Ok(entries) = std::fs::read_dir(dir) else { return vec![] };
    entries
        .flatten()
        .filter_map(|e| {
            let name = e.file_name().into_string().ok()?;
            let folder = e.file_type().is_ok_and(|t| t.is_dir() || t.is_symlink() && e.path().is_dir());
            if folder { Some(name + "/") } else { files.then_some(name) }
        })
        .filter(|name| !name.contains(char::is_control))
        .collect()
}

/// Names matching `prefix`, best first, at most `ROWS`. Hidden names only
/// when the prefix itself starts with `.`. An empty prefix keeps name order.
pub fn candidates(prefix: &str, entries: impl IntoIterator<Item = String>) -> Vec<String> {
    let prefix = &unescape(prefix);
    let hidden = prefix.starts_with('.');
    let mut ranked: Vec<(i32, String)> = entries
        .into_iter()
        .filter(|name| name.starts_with('.') == hidden)
        .filter_map(|name| Some((if prefix.is_empty() { 0 } else { fuzzy::score(prefix, name.trim_end_matches('/'))? }, name)))
        .collect();
    ranked.sort_by(|a, b| (Reverse(a.0), &a.1).cmp(&(Reverse(b.0), &b.1)));
    ranked.into_iter().map(|(_, name)| name).take(ROWS).collect()
}

/// What to type so the shell's partial word becomes `name`: erase the prefix, then the name.
pub fn type_bytes(prefix: &str, name: &str) -> Vec<u8> {
    let mut out = vec![0x7f; prefix.chars().count()];
    let folder = name.strip_suffix('/');
    out.extend_from_slice(input::shell_escape(folder.unwrap_or(name)).as_bytes());
    out.extend(folder.map(|_| b'/'));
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
    fn escaped_names_match_and_resolve() {
        assert_eq!(candidates("My\\ Fo", names(&["Music", "My Folder"])), names(&["My Folder"]));
        assert_eq!(resolve("My\\ Folder/", Path::new("/w"), Path::new("/h")), PathBuf::from("/w/My Folder/"));
    }

    #[test]
    fn folders_follow_links_and_skip_control_characters() {
        let root = std::env::temp_dir().join(format!("cardumen-test-folders-{}", std::process::id()));
        for dir in ["real", "bad\rname"] {
            std::fs::create_dir_all(root.join(dir)).unwrap();
        }
        std::fs::write(root.join("file"), "").unwrap();
        std::os::unix::fs::symlink(root.join("real"), root.join("link")).unwrap();
        std::os::unix::fs::symlink(root.join("gone"), root.join("broken")).unwrap();
        let sorted = |files| {
            let mut got = entries(&root, files);
            got.sort();
            got
        };
        assert_eq!(sorted(false), names(&["link/", "real/"]));
        assert_eq!(sorted(true), names(&["broken", "file", "link/", "real/"]));
        assert_eq!(entries(&root.join("gone"), true), names(&[]));
        std::fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn type_bytes_backspaces_prefix_chars_and_escapes() {
        assert_eq!(type_bytes("dsk", "Desktop/"), b"\x7f\x7f\x7fDesktop/".to_vec());
        assert_eq!(type_bytes("My\\ Fo", "My Folder/"), b"\x7f\x7f\x7f\x7f\x7f\x7fMy\\ Folder/".to_vec());
        assert_eq!(type_bytes("日本", "日本語/"), "\u{7f}\u{7f}日本語/".as_bytes().to_vec());
        assert_eq!(type_bytes("", "a/"), b"a/".to_vec());
        assert_eq!(type_bytes("no", "my notes.md"), b"\x7f\x7fmy\\ notes.md".to_vec());
    }

    #[test]
    fn parse_cd_with_prompt() {
        let r = parse_line("~ ❯ cd Des").unwrap();
        assert_eq!(r, Request { dir: "".into(), prefix: "Des".into(), files: false });
        assert_eq!(parse_line("~ ❯ cd ").unwrap(), Request { dir: "".into(), prefix: "".into(), files: false });
        assert_eq!(parse_line("cd src/re").unwrap(), Request { dir: "src/".into(), prefix: "re".into(), files: false });
        assert_eq!(parse_line("❯ z ~/pro").unwrap(), Request { dir: "~/".into(), prefix: "pro".into(), files: false });
        assert_eq!(parse_line("pushd /usr/lo").unwrap().dir, "/usr/");
    }

    #[test]
    fn parse_rejects_other_lines() {
        assert!(parse_line("~ ❯ cat Des").is_none());
        assert!(parse_line("~ ❯ cd").is_none());
        assert!(parse_line("~ ❯ cd a b").is_none());
        assert!(parse_line("Desktop").is_none());
        assert!(parse_line("").is_none());
        assert!(parse_line("echo cd ").is_some_and(|r| r.prefix.is_empty()), "the word before the space decides");
    }

    #[test]
    fn parse_commands_that_take_files() {
        for line in ["~ ❯ ls src/ma", "~ ❯ ls -la src/ma", "ls -l -a src/ma", "code src/ma", "❯ open src/ma"] {
            assert_eq!(parse_line(line), Some(Request { dir: "src/".into(), prefix: "ma".into(), files: true }), "{line}");
        }
        // An option being typed, or one that may take a value: what follows may not be a path.
        for line in ["ls -l", "open -a Saf", "code --goto sr", "cd -P sr", "-l sr", "code a b", "- - a"] {
            assert_eq!(parse_line(line), None, "{line}");
        }
    }

    #[test]
    fn parse_keeps_escaped_spaces() {
        let r = parse_line("cd My\\ Fo").unwrap();
        assert_eq!(r.prefix, "My\\ Fo");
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

    use alacritty_terminal::event::VoidListener;
    use alacritty_terminal::grid::Dimensions;
    use alacritty_terminal::term::{self, Term};
    use alacritty_terminal::vte::ansi;

    struct Size;
    impl Dimensions for Size {
        fn total_lines(&self) -> usize {
            5
        }
        fn screen_lines(&self) -> usize {
            5
        }
        fn columns(&self) -> usize {
            40
        }
    }

    fn advance(term: &mut Term<VoidListener>, bytes: &[u8]) {
        ansi::Processor::<ansi::StdSyncHandler>::new().advance(term, bytes);
    }

    fn term_with(text: &str) -> Term<VoidListener> {
        let mut term = Term::new(term::Config::default(), &Size, VoidListener);
        advance(&mut term, text.as_bytes());
        term
    }

    #[test]
    fn cursor_row_reads_up_to_the_cursor_skipping_spacers() {
        let mut term = term_with("~ ❯ cd 日本");
        assert_eq!(cursor_row(&term).as_deref(), Some("~ ❯ cd 日本"));
        advance(&mut term, b"\x1b[?1049h");
        assert_eq!(cursor_row(&term), None);
    }

    #[test]
    fn key_table() {
        use PopupKey::*;
        use SelStep::*;
        assert_eq!(next_sel(None, 3, Tab), Fill(0));
        assert_eq!(next_sel(None, 3, Down), Select(Some(0)));
        assert_eq!(next_sel(None, 3, Enter), Pass);
        assert_eq!(next_sel(None, 3, Esc), Pass);
        assert_eq!(next_sel(Some(0), 3, Up), Select(None));
        assert_eq!(next_sel(Some(2), 3, Down), Select(Some(2)));
        assert_eq!(next_sel(Some(1), 3, Enter), Fill(1));
        assert_eq!(next_sel(Some(1), 3, Esc), Dismiss);
        assert_eq!(next_sel(Some(1), 3, Other), Pass);
    }
}
