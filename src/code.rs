//! Basic highlighting for the file viewer: quoted strings and line comments,
//! chosen by extension. Per line, no grammar (multi-line strings and block
//! comments that span lines are not tracked).

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Kind {
    Code,
    Str,
    Comment,
}

/// Comment marker, whether `/* */` exists, and the string quotes of a language.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Lang {
    pub line: Option<&'static str>,
    pub block: bool,
    pub quotes: &'static str,
}

/// The language of a file by its name (extension, or a few known names).
pub fn lang(file_name: &str) -> Lang {
    let lower = file_name.to_ascii_lowercase();
    let ext = lower.rsplit_once('.').map_or(lower.as_str(), |(_, e)| e);
    let (line, block, quotes) = match ext {
        "rs" => (Some("//"), true, "\""),
        "c" | "h" | "cc" | "cpp" | "hpp" | "m" | "mm" | "java" | "kt" | "kts" | "swift" | "go" | "cs" | "scala" | "dart" | "scss" | "less" | "proto" | "zig" => (Some("//"), true, "\"'"),
        "js" | "jsx" | "ts" | "tsx" | "mjs" | "cjs" | "vue" | "svelte" => (Some("//"), true, "\"'`"),
        "css" => (None, true, "\"'"),
        "sh" | "bash" | "zsh" | "fish" | "py" | "rb" | "toml" | "yaml" | "yml" | "conf" | "ini" | "env" | "r" | "pl" | "tf" | "nix" | "gitignore" | "dockerignore" | "makefile" | "dockerfile" | "zshrc" | "bashrc" => (Some("#"), false, "\"'"),
        "sql" | "lua" | "hs" => (Some("--"), false, "'\""),
        "json" | "jsonc" => (None, false, "\""),
        _ => (None, false, ""),
    };
    Lang { line, block, quotes }
}

/// Byte ranges of `text` with their kind, covering the whole line in order.
pub fn spans(text: &str, lang: Lang) -> Vec<(Kind, std::ops::Range<usize>)> {
    let mut out: Vec<(Kind, std::ops::Range<usize>)> = vec![];
    let push = |out: &mut Vec<(Kind, std::ops::Range<usize>)>, kind: Kind, r: std::ops::Range<usize>| {
        if r.is_empty() {
            return;
        }
        match out.last_mut() {
            Some((k, last)) if *k == kind && last.end == r.start => last.end = r.end,
            _ => out.push((kind, r)),
        }
    };
    let bytes = text.as_bytes();
    let mut i = 0;
    let mut start = 0;
    while i < bytes.len() {
        let rest = &text[i..];
        if lang.line.is_some_and(|m| rest.starts_with(m)) {
            push(&mut out, Kind::Code, start..i);
            push(&mut out, Kind::Comment, i..text.len());
            return out;
        }
        if lang.block && rest.starts_with("/*") {
            push(&mut out, Kind::Code, start..i);
            let end = rest[2..].find("*/").map_or(text.len(), |e| i + 2 + e + 2);
            push(&mut out, Kind::Comment, i..end);
            i = end;
            start = end;
            continue;
        }
        let c = bytes[i] as char;
        if lang.quotes.contains(c) {
            push(&mut out, Kind::Code, start..i);
            let mut j = i + 1;
            while j < bytes.len() && bytes[j] as char != c {
                j += if bytes[j] == b'\\' { 2 } else { 1 };
            }
            let end = (j + 1).min(text.len());
            push(&mut out, Kind::Str, i..end);
            i = end;
            start = end;
            continue;
        }
        i += rest.chars().next().map_or(1, char::len_utf8);
    }
    push(&mut out, Kind::Code, start..text.len());
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn kinds<'a>(text: &'a str, file: &str) -> Vec<(Kind, &'a str)> {
        spans(text, lang(file)).into_iter().map(|(k, r)| (k, &text[r])).collect()
    }

    #[test]
    fn rust_strings_and_comments() {
        assert_eq!(kinds(r#"let x = "ho\"la"; // saludo"#, "main.rs"), vec![(Kind::Code, "let x = "), (Kind::Str, r#""ho\"la""#), (Kind::Code, "; "), (Kind::Comment, "// saludo")]);
        // A lifetime is not a string in Rust.
        assert_eq!(kinds("fn f<'a>(x: &'a str)", "lib.rs"), vec![(Kind::Code, "fn f<'a>(x: &'a str)")]);
        assert_eq!(kinds("a /* b */ c", "x.rs"), vec![(Kind::Code, "a "), (Kind::Comment, "/* b */"), (Kind::Code, " c")]);
    }

    #[test]
    fn other_languages() {
        assert_eq!(kinds("x = 'a#b' # c", "s.py"), vec![(Kind::Code, "x = "), (Kind::Str, "'a#b'"), (Kind::Code, " "), (Kind::Comment, "# c")]);
        assert_eq!(kinds("select 1 -- uno", "q.sql")[1], (Kind::Comment, "-- uno"));
        assert_eq!(kinds("const s = `tpl`", "a.ts")[1], (Kind::Str, "`tpl`"));
        assert_eq!(kinds("unterminated \"str", "a.go")[1], (Kind::Str, "\"str"));
        assert_eq!(kinds("# no comments here", "notes.txt"), vec![(Kind::Code, "# no comments here")]);
        assert_eq!(kinds("ñandú // é", "a.rs")[1], (Kind::Comment, "// é"));
        assert_eq!(lang("Dockerfile").line, Some("#"));
    }
}
