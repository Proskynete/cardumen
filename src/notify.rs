//! Phone pushes through ntfy (`[notify]` in the config): one `curl` POST per
//! waiting or finished session, off the UI thread. Never sends a tool's arguments.
use std::io::Write;
use std::process::{Command, Stdio};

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

/// POST the push with the system `curl` in its own thread; failures are ignored.
pub fn send(url: String, title: String, body: String, waiting: bool) {
    if !valid_url(&url) {
        return;
    }
    let _ = std::thread::Builder::new().name("notify".into()).spawn(move || {
        // Header values cannot carry newlines.
        let title = title.replace(['\r', '\n'], " ");
        let tags = if waiting { "hourglass" } else { "white_check_mark" };
        let child = Command::new("curl")
            .args(["-fsS", "-m", "10", "-o", "/dev/null", "-H", &format!("Title: {title}"), "-H", &format!("Tags: {tags}"), "--data-binary", "@-", &url])
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn();
        if let Ok(mut child) = child {
            if let Some(mut stdin) = child.stdin.take() {
                let _ = stdin.write_all(body.as_bytes());
            }
            let _ = child.wait();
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
}
