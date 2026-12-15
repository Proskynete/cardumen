use serde::Deserialize;
use std::path::PathBuf;

#[derive(Debug, Clone, Deserialize, PartialEq)]
#[serde(default)]
pub struct FontConfig {
    pub family: String,
    pub size: f32,
}

impl Default for FontConfig {
    fn default() -> Self {
        Self { family: "FiraCode Nerd Font Mono".into(), size: 14.0 }
    }
}

#[derive(Debug, Clone, Deserialize, PartialEq)]
#[serde(default)]
pub struct Config {
    pub font: FontConfig,
    pub scrollback: usize,
    pub welcome: bool,
    /// Name shown in the welcome banner; defaults to the macOS full name.
    pub user_name: Option<String>,
    /// Which Option key sends Meta (ESC + key) for shell word motions; the
    /// other one still types the layout's characters (`@`, `[`, …).
    pub meta_option: MetaOption,
    /// Context window to measure sessions against; unset = 200k, or 1M once past 200k.
    pub context_window: Option<u64>,
    pub notify: NotifyConfig,
}

/// Phone pushes through an ntfy topic and/or a Telegram bot; off while neither is set.
#[derive(Debug, Clone, Deserialize, PartialEq)]
#[serde(default)]
pub struct NotifyConfig {
    /// `https://ntfy.sh/<topic>` or a self-hosted ntfy topic URL.
    pub url: Option<String>,
    /// Telegram bot token from @BotFather (`123456:ABC…`).
    pub telegram_token: Option<String>,
    /// Telegram chat id the bot writes to (your user id, or a group's negative id).
    pub telegram_chat: Option<String>,
    /// Seconds a session must keep waiting before the push.
    pub after: u64,
    /// Also push when a turn ends.
    pub done: bool,
}

impl Default for NotifyConfig {
    fn default() -> Self {
        Self { url: None, telegram_token: None, telegram_chat: None, after: 60, done: false }
    }
}

#[derive(Debug, Clone, Copy, Deserialize, PartialEq, Default)]
#[serde(rename_all = "lowercase")]
pub enum MetaOption {
    #[default]
    None,
    Left,
    Right,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            font: FontConfig::default(),
            scrollback: 10_000,
            welcome: true,
            user_name: None,
            meta_option: MetaOption::None,
            context_window: None,
            notify: NotifyConfig::default(),
        }
    }
}

pub fn path() -> Option<PathBuf> {
    std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".config/cardumen/config.toml"))
}

pub fn parse(text: &str) -> Result<Config, String> {
    toml::from_str(text).map_err(|e| e.to_string())
}

/// Never fails: a missing file or a bad file both fall back to defaults.
pub fn load() -> Config {
    let Some(path) = path() else { return Config::default() };
    match std::fs::read_to_string(&path) {
        Ok(text) => parse(&text).unwrap_or_else(|e| {
            eprintln!("cardumen: invalid {}, using defaults:\n{e}", path.display());
            Config::default()
        }),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Config::default(),
        Err(e) => {
            eprintln!("cardumen: cannot read {}: {e}", path.display());
            Config::default()
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn empty_file_gives_defaults() {
        assert_eq!(parse("").unwrap(), Config::default());
    }

    #[test]
    fn partial_file_keeps_other_defaults() {
        let c = parse("welcome = false\n[font]\nsize = 16").unwrap();
        assert_eq!(c.font.size, 16.0);
        assert_eq!(c.font.family, "FiraCode Nerd Font Mono");
        assert!(!c.welcome);
        assert_eq!(c.scrollback, 10_000);
    }

    #[test]
    fn meta_option_sides() {
        assert_eq!(parse("meta_option = \"left\"").unwrap().meta_option, MetaOption::Left);
        assert!(parse("meta_option = \"both\"").is_err());
    }

    #[test]
    fn notify_and_window() {
        let c = parse("context_window = 1000000\n[notify]\nurl = \"https://ntfy.sh/x\"\ndone = true").unwrap();
        assert_eq!(c.context_window, Some(1_000_000));
        assert_eq!(c.notify, NotifyConfig { url: Some("https://ntfy.sh/x".into()), after: 60, done: true, ..NotifyConfig::default() });
        assert_eq!(parse("").unwrap().notify.url, None);
    }

    /// `config.example.toml` documents every option and stays valid when uncommented.
    #[test]
    fn example_template_is_complete_and_valid() {
        let template = include_str!("../config.example.toml");
        // Uncomment "# key = value" lines; prose comments have no " = ".
        let uncommented: String = template
            .lines()
            .map(|l| match l.strip_prefix("# ") {
                Some(rest) if rest.split_once(" = ").is_some_and(|(k, _)| !k.is_empty() && k.chars().all(|c| c.is_ascii_lowercase() || c == '_')) => rest,
                _ => l,
            })
            .collect::<Vec<_>>()
            .join("\n");
        let c = parse(&uncommented).unwrap();
        assert_eq!(c.notify.url.as_deref(), Some("https://ntfy.sh/un-tema-largo-y-dificil-de-adivinar"));
        assert_eq!(c.context_window, Some(1_000_000));
        // Every field must be in the template: add it there when adding it here.
        let fields = ["scrollback", "welcome", "user_name", "meta_option", "context_window", "[font]", "family", "size", "[notify]", "url", "telegram_token", "telegram_chat", "after", "done"];
        for f in fields {
            let key = if f.starts_with('[') { f.to_string() } else { format!("# {f} = ") };
            assert!(template.contains(&key), "{f} missing from config.example.toml");
        }
        let Config { font: FontConfig { family: _, size: _ }, scrollback: _, welcome: _, user_name: _, meta_option: _, context_window: _, notify: NotifyConfig { url: _, telegram_token: _, telegram_chat: _, after: _, done: _ } } = Config::default();
        // Everything commented out behaves like having no file.
        assert_eq!(parse(template).unwrap(), Config::default());
    }

    #[test]
    fn invalid_file_reports_location() {
        let err = parse("[font]\nsize = \"big\"").unwrap_err();
        assert!(err.contains("line 2"), "{err}");
    }
}
