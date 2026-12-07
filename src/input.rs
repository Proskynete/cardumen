//! Key events to the bytes an xterm-compatible program expects.
use winit::keyboard::{Key, ModifiersState, NamedKey};

/// xterm modifier parameter: 1 + shift + 2·alt + 4·ctrl.
fn modifier_param(m: ModifiersState) -> u8 {
    1 + m.shift_key() as u8 + 2 * m.alt_key() as u8 + 4 * m.control_key() as u8
}

fn ctrl_byte(c: char) -> Option<u8> {
    match c.to_ascii_lowercase() {
        c @ 'a'..='z' => Some(c as u8 - b'a' + 1),
        '@' | ' ' | '2' => Some(0),
        '[' | '3' => Some(0x1b),
        '\\' | '4' => Some(0x1c),
        ']' | '5' => Some(0x1d),
        '^' | '6' => Some(0x1e),
        '_' | '-' | '7' => Some(0x1f),
        '?' | '8' => Some(0x7f),
        _ => None,
    }
}

/// `key` is the logical key; `plain` is the same key without modifiers applied.
/// Option+character types what the layout gives (`@` is Option+2 on Spanish
/// layouts); only Option with named keys (arrows, Backspace, Enter) is Meta.
/// `meta`: this Option is the one configured as Meta (right Option).
pub fn encode(key: &Key, plain: &Key, text: Option<&str>, mods: ModifiersState, app_cursor: bool, meta: bool) -> Option<Vec<u8>> {
    let esc = |mut v: Vec<u8>| {
        if mods.alt_key() {
            v.insert(0, 0x1b);
        }
        v
    };
    match key {
        Key::Named(named) => encode_named(*named, mods, app_cursor),
        Key::Character(_) if mods.super_key() => None,
        Key::Character(s) if mods.control_key() => {
            let c = match plain {
                Key::Character(p) => p.chars().next(),
                _ => s.chars().next(),
            }?;
            ctrl_byte(c).map(|b| esc(vec![b]))
        }
        Key::Character(_) if meta && mods.alt_key() => match plain {
            Key::Character(p) => Some(esc(if mods.shift_key() { p.to_uppercase() } else { p.to_string() }.into_bytes())),
            _ => text.map(|t| t.as_bytes().to_vec()),
        },
        _ => text.map(|t| t.as_bytes().to_vec()),
    }
}

fn encode_named(key: NamedKey, mods: ModifiersState, app_cursor: bool) -> Option<Vec<u8>> {
    let m = modifier_param(mods);
    let alt_only = mods.alt_key() && !mods.shift_key() && !mods.control_key() && !mods.super_key();
    let csi_letter = |c: char| -> Vec<u8> {
        if m > 1 {
            format!("\x1b[1;{m}{c}").into_bytes()
        } else if app_cursor {
            format!("\x1bO{c}").into_bytes()
        } else {
            format!("\x1b[{c}").into_bytes()
        }
    };
    let tilde = |n: u8| -> Vec<u8> {
        if m > 1 { format!("\x1b[{n};{m}~").into_bytes() } else { format!("\x1b[{n}~").into_bytes() }
    };
    let ss3 = |c: char| -> Vec<u8> {
        if m > 1 { format!("\x1b[1;{m}{c}").into_bytes() } else { format!("\x1bO{c}").into_bytes() }
    };
    let alt = |b: &[u8]| -> Vec<u8> {
        let mut v = b.to_vec();
        if mods.alt_key() {
            v.insert(0, 0x1b);
        }
        v
    };
    // macOS line-editing conventions: Cmd moves by line, Option by word.
    if mods.super_key() {
        return match key {
            NamedKey::ArrowLeft => Some(vec![0x01]),
            NamedKey::ArrowRight => Some(vec![0x05]),
            NamedKey::Backspace => Some(vec![0x15]),
            _ => None,
        };
    }
    Some(match key {
        NamedKey::ArrowLeft if alt_only => b"\x1bb".to_vec(),
        NamedKey::ArrowRight if alt_only => b"\x1bf".to_vec(),
        NamedKey::ArrowUp => csi_letter('A'),
        NamedKey::ArrowDown => csi_letter('B'),
        NamedKey::ArrowRight => csi_letter('C'),
        NamedKey::ArrowLeft => csi_letter('D'),
        NamedKey::Home => csi_letter('H'),
        NamedKey::End => csi_letter('F'),
        NamedKey::Insert => tilde(2),
        NamedKey::Delete => tilde(3),
        NamedKey::PageUp => tilde(5),
        NamedKey::PageDown => tilde(6),
        NamedKey::F1 => ss3('P'),
        NamedKey::F2 => ss3('Q'),
        NamedKey::F3 => ss3('R'),
        NamedKey::F4 => ss3('S'),
        NamedKey::F5 => tilde(15),
        NamedKey::F6 => tilde(17),
        NamedKey::F7 => tilde(18),
        NamedKey::F8 => tilde(19),
        NamedKey::F9 => tilde(20),
        NamedKey::F10 => tilde(21),
        NamedKey::F11 => tilde(23),
        NamedKey::F12 => tilde(24),
        // Shift+Enter as Meta-Enter: newline in Claude Code's prompt and zsh (self-insert-unmeta).
        NamedKey::Enter if mods.shift_key() => b"\x1b\r".to_vec(),
        NamedKey::Enter => alt(b"\r"),
        NamedKey::Tab if mods.shift_key() => b"\x1b[Z".to_vec(),
        NamedKey::Tab => alt(b"\t"),
        NamedKey::Backspace if mods.control_key() => vec![0x08],
        NamedKey::Backspace => alt(&[0x7f]),
        NamedKey::Escape => vec![0x1b],
        NamedKey::Space if mods.control_key() => vec![0],
        NamedKey::Space => alt(b" "),
        _ => return None,
    })
}

/// Backslash-escapes a path for the shell, like Terminal.app does on drop.
pub fn shell_escape(path: &str) -> String {
    let mut out = String::with_capacity(path.len());
    for c in path.chars() {
        if !(c.is_alphanumeric() || "/._-+,:@%".contains(c)) {
            out.push('\\');
        }
        out.push(c);
    }
    out
}

/// Lines of a paste that would run one by one: the app has no bracketed paste
/// and the text has a line break. `None` means it can be sent at once.
pub fn unprotected_lines(text: &str, bracketed: bool) -> Option<usize> {
    (!bracketed && text.contains(['\n', '\r'])).then(|| text.lines().count().max(1))
}

/// Claude Code scrolls its prompt box only with arrow keys (the wheel scrolls the
/// conversation). Its box sits between two `─` rules that say "↑ N more" / "↓ N more"
/// when text is hidden. True when screen row `row` is inside such a box and its rule
/// on the wheel's side says there is more, so arrows never walk into prompt history.
pub fn prompt_box_scrolls(rows: &[String], row: usize, up: bool) -> bool {
    let rule = |r: &String| {
        let n = r.chars().filter(|c| !c.is_whitespace()).count();
        n > 0 && r.chars().filter(|&c| c == '─').count() * 2 >= r.trim_end().chars().count()
    };
    let Some(top) = (0..row.min(rows.len())).rev().find(|&i| rule(&rows[i])) else { return false };
    let Some(bottom) = (row + 1..rows.len()).find(|&i| rule(&rows[i])) else { return false };
    let (edge, arrow) = if up { (&rows[top], '↑') } else { (&rows[bottom], '↓') };
    edge.contains(arrow) && edge.contains("more")
}

pub enum Edit {
    Continue,
    Commit,
    Cancel,
}

/// Line editing with the caret pinned to the end (switcher and find queries).
pub fn edit_line(buf: &mut String, key: &Key, text: Option<&str>, mods: ModifiersState) -> Edit {
    let mut end = buf.len();
    edit_at(buf, &mut end, key, text, mods)
}

/// Line editing with a movable caret, `cursor` being a byte offset into `buf`.
pub fn edit_at(buf: &mut String, cursor: &mut usize, key: &Key, text: Option<&str>, mods: ModifiersState) -> Edit {
    let c = (*cursor).min(buf.len());
    let prev = buf[..c].chars().next_back().map_or(c, |ch| c - ch.len_utf8());
    let next = buf[c..].chars().next().map_or(c, |ch| c + ch.len_utf8());
    match key {
        Key::Named(NamedKey::Enter) => return Edit::Commit,
        Key::Named(NamedKey::Escape) => return Edit::Cancel,
        Key::Named(NamedKey::ArrowLeft) if mods.super_key() => *cursor = 0,
        Key::Named(NamedKey::ArrowRight) if mods.super_key() => *cursor = buf.len(),
        Key::Named(NamedKey::ArrowLeft) => *cursor = prev,
        Key::Named(NamedKey::ArrowRight) => *cursor = next,
        Key::Named(NamedKey::Home) => *cursor = 0,
        Key::Named(NamedKey::End) => *cursor = buf.len(),
        Key::Named(NamedKey::Backspace) if mods.super_key() => {
            buf.replace_range(..c, "");
            *cursor = 0;
        }
        Key::Named(NamedKey::Backspace) => {
            buf.replace_range(prev..c, "");
            *cursor = prev;
        }
        Key::Named(NamedKey::Delete) => buf.replace_range(c..next, ""),
        _ if mods.super_key() || mods.control_key() => {}
        _ => {
            let add: String = text.unwrap_or("").chars().filter(|c| !c.is_control()).collect();
            buf.insert_str(c, &add);
            *cursor = c + add.len();
        }
    }
    Edit::Continue
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn prompt_box_scroll() {
        let rows: Vec<String> = [
            " ▐▛███▛█   Claude Code",
            "─── ↑ 27 more ──────────────────────────────",
            "  linea 28",
            "  linea 29",
            "─── ↓ 8 more ───────────────────────────────",
            "  ⏵⏵ auto mode on",
        ]
        .map(String::from)
        .to_vec();
        assert!(prompt_box_scrolls(&rows, 2, true));
        assert!(prompt_box_scrolls(&rows, 3, false));
        // Outside the box, or on a rule: the wheel goes to Claude Code as usual.
        assert!(!prompt_box_scrolls(&rows, 0, true));
        assert!(!prompt_box_scrolls(&rows, 5, false));
        assert!(!prompt_box_scrolls(&rows, 1, true));
        // Top reached (no "↑ more"): stop, so Up never recalls an older prompt.
        let mut top = rows.clone();
        top[1] = "─".repeat(44);
        assert!(!prompt_box_scrolls(&top, 2, true));
        assert!(prompt_box_scrolls(&top, 2, false));
        // A plain box of rules (another TUI) is left alone.
        let plain: Vec<String> = ["─".repeat(20), "texto".into(), "─".repeat(20)].to_vec();
        assert!(!prompt_box_scrolls(&plain, 1, true));
    }

    #[test]
    fn unprotected_paste() {
        assert_eq!(unprotected_lines("a\nb\nc", true), None);
        assert_eq!(unprotected_lines("git status", false), None);
        assert_eq!(unprotected_lines("git status\n", false), Some(1));
        assert_eq!(unprotected_lines("a\r\nb", false), Some(2));
        assert_eq!(unprotected_lines("a\nb\nc", false), Some(3));
    }

    fn ch(s: &str) -> Key {
        Key::Character(s.into())
    }

    fn named(k: NamedKey, mods: ModifiersState, app: bool) -> Vec<u8> {
        encode(&Key::Named(k), &Key::Named(k), None, mods, app, false).unwrap()
    }

    #[test]
    fn plain_text() {
        assert_eq!(encode(&ch("a"), &ch("a"), Some("a"), ModifiersState::empty(), false, false).unwrap(), b"a");
    }

    #[test]
    fn ctrl_c_is_etx() {
        assert_eq!(encode(&ch("c"), &ch("c"), None, ModifiersState::CONTROL, false, false).unwrap(), [3]);
    }

    #[test]
    fn option_types_layout_chars() {
        assert_eq!(encode(&ch("@"), &ch("2"), Some("@"), ModifiersState::ALT, false, false).unwrap(), b"@");
        assert_eq!(encode(&ch("c"), &ch("c"), None, ModifiersState::ALT | ModifiersState::CONTROL, false, false).unwrap(), b"\x1b\x03");
    }

    #[test]
    fn right_option_is_meta() {
        // With OptionAsAlt::OnlyRight winit reports the plain key for right Option.
        assert_eq!(encode(&ch("b"), &ch("b"), Some("b"), ModifiersState::ALT, false, true).unwrap(), b"\x1bb");
        assert_eq!(encode(&ch("B"), &ch("b"), Some("B"), ModifiersState::ALT | ModifiersState::SHIFT, false, true).unwrap(), b"\x1bB");
    }

    #[test]
    fn arrows() {
        assert_eq!(named(NamedKey::ArrowUp, ModifiersState::empty(), false), b"\x1b[A");
        assert_eq!(named(NamedKey::ArrowUp, ModifiersState::empty(), true), b"\x1bOA");
        assert_eq!(named(NamedKey::ArrowUp, ModifiersState::SHIFT, false), b"\x1b[1;2A");
        assert_eq!(named(NamedKey::ArrowLeft, ModifiersState::ALT, false), b"\x1bb");
        assert_eq!(named(NamedKey::ArrowLeft, ModifiersState::SUPER, false), [1]);
    }

    #[test]
    fn misc_keys() {
        assert_eq!(named(NamedKey::Enter, ModifiersState::empty(), false), b"\r");
        assert_eq!(named(NamedKey::Enter, ModifiersState::SHIFT, false), b"\x1b\r");
        assert_eq!(named(NamedKey::Backspace, ModifiersState::empty(), false), [0x7f]);
        assert_eq!(named(NamedKey::Tab, ModifiersState::SHIFT, false), b"\x1b[Z");
        assert_eq!(named(NamedKey::Delete, ModifiersState::CONTROL, false), b"\x1b[3;5~");
        assert_eq!(named(NamedKey::F5, ModifiersState::empty(), false), b"\x1b[15~");
    }

    #[test]
    fn escapes_dropped_paths() {
        assert_eq!(shell_escape("/Users/a/Captura de pantalla (1).png"), "/Users/a/Captura\\ de\\ pantalla\\ \\(1\\).png");
        assert_eq!(shell_escape("/tmp/añadido.png"), "/tmp/añadido.png");
    }

    #[test]
    fn rename_editing() {
        let mut b = String::from("ab");
        let none = ModifiersState::empty();
        assert!(matches!(edit_line(&mut b, &ch("c"), Some("c"), none), Edit::Continue));
        assert_eq!(b, "abc");
        edit_line(&mut b, &Key::Named(NamedKey::Backspace), None, none);
        assert_eq!(b, "ab");
        edit_line(&mut b, &ch("x"), Some("x"), ModifiersState::CONTROL);
        assert_eq!(b, "ab");
        edit_line(&mut b, &Key::Named(NamedKey::Backspace), None, ModifiersState::SUPER);
        assert_eq!(b, "");
        assert!(matches!(edit_line(&mut b, &Key::Named(NamedKey::Enter), None, none), Edit::Commit));
        assert!(matches!(edit_line(&mut b, &Key::Named(NamedKey::Escape), None, none), Edit::Cancel));
    }

    #[test]
    fn rename_caret() {
        let none = ModifiersState::empty();
        let mut b = String::from("añb");
        let mut c = b.len();
        edit_at(&mut b, &mut c, &Key::Named(NamedKey::ArrowLeft), None, none);
        edit_at(&mut b, &mut c, &Key::Named(NamedKey::ArrowLeft), None, none);
        assert_eq!(c, 1);
        edit_at(&mut b, &mut c, &ch("x"), Some("x"), none);
        assert_eq!((b.as_str(), c), ("axñb", 2));
        edit_at(&mut b, &mut c, &Key::Named(NamedKey::Delete), None, none);
        assert_eq!((b.as_str(), c), ("axb", 2));
        edit_at(&mut b, &mut c, &Key::Named(NamedKey::Backspace), None, none);
        assert_eq!((b.as_str(), c), ("ab", 1));
        edit_at(&mut b, &mut c, &Key::Named(NamedKey::ArrowRight), None, ModifiersState::SUPER);
        assert_eq!(c, 2);
        edit_at(&mut b, &mut c, &Key::Named(NamedKey::ArrowLeft), None, none);
        edit_at(&mut b, &mut c, &Key::Named(NamedKey::Backspace), None, ModifiersState::SUPER);
        assert_eq!((b.as_str(), c), ("b", 0));
        // Past the end (stale cursor) is clamped, never a panic.
        let mut over = 9;
        edit_at(&mut b, &mut over, &ch("c"), Some("c"), none);
        assert_eq!((b.as_str(), over), ("bc", 2));
    }
}
