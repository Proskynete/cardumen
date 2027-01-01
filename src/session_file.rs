//! What survives a relaunch: tabs, names, split trees, directories, focus, and the
//! sidebar/panel flags. Pure conversion to and from `Tabs`, plus atomic file I/O.
//! Shells are not kept: each restored pane starts a new one. A pane's Claude Code
//! conversation is kept as a reference, to offer resuming it.
use std::path::{Path, PathBuf};

use serde::{de::DeserializeOwned, Deserialize, Deserializer, Serialize};

use crate::agent::Agent;
use crate::layout::{Dir, Node, PaneId, Tab, Tabs};
use crate::limits::Limits;

const VERSION: u32 = 1;

#[derive(Serialize, Deserialize, Clone, PartialEq, Debug)]
pub struct Saved {
    pub version: u32,
    pub tabs: Vec<SavedTab>,
    pub active: usize,
    pub sidebar: bool,
    pub panel: bool,
    /// Cell size (physical px) the grids were laid out with, so a relaunch can start
    /// the shells before fonts load. Absent in files from older versions.
    #[serde(default)]
    pub cell: Option<[f32; 2]>,
    /// The last limits reported, to show them until the first report of this run.
    #[serde(default, deserialize_with = "or_default")]
    pub limits: Limits,
    /// The window outside full screen. Absent in files from older versions.
    #[serde(default)]
    pub window: Option<Frame>,
}

/// Position and size of a window or a screen, in points from the main screen's top left.
#[derive(Serialize, Deserialize, Clone, Copy, PartialEq, Debug)]
pub struct Frame {
    pub x: f64,
    pub y: f64,
    pub w: f64,
    pub h: f64,
}

impl Frame {
    /// The saved window on today's screens: the one holding most of its title bar limits its
    /// size. `None` when no screen shows enough of that bar to drag the window by it.
    pub fn fit(self, screens: &[Frame]) -> Option<Frame> {
        const GRIP: f64 = 100.0;
        const MIN: (f64, f64) = (480.0, 320.0);
        let shown = |s: &Frame| (self.x + self.w).min(s.x + s.w) - self.x.max(s.x);
        let screen = screens
            .iter()
            .filter(|s| self.y >= s.y && self.y < s.y + s.h - GRIP && shown(s) >= GRIP)
            .max_by(|a, b| shown(a).total_cmp(&shown(b)))?;
        Some(Frame { w: self.w.min(screen.w).max(MIN.0), h: self.h.min(screen.h).max(MIN.1), ..self })
    }
}

/// What this version cannot read (another agent's) must not cost the user their tabs.
fn or_default<'de, D: Deserializer<'de>, T: DeserializeOwned + Default>(d: D) -> Result<T, D::Error> {
    Ok(serde_json::from_value(serde_json::Value::deserialize(d)?).unwrap_or_default())
}

#[derive(Serialize, Deserialize, Clone, PartialEq, Debug)]
pub struct SavedTab {
    #[serde(default)]
    pub name: Option<String>,
    /// Index of the focused pane among the tab's leaves, left to right.
    #[serde(default)]
    pub focused: usize,
    pub root: SavedNode,
}

#[derive(Serialize, Deserialize, Clone, PartialEq, Debug)]
#[serde(rename_all = "lowercase")]
pub enum SavedNode {
    Pane {
        cwd: Option<String>,
        /// Any agent's: the name is from when there was only one. Absent in files from older
        /// versions and in panes without an agent.
        #[serde(default, deserialize_with = "or_default", skip_serializing_if = "Option::is_none")]
        claude: Option<Conversation>,
    },
    Split {
        dir: Dir,
        children: Vec<SavedNode>,
        /// See `Node::Split`. Absent in files from older versions: an even split.
        #[serde(default)]
        weights: Vec<f32>,
    },
}

/// An agent's conversation that can be resumed.
#[derive(Serialize, Deserialize, Clone, PartialEq, Debug)]
pub struct Conversation {
    #[serde(default)]
    pub agent: Agent,
    /// Its file name holds the session id.
    pub transcript: PathBuf,
    /// It ran in `bypassPermissions`, a mode Claude Code does not restore on resume.
    pub bypass: bool,
}

impl Conversation {
    /// The pane's conversation after a hook. The mode is kept while hooks do not report it
    /// (SessionStart never does, not even when resuming).
    pub fn follow(current: Option<Self>, agent: Agent, transcript: Option<PathBuf>, bypass: Option<bool>) -> Option<Self> {
        let Some(transcript) = transcript else { return current };
        let was = current.is_some_and(|c| c.transcript == transcript && c.bypass);
        Some(Self { agent, transcript, bypass: bypass.unwrap_or(was) })
    }

    /// What to type in a shell to resume it; `None` unless its session id is a UUID, since
    /// this ends up at a prompt.
    pub fn resume_command(&self) -> Option<String> {
        let id = self.agent.session_id(self.transcript.file_name()?.to_str()?.strip_suffix(".jsonl")?)?;
        Some(self.agent.resume_command(id, self.bypass))
    }
}

/// `~/Library/Application Support/cardumen/session.json`, or `CARDUMEN_SESSION` when set
/// (`scripts/budget.sh` uses a throwaway session).
pub fn path() -> Option<PathBuf> {
    path_from(std::env::var_os("CARDUMEN_SESSION"), std::env::var_os("HOME"))
}

fn path_from(session: Option<std::ffi::OsString>, home: Option<std::ffi::OsString>) -> Option<PathBuf> {
    session.filter(|s| !s.is_empty()).map(PathBuf::from).or_else(|| home.map(|h| PathBuf::from(h).join("Library/Application Support/cardumen/session.json")))
}

pub fn capture(
    tabs: &Tabs,
    cwd: impl Fn(PaneId) -> Option<PathBuf>,
    claude: impl Fn(PaneId) -> Option<Conversation>,
    sidebar: bool,
    panel: bool,
) -> Saved {
    fn node(n: &Node, pane: &dyn Fn(PaneId) -> SavedNode) -> SavedNode {
        match n {
            Node::Leaf(id) => pane(*id),
            Node::Split { dir, children, weights } => {
                SavedNode::Split { dir: *dir, children: children.iter().map(|c| node(c, pane)).collect(), weights: weights.clone() }
            }
        }
    }
    let pane = |id| SavedNode::Pane { cwd: cwd(id).map(|p| p.to_string_lossy().into_owned()), claude: claude(id) };
    let tabs_out = tabs
        .list
        .iter()
        .map(|t| SavedTab {
            name: t.name.clone(),
            focused: t.root.leaves().iter().position(|&p| p == t.focused).unwrap_or(0),
            root: node(&t.root, &pane),
        })
        .collect();
    Saved { version: VERSION, tabs: tabs_out, active: tabs.active, sidebar, panel, cell: None, limits: Limits::default(), window: None }
}

/// A restored pane: its id, start directory and conversation to offer.
pub type RestoredPane = (PaneId, Option<PathBuf>, Option<Conversation>);

/// Build tabs with fresh pane ids taken from `next_id` (pre-incremented, like
/// `State::take_id`). Also returns each pane's start directory, in tab then leaf
/// order; a directory that no longer exists becomes `home`. A conversation is dropped
/// when that directory or its transcript is gone. Out-of-range indices are clamped and
/// empty splits dropped.
pub fn rebuild(saved: &Saved, next_id: &mut PaneId, home: Option<&Path>) -> (Tabs, Vec<RestoredPane>) {
    fn node(n: &SavedNode, next_id: &mut PaneId, home: Option<&Path>, panes: &mut Vec<RestoredPane>) -> Option<Node> {
        match n {
            SavedNode::Pane { cwd, claude } => {
                *next_id += 1;
                let in_place = cwd.as_ref().is_some_and(|d| Path::new(d).is_dir());
                let claude = claude.clone().filter(|c| in_place && c.transcript.is_file());
                panes.push((*next_id, resolve_dir(cwd.as_deref(), home), claude));
                Some(Node::Leaf(*next_id))
            }
            SavedNode::Split { dir, children, weights } => {
                let valid = weights.len() == children.len() && weights.iter().all(|w| (0.001..1000.0).contains(w));
                let weight = |i| if valid { weights[i] } else { 1.0 };
                let kids = children.iter().enumerate().filter_map(|(i, c)| Some((node(c, next_id, home, panes)?, weight(i))));
                let (mut children, weights): (Vec<Node>, Vec<f32>) = kids.unzip();
                match children.len() {
                    0 => None,
                    1 => children.pop(),
                    _ => Some(Node::Split { dir: *dir, children, weights }),
                }
            }
        }
    }
    let (mut list, mut panes) = (vec![], vec![]);
    for t in &saved.tabs {
        let Some(root) = node(&t.root, next_id, home, &mut panes) else { continue };
        let leaves = root.leaves();
        let focused = leaves[t.focused.min(leaves.len() - 1)];
        let name = t.name.clone().filter(|n| !n.trim().is_empty());
        list.push(Tab { id: leaves[0], root, focused, name });
    }
    let active = saved.active.min(list.len().saturating_sub(1));
    (Tabs { list, active }, panes)
}

pub fn resolve_dir(cwd: Option<&str>, home: Option<&Path>) -> Option<PathBuf> {
    cwd.map(PathBuf::from).filter(|d| d.is_dir()).or_else(|| home.map(Path::to_path_buf))
}

/// `None` for invalid JSON, another version, or no tabs.
pub fn parse(text: &str) -> Option<Saved> {
    serde_json::from_str::<Saved>(text).ok().filter(|s| s.version == VERSION && !s.tabs.is_empty())
}

pub fn load(path: &Path) -> Option<Saved> {
    parse(&std::fs::read_to_string(path).ok()?)
}

/// Write atomically (temp file + rename). With no tabs, delete the file instead.
pub fn store(path: &Path, saved: &Saved) -> std::io::Result<()> {
    if saved.tabs.is_empty() {
        return match std::fs::remove_file(path) {
            Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(e),
            _ => Ok(()),
        };
    }
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let tmp = path.with_extension("json.tmp");
    std::fs::write(&tmp, serde_json::to_vec_pretty(saved)?)?;
    std::fs::rename(&tmp, path)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn session_path_override() {
        let home = Some("/Users/a".into());
        assert_eq!(path_from(Some("/tmp/x/s.json".into()), home.clone()), Some(PathBuf::from("/tmp/x/s.json")));
        assert_eq!(path_from(None, home.clone()), Some(PathBuf::from("/Users/a/Library/Application Support/cardumen/session.json")));
        assert_eq!(path_from(Some("".into()), home), Some(PathBuf::from("/Users/a/Library/Application Support/cardumen/session.json")));
    }

    fn sample() -> Tabs {
        let mut t = Tabs::default();
        t.open(1);
        t.active_mut().root.split(1, 2, Dir::Right);
        t.active_mut().root.split(2, 3, Dir::Down);
        let window = crate::layout::Rect { x: 0.0, y: 0.0, w: 100.0, h: 100.0 };
        t.active_mut().root.move_divider(window, 0.0, 0, 30.0, (1.0, 1.0));
        t.active_mut().focused = 3;
        t.active_mut().name = Some("api".into());
        t.open(4);
        t.select(0);
        t
    }

    #[test]
    fn round_trip() {
        let tmp = std::env::temp_dir();
        let cwd = |id: PaneId| Some(if id == 4 { tmp.clone() } else { PathBuf::from("/") });
        let saved = capture(&sample(), cwd, |_| None, false, true);
        let parsed = parse(&serde_json::to_string(&saved).unwrap()).unwrap();
        assert_eq!(parsed, saved);

        let mut next = 10;
        let (tabs, panes) = rebuild(&parsed, &mut next, None);
        assert_eq!(next, 14);
        assert_eq!(tabs.active, 0);
        assert_eq!(tabs.list.len(), 2);
        let a = &tabs.list[0];
        assert_eq!(a.name.as_deref(), Some("api"));
        assert_eq!(a.root.leaves(), [11, 12, 13]);
        assert_eq!(a.focused, 13);
        assert_eq!(a.id, 11);
        assert_eq!(panes, [(11, Some("/".into()), None), (12, Some("/".into()), None), (13, Some("/".into()), None), (14, Some(tmp), None)]);
        // Same shape, new ids: capturing again gives the same file.
        let again = capture(&tabs, |id| panes.iter().find(|p| p.0 == id).and_then(|p| p.1.clone()), |_| None, false, true);
        assert_eq!(again, saved);
    }

    #[test]
    fn invalid_files() {
        assert_eq!(parse("not json"), None);
        assert_eq!(parse(""), None);
        assert_eq!(parse(r#"{"version":1,"tabs":[],"active":0,"sidebar":true,"panel":true}"#), None);
        let mut saved = capture(&sample(), |_| None, |_| None, true, true);
        saved.version = 99;
        assert_eq!(parse(&serde_json::to_string(&saved).unwrap()), None);
    }

    #[test]
    fn file_without_cell_size_still_loads() {
        let old = r#"{"version":1,"tabs":[{"root":{"pane":{"cwd":null}}}],"active":0,"sidebar":true,"panel":true}"#;
        assert_eq!(parse(old).unwrap().cell, None);
        assert_eq!(parse(old).unwrap().window, None);
    }

    #[test]
    fn window_fits_the_screens_of_today() {
        let f = |x, y, w, h| Frame { x, y, w, h };
        let (main, left) = (f(0.0, 0.0, 1440.0, 900.0), f(-1920.0, 0.0, 1920.0, 1080.0));
        let two = [main, left];
        for same in [f(100.0, 50.0, 1000.0, 700.0), f(-1500.0, 30.0, 1400.0, 1000.0), f(1300.0, 600.0, 900.0, 800.0)] {
            assert_eq!(same.fit(&two), Some(same), "partly outside is where the user left it");
        }
        // The second screen is gone, or only a sliver of the title bar would show.
        assert_eq!(f(-1500.0, 30.0, 1400.0, 1000.0).fit(&[main]), None);
        assert_eq!(f(1400.0, 30.0, 900.0, 700.0).fit(&[main]), None);
        assert_eq!(f(100.0, -50.0, 900.0, 700.0).fit(&[main]), None);
        assert_eq!(f(100.0, 890.0, 900.0, 700.0).fit(&[main]), None);
        assert_eq!(f(0.0, 0.0, 3000.0, 10.0).fit(&[main]), Some(f(0.0, 0.0, 1440.0, 320.0)));
    }

    #[test]
    fn split_without_weights_is_even() {
        let old = r#"{"version":1,"tabs":[{"root":{"split":{"dir":"right","children":[{"pane":{"cwd":null}},{"pane":{"cwd":null}}]}}}],"active":0,"sidebar":true,"panel":true}"#;
        let (tabs, _) = rebuild(&parse(old).unwrap(), &mut 0, None);
        assert_eq!(tabs.list[0].root, Node::even(Dir::Right, vec![Node::Leaf(1), Node::Leaf(2)]));
    }

    #[test]
    fn limits_survive_and_never_cost_the_tabs() {
        let limits = crate::limits::parse(r#"1 limits {"rate_limits":{"five_hour":{"used_percentage":84,"resets_at":100}}}"#).unwrap();
        let saved = Saved { limits, ..capture(&sample(), |_| None, |_| None, true, true) };
        let json = serde_json::to_string(&saved).unwrap();
        assert_eq!(parse(&json), Some(saved.clone()));
        // An agent of a newer version, and a file from before limits were saved.
        let bare = Saved { limits: Limits::default(), ..saved };
        assert_eq!(parse(&json.replace("\"claude\"", "\"another\"")), Some(bare.clone()));
        let mut old: serde_json::Value = serde_json::from_str(&json).unwrap();
        old.as_object_mut().unwrap().remove("limits").unwrap();
        assert_eq!(parse(&old.to_string()), Some(bare));
    }

    const ID: &str = "51d16228-56fd-45dc-8020-79af85900a80";

    #[test]
    fn conversations_survive_and_are_checked() {
        let dir = std::env::temp_dir().join(format!("cardumen-conversation-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join(format!("{ID}.jsonl"));
        std::fs::write(&file, "{}").unwrap();
        let (open, gone) = (Conversation { agent: Agent::Codex, transcript: file, bypass: true }, Conversation { agent: Agent::Claude, transcript: dir.join("gone.jsonl"), bypass: false });
        // 1 is fine, 2's transcript is gone, 3's directory is gone, 4 has no Claude.
        let cwd = |id: PaneId| Some(if id == 3 { "/no/such/dir/cardumen".into() } else { PathBuf::from("/") });
        let claude = |id: PaneId| match id {
            1 | 3 => Some(open.clone()),
            2 => Some(gone.clone()),
            _ => None,
        };
        let saved = capture(&sample(), cwd, claude, true, true);
        let json = serde_json::to_string(&saved).unwrap();
        assert_eq!(parse(&json).unwrap(), saved);
        assert_eq!(json.matches("\"claude\":{").count(), 3, "nothing written for a pane without an agent");
        // A conversation of an agent of a newer version costs only that conversation.
        let newer = parse(&json.replace("\"codex\"", "\"another\"")).unwrap();
        assert_eq!(rebuild(&newer, &mut 0, None).1.len(), 4);
        // One saved before there was an agent is Claude's.
        assert_eq!(serde_json::from_str::<Conversation>(r#"{"transcript":"/a","bypass":false}"#).unwrap().agent, Agent::Claude);
        let (_, panes) = rebuild(&saved, &mut 0, None);
        assert_eq!(panes.into_iter().map(|p| p.2).collect::<Vec<_>>(), [Some(open), None, None, None]);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn resume_command_needs_a_uuid() {
        let cmd = |name: &str, bypass| Conversation { agent: Agent::Claude, transcript: Path::new("/p").join(name), bypass }.resume_command();
        assert_eq!(cmd(&format!("{ID}.jsonl"), false), Some(format!("claude --resume {ID}")));
        assert_eq!(cmd(&format!("{ID}.jsonl"), true), Some(format!("claude --resume {ID} --dangerously-skip-permissions")));
        for bad in ["x; echo hola.jsonl", ID, "51d16228-56fd-45dc-8020-79af85900a8\n.jsonl", "51d1622856fd-45dc-8020-79af85900a80-.jsonl", ".jsonl"] {
            assert_eq!(cmd(bad, false), None, "{bad}");
        }
        let codex = |name: &str| Conversation { agent: Agent::Codex, transcript: Path::new("/p").join(name), bypass: true }.resume_command();
        assert_eq!(codex(&format!("rollout-2027-01-01T16-38-50-{ID}.jsonl")), Some(format!("codex resume {ID}")));
        for bad in [format!("{ID}.jsonl"), format!("rollout-{ID}.jsonl"), "rollout-2027-01-01T16-38-50-x; echo hola.jsonl".into(), "rollout-ñ.jsonl".into()] {
            assert_eq!(codex(&bad), None, "{bad}");
        }
    }

    #[test]
    fn follows_the_session_in_the_pane() {
        let at = |t: &str, bypass| Some(Conversation { agent: Agent::Claude, transcript: t.into(), bypass });
        let follow = |c, t, b| Conversation::follow(c, Agent::Claude, t, b);
        // SessionStart brings no mode, the first prompt does.
        assert_eq!(follow(None, Some("/a".into()), None), at("/a", false));
        assert_eq!(follow(at("/a", false), Some("/a".into()), Some(true)), at("/a", true));
        // Resumed: same file, mode still unknown.
        assert_eq!(follow(at("/a", true), Some("/a".into()), None), at("/a", true));
        assert_eq!(follow(at("/a", true), Some("/b".into()), None), at("/b", false));
        assert_eq!(follow(at("/a", true), None, None), at("/a", true));
    }

    #[test]
    fn missing_dir_falls_back_to_home() {
        let home = Path::new("/home-for-test");
        assert_eq!(resolve_dir(Some("/no/such/dir/cardumen"), Some(home)), Some(home.into()));
        assert_eq!(resolve_dir(None, Some(home)), Some(home.into()));
        assert_eq!(resolve_dir(Some("/"), Some(home)), Some("/".into()));
    }

    #[test]
    fn indices_are_clamped_and_empty_splits_dropped() {
        let pane = || SavedNode::Pane { cwd: None, claude: None };
        let saved = Saved {
            version: VERSION,
            tabs: vec![
                SavedTab { name: Some("  ".into()), focused: 5, root: SavedNode::Split { dir: Dir::Right, children: vec![pane(), pane()], weights: vec![1.0, 0.0] } },
                SavedTab { name: None, focused: 0, root: SavedNode::Split { dir: Dir::Down, children: vec![], weights: vec![] } },
                SavedTab {
                    name: None,
                    focused: 0,
                    root: SavedNode::Split { dir: Dir::Down, children: vec![SavedNode::Split { dir: Dir::Right, children: vec![], weights: vec![] }, pane()], weights: vec![] },
                },
            ],
            active: 9,
            sidebar: true,
            panel: false,
            cell: None,
            limits: Limits::default(),
            window: None,
        };
        let mut next = 0;
        let (tabs, panes) = rebuild(&saved, &mut next, None);
        assert_eq!(tabs.list.len(), 2);
        assert_eq!(tabs.active, 1);
        assert_eq!(tabs.list[0].focused, 2);
        assert_eq!(tabs.list[0].name, None);
        assert_eq!(tabs.list[0].root, Node::even(Dir::Right, vec![Node::Leaf(1), Node::Leaf(2)]), "a zero weight falls back to even");
        assert_eq!(tabs.list[1].root, Node::Leaf(3));
        assert_eq!(panes.len(), 3);
    }

    #[test]
    fn store_and_load() {
        let dir = std::env::temp_dir().join(format!("cardumen-session-test-{}", std::process::id()));
        let file = dir.join("session.json");
        let mut saved = capture(&sample(), |_| None, |_| None, true, false);
        saved.cell = Some([9.0, 18.0]);
        saved.window = Some(Frame { x: -900.0, y: 25.0, w: 1000.5, h: 700.0 });
        store(&file, &saved).unwrap();
        assert_eq!(load(&file), Some(saved));
        assert!(!file.with_extension("json.tmp").exists());
        std::fs::write(&file, "{garbage").unwrap();
        assert_eq!(load(&file), None);
        store(&file, &capture(&Tabs::default(), |_| None, |_| None, true, true)).unwrap();
        assert!(!file.exists());
        store(&file, &capture(&Tabs::default(), |_| None, |_| None, true, true)).unwrap(); // already gone: fine
        let _ = std::fs::remove_dir_all(&dir);
    }
}
