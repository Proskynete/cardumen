//! The coding agents Cardumen understands. Another one is a variant here: its entry in `ALL`
//! and its arms in the methods, here and in `limits`, which the compiler asks for.

use serde::{Deserialize, Serialize};

#[derive(Serialize, Deserialize, Clone, Copy, PartialEq, Eq, Debug)]
#[serde(rename_all = "lowercase")]
pub enum Agent {
    Claude,
}

impl Agent {
    pub const ALL: [Agent; 1] = [Agent::Claude];

    pub fn name(self) -> &'static str {
        match self {
            Agent::Claude => "Claude",
        }
    }
}
