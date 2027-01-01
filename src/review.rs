//! Review comments on diff lines, sent to Claude as one prompt.
use crate::diff::{Kind, Line};

/// Lines quoted per comment in the prompt.
const QUOTED: usize = 6;

#[derive(Clone, PartialEq, Debug)]
pub struct Comment {
    pub path: String,
    /// The commented lines, as the viewer showed them.
    pub lines: Vec<Line>,
    pub text: String,
}

impl Comment {
    /// Does this comment cover `line` of `path`?
    pub fn covers(&self, path: &str, line: &Line) -> bool {
        self.path == path && self.lines.iter().any(|l| l.old == line.old && l.new == line.new && l.kind == line.kind)
    }

    /// "src/main.rs:120-124", or old numbers "(eliminadas)" when only removed lines.
    pub fn place(&self) -> String {
        let span = |nums: Vec<u32>| match (nums.iter().min(), nums.iter().max()) {
            (Some(a), Some(b)) if a == b => Some(a.to_string()),
            (Some(a), Some(b)) => Some(format!("{a}-{b}")),
            _ => None,
        };
        if let Some(r) = span(self.lines.iter().filter_map(|l| l.new).collect()) {
            return format!("{}:{r}", self.path);
        }
        match span(self.lines.iter().filter_map(|l| l.old).collect()) {
            Some(r) => format!("{}:{r} (eliminadas)", self.path),
            None => self.path.clone(),
        }
    }
}

/// One prompt with every comment: place, quoted lines and the comment text.
pub fn prompt(comments: &[Comment]) -> String {
    let mut out = String::from("Comentarios de revisión sobre el diff:\n");
    for c in comments {
        out.push('\n');
        out.push_str(&c.place());
        out.push('\n');
        for l in c.lines.iter().take(QUOTED) {
            let sign = match l.kind {
                Kind::Add => '+',
                Kind::Del => '-',
                _ => ' ',
            };
            out.push_str(&format!("> {sign} {}\n", l.text));
        }
        if c.lines.len() > QUOTED {
            out.push_str(&format!("> … ({} líneas más)\n", c.lines.len() - QUOTED));
        }
        out.push_str(c.text.trim());
        out.push('\n');
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn line(kind: Kind, old: Option<u32>, new: Option<u32>, text: &str) -> Line {
        Line { kind, old, new, text: text.into() }
    }

    #[test]
    fn places_and_prompt() {
        let range = Comment {
            path: "src/main.rs".into(),
            lines: (120..128).map(|n| line(Kind::Add, None, Some(n), &format!("l{n}"))).collect(),
            text: " extrae esto ".into(),
        };
        let removed = Comment { path: "a.rs".into(), lines: vec![line(Kind::Del, Some(7), None, "old")], text: "¿por qué?".into() };
        let mixed = Comment { path: "b.rs".into(), lines: vec![line(Kind::Del, Some(3), None, "x"), line(Kind::Ctx, Some(4), Some(5), "y")], text: "ok".into() };
        assert_eq!(range.place(), "src/main.rs:120-127");
        assert_eq!(removed.place(), "a.rs:7 (eliminadas)");
        assert_eq!(mixed.place(), "b.rs:5");
        assert!(range.covers("src/main.rs", &line(Kind::Add, None, Some(121), "l121")));
        assert!(!range.covers("other.rs", &line(Kind::Add, None, Some(121), "l121")));

        let p = prompt(&[range, removed]);
        assert!(p.starts_with("Comentarios de revisión sobre el diff:\n\nsrc/main.rs:120-127\n> + l120\n"));
        assert!(p.contains("> + l125\n> … (2 líneas más)\nextrae esto\n"));
        assert!(p.ends_with("\na.rs:7 (eliminadas)\n> - old\n¿por qué?\n"));
    }
}
