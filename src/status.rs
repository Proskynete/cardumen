//! State of each agent's session, reported by its hooks over a Unix socket.
use std::io::{BufRead, BufReader};
use std::os::unix::fs::PermissionsExt;
use std::os::unix::net::UnixListener;
use std::path::PathBuf;
use std::time::Instant;

use winit::event_loop::EventLoopProxy;

use crate::agent::Agent;
use crate::layout::PaneId;
use crate::session::UserEvent;

/// What an agent's session is doing.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Phase {
    Working,
    Waiting,
    Done,
}

/// `Some(None)` ends the session; `None` means an unknown event (ignored).
/// `start` (SessionStart) counts as idle: it also fires after a compaction, when a
/// turn may still be running, so the caller keeps a known state over it.
pub fn transition(event: &str) -> Option<Option<Phase>> {
    Some(match event {
        "start" => Some(Phase::Done),
        "prompt" | "tool" => Some(Phase::Working),
        "waiting" => Some(Phase::Waiting),
        "stop" => Some(Phase::Done),
        "end" => None,
        _ => return None,
    })
}

/// What a hook's JSON payload tells us beyond the state.
#[derive(Clone, Default, PartialEq, Debug)]
pub struct Hook {
    pub agent: Agent,
    /// Permission request summary, e.g. "Bash · git push".
    pub ask: Option<String>,
    /// Claude's description of the call, or the file it touches (for the phone push).
    pub about: Option<String>,
    pub transcript: Option<PathBuf>,
    /// The model's context window in tokens (Claude Code 2.1.345+).
    pub window: Option<u64>,
    /// Whether the session runs in `bypassPermissions`, when the event says its mode.
    pub bypass: Option<bool>,
    /// Fired inside a subagent: the window and mode are not the session's.
    pub subagent: bool,
    /// SessionStart: only fills in a missing state (see `transition`).
    pub start: bool,
}

/// Parse `<pane id> <event> [<hook json>]`; the event says which agent it is.
pub fn parse(line: &str) -> Option<(PaneId, Option<Phase>, Hook)> {
    let mut parts = line.trim().splitn(3, ' ');
    let pane = parts.next()?.parse().ok()?;
    let (agent, event) = Agent::of_event(parts.next()?.trim())?;
    let state = transition(event)?;
    let json: Option<serde_json::Value> = parts.next().and_then(|j| serde_json::from_str(j).ok());
    let mut hook = json.map_or_else(Hook::default, |v| Hook {
        ask: (state == Some(Phase::Waiting)).then(|| crate::context::permission_summary(&v)).flatten(),
        about: (state == Some(Phase::Waiting)).then(|| crate::notify::about(&v)).flatten(),
        transcript: v["transcript_path"].as_str().map(PathBuf::from),
        window: v["context_window"]["context_window_size"].as_u64(),
        bypass: v["permission_mode"].as_str().map(|m| m == "bypassPermissions"),
        subagent: !v["agent_id"].is_null(),
        ..Hook::default()
    });
    hook.agent = agent;
    hook.start = event == "start";
    Some((pane, state, hook))
}

#[derive(Clone, Copy)]
pub struct State {
    pub agent: Agent,
    pub phase: Phase,
    pub since: Instant,
}

pub fn elapsed(since: Instant) -> String {
    let s = since.elapsed().as_secs();
    match s {
        0..60 => "ahora".into(),
        60..3600 => format!("{}m", s / 60),
        _ => format!("{}h {}m", s / 3600, s / 60 % 60),
    }
}

/// Cmd+J target among `(pane, unread, since)`: waiting panes, then unread ones, each from
/// oldest to newest; the one after `focused` in that order (wrapping), or the first when
/// `focused` is not in it.
pub fn next_waiting(mut panes: Vec<(PaneId, bool, Instant)>, focused: PaneId) -> Option<PaneId> {
    panes.sort_by_key(|&(id, unread, since)| (unread, since, id));
    let next = panes.iter().position(|p| p.0 == focused).map_or(0, |i| (i + 1) % panes.len());
    panes.get(next).map(|p| p.0)
}

pub fn socket_path() -> PathBuf {
    std::env::temp_dir().join(format!("cardumen-{}.sock", std::process::id()))
}

/// Listen for hook lines and forward them to the event loop.
pub fn listen(path: PathBuf, proxy: EventLoopProxy<UserEvent>) -> std::io::Result<()> {
    serve(path, move |event| proxy.send_event(event).is_ok())
}

/// A line from a hook, or from the status line, which never changes a pane's state.
fn event(line: &str) -> Option<UserEvent> {
    if let Some(limits) = crate::limits::parse(line) {
        return Some(UserEvent::Limits(limits));
    }
    parse(line).map(|(pane, state, hook)| UserEvent::Status(pane, state, hook))
}

/// Accept connections and call `on_event` per valid line; stops when it returns false.
fn serve(path: PathBuf, on_event: impl Fn(UserEvent) -> bool + Send + 'static) -> std::io::Result<()> {
    let _ = std::fs::remove_file(&path);
    let listener = UnixListener::bind(&path)?;
    // Owner only; $TMPDIR is already per-user, this is defence in depth.
    std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o600))?;
    std::thread::Builder::new().name("status socket".into()).spawn(move || {
        for stream in listener.incoming().flatten() {
            for line in BufReader::new(stream).lines().map_while(Result::ok) {
                if let Some(event) = event(&line)
                    && !on_event(event) {
                        return;
                    }
            }
        }
    })?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn next_waiting_cycles_oldest_first() {
        let now = Instant::now();
        let (old, new) = (now - std::time::Duration::from_secs(300), now - std::time::Duration::from_secs(60));
        let w = || vec![(2, false, new), (5, false, old)];
        assert_eq!(next_waiting(w(), 9), Some(5));
        assert_eq!(next_waiting(w(), 5), Some(2));
        assert_eq!(next_waiting(w(), 2), Some(5));
        assert_eq!(next_waiting(vec![], 1), None);
    }

    #[test]
    fn next_waiting_leaves_unread_for_last() {
        let now = Instant::now();
        let ago = |s| now - std::time::Duration::from_secs(s);
        // 5 waits; 3 and 7 finished before it started waiting and are unread.
        let all = vec![(3, true, ago(600)), (7, true, ago(300)), (5, false, ago(60))];
        assert_eq!(next_waiting(all.clone(), 9), Some(5));
        assert_eq!(next_waiting(all, 5), Some(3));
        // Visiting 3 reads it, so it is gone from the list: back to the waiting one, then 7.
        let rest = vec![(7, true, ago(300)), (5, false, ago(60))];
        assert_eq!(next_waiting(rest.clone(), 3), Some(5));
        assert_eq!(next_waiting(rest, 5), Some(7));
        // Only unread ones: each press reads one and moves on.
        assert_eq!(next_waiting(vec![(7, true, ago(300))], 3), Some(7));
    }

    #[test]
    fn parses_lines() {
        let none = Hook::default();
        assert_eq!(parse("3 waiting\n"), Some((3, Some(Phase::Waiting), none.clone())));
        assert_eq!(parse("12 prompt"), Some((12, Some(Phase::Working), none.clone())));
        assert_eq!(parse("12 tool"), Some((12, Some(Phase::Working), none.clone())));
        assert_eq!(parse("1 stop"), Some((1, Some(Phase::Done), none.clone())));
        assert_eq!(parse("1 end"), Some((1, None, none.clone())));
        assert_eq!(parse("1 start"), Some((1, Some(Phase::Done), Hook { start: true, ..none })));
        let (_, _, hook) = parse(r#"4 waiting {"transcript_path":"/t.jsonl","tool_name":"Bash","tool_input":{"command":"ls"}}"#).unwrap();
        assert_eq!(hook, Hook { ask: Some("Bash · ls".into()), about: None, transcript: Some("/t.jsonl".into()), ..Hook::default() });
        let (_, _, hook) = parse(r#"4 stop {"transcript_path":"/t.jsonl"}"#).unwrap();
        assert_eq!((hook.ask, hook.window), (None, None));
        let window = |json: &str| parse(&format!("4 tool {json}")).unwrap().2.window;
        assert_eq!(window(r#"{"context_window":{"context_window_size":1000000}}"#), Some(1_000_000));
        let bypass = |json: &str| parse(&format!("4 prompt {json}")).unwrap().2.bypass;
        assert_eq!(bypass(r#"{"permission_mode":"bypassPermissions"}"#), Some(true));
        assert_eq!(bypass(r#"{"permission_mode":"default"}"#), Some(false));
        assert_eq!(bypass("{}"), None);
        assert!(parse(r#"4 tool {"agent_id":"a1"}"#).unwrap().2.subagent);
        let codex = parse(r#"7 codex:waiting {"tool_name":"Bash","tool_input":{"command":"ls"}}"#).unwrap();
        assert_eq!((codex.1, codex.2.agent, codex.2.ask.as_deref()), (Some(Phase::Waiting), Agent::Codex, Some("Bash · ls")));
        assert_eq!(parse("7 codex:end").unwrap().1, None);
        assert_eq!(parse("7 other:stop"), None);
        assert_eq!(parse("1 dance"), None);
        assert_eq!(parse("x waiting"), None);
        assert_eq!(parse(""), None);
    }

    /// The exact command `scripts/install-hooks.py` installs, sent through a real socket.
    #[test]
    fn hook_command_reaches_socket() {
        let path = std::env::temp_dir().join(format!("cardumen-test-{}.sock", std::process::id()));
        let (tx, rx) = std::sync::mpsc::channel();
        serve(path.clone(), move |e| match e {
            UserEvent::Status(pane, state, hook) => tx.send((pane, state, hook)).is_ok(),
            _ => true,
        }).unwrap();
        assert_eq!(std::fs::metadata(&path).unwrap().permissions().mode() & 0o777, 0o600);
        let hook = r#"[ -n "$CARDUMEN_SOCKET" ] && { printf '%s waiting ' "$CARDUMEN_PANE"; tr -d '\n'; echo; } | nc -U -w 1 "$CARDUMEN_SOCKET" >/dev/null 2>&1; exit 0"#;
        let mut child = std::process::Command::new("sh")
            .args(["-c", hook])
            .env("CARDUMEN_SOCKET", &path)
            .env("CARDUMEN_PANE", "7")
            .stdin(std::process::Stdio::piped())
            .stdout(std::process::Stdio::piped())
            .spawn()
            .unwrap();
        use std::io::Write;
        // Claude Code sends pretty or compact JSON on stdin; newlines must not split the line.
        child.stdin.take().unwrap().write_all(b"{\"tool_name\": \"Bash\",\n \"tool_input\": {\"command\": \"git push\"}}\n").unwrap();
        let out = child.wait_with_output().unwrap();
        assert!(out.status.success() && out.stdout.is_empty());
        let got = rx.recv_timeout(std::time::Duration::from_secs(5)).unwrap();
        assert_eq!(got.0, 7);
        assert_eq!(got.1, Some(Phase::Waiting));
        assert_eq!(got.2.ask.as_deref(), Some("Bash · git push"));
        let _ = std::fs::remove_file(path);
    }
}
