//! Phone pushes (`[notify]` in the config) through ntfy and/or a Telegram bot:
//! one `curl` per channel per waiting or finished session, off the UI thread.
//! Never sends a tool's arguments.
use std::io::Write;
use std::process::{Command, Stdio};

use crate::config::NotifyConfig;

/// Title and body of the push for a session in tab `tab`. `ask` is the panel's
/// "Tool · argument" line while waiting; `None` means the turn ended.
pub fn message(tab: &str, ask: Option<&str>) -> (String, String) {
    let title = format!("Cardumen · {tab}");
    let body = match ask {
        Some(a) => {
            let tool = a.split(" · ").next().unwrap_or("").trim();
            if tool.is_empty() { "Te espera".to_string() } else { format!("Te espera: {tool}") }
        }
        None => "Lista".to_string(),
    };
    (title, body)
}

/// Only web URLs: the value comes from the config file, but `curl` also speaks file:// and others.
pub fn valid_url(url: &str) -> bool {
    url.starts_with("https://") || url.starts_with("http://")
}

/// A Telegram bot token as @BotFather gives it: `<digits>:<letters, digits, _ or ->`.
pub fn valid_token(t: &str) -> bool {
    match t.split_once(':') {
        Some((id, key)) => !id.is_empty() && id.chars().all(|c| c.is_ascii_digit()) && !key.is_empty() && key.chars().all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-'),
        None => false,
    }
}

/// A numeric Telegram chat id (negative for groups).
pub fn valid_chat(c: &str) -> bool {
    let digits = c.strip_prefix('-').unwrap_or(c);
    !digits.is_empty() && digits.chars().all(|c| c.is_ascii_digit())
}

/// The Telegram bot and chat, when both are set and well formed.
fn telegram(cfg: &NotifyConfig) -> Option<(String, String)> {
    let token = cfg.telegram_token.as_deref().map(str::trim).filter(|t| valid_token(t))?;
    let chat = cfg.telegram_chat.as_deref().map(str::trim).filter(|c| valid_chat(c))?;
    Some((token.to_string(), chat.to_string()))
}

/// The ntfy URL, when set and a web URL.
fn ntfy(cfg: &NotifyConfig) -> Option<String> {
    cfg.url.as_deref().map(str::trim).filter(|u| valid_url(u)).map(str::to_string)
}

/// Is any channel on?
pub fn enabled(cfg: &NotifyConfig) -> bool {
    ntfy(cfg).is_some() || telegram(cfg).is_some()
}

/// A value inside double quotes of a curl config file.
fn quoted(s: &str) -> String {
    let mut out = String::with_capacity(s.len() + 2);
    out.push('"');
    for c in s.chars() {
        match c {
            '\\' => out.push_str("\\\\"),
            '"' => out.push_str("\\\""),
            '\n' => out.push_str("\\n"),
            '\r' => {}
            '\t' => out.push_str("\\t"),
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

/// curl options for Telegram's `sendMessage`, read from stdin (`--config -`) so the
/// token, which is part of the URL, never shows in the process list.
fn telegram_config(token: &str, chat: &str, title: &str, body: &str) -> String {
    let url = format!("https://api.telegram.org/bot{token}/sendMessage");
    let text = format!("{title}\n{body}");
    format!(
        "silent\nshow-error\nfail\nmax-time = 10\noutput = \"/dev/null\"\nurl = {}\ndata-urlencode = {}\ndata-urlencode = {}\n",
        quoted(&url),
        quoted(&format!("chat_id={chat}")),
        quoted(&format!("text={text}")),
    )
}

/// Run `curl` with `args`, writing `stdin` to it; failures are ignored.
fn curl(args: &[&str], stdin: &str) {
    let child = Command::new("curl").args(args).stdin(Stdio::piped()).stdout(Stdio::null()).stderr(Stdio::null()).spawn();
    if let Ok(mut child) = child {
        if let Some(mut pipe) = child.stdin.take() {
            let _ = pipe.write_all(stdin.as_bytes());
        }
        let _ = child.wait();
    }
}

/// Send the push to every channel that is on, in its own thread.
pub fn send(cfg: &NotifyConfig, title: String, body: String, waiting: bool) {
    let (url, bot) = (ntfy(cfg), telegram(cfg));
    if url.is_none() && bot.is_none() {
        return;
    }
    let _ = std::thread::Builder::new().name("notify".into()).spawn(move || {
        // Header values cannot carry newlines.
        let title = title.replace(['\r', '\n'], " ");
        if let Some(url) = url {
            let tags = if waiting { "hourglass" } else { "white_check_mark" };
            curl(&["-fsS", "-m", "10", "-o", "/dev/null", "-H", &format!("Title: {title}"), "-H", &format!("Tags: {tags}"), "--data-binary", "@-", &url], &body);
        }
        if let Some((token, chat)) = bot {
            let icon = if waiting { "⏳" } else { "✅" };
            curl(&["--config", "-"], &telegram_config(&token, &chat, &format!("{icon} {title}"), &body));
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn messages_hide_arguments() {
        assert_eq!(message("api", Some("Bash · git push https://token@host")), ("Cardumen · api".into(), "Te espera: Bash".into()));
        assert_eq!(message("api", Some("")).1, "Te espera");
        assert_eq!(message("api", None).1, "Lista");
        assert!(valid_url("https://ntfy.sh/x") && !valid_url("file:///etc/passwd") && !valid_url("-o/tmp/x"));
    }

    #[test]
    fn telegram_channel() {
        assert!(valid_token("123456:ABC-def_9") && !valid_token("123456") && !valid_token(":abc") && !valid_token("12:a b") && !valid_token("x1:abc"));
        assert!(valid_chat("987654321") && valid_chat("-100123") && !valid_chat("-") && !valid_chat("@canal") && !valid_chat(""));
        let mut cfg = NotifyConfig::default();
        assert!(!enabled(&cfg));
        cfg.telegram_token = Some("123:abc".into());
        assert!(!enabled(&cfg), "needs the chat too");
        cfg.telegram_chat = Some(" 42 ".into());
        assert!(enabled(&cfg));
        assert_eq!(telegram(&cfg), Some(("123:abc".into(), "42".into())));
        cfg.telegram_chat = Some("42; rm -rf".into());
        assert!(!enabled(&cfg));

        let c = telegram_config("123:abc", "42", "Cardumen · \"api\"", "Te espera: Bash");
        assert!(c.contains("url = \"https://api.telegram.org/bot123:abc/sendMessage\"\n"));
        assert!(c.contains("data-urlencode = \"chat_id=42\"\n"));
        assert!(c.contains("data-urlencode = \"text=Cardumen · \\\"api\\\"\\nTe espera: Bash\"\n"));
        assert!(c.contains("fail\n") && c.contains("max-time = 10\n"));
    }
}
