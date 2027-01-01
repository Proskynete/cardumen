//! Phone pushes (`[notify]` in the config) through a Telegram bot, and the
//! replies to them. Every Bot API call is one `curl` off the UI thread, with its
//! options on stdin so the token never shows in the process list. Never sends a
//! tool's arguments; never logs the token or the user's texts.
use std::io::Write;
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Mutex;
use std::time::{Duration, Instant};

use serde_json::{json, Value};
use winit::event_loop::EventLoopProxy;

use crate::config::NotifyConfig;
use crate::layout::PaneId;
use crate::session::UserEvent;

/// How long replies are read after the last push.
const LISTEN: Duration = Duration::from_secs(30 * 60);
/// Long-poll wait of each `getUpdates`, in seconds.
const POLL_WAIT: u64 = 25;

/// The text of the push for a session of `agent` in tab `tab`. `ask` is the panel's
/// "Tool · argument" line while waiting (`None`: the turn ended); `about` is
/// Claude's description of the call or the file it touches. The argument is dropped.
pub fn message(agent: &str, tab: &str, ask: Option<&str>, about: Option<&str>) -> String {
    let mut text = match ask {
        Some(a) => {
            let tool = a.split(" · ").next().unwrap_or("").trim();
            let line = if tool.is_empty() { "Te espera".to_string() } else { format!("Te espera: {tool}") };
            format!("⏳ Cardumen · {tab}\n{line}")
        }
        None => format!("✅ Cardumen · {tab}\nLista"),
    };
    if let Some(about) = about.map(str::trim).filter(|a| !a.is_empty()) {
        text.push('\n');
        // Telegram caps a message at 4096 characters; leave room for the header and footer.
        let mut body: String = about.chars().take(3500).collect();
        if body.len() < about.len() {
            body.push('…');
        }
        text.push_str(&body);
    }
    text.push_str(&format!("\n\nResponde a este mensaje para escribirle a {agent}."));
    text
}

/// The push for a plan window near its limit, from its agent, "5 h" and "84% · hasta 17:50".
pub fn limit_message(agent: &str, window: &str, status: &str) -> String {
    format!("⚠️ Cardumen · {agent}\nLímite {window}: {status}")
}

/// The push as Telegram HTML: bold header, italic footer, Claude's Markdown in between.
pub fn html_message(text: &str) -> String {
    let (head, rest) = text.split_once('\n').unwrap_or((text, ""));
    let (body, foot) = rest.rsplit_once("\n\n").unwrap_or((rest, ""));
    let mut out = format!("<b>{}</b>\n{}", escape(head), html(body));
    if !foot.is_empty() {
        out.push_str(&format!("\n\n<i>{}</i>", escape(foot)));
    }
    out
}

fn escape(s: &str) -> String {
    s.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;")
}

/// Claude's Markdown as the subset of HTML Telegram renders: fenced code, headings and
/// `**bold**` as <b>, `code` as <code>, bullets as •. Unmatched markers stay as typed.
pub fn html(md: &str) -> String {
    let mut out = String::new();
    let mut fence: Option<String> = None;
    for line in md.lines() {
        if let Some(code) = fence.as_mut() {
            if line.trim_start().starts_with("```") {
                out.push_str(&format!("<pre>{}</pre>\n", code.trim_end()));
                fence = None;
            } else {
                code.push_str(&escape(line));
                code.push('\n');
            }
            continue;
        }
        if line.trim_start().starts_with("```") {
            fence = Some(String::new());
            continue;
        }
        let trimmed = line.trim_start();
        if let Some(h) = trimmed.strip_prefix('#').map(|h| h.trim_start_matches('#')).filter(|h| h.starts_with(' ')) {
            out.push_str(&format!("<b>{}</b>\n", inline(h.trim())));
        } else if let Some(item) = trimmed.strip_prefix("- ").or_else(|| trimmed.strip_prefix("* ")) {
            let indent = &line[..line.len() - trimmed.len()];
            out.push_str(&format!("{indent}• {}\n", inline(item)));
        } else {
            out.push_str(&inline(line));
            out.push('\n');
        }
    }
    if let Some(code) = fence {
        out.push_str(&format!("<pre>{}</pre>\n", code.trim_end()));
    }
    out.trim_end().to_string()
}

/// `code` spans first (their content is kept verbatim), then **bold** in the text between.
fn inline(line: &str) -> String {
    let mut out = String::new();
    let parts: Vec<&str> = line.split('`').collect();
    let paired = parts.len() % 2 == 1;
    for (i, part) in parts.iter().enumerate() {
        if i % 2 == 1 && paired {
            out.push_str(&format!("<code>{}</code>", escape(part)));
        } else {
            if i % 2 == 1 {
                out.push('`');
            }
            out.push_str(&bold(part));
        }
    }
    out
}

fn bold(text: &str) -> String {
    let parts: Vec<&str> = text.split("**").collect();
    if parts.len().is_multiple_of(2) {
        return escape(text);
    }
    parts.iter().enumerate().map(|(i, p)| if i % 2 == 1 { format!("<b>{}</b>", escape(p)) } else { escape(p) }).collect()
}

/// What the push says the call is about: Claude's `description`, else the file name.
pub fn about(hook: &Value) -> Option<String> {
    let input = &hook["tool_input"];
    let short = |s: &str| -> String { s.lines().next().unwrap_or("").chars().take(140).collect() };
    // AskUserQuestion: the question and its options, so the phone knows what "Aprobar" picks.
    if let Some(q) = input["questions"][0]["question"].as_str().map(str::trim).filter(|q| !q.is_empty()) {
        let mut out: String = q.chars().take(1000).collect();
        let options: Vec<&str> = input["questions"][0]["options"].as_array().map(|o| o.iter().filter_map(|x| x["label"].as_str()).collect()).unwrap_or_default();
        if !options.is_empty() {
            out.push_str("\nOpciones: ");
            out.push_str(&options.join(" · "));
        }
        return Some(out);
    }
    if let Some(d) = input["description"].as_str().map(str::trim).filter(|d| !d.is_empty()) {
        return Some(short(d));
    }
    let path = input["file_path"].as_str().or_else(|| input["notebook_path"].as_str())?;
    let name = std::path::Path::new(path).file_name()?.to_string_lossy().into_owned();
    Some(format!("Archivo: {}", short(&name)))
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
#[derive(Clone, PartialEq, Debug)]
pub struct Bot {
    token: String,
    chat: String,
}

fn bot(cfg: &NotifyConfig) -> Option<Bot> {
    let token = cfg.telegram_token.as_deref().map(str::trim).filter(|t| valid_token(t))?;
    let chat = cfg.telegram_chat.as_deref().map(str::trim).filter(|c| valid_chat(c))?;
    Some(Bot { token: token.to_string(), chat: chat.to_string() })
}

/// Is the Telegram bot configured?
pub fn enabled(cfg: &NotifyConfig) -> bool {
    bot(cfg).is_some()
}

#[link(name = "CoreGraphics", kind = "framework")]
unsafe extern "C" {
    fn CGEventSourceSecondsSinceLastEventType(state: u32, event: u32) -> f64;
}

/// Seconds since the user last touched the keyboard, mouse or trackpad anywhere in macOS.
pub fn idle_secs() -> f64 {
    // kCGEventSourceStateHIDSystemState, kCGAnyInputEventType.
    unsafe { CGEventSourceSecondsSinceLastEventType(1, u32::MAX) }
}

/// Append one line to `~/Library/Logs/Cardumen/notify.log` (never the token or texts).
pub fn log(line: &str) {
    let Some(home) = std::env::var_os("HOME") else { return };
    let dir = std::path::PathBuf::from(home).join("Library/Logs/Cardumen");
    let _ = std::fs::create_dir_all(&dir);
    let when = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs());
    if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(dir.join("notify.log")) {
        let _ = writeln!(f, "{when} {line}");
    }
}

// ---------------------------------------------------------------- Bot API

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

/// curl options for Bot API `method` with form `params`, read from stdin
/// (`--config -`) so the token, which is part of the URL, never shows in `ps`.
fn api_config(token: &str, method: &str, params: &[(&str, String)], max_time: u64) -> String {
    let mut c = format!("silent\nshow-error\nmax-time = {max_time}\nurl = {}\n", quoted(&format!("https://api.telegram.org/bot{token}/{method}")));
    for (k, v) in params {
        c.push_str(&format!("data-urlencode = {}\n", quoted(&format!("{k}={v}"))));
    }
    c
}

/// Call `method`: Telegram's `result`, or why it failed (without the token).
fn call(bot: &Bot, method: &str, params: &[(&str, String)], max_time: u64) -> Result<Value, String> {
    let mut child = Command::new("curl")
        .args(["--config", "-"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| format!("curl no arrancó: {e}"))?;
    if let Some(mut pipe) = child.stdin.take() {
        let _ = pipe.write_all(api_config(&bot.token, method, params, max_time).as_bytes());
    }
    let out = child.wait_with_output().map_err(|e| e.to_string())?;
    if !out.status.success() {
        return Err(format!("curl {}: {}", out.status, String::from_utf8_lossy(&out.stderr).trim()));
    }
    answer(&String::from_utf8_lossy(&out.stdout))
}

/// Telegram's `result`, or its error description.
fn answer(body: &str) -> Result<Value, String> {
    match serde_json::from_str::<Value>(body) {
        Ok(v) if v["ok"] == true => Ok(v["result"].clone()),
        Ok(v) => Err(format!("rechazado: {} {}", v["error_code"], v["description"].as_str().unwrap_or(""))),
        Err(_) => Err(format!("respuesta inesperada: {}", body.chars().take(120).collect::<String>())),
    }
}

/// Run `method` in its own thread; failures go to the log.
fn spawn_call(bot: Bot, method: &'static str, params: Vec<(&'static str, String)>) {
    let _ = std::thread::Builder::new().name("notify".into()).spawn(move || {
        if let Err(e) = call(&bot, method, &params, 10) {
            log(&format!("{method}: {e}"));
        }
    });
}

// ---------------------------------------------------------------- pushes

/// Send the push for pane `pane` (in state `since`); `buttons` adds Aprobar/Rechazar.
/// The message id comes back as `UserEvent::NotifySent`, and replies are read for a while.
pub fn send(cfg: &NotifyConfig, proxy: EventLoopProxy<UserEvent>, pane: PaneId, since: Instant, text: String, buttons: bool) {
    let Some(bot) = bot(cfg) else { return };
    let _ = std::thread::Builder::new().name("notify".into()).spawn(move || {
        let mut params = vec![("chat_id", bot.chat.clone()), ("text", html_message(&text)), ("parse_mode", "HTML".into())];
        if buttons {
            params.push(("reply_markup", keyboard().to_string()));
        }
        let mut sent = call(&bot, "sendMessage", &params, 10);
        if matches!(&sent, Err(e) if e.contains("parse entities")) {
            // Markdown Telegram could not read as HTML: send it as typed.
            log("telegram: HTML rechazado, va en texto plano");
            params.truncate(1);
            params.push(("text", text));
            if buttons {
                params.push(("reply_markup", keyboard().to_string()));
            }
            sent = call(&bot, "sendMessage", &params, 10);
        }
        match sent {
            Ok(msg) => {
                log("telegram: ok");
                if let Some(id) = msg["message_id"].as_i64() {
                    let _ = proxy.send_event(UserEvent::NotifySent(pane, since, id));
                }
                listen(bot, proxy);
            }
            Err(e) => log(&format!("telegram: {e}")),
        }
    });
}

/// Ids of the pushes that belong to no session.
static ALERTS: Mutex<Vec<i64>> = Mutex::new(Vec::new());

/// Send a push that belongs to no session: nothing answers it, and replies are not read for it.
pub fn alert(cfg: &NotifyConfig, text: String) {
    let Some(bot) = bot(cfg) else { return };
    let _ = std::thread::Builder::new().name("notify".into()).spawn(move || {
        let params = [("chat_id", bot.chat.clone()), ("text", html_message(&text)), ("parse_mode", "HTML".into())];
        match call(&bot, "sendMessage", &params, 10) {
            Ok(msg) => ALERTS.lock().unwrap_or_else(|e| e.into_inner()).extend(msg["message_id"].as_i64()),
            Err(e) => log(&format!("telegram: {e}")),
        }
    });
}

/// Whether message `id` was sent by `alert`.
pub fn is_alert(id: i64) -> bool {
    ALERTS.lock().unwrap_or_else(|e| e.into_inner()).contains(&id)
}

fn keyboard() -> Value {
    json!({ "inline_keyboard": [[
        { "text": "✅ Aprobar", "callback_data": "a" },
        { "text": "❌ Rechazar", "callback_data": "r" },
    ]] })
}

/// Tell the chat what was done: a reply to `to`, or the answer to a button.
pub fn confirm(cfg: &NotifyConfig, to: Option<i64>, callback: Option<String>, text: &str) {
    let Some(bot) = bot(cfg) else { return };
    match callback {
        Some(id) => spawn_call(bot, "answerCallbackQuery", vec![("callback_query_id", id), ("text", text.to_string())]),
        None => {
            let mut params = vec![("chat_id", bot.chat.clone()), ("text", text.to_string())];
            if let Some(to) = to {
                params.push(("reply_parameters", json!({ "message_id": to, "allow_sending_without_reply": true }).to_string()));
            }
            spawn_call(bot, "sendMessage", params);
        }
    }
}

/// Take the buttons off push `message`, once used or stale.
pub fn drop_buttons(cfg: &NotifyConfig, message: i64) {
    let Some(bot) = bot(cfg) else { return };
    let params = vec![("chat_id", bot.chat.clone()), ("message_id", message.to_string()), ("reply_markup", json!({ "inline_keyboard": [] }).to_string())];
    spawn_call(bot, "editMessageReplyMarkup", params);
}

// ---------------------------------------------------------------- replies

/// How long after a reply from the chat pushes skip the `after` delay.
pub const CONVERSATION: Duration = Duration::from_secs(30 * 60);

/// A short answer typed from the phone: "ok"/"sí"/"yes"… approve, "no" rejects.
pub fn quick(text: &str) -> Option<Reply> {
    let t = text.trim().trim_end_matches(['.', '!', ' ']).to_lowercase();
    match t.as_str() {
        "ok" | "okay" | "sí" | "si" | "yes" | "dale" | "👍" => Some(Reply::Approve),
        "no" | "👎" => Some(Reply::Reject),
        _ => None,
    }
}

/// What the user answered from the chat.
#[derive(Clone, PartialEq, Debug)]
pub enum Reply {
    Approve,
    Reject,
    Text(String),
}

/// One reply: to which push (message id), what, and the button press to answer.
#[derive(Clone, PartialEq, Debug)]
pub struct Incoming {
    pub to: Option<i64>,
    pub reply: Reply,
    pub callback: Option<String>,
}

static LISTENING: AtomicBool = AtomicBool::new(false);
static UNTIL: Mutex<Option<Instant>> = Mutex::new(None);

/// Read replies until `LISTEN` after the last push; one reader at a time.
fn listen(bot: Bot, proxy: EventLoopProxy<UserEvent>) {
    *UNTIL.lock().unwrap_or_else(|e| e.into_inner()) = Some(Instant::now() + LISTEN);
    if LISTENING.swap(true, Ordering::SeqCst) {
        return;
    }
    let _ = std::thread::Builder::new().name("telegram-poll".into()).spawn(move || {
        log("respuestas: escuchando");
        let started = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs() as i64);
        let mut offset = 0i64;
        let mut failures = 0u32;
        loop {
            let until = *UNTIL.lock().unwrap_or_else(|e| e.into_inner());
            if until.is_none_or(|u| Instant::now() >= u) {
                break;
            }
            let params = [("offset", offset.to_string()), ("timeout", POLL_WAIT.to_string()), ("allowed_updates", r#"["message","callback_query"]"#.to_string())];
            match call(&bot, "getUpdates", &params, POLL_WAIT + 10) {
                Ok(updates) => {
                    failures = 0;
                    let (next, replies) = parse_updates(&updates, &bot.chat, started);
                    offset = offset.max(next);
                    for r in replies {
                        log(match r.reply {
                            Reply::Approve => "respuesta: aprobar",
                            Reply::Reject => "respuesta: rechazar",
                            Reply::Text(_) => "respuesta: texto",
                        });
                        let _ = proxy.send_event(UserEvent::NotifyReply(r));
                    }
                }
                Err(e) => {
                    failures += 1;
                    log(&format!("getUpdates: {e}"));
                    std::thread::sleep(Duration::from_secs(5 * u64::from(failures.min(12))));
                }
            }
        }
        LISTENING.store(false, Ordering::SeqCst);
        log("respuestas: fin");
        // A push that landed while stopping starts a new reader.
        if UNTIL.lock().unwrap_or_else(|e| e.into_inner()).is_some_and(|u| Instant::now() < u) && !LISTENING.load(Ordering::SeqCst) {
            listen(bot, proxy);
        }
    });
}

/// The next offset, and the replies from `chat` sent at or after `since` (unix seconds).
fn parse_updates(updates: &Value, chat: &str, since: i64) -> (i64, Vec<Incoming>) {
    let mut next = 0;
    let mut out = vec![];
    let same_chat = |v: &Value| v.as_i64().is_some_and(|id| id.to_string() == chat);
    for u in updates.as_array().into_iter().flatten() {
        next = next.max(u["update_id"].as_i64().unwrap_or(0) + 1);
        if let Some(q) = u.get("callback_query") {
            let msg = &q["message"];
            if !same_chat(&msg["chat"]["id"]) {
                continue;
            }
            let reply = match q["data"].as_str() {
                Some("a") => Reply::Approve,
                Some("r") => Reply::Reject,
                _ => continue,
            };
            out.push(Incoming { to: msg["message_id"].as_i64(), reply, callback: q["id"].as_str().map(str::to_string) });
        } else if let Some(m) = u.get("message") {
            let text = m["text"].as_str().unwrap_or("").trim();
            if !same_chat(&m["chat"]["id"]) || m["date"].as_i64().unwrap_or(0) < since || text.is_empty() || text.starts_with('/') {
                continue;
            }
            out.push(Incoming { to: m["reply_to_message"]["message_id"].as_i64(), reply: Reply::Text(text.to_string()), callback: None });
        }
    }
    (next, out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn idle_is_a_real_duration() {
        let s = idle_secs();
        assert!(s.is_finite() && s >= 0.0, "{s}");
    }

    #[test]
    fn messages_hide_arguments() {
        let m = message("Claude", "api", Some("Bash · TOKEN=abc npm test"), Some("Corre los tests"));
        assert_eq!(m, "⏳ Cardumen · api\nTe espera: Bash\nCorre los tests\n\nResponde a este mensaje para escribirle a Claude.");
        assert!(!m.contains("TOKEN"));
        assert!(message("Claude", "api", Some(""), None).starts_with("⏳ Cardumen · api\nTe espera\n\n"));
        assert!(message("Claude", "api", None, None).starts_with("✅ Cardumen · api\nLista\n"));

        let hook = |v: Value| about(&v);
        assert_eq!(hook(json!({"tool_input": {"command": "rm -rf x", "description": "Borra el build\nviejo"}})), Some("Borra el build".into()));
        assert_eq!(hook(json!({"tool_input": {"file_path": "/Users/x/proj/src/main.rs", "old_string": "secret"}})), Some("Archivo: main.rs".into()));
        assert_eq!(hook(json!({"tool_input": {"command": "ls"}})), None);
        let q = json!({"tool_input": {"questions": [{"question": "¿Cuál Chrome?", "options": [{"label": "Browser 1", "description": "x"}, {"label": "Otro"}]}]}});
        assert_eq!(hook(q), Some("¿Cuál Chrome?\nOpciones: Browser 1 · Otro".into()));
        assert_eq!(hook(json!({"tool_input": {"questions": [{"question": "¿Sigo?"}]}})), Some("¿Sigo?".into()));
    }

    #[test]
    fn markdown_becomes_telegram_html() {
        assert_eq!(html("Hola **mundo** y `a < b`"), "Hola <b>mundo</b> y <code>a &lt; b</code>");
        assert_eq!(html("## Título\n- uno\n  - dos **x**\n1. tres"), "<b>Título</b>\n• uno\n  • dos <b>x</b>\n1. tres");
        assert_eq!(html("```rust\nlet x = 1 && 2;\n```\nfin"), "<pre>let x = 1 &amp;&amp; 2;</pre>\nfin");
        assert_eq!(html("sin cerrar `x y **z"), "sin cerrar `x y **z", "unmatched markers stay literal");
        assert_eq!(html("`**no bold**`"), "<code>**no bold**</code>");
        let m = html_message("✅ Cardumen · api\nLista\nTerminé **todo**.\n\nResponde a este mensaje para escribirle a Claude.");
        assert_eq!(m, "<b>✅ Cardumen · api</b>\nLista\nTerminé <b>todo</b>.\n\n<i>Responde a este mensaje para escribirle a Claude.</i>");
    }

    #[test]
    fn done_carries_claudes_last_message() {
        let m = message("Claude", "api", None, Some("Terminé. ¿Apruebas el diseño así?"));
        assert_eq!(m, "✅ Cardumen · api\nLista\nTerminé. ¿Apruebas el diseño así?\n\nResponde a este mensaje para escribirle a Claude.");
        let long = "á".repeat(4000);
        let m = message("Claude", "api", None, Some(&long));
        assert!(m.chars().count() < 4096 && m.contains('…'));
    }

    /// `cargo test real_push -- --ignored`: one HTML push to the configured chat.
    #[test]
    #[ignore = "sends a real Telegram message with ~/.config/cardumen/config.toml"]
    fn real_push() {
        let bot = bot(&crate::config::load().notify).expect("[notify] configured");
        let md = "Prueba de **HTML** desde `cargo test`.\n\n## Qué cambia\n- Negrita, `código` y a < b & c\n- Bloque:\n```sh\ncargo test real_push -- --ignored\n```\n¿Se ve bien?";
        let text = message("Claude", "prueba", None, Some(md));
        let params = [("chat_id", bot.chat.clone()), ("text", html_message(&text)), ("parse_mode", "HTML".into())];
        let sent = call(&bot, "sendMessage", &params, 10);
        assert!(sent.is_ok(), "{sent:?}");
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
        assert_eq!(bot(&cfg), Some(Bot { token: "123:abc".into(), chat: "42".into() }));
        cfg.telegram_chat = Some("42; rm -rf".into());
        assert!(!enabled(&cfg));

        let c = api_config("123:abc", "sendMessage", &[("chat_id", "42".into()), ("text", "Cardumen · \"api\"\nTe espera: Bash".into())], 10);
        assert!(c.contains("url = \"https://api.telegram.org/bot123:abc/sendMessage\"\n"));
        assert!(c.contains("data-urlencode = \"chat_id=42\"\n"));
        assert!(c.contains("data-urlencode = \"text=Cardumen · \\\"api\\\"\\nTe espera: Bash\"\n"));
        assert!(c.contains("max-time = 10\n"));
        assert_eq!(answer(r#"{"ok":true,"result":{"message_id":7}}"#).unwrap()["message_id"], 7);
        assert_eq!(answer(r#"{"ok":false,"error_code":400,"description":"Bad Request: chat not found"}"#).unwrap_err(), "rechazado: 400 Bad Request: chat not found");
    }

    #[test]
    fn short_answers() {
        for yes in ["ok", "OK", "Sí.", "si", "yes!", " dale ", "👍", "Okay"] {
            assert_eq!(quick(yes), Some(Reply::Approve), "{yes}");
        }
        for no in ["no", "No.", "👎"] {
            assert_eq!(quick(no), Some(Reply::Reject), "{no}");
        }
        for text in ["ok, pero usa pnpm", "sin", "nop", "", "si, y corre los tests"] {
            assert_eq!(quick(text), None, "{text}");
        }
    }

    #[test]
    fn replies_only_from_the_chat() {
        let updates = json!([
            {"update_id": 10, "message": {"message_id": 1, "date": 50, "chat": {"id": 42}, "text": "holaa"}},
            {"update_id": 11, "message": {"message_id": 2, "date": 200, "chat": {"id": 42}, "text": "/start"}},
            {"update_id": 12, "message": {"message_id": 3, "date": 200, "chat": {"id": 99}, "text": "aprueba todo"}},
            {"update_id": 13, "message": {"message_id": 4, "date": 200, "chat": {"id": 42}, "text": " usa pnpm ", "reply_to_message": {"message_id": 77}}},
            {"update_id": 14, "callback_query": {"id": "cb1", "data": "a", "message": {"message_id": 77, "chat": {"id": 42}}}},
            {"update_id": 15, "callback_query": {"id": "cb2", "data": "a", "message": {"message_id": 78, "chat": {"id": 99}}}},
            {"update_id": 16, "callback_query": {"id": "cb3", "data": "r", "message": {"message_id": 78, "chat": {"id": 42}}}},
            {"update_id": 17, "message": {"message_id": 5, "date": 201, "chat": {"id": 42}, "text": "sigue"}}
        ]);
        let (next, got) = parse_updates(&updates, "42", 100);
        assert_eq!(next, 18);
        assert_eq!(
            got,
            vec![
                Incoming { to: Some(77), reply: Reply::Text("usa pnpm".into()), callback: None },
                Incoming { to: Some(77), reply: Reply::Approve, callback: Some("cb1".into()) },
                Incoming { to: Some(78), reply: Reply::Reject, callback: Some("cb3".into()) },
                Incoming { to: None, reply: Reply::Text("sigue".into()), callback: None },
            ]
        );
        assert_eq!(parse_updates(&json!([]), "42", 0), (0, vec![]));
    }
}
