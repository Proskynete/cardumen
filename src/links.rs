//! Finding and opening URLs: terminal text, panel Markdown links, the PR card.

/// The http(s) URL covering char index `col` of `line`, if any.
pub fn url_at(line: &str, col: usize) -> Option<String> {
    let chars: Vec<char> = line.chars().collect();
    let starts_with = |i: usize, p: &str| p.chars().enumerate().all(|(k, c)| chars.get(i + k) == Some(&c));
    let mut i = 0;
    while i < chars.len() {
        if !(starts_with(i, "https://") || starts_with(i, "http://")) {
            i += 1;
            continue;
        }
        let start = i;
        let mut end = start;
        while end < chars.len() && !chars[end].is_whitespace() && !"<>\"'`│".contains(chars[end]) {
            end += 1;
        }
        // Trailing punctuation belongs to the sentence; a `)` only to a URL that opened one.
        while end > start {
            let (c, url) = (chars[end - 1], &chars[start..end]);
            let count = |x: char| url.iter().filter(|&&u| u == x).count();
            if ".,;:!?".contains(c) || (c == ')' && count('(') < count(')')) || (c == ']' && count('[') < count(']')) {
                end -= 1;
            } else {
                break;
            }
        }
        if (start..end).contains(&col) {
            return Some(chars[start..end].iter().collect());
        }
        i = end.max(start + 1);
    }
    None
}

const IMAGE_EXTS: [&str; 6] = ["png", "jpg", "jpeg", "gif", "webp", "bmp"];

/// The image path covering char index `col` of `line` (as typed: maybe relative,
/// `~/`, quoted or with backslash-escaped spaces), unescaped.
/// Is `path` an image the hover preview shows (by extension)?
pub fn is_image(path: &std::path::Path) -> bool {
    path.extension().and_then(|e| e.to_str()).is_some_and(|e| IMAGE_EXTS.contains(&e.to_ascii_lowercase().as_str()))
}

pub fn image_path_at(line: &str, col: usize) -> Option<String> {
    path_at(line, col, &IMAGE_EXTS)
}

/// Like `image_path_at`, for Markdown files.
pub fn md_path_at(line: &str, col: usize) -> Option<String> {
    path_at(line, col, &["md", "markdown"])
}

/// Any path covering `col`, with an optional `:line` or `:line:col` suffix
/// (as Claude writes `src/main.rs:120`): the path and the 1-based line.
pub fn any_path_at(line: &str, col: usize) -> Option<(String, Option<u32>)> {
    let token = token_at(line, col)?;
    let mut parts = token.rsplitn(3, ':').collect::<Vec<_>>();
    parts.reverse();
    let num = |p: &str| !p.is_empty() && p.chars().all(|c| c.is_ascii_digit());
    let (path, at) = match parts.as_slice() {
        [p, l, c] if num(l) && num(c) => (p.to_string(), l.parse().ok()),
        [p, l] if num(l) => (p.to_string(), l.parse().ok()),
        [a, b, l] if num(l) => (format!("{a}:{b}"), l.parse().ok()),
        _ => (token.clone(), None),
    };
    (!path.is_empty()).then_some((path, at))
}

fn path_at(line: &str, col: usize, exts: &[&str]) -> Option<String> {
    let token = token_at(line, col)?;
    let ext = token.rsplit_once('.')?.1.to_ascii_lowercase();
    exts.contains(&ext.as_str()).then_some(token)
}

/// The whitespace-delimited token covering `col` (backslash-escaped spaces kept),
/// without surrounding quotes, brackets and trailing punctuation.
fn token_at(line: &str, col: usize) -> Option<String> {
    let chars: Vec<char> = line.chars().collect();
    let escaped = |i: usize| i > 0 && chars[i - 1] == '\\';
    let part = |i: usize| !chars[i].is_whitespace() || escaped(i);
    if col >= chars.len() || !part(col) {
        return None;
    }
    let (mut start, mut end) = (col, col + 1);
    while start > 0 && part(start - 1) {
        start -= 1;
    }
    while end < chars.len() && part(end) {
        end += 1;
    }
    let token: String = (start..end).filter(|&i| chars[i] != '\\' || escaped(i)).map(|i| chars[i]).collect();
    let token = token.trim_start_matches(|c: char| "\"'`([<".contains(c)).trim_end_matches(|c: char| "\"'`)]>,;:.".contains(c));
    (!token.is_empty()).then(|| token.to_string())
}

/// Only web links: terminal output and Claude's text are untrusted, and `open`
/// would otherwise launch any app registered for a scheme (or run a file:// path).
pub fn is_web(url: &str) -> bool {
    url.starts_with("https://") || url.starts_with("http://")
}

pub fn open(url: &str) {
    if is_web(url) {
        let _ = std::process::Command::new("open").arg(url).spawn();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_url_under_column() {
        let line = "ver https://github.com/a/b/pull/2. y (https://x.dev/a_(b)) fin";
        assert_eq!(url_at(line, 4).as_deref(), Some("https://github.com/a/b/pull/2"));
        assert_eq!(url_at(line, 32).as_deref(), Some("https://github.com/a/b/pull/2"));
        assert_eq!(url_at(line, 33), None); // the period
        assert_eq!(url_at(line, 40).as_deref(), Some("https://x.dev/a_(b)"));
        assert_eq!(url_at(line, 0), None);
        assert_eq!(url_at("añadí http://ñ.cl/é ok", 8).as_deref(), Some("http://ñ.cl/é"));
    }

    #[test]
    fn finds_image_paths() {
        let line = r"ver /Users/a/Captura\ de\ pantalla.png y 'img/logo.JPG'. fin";
        assert_eq!(image_path_at(line, 10).as_deref(), Some("/Users/a/Captura de pantalla.png"));
        assert_eq!(image_path_at(line, 24).as_deref(), Some("/Users/a/Captura de pantalla.png"));
        assert_eq!(image_path_at(line, 44).as_deref(), Some("img/logo.JPG"));
        assert_eq!(image_path_at(line, 1), None);
        assert_eq!(image_path_at("src/main.rs", 3), None);
        assert_eq!(md_path_at("ver `businesses/README.md`.", 8).as_deref(), Some("businesses/README.md"));
        assert_eq!(md_path_at("img/logo.png", 3), None);
        let any = |l: &str, c: usize| any_path_at(l, c);
        assert_eq!(any("ver `src/main.rs:120`.", 6), Some(("src/main.rs".into(), Some(120))));
        assert_eq!(any("src/prs.rs:33:9 error", 2), Some(("src/prs.rs".into(), Some(33))));
        assert_eq!(any("Cargo.toml", 0), Some(("Cargo.toml".into(), None)));
        assert_eq!(any("(scripts/bundle.sh)", 3), Some(("scripts/bundle.sh".into(), None)));
        assert_eq!(any("a  b", 1), None);
    }

    #[test]
    fn only_web_schemes() {
        assert!(is_web("https://a.b"));
        assert!(!is_web("file:///etc/passwd"));
        assert!(!is_web("javascript:alert(1)"));
    }
}
