//! Native macOS menu bar: the actions it offers, the menu itself, and the bridge to the event loop.

/// One menu item that does something in the app (standard AppKit items such as Hide are not here).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Action {
    NewTab,
    ClosePane,
    SplitRight,
    SplitDown,
    Rename,
    Copy,
    Paste,
    Find,
    Sidebar,
    Panel,
    Diff,
    Prs,
    Usage,
    JumpWaiting,
    Switcher,
    FontBigger,
    FontSmaller,
    FontReset,
    Settings,
    Quit,
    HelpShortcuts,
    HelpRepo,
    HelpIssue,
}

impl Action {
    pub const ALL: [Action; 23] = [
        Action::NewTab,
        Action::ClosePane,
        Action::SplitRight,
        Action::SplitDown,
        Action::Rename,
        Action::Copy,
        Action::Paste,
        Action::Find,
        Action::Sidebar,
        Action::Panel,
        Action::Diff,
        Action::Prs,
        Action::Usage,
        Action::JumpWaiting,
        Action::Switcher,
        Action::FontBigger,
        Action::FontSmaller,
        Action::FontReset,
        Action::Settings,
        Action::Quit,
        Action::HelpShortcuts,
        Action::HelpRepo,
        Action::HelpIssue,
    ];

    /// Menu item id: snake_case of the variant.
    pub fn id(self) -> &'static str {
        match self {
            Action::NewTab => "new_tab",
            Action::ClosePane => "close_pane",
            Action::SplitRight => "split_right",
            Action::SplitDown => "split_down",
            Action::Rename => "rename",
            Action::Copy => "copy",
            Action::Paste => "paste",
            Action::Find => "find",
            Action::Sidebar => "sidebar",
            Action::Panel => "panel",
            Action::Diff => "diff",
            Action::Prs => "prs",
            Action::Usage => "usage",
            Action::JumpWaiting => "jump_waiting",
            Action::Switcher => "switcher",
            Action::FontBigger => "font_bigger",
            Action::FontSmaller => "font_smaller",
            Action::FontReset => "font_reset",
            Action::Settings => "settings",
            Action::Quit => "quit",
            Action::HelpShortcuts => "help_shortcuts",
            Action::HelpRepo => "help_repo",
            Action::HelpIssue => "help_issue",
        }
    }

    pub fn from_id(id: &str) -> Option<Action> {
        Action::ALL.into_iter().find(|a| a.id() == id)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ids_round_trip() {
        for a in Action::ALL {
            assert_eq!(Action::from_id(a.id()), Some(a), "{a:?}");
        }
        assert_eq!(Action::from_id("nope"), None);
    }
}
