//! The coding agents Cardumen understands. Another one is a variant here: its entry in `ALL`
//! and its arms in the methods, here, in `limits` and in `context` (how to read its
//! transcript), which the compiler asks for.

use serde::{Deserialize, Serialize};

#[derive(Serialize, Deserialize, Clone, Copy, PartialEq, Eq, Debug, Default)]
#[serde(rename_all = "lowercase")]
pub enum Agent {
    #[default]
    Claude,
    Codex,
}

impl Agent {
    pub const ALL: [Agent; 2] = [Agent::Claude, Agent::Codex];

    pub fn name(self) -> &'static str {
        match self {
            Agent::Claude => "Claude",
            Agent::Codex => "Codex",
        }
    }

    /// Whose hook sent `event`, and the event without its mark: "codex:stop"; Claude's has none.
    pub fn of_event(event: &str) -> Option<(Agent, &str)> {
        match event.split_once(':') {
            None => Some((Agent::Claude, event)),
            Some(("codex", event)) => Some((Agent::Codex, event)),
            Some(_) => None,
        }
    }

    /// The session id inside a transcript's file name without its extension.
    pub fn session_id(self, stem: &str) -> Option<&str> {
        let id = match self {
            Agent::Claude => stem,
            // rollout-2027-01-01T16-38-50-<id>
            Agent::Codex => stem.strip_prefix("rollout-")?.get("2027-01-01T16-38-50-".len()..)?,
        };
        let uuid = id.len() == 36 && id.bytes().enumerate().all(|(i, b)| if matches!(i, 8 | 13 | 18 | 23) { b == b'-' } else { b.is_ascii_hexdigit() });
        uuid.then_some(id)
    }

    /// What to type in a shell to resume session `id`. `bypass`: it ran without permissions.
    pub fn resume_command(self, id: &str, bypass: bool) -> String {
        match self {
            Agent::Claude => format!("claude --resume {id}{}", if bypass { " --dangerously-skip-permissions" } else { "" }),
            // Codex reports "bypass" even inside its sandbox, so it is never turned into a flag.
            Agent::Codex => format!("codex resume {id}"),
        }
    }
}
