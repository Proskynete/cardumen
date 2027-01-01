mod agent;
mod ci;
mod code;
mod complete;
mod config;
mod context;
mod diff;
mod dock;
mod font;
mod fuzzy;
mod input;
mod layout;
mod limits;
mod links;
mod markdown;
mod menu;
mod notify;
mod prs;
mod renderer;
mod review;
mod search;
mod session;
mod session_file;
mod status;
mod theme;
mod usage;
mod welcome;
mod worktree;

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

use alacritty_terminal::event::{Event, WindowSize};
use alacritty_terminal::grid::Scroll;
use alacritty_terminal::index::{Column, Direction, Line, Point, Side};
use alacritty_terminal::selection::{Selection, SelectionType};
use alacritty_terminal::term::TermMode;
use winit::application::ApplicationHandler;
use winit::dpi::{LogicalPosition, LogicalSize, PhysicalPosition, PhysicalSize};
use winit::event::{ElementState, Ime, MouseButton, MouseScrollDelta, WindowEvent};
use winit::event_loop::{ActiveEventLoop, ControlFlow, EventLoop, EventLoopProxy};
use winit::keyboard::{Key, KeyCode, ModifiersKeyState, ModifiersState, NamedKey, PhysicalKey};
use winit::platform::macos::{OptionAsAlt, WindowAttributesExtMacOS};
use winit::platform::modifier_supplement::KeyEventExtModifierSupplement;
use winit::window::{CursorIcon, Window, WindowId};

use config::Config;
use font::Fonts;
use layout::{Arrow, Dir, PaneId, Rect, Tabs};
use font::Face;
use renderer::{Chrome, Frame, Renderer};
use menu::Action;
use session::{Listener, Session, UserEvent};
use theme::Rgb;

// Logical sizes (points); multiplied by the scale factor when used.
/// Titlebar band holding the tabs, next to the traffic lights.
const BAR_H: f32 = 34.0;
const TABS_X: f32 = 80.0;
const TAB_MAX_W: f32 = 180.0;
const TAB_PAD: f32 = 12.0;
const PLUS_W: f32 = 28.0;
/// Inner padding of each pane.
const PAD: f32 = 8.0;
const DIVIDER: f32 = 8.0;
/// Smallest pane a divider can be dragged to, in points.
const MIN_PANE: (f32, f32) = (160.0, 90.0);
const GUTTER_W: f32 = 8.0;
const HEADER_H: f32 = 28.0;

const HAIRLINE: Rgb = [0x1F, 0x33, 0x3D];
const SIDEBAR_W: f32 = 230.0;
const PANEL_W: f32 = 320.0;
const MERGED: Rgb = [0xC3, 0x8F, 0xD9];
const ERROR: Rgb = [0xE1, 0x57, 0x57];
const PANEL: Rgb = [0x0C, 0x17, 0x1D];
const GUTTER: Rgb = [0x06, 0x0D, 0x11];
const SELECTED: Rgb = [0x13, 0x25, 0x2E];
const CARD: Rgb = [0x0F, 0x1E, 0x25];
const BODY: Rgb = [0xC9, 0xD6, 0xD8];
const WARM: Rgb = [0xF2, 0xA6, 0x5A];
const SUCCESS: Rgb = [0x4F, 0xB4, 0x77];
/// Diff viewer: header, file list width and rows, file header, diff rows.
const DIFF_HEAD_H: f32 = 40.0;
const DIFF_LIST_W: f32 = 240.0;
const DIFF_LIST_ROW_H: f32 = 42.0;
const DIFF_FILE_H: f32 = 32.0;
const DIFF_ROW_H: f32 = 18.0;
const DOC_PX: f32 = 13.5;
const DOC_LINE_H: f32 = 21.0;
/// Diff viewer footer: comment field, comment count, hints.
const DIFF_FOOT_H: f32 = 32.0;
/// PR dashboard: row height, and the content width under which the preview goes below the table.
const PRS_ROW_H: f32 = 48.0;
const PRS_WIDE: f32 = 900.0;
/// Height of the date range chips above the rows.
const PRS_CHIPS_H: f32 = 36.0;
/// A dashboard list younger than this is reused when it opens again.
const PRS_FRESH: Duration = Duration::from_secs(120);

const BLINK: Duration = Duration::from_millis(530);
const MULTI_CLICK: Duration = Duration::from_millis(400);
/// Quiet time after a structural change before the session file is written.
const SAVE_DELAY: Duration = Duration::from_secs(1);

/// The pane area: the window minus the tab bar, sidebar, panel and gutters.
fn content_rect(size: PhysicalSize<u32>, s: f32, sidebar: bool, panel: bool) -> Rect {
    let (top, left) = (BAR_H * s, if sidebar { SIDEBAR_W * s } else { 0.0 } + GUTTER_W * s);
    let panel = if panel { PANEL_W * s } else { 0.0 };
    let w = size.width as f32 - left - panel - GUTTER_W * s;
    Rect { x: left, y: top, w: w.max(1.0), h: (size.height as f32 - top - GUTTER_W * s).max(1.0) }
}

/// Terminal grid that fits pane rect `r` with cells of `cw` × `ch` physical px.
fn grid_size(r: Rect, s: f32, cw: f32, ch: f32) -> WindowSize {
    WindowSize {
        num_cols: ((r.w - 2.0 * PAD * s) / cw).floor().max(2.0) as u16,
        num_lines: ((r.h - (HEADER_H + PAD) * s) / ch).floor().max(1.0) as u16,
        cell_width: cw as u16,
        cell_height: ch as u16,
    }
}

/// Environment for a pane's shell: how `cardumen-status` reaches this app and pane.
fn pane_env(socket: &Path, id: PaneId) -> Vec<(String, String)> {
    vec![("CARDUMEN_SOCKET".to_string(), socket.to_string_lossy().into_owned()), ("CARDUMEN_PANE".to_string(), id.to_string())]
}

/// The welcome banner for a `cols`-wide pane.
fn banner_text(window: &Window, config: &Config, family: &str, points: f32, cols: u16) -> String {
    let display = window.current_monitor().map(|m| {
        let s = m.size().to_logical::<u32>(m.scale_factor());
        let hz = m.refresh_rate_millihertz().map_or(String::new(), |r| format!(", {} Hz", (r + 500) / 1000));
        // winit falls back to "Monitor #<id>" when macOS gives no name; that adds nothing.
        let name = m.name().filter(|n| !n.starts_with("Monitor #")).map_or(String::new(), |n| format!("{n} · "));
        format!("{name}{}×{} @ {}x{hz}", s.width, s.height, m.scale_factor())
    });
    let font = format!("{family} ({points}pt)");
    let info = welcome::SysInfo::read(config.user_name.as_deref(), &font, display);
    welcome::banner(&info, cols as usize)
}

struct Pane {
    session: Session,
    title: Option<String>,
    rect: Rect,
    agent: Option<status::State>,
    ctx: Option<Box<context::Context>>,
    /// What Claude asked permission for, while waiting.
    ask: Option<String>,
    /// Claude's description of the pending call (see `notify::about`).
    about: Option<String>,
    last_message: Option<String>,
    /// Model and effort of Claude's last reply, e.g. "Fable 5.1 · high".
    model: Option<String>,
    /// Prompt size of Claude's last reply, and output tokens of the whole session.
    context_tokens: Option<u64>,
    generated: Option<u64>,
    /// The model's context window, as the session's hooks report it.
    window: Option<u64>,
    /// The Claude Code conversation open here, or the one offered on launch and not resumed
    /// yet: what the next launch offers.
    conversation: Option<session_file::Conversation>,
    /// Branch last seen and whether its CI had failed (see `context::ci_turned_red`).
    ci: Option<(Option<String>, bool)>,
    /// The log of its failed CI is being fetched for Claude, or why it was not sent.
    ci_fetching: bool,
    ci_notice: Option<String>,
    /// The user looked at this pane since Claude last finished or asked.
    seen: bool,
}

impl Pane {
    fn waiting(&self) -> bool {
        self.agent.is_some_and(|c| c.phase == status::Phase::Waiting)
    }

    /// Claude finished a turn here and the user has not looked at it.
    fn unread(&self) -> bool {
        !self.seen && self.agent.is_some_and(|c| c.phase == status::Phase::Done)
    }

    fn agent_name(&self) -> &'static str {
        self.agent.map_or("Agente", |a| a.agent.name())
    }

    /// Context of the open session: tokens in use, the size they are measured
    /// against and the percentage.
    fn context_use(&self, configured: Option<u64>) -> Option<(u64, u64, u64)> {
        let (agent, used) = (self.agent?.agent, self.context_tokens?);
        let window = match agent {
            agent::Agent::Claude => context::context_window(used, configured, self.window),
            agent::Agent::Codex => self.window.filter(|w| *w > 0)?,
        };
        Some((used, window, (used * 100 / window).min(100)))
    }
}

/// From this percentage of the context on, compaction is near.
const CONTEXT_WARN: u64 = 80;

#[derive(Clone, Copy)]
enum UiHit {
    PanelTab(bool),
    ClosePane(PaneId),
    Range(usage::Range),
    CloseUsage,
    OpenUsage,
    /// A file of the focused pane's Cambios list.
    DiffFile(usize),
    /// A file in the diff viewer's list.
    DiffRow(usize),
    /// A line of the diff viewer's selected file.
    DiffLine(usize),
    CloseDiff,
    CloseDoc,
    /// A link in the panel: index into `State::links`.
    Link(usize),
    /// The panel's title: a double click renames the active tab.
    PanelTitle,
    /// The panel's Claude card: opens the whole message (`State::panel_text`).
    ClaudeMessage,
    /// The panel's "Compactar ahora": types `/compact` in the pane.
    Compact(PaneId),
    /// The PR card's "Enviar a Claude": sends the failed CI's log to the pane's session.
    SendCi(PaneId),
    /// The panel's "Ver los N abiertos": opens the PR dashboard on "Este repo".
    OpenPrs,
    /// A section tab of the PR dashboard.
    PrsTab(usize),
    /// A row of the PR dashboard.
    PrsRow(usize),
    /// A date range chip of the PR dashboard.
    PrsRange(usize),
    ClosePrs,
}

/// Quick switcher (Cmd+P).
struct Switcher {
    query: String,
    sel: usize,
    /// Row hit-boxes from the last draw, in item order.
    rows: Vec<Rect>,
    /// Main checkout of the focused pane's repo and its active OpenSpec changes, read on open.
    repo: Option<PathBuf>,
    changes: Vec<String>,
    /// A change being started, and git's error if it failed.
    starting: Option<(String, Option<String>)>,
    /// Worktrees whose PR is merged, looked up on open, and the branch being cleaned up.
    merged: Vec<worktree::Merged>,
    cleaning: Option<(String, Cleaning)>,
}

#[derive(Clone, PartialEq)]
enum Cleaning {
    /// Waiting for Enter.
    Confirm,
    Running,
    Failed(String),
}

#[derive(Clone)]
enum Target {
    Tab(usize),
    /// An OpenSpec change with no tab yet: start it in its worktree.
    Change(String),
    /// Remove this branch and its worktree: its PR is merged.
    Clean(String),
}

/// A quick-switcher row.
struct SwitchItem {
    title: String,
    project: String,
    waiting: bool,
    target: Target,
}

const SWITCHER_ROWS: usize = 8;

/// The path popup: what is being completed, the names offered, and the chosen row.
struct Popup {
    request: complete::Request,
    items: Vec<String>,
    sel: Option<usize>,
    /// Row hit-boxes from the last draw, in item order.
    rows: Vec<Rect>,
    /// Grid cell (column of the partial name, cursor line) the box hangs from.
    anchor: (usize, usize),
}

/// Full diff over the pane area.
struct DiffView {
    repo: PathBuf,
    data: Option<Box<diff::Diff>>,
    loading: bool,
    file: usize,
    /// Pixel offsets of the diff rows and of the file list.
    scroll: f32,
    list_scroll: f32,
    /// File to select when the data arrives.
    want: Option<String>,
    /// The pane the viewer was opened from: comments are sent there.
    pane: PaneId,
    /// Selected lines of the current file (anchor, end), as row indices.
    sel: Option<(usize, usize)>,
    /// The comment being typed for the selection.
    field: Option<String>,
    /// The last action's message; `true` when it is an error.
    notice: Option<(String, bool)>,
}

/// Markdown over the pane area: a `.md` file (Cmd+click on its path) or
/// Claude's last message (click on the panel's Claude card).
struct DocView {
    /// Header line: the file's path, or what the text is.
    title: String,
    text: String,
    scroll: f32,
    /// Lines wrapped for a text width, kept while the width holds.
    wrapped: Option<(f32, Vec<Vec<MdWord>>)>,
    /// A source file shown as code instead of Markdown.
    code: Option<CodeView>,
}

/// A text file in the viewer: its lines, language and the line asked for.
struct CodeView {
    lines: Vec<String>,
    lang: code::Lang,
    /// 0-based line to highlight.
    target: Option<usize>,
    /// Shown instead of the lines (too big, binary, unreadable).
    notice: Option<String>,
}

/// The PR/MR dashboard (Cmd+E) over the pane area.
struct PrsView {
    section: prs::Section,
    sel: usize,
    /// Table scroll in pixels, whole rows.
    scroll: f32,
    preview_scroll: f32,
    data: Option<prs::Dashboard>,
    fetched: Option<Instant>,
    loading: bool,
    /// Details by URL, kept while the dashboard is open.
    details: HashMap<String, Result<prs::Detail, String>>,
    loading_detail: Option<String>,
    /// The last action's message; `true` when it is an error.
    notice: Option<(String, bool)>,
    /// Preview lines wrapped for (row URL + whether details are in, width).
    wrapped: Option<(String, f32, Vec<Vec<MdWord>>)>,
}

enum TabHit {
    Tab(usize),
    Close(usize),
    New,
}

struct State {
    window: Arc<Window>,
    renderer: Renderer,
    fonts: Fonts,
    config: Config,
    proxy: EventLoopProxy<UserEvent>,
    clipboard: Option<arboard::Clipboard>,
    font_points: f32,
    panes: HashMap<PaneId, Pane>,
    tabs: Tabs,
    next_id: PaneId,
    tab_hits: Vec<(Rect, TabHit)>,
    mods: ModifiersState,
    window_focused: bool,
    cursor_on: bool,
    next_blink: Instant,
    mouse: PhysicalPosition<f64>,
    selecting: Option<PaneId>,
    last_click: Option<(Instant, Point, u8)>,
    scroll_px: f64,
    pressed_button: Option<(PaneId, u8)>,
    /// Tab being renamed, its edit buffer and the caret's byte offset in it.
    renaming: Option<(usize, String, usize)>,
    /// IME composition in progress (dead key pending), drawn at the cursor.
    preedit: String,
    last_tab_click: Option<(Instant, usize)>,
    /// Last click on the panel's title, to tell a double click.
    last_title_click: Option<Instant>,
    dragging_tab: Option<TabDrag>,
    dragging_divider: Option<DividerDrag>,
    /// Drawn x of each tab (by tab id), eased towards its slot every frame.
    tab_x: HashMap<u64, f32>,
    animating: bool,
    /// The window is hidden or fully covered: no frames are drawn.
    occluded: bool,
    hovered_tab: Option<usize>,
    tab_w: f32,
    socket: PathBuf,
    sidebar: bool,
    sidebar_hits: Vec<(Rect, PaneId)>,
    next_tick: Instant,
    panel: bool,
    panel_changes: bool,
    /// How far the panel's content is scrolled, and how far it can be, in px.
    panel_scroll: f32,
    panel_max: f32,
    /// The pane and tab it is scrolled in; another one starts at the top.
    panel_view: (PaneId, bool),
    usage_open: bool,
    usage_range: usage::Range,
    usage: Option<Box<usage::Summary>>,
    usage_loading: bool,
    footer_hover: bool,
    ui_hits: Vec<(Rect, UiHit)>,
    /// URLs behind `UiHit::Link`, rebuilt with the hit-boxes every frame.
    links: Vec<String>,
    /// Text of the panel's Claude card as last drawn, opened whole by `UiHit::ClaudeMessage`.
    panel_text: Option<String>,
    prs: Option<PrsView>,
    /// Telegram pushes that can be answered: message id → (pane, state it was sent for).
    pushes: HashMap<i64, (PaneId, Instant)>,
    /// The last push: where a text that replies to no push goes.
    last_push: Option<i64>,
    limits: limits::Limits,
    /// (pane, state) already pushed: the delayed timer must not send them again.
    pushed: HashSet<(PaneId, Instant)>,
    /// When the chat last answered: pushes skip the delay for a while after.
    remote_at: Option<Instant>,
    /// Review comments on diff lines per repository, until sent to Claude.
    comments: HashMap<PathBuf, Vec<review::Comment>>,
    /// The last dashboard lists: when, for which focused directory and date range.
    prs_cache: Option<(Instant, Option<PathBuf>, prs::Range, prs::Dashboard)>,
    /// The dashboard's date range, kept across openings.
    prs_range: prs::Range,
    /// Hand cursor shown: the mouse is over a clickable link.
    pointer: CursorIcon,
    /// Image under the mouse while Cmd is held.
    preview: Option<Preview>,
    /// The Option key configured as Meta is held.
    meta_alt: bool,
    /// Find bar (Cmd+F) of a pane.
    search: Option<search::Search>,
    /// Multi-line paste waiting for Enter, since the app did not enable bracketed paste: (pane, text, lines).
    pending_paste: Option<(PaneId, String, usize)>,
    switcher: Option<Switcher>,
    /// Folder list under the cursor while the focused pane's line reads `cd <partial>`.
    popup: Option<Popup>,
    /// The partial name for which Esc hid the popup; cleared when it changes.
    popup_dismissed: Option<String>,
    /// Text to type into new panes once their shell is ready (or after a few seconds); it
    /// runs only if it ends in `\r`.
    startup: Vec<(PaneId, String, Instant)>,
    /// Number shown on the Dock icon.
    badge: usize,
    diff: Option<DiffView>,
    doc: Option<DocView>,
    ctx_tx: std::sync::mpsc::Sender<context::Request>,
    /// Last seen structure (without directories) and when to save it.
    saved_shape: Option<session_file::Saved>,
    /// The window as it was last outside full screen.
    frame: Option<session_file::Frame>,
    /// Shells started before fonts loaded, waiting for `spawn_pane` to adopt them.
    prespawned: HashMap<PaneId, Session>,
    /// Panes last reported on screen to the context worker.
    visible_sent: Vec<PaneId>,
    save_at: Option<Instant>,
}

struct DividerDrag {
    /// The tab's id and the divider's index in its layout.
    tab: u64,
    index: usize,
    dir: Dir,
    /// Pointer minus the divider's start at press time, so it doesn't jump.
    grab: f32,
}

struct TabDrag {
    index: usize,
    press_x: f32,
    /// Pointer x minus the tab's left edge at press time, so the tab doesn't jump.
    grab: f32,
    moving: bool,
}

struct App {
    socket: PathBuf,
    config: Config,
    proxy: EventLoopProxy<UserEvent>,
    state: Option<State>,
    /// Launch time while `CARDUMEN_STARTUP_LOG` asks for the first-frame time; cleared once printed.
    startup_log: Option<Instant>,
    /// The menu bar, kept for the app's lifetime.
    menu: Option<muda::Menu>,
}

impl State {
    fn scale(&self) -> f32 {
        self.window.scale_factor() as f32
    }

    fn sidebar_w(&self) -> f32 {
        if self.sidebar { SIDEBAR_W * self.scale() } else { 0.0 }
    }

    fn panel_w(&self) -> f32 {
        if self.panel { PANEL_W * self.scale() } else { 0.0 }
    }

    fn content_rect(&self) -> Rect {
        content_rect(self.window.inner_size(), self.scale(), self.sidebar, self.panel)
    }

    /// Something is drawn instead of the pane cards.
    fn overlay(&self) -> bool {
        self.diff.is_some() || self.doc.is_some() || self.prs.is_some()
    }

    /// Tell the context worker which shells exist.
    fn sync_panes(&self) {
        let panes = self.panes.iter().map(|(id, p)| (*id, p.session.pid())).collect();
        let _ = self.ctx_tx.send(context::Request::Panes(panes));
    }

    /// Where the first tab starts: after the traffic lights, or after the sidebar.
    fn tabs_x(&self) -> f32 {
        let s = self.scale();
        if self.sidebar { self.sidebar_w() + 8.0 * s } else { TABS_X * s }
    }

    fn grid_size(&self, r: Rect) -> WindowSize {
        grid_size(r, self.scale(), self.fonts.cell_w, self.fonts.cell_h)
    }

    /// Terminal grid starts under the pane header.
    fn grid_origin(&self, r: Rect) -> (f32, f32) {
        let s = self.scale();
        (r.x + PAD * s, r.y + HEADER_H * s)
    }

    fn tab_layout(&self, tab: usize) -> layout::Layout {
        let (mut panes, mut dividers) = (vec![], vec![]);
        self.tabs.list[tab].root.layout(self.content_rect(), DIVIDER * self.scale(), &mut panes, &mut dividers);
        (panes, dividers)
    }

    fn focused_id(&self) -> PaneId {
        self.tabs.active().focused
    }

    fn focused(&self) -> &Pane {
        &self.panes[&self.focused_id()]
    }

    /// Give every pane its rect and resize PTYs whose rect changed.
    fn relayout(&mut self) {
        for t in 0..self.tabs.list.len() {
            for (id, rect) in self.tab_layout(t).0 {
                let size = self.grid_size(rect);
                let old = self.panes.get(&id).map(|p| (p.rect, self.grid_size(p.rect)));
                if let Some(p) = self.panes.get_mut(&id)
                    && let Some((old, was)) = old
                    && old != rect {
                        p.rect = rect;
                        // A dragged divider moves by pixels; programs only care about whole cells.
                        if old == Rect::default() || (was.num_cols, was.num_lines) != (size.num_cols, size.num_lines) {
                            p.session.resize(size);
                        }
                    }
            }
        }
        self.update_title();
        self.window.request_redraw();
    }

    /// Start a shell for `id`, which must already be in the active tab's tree.
    fn spawn_pane(&mut self, id: PaneId, banner: bool, cwd: Option<PathBuf>) -> bool {
        let Some(rect) = self.tab_layout(self.tabs.active).0.into_iter().find(|(p, _)| *p == id).map(|(_, r)| r) else {
            return false;
        };
        let (session, rect) = match self.prespawned.remove(&id) {
            // Laid out with the last run's cell size: a zero rect makes relayout() resize it to the real one.
            Some(session) => (Ok(session), Rect::default()),
            None => {
                let size = self.grid_size(rect);
                let banner = (banner && self.config.welcome).then(|| banner_text(&self.window, &self.config, &self.fonts.family, self.font_points, size.num_cols));
                (Session::spawn(size, self.config.scrollback, Listener(self.proxy.clone(), id), banner, cwd, pane_env(&self.socket, id)), rect)
            }
        };
        match session {
            Ok(session) => {
                self.panes.insert(id, Pane { session, title: None, rect, agent: None, ctx: None, ask: None, about: None, last_message: None, model: None, context_tokens: None, generated: None, window: None, conversation: None, ci: None, ci_fetching: false, ci_notice: None, seen: true });
                self.sync_panes();
                true
            }
            Err(e) => {
                eprintln!("cardumen: cannot start shell: {e}");
                false
            }
        }
    }

    fn take_id(&mut self) -> PaneId {
        self.next_id += 1;
        self.next_id
    }

    fn focused_cwd(&self) -> Option<PathBuf> {
        self.panes.get(&self.tabs.list.get(self.tabs.active)?.focused)?.session.cwd()
    }

    fn new_tab(&mut self) {
        let cwd = if self.tabs.list.is_empty() { None } else { self.focused_cwd() };
        let id = self.take_id();
        self.tabs.open(id);
        if !self.spawn_pane(id, true, cwd) {
            self.tabs.remove_pane(id);
        }
        self.relayout();
    }

    fn split(&mut self, dir: Dir) {
        let cwd = self.focused_cwd();
        let (target, id) = (self.focused_id(), self.take_id());
        self.tabs.active_mut().root.split(target, id, dir);
        self.tabs.active_mut().focused = id;
        if !self.spawn_pane(id, false, cwd) {
            self.tabs.remove_pane(id);
        }
        self.relayout();
    }

    /// Returns true when no tabs are left (the app should quit).
    fn close_pane(&mut self, id: PaneId) -> bool {
        if self.panes.remove(&id).is_none() {
            return self.tabs.list.is_empty();
        }
        self.renaming = None;
        if self.search.as_ref().is_some_and(|s| s.pane == id) {
            self.search = None;
        }
        if self.pending_paste.as_ref().is_some_and(|p| p.0 == id) {
            self.pending_paste = None;
        }
        // A drag that started in this pane must not index it after it is gone.
        if self.selecting == Some(id) {
            self.selecting = None;
        }
        if self.pressed_button.is_some_and(|(p, _)| p == id) {
            self.pressed_button = None;
        }
        self.tabs.remove_pane(id);
        self.sync_panes();
        if self.tabs.list.is_empty() {
            return true;
        }
        self.reset_blink();
        self.relayout();
        false
    }

    /// Close tab `i` and all its panes. Returns true when no tabs are left.
    fn close_tab(&mut self, i: usize) -> bool {
        let Some(tab) = self.tabs.list.get(i) else { return false };
        let mut quit = false;
        for id in tab.root.leaves() {
            quit = self.close_pane(id);
        }
        quit
    }

    fn tab_title(&self, i: usize) -> String {
        if let Some(name) = &self.tabs.list[i].name {
            return name.clone();
        }
        let Some(pane) = self.panes.get(&self.tabs.list[i].focused) else { return String::new() };
        // Shell prompts set "user@host: path" on every tab; the folder name says more.
        let user_prefix = format!("{}@", std::env::var("USER").unwrap_or_default());
        if let Some(t) = pane.title.as_deref().filter(|t| !t.is_empty() && !t.starts_with(&user_prefix)) {
            return t.to_string();
        }
        let home = std::env::var_os("HOME").map(PathBuf::from);
        match pane.session.cwd() {
            Some(p) if Some(&p) == home.as_ref() => "~".into(),
            Some(p) => p.file_name().map_or("/".into(), |n| n.to_string_lossy().into_owned()),
            None => "zsh".into(),
        }
    }

    /// A pane's own label: its program title (not the shell's user@host), else its folder.
    fn pane_label(&self, id: PaneId) -> String {
        let Some(pane) = self.panes.get(&id) else { return String::new() };
        let user_prefix = format!("{}@", std::env::var("USER").unwrap_or_default());
        if let Some(t) = pane.title.as_deref().filter(|t| !t.is_empty() && !t.starts_with(&user_prefix)) {
            return t.to_string();
        }
        folder_name(pane.session.cwd())
    }

    /// The dot before a tab's title: warm when a session waits, green when one is unread.
    fn tab_dot(&self, i: usize) -> Option<Rgb> {
        let leaves = self.tabs.list[i].root.leaves();
        let any = |f: fn(&Pane) -> bool| leaves.iter().filter_map(|id| self.panes.get(id)).any(f);
        if any(Pane::waiting) {
            Some(WARM)
        } else {
            any(Pane::unread).then_some(SUCCESS)
        }
    }

    /// Sidebar: summary pills, then panes grouped by project with their Claude state.
    fn sidebar_chrome(&mut self, out: &mut Vec<Chrome>) {
        self.sidebar_hits.clear();
        if !self.sidebar {
            return;
        }
        let s = self.scale();
        let (w, height) = (self.sidebar_w(), self.window.inner_size().height as f32);
        out.push(Chrome::Rect { rect: Rect { x: 0.0, y: 0.0, w, h: height }, color: PANEL });
        out.push(Chrome::Rect { rect: Rect { x: w - s, y: 0.0, w: s, h: height }, color: HAIRLINE });

        // (project, pane id, tab index), grouped by first appearance in tab order.
        let mut groups: Vec<(String, Vec<(PaneId, usize)>)> = vec![];
        for (i, tab) in self.tabs.list.iter().enumerate() {
            for id in tab.root.leaves() {
                let project = project_name(self.panes.get(&id).and_then(|p| p.session.cwd()));
                match groups.iter_mut().find(|(p, _)| *p == project) {
                    Some((_, rows)) => rows.push((id, i)),
                    None => groups.push((project, vec![(id, i)])),
                }
            }
        }
        let count = |f: fn(&Pane) -> bool| self.panes.values().filter(|p| f(p)).count();
        let working = count(|p| p.agent.is_some_and(|c| c.phase == status::Phase::Working));
        let pills = [(count(Pane::waiting), "te espera", WARM), (working, "trabajando", theme::ACCENT), (count(Pane::unread), "sin leer", SUCCESS)];

        let mut y = BAR_H * s + 2.0 * s;
        let mut x = 14.0 * s;
        for (n, label, color) in pills.into_iter().filter(|p| p.0 > 0) {
            let text = format!("{n} {label}");
            // All three do not fit in one line.
            if x + self.pill_w(&text) > w - 8.0 * s {
                x = 14.0 * s;
                y += 24.0 * s;
            }
            x += self.pill(out, x, y, &text, color, PANEL) + 6.0 * s;
        }
        y += 34.0 * s;

        // Footer: button to the usage dashboard.
        let footer = Rect { x: 8.0 * s, y: height - 44.0 * s, w: w - 16.0 * s, h: 34.0 * s };
        let hover = footer.contains(self.mouse.x as f32, self.mouse.y as f32);
        // Above it, the agents near a limit of their plan.
        let limits = self.limits.warnings(epoch_now());
        let limits_h = if limits.is_empty() { 0.0 } else { 17.0 * s * limits.len() as f32 + 4.0 * s };
        for (i, text) in limits.into_iter().enumerate() {
            out.push(label(18.0 * s, footer.y - limits_h + 17.0 * s * i as f32, text, Face::Sans, 11.5 * s, false, WARM, w - 36.0 * s));
        }
        out.push(Chrome::Rect { rect: Rect { x: 0.0, y: footer.y - 8.0 * s - limits_h, w: w - s, h: s }, color: HAIRLINE });
        if hover {
            out.push(Chrome::Round { rect: footer, radius: 8.0 * s, color: CARD });
        }
        let fy = footer.y + (footer.h - 12.5 * s * 1.3) / 2.0;
        out.push(label(footer.x + 10.0 * s, fy, "\u{f080}".into(), Face::Mono, 12.5 * s, false, theme::MUTED, 18.0 * s));
        out.push(label(footer.x + 32.0 * s, fy, "Uso".into(), Face::Sans, 12.5 * s, false, theme::FOREGROUND, 80.0 * s));
        let key_w = self.fonts.run("⌘U", Face::Sans, 11.0 * s, false).width;
        out.push(label(footer.x + footer.w - 10.0 * s - key_w, fy + s, "⌘U".into(), Face::Sans, 11.0 * s, false, theme::MUTED, key_w + s));
        self.ui_hits.push((footer, UiHit::OpenUsage));
        let height = footer.y - 12.0 * s - limits_h;

        let focused = self.focused_id();
        let row_w = w - 16.0 * s;
        for (project, rows) in groups {
            if y > height {
                break;
            }
            out.push(label(18.0 * s, y, project.to_uppercase(), Face::Sans, 10.5 * s, true, theme::MUTED, row_w));
            y += 20.0 * s;
            for (id, tab) in rows {
                if y + 62.0 * s > height {
                    break;
                }
                let row = Rect { x: 8.0 * s, y, w: row_w, h: 62.0 * s };
                if id == focused {
                    out.push(Chrome::Round { rect: row, radius: 10.0 * s, color: SELECTED });
                }
                let pane = self.panes.get(&id);
                let state = pane.and_then(|p| p.agent);
                let ctx = pane.and_then(|p| p.ctx.as_deref());
                let pct = pane.and_then(|p| p.context_use(self.config.context_window)).map(|(.., pct)| pct);
                let (dot, mut detail) = match state {
                    Some(st) => match st.phase {
                        status::Phase::Waiting => (WARM, format!("te espera · {}", status::elapsed(st.since))),
                        status::Phase::Working => (theme::ACCENT, format!("trabajando · {}", status::elapsed(st.since))),
                        status::Phase::Done if pane.is_some_and(Pane::unread) => (SUCCESS, format!("lista sin leer · {}", status::elapsed(st.since))),
                        status::Phase::Done => (theme::MUTED, format!("lista · {}", status::elapsed(st.since))),
                    },
                    None => (theme::MUTED, "sin agente".into()),
                };
                if pct.is_some() {
                    detail.push_str(" ·");
                }
                let badge = match (state.map(|s| s.phase), ctx) {
                    (Some(status::Phase::Waiting), _) => Some(("te toca".to_string(), WARM)),
                    (_, Some(c)) => Some((c.step().label(), theme::MUTED)),
                    _ => None,
                };
                let mut ci_failed = false;
                let mut meta = ctx.and_then(|c| c.branch.clone()).unwrap_or_else(|| folder_name(pane.and_then(|p| p.session.cwd())));
                if let Some(context::PrInfo::Found(pr)) = ctx.map(|c| &c.pr) {
                    meta.push_str(&format!(" · {}", pr.number));
                    ci_failed = pr.ci == Some(context::Ci::Failed);
                }
                let title = self.tabs.list[tab].name.clone().unwrap_or_else(|| self.pane_label(id));

                let text_x = row.x + 24.0 * s;
                let text_w = row.x + row.w - 10.0 * s - text_x;
                out.push(Chrome::Round { rect: Rect { x: row.x + 10.0 * s, y: y + 9.0 * s, w: 7.0 * s, h: 7.0 * s }, radius: 3.5 * s, color: dot });
                let badge_w = badge.as_ref().map_or(0.0, |(t, _)| self.fonts.run(t, Face::Sans, 10.5 * s, true).width + 18.0 * s);
                let title_w = self.fonts.run(&title, Face::Sans, 13.0 * s, true).width.min(text_w - badge_w);
                out.push(label(text_x, y + 3.0 * s, title, Face::Sans, 13.0 * s, true, theme::FOREGROUND, text_w - badge_w));
                if let Some((t, c)) = badge {
                    self.pill(out, text_x + title_w + 6.0 * s, y + 4.0 * s, &t, c, if id == focused { SELECTED } else { PANEL });
                }
                if let Some(pct) = pct {
                    let dx = self.fonts.run(&detail, Face::Sans, 12.0 * s, false).width + 3.5 * s;
                    let color = if pct >= CONTEXT_WARN { WARM } else { dot };
                    out.push(label(text_x + dx, y + 22.0 * s, format!("{pct}%"), Face::Sans, 12.0 * s, false, color, text_w - dx));
                }
                out.push(label(text_x, y + 22.0 * s, detail, Face::Sans, 12.0 * s, false, dot, text_w));
                out.push(label(text_x, y + 40.0 * s, "\u{e0a0}".into(), Face::Mono, 11.0 * s, false, theme::MUTED, 14.0 * s));
                // The mark keeps its place: a long branch name is cut before it.
                let (mark, mut meta_w) = ("✗ CI", text_w - 14.0 * s);
                if ci_failed {
                    let w = self.fonts.run(mark, Face::Sans, 11.5 * s, false).width + s;
                    meta_w -= w + 6.0 * s;
                    let dx = self.fonts.run(&meta, Face::Sans, 11.5 * s, false).width.min(meta_w) + 6.0 * s;
                    out.push(label(text_x + 14.0 * s + dx, y + 40.0 * s, mark.into(), Face::Sans, 11.5 * s, false, WARM, w));
                }
                out.push(label(text_x + 14.0 * s, y + 40.0 * s, meta, Face::Sans, 11.5 * s, false, theme::MUTED, meta_w));
                self.sidebar_hits.push((row, id));
                y += 66.0 * s;
            }
            y += 8.0 * s;
        }
    }

    fn pill_w(&mut self, text: &str) -> f32 {
        let s = self.scale();
        self.fonts.run(text, Face::Sans, 10.5 * s, true).width + 14.0 * s
    }

    /// A tinted rounded badge with `text`; returns its width.
    fn pill(&mut self, out: &mut Vec<Chrome>, x: f32, y: f32, text: &str, color: Rgb, on: Rgb) -> f32 {
        let s = self.scale();
        let px = 10.5 * s;
        let w = self.pill_w(text);
        let h = 18.0 * s;
        out.push(Chrome::Round { rect: Rect { x, y, w, h }, radius: 6.0 * s, color: mix(color, on, 0.16) });
        out.push(label(x + 7.0 * s, y + (h - px * 1.3) / 2.0, text.into(), Face::Sans, px, true, color, w));
        w
    }

    /// Markdown wrapped to `max_w`: each visual line is a list of (x offset, word, style).
    fn wrap_md(&mut self, md: &str, px: f32, max_w: f32) -> Vec<Vec<MdWord>> {
        use markdown::Style;
        let mut out: Vec<Vec<MdWord>> = vec![];
        for line in markdown::parse(md) {
            if line.spans.first().is_some_and(|sp| sp.style == Style::Code) && line.spans.len() == 1 && line.prefix.is_empty() {
                // Fenced code: one line, clipped by the label's max width.
                out.push(vec![MdWord { x: 0.0, text: line.spans[0].text.clone(), style: Style::Code, url: None }]);
                continue;
            }
            let indent = if line.prefix.is_empty() { 0.0 } else { self.fonts.run(line.prefix, Face::Sans, px, false).width };
            let space = self.fonts.run(" ", Face::Sans, px, false).width;
            let mut cur = if line.prefix.is_empty() { vec![] } else { vec![MdWord { x: 0.0, text: line.prefix.to_string(), style: Style::Plain, url: None }] };
            let (mut x, mut words, mut pending) = (indent, 0, false);
            for span in &line.spans {
                for (i, word) in span.text.split(' ').enumerate() {
                    pending |= i > 0;
                    if word.is_empty() {
                        continue;
                    }
                    let (face, bold) = md_face(span.style);
                    let w = self.fonts.run(word, face, px, bold).width;
                    let mut sp = if pending && words > 0 { space } else { 0.0 };
                    if words > 0 && x + sp + w > max_w {
                        out.push(std::mem::take(&mut cur));
                        (x, sp) = (indent, 0.0);
                    }
                    cur.push(MdWord { x: x + sp, text: word.to_string(), style: span.style, url: span.url.clone() });
                    x += sp + w;
                    words += 1;
                    pending = false;
                }
            }
            out.push(cur);
        }
        while out.last().is_some_and(Vec::is_empty) {
            out.pop();
        }
        out
    }

    /// Right "Resumen" panel for the focused pane: step, Claude, PR/MR, changes.
    fn panel_chrome(&mut self, out: &mut Vec<Chrome>) {
        let pw = self.panel_w();
        if pw == 0.0 {
            return;
        }
        let s = self.scale();
        let size = self.window.inner_size();
        let (x0, height) = (size.width as f32 - pw, size.height as f32);
        out.push(Chrome::Rect { rect: Rect { x: x0, y: 0.0, w: pw, h: height }, color: PANEL });
        let (mut header, mut footer) = (vec![], vec![]);
        let top = self.panel_header(&mut header, x0, pw);
        let bottom = self.panel_footer(&mut footer, x0, pw, height);
        let view = (self.focused_id(), self.panel_changes);
        if self.panel_view != view {
            self.panel_view = view;
            self.panel_scroll = 0.0;
        }
        let first = self.ui_hits.len();
        let start = top + 14.0 * s - self.panel_scroll;
        let end = self.panel_body(out, x0, pw, start) + 14.0 * s;
        self.panel_max = (end + self.panel_scroll - bottom).max(0.0);
        // The content got shorter: one more frame at its new end.
        if self.panel_scroll > self.panel_max {
            self.panel_scroll = self.panel_max;
            self.window.request_redraw();
        }
        // The header and the footer cover what scrolls under them, clicks included.
        for (r, _) in &mut self.ui_hits[first..] {
            *r = clip_y(*r, top, bottom);
        }
        out.push(Chrome::Rect { rect: Rect { x: x0, y: 0.0, w: pw, h: top }, color: PANEL });
        out.extend(header);
        out.extend(footer);
        out.push(Chrome::Rect { rect: Rect { x: x0, y: 0.0, w: s, h: height }, color: HAIRLINE });
    }

    /// Fixed at the bottom of the panel: the context of the pane's agent and the limits of its
    /// plan. Returns its top, or `height` when there is nothing to show.
    fn panel_footer(&mut self, out: &mut Vec<Chrome>, x0: f32, pw: f32, height: f32) -> f32 {
        let s = self.scale();
        let left = x0 + 18.0 * s;
        let tw = pw - 36.0 * s;
        let id = self.focused_id();
        let Some(pane) = self.panes.get(&id) else { return height };
        let phase = pane.agent.map(|c| c.phase);
        let (context_use, generated) = (pane.context_use(self.config.context_window), pane.generated);
        let now = epoch_now();
        let limits = pane.agent.map_or(vec![], |a| self.limits.of(a.agent, now));
        if context_use.is_none() && limits.is_empty() {
            return height;
        }
        let context_h = context_use.map_or(0.0, |(_, _, pct)| if pct >= CONTEXT_WARN { 57.0 } else { 33.0 });
        let top = height - (22.0 + context_h + 19.0 * limits.len() as f32) * s;
        out.push(Chrome::Rect { rect: Rect { x: x0, y: top, w: pw, h: height - top }, color: PANEL });
        out.push(Chrome::Rect { rect: Rect { x: x0, y: top, w: pw, h: s }, color: HAIRLINE });
        let mut y = top + 12.0 * s;
        if let Some((used, window, pct)) = context_use {
            let mut text = format!("Contexto {} de {} · {pct}%", context::tokens_short(used), context::tokens_short(window));
            if let Some(g) = generated {
                text.push_str(&format!(" · {} generados", context::tokens_short(g)));
            }
            out.push(label(left, y, text, Face::Sans, 11.5 * s, false, theme::MUTED, tw));
            y += 19.0 * s;
            let bar = Rect { x: left, y, w: tw, h: 3.0 * s };
            out.push(Chrome::Round { rect: bar, radius: 1.5 * s, color: HAIRLINE });
            let warn = pct >= CONTEXT_WARN;
            let color = if warn { WARM } else { theme::ACCENT };
            out.push(Chrome::Round { rect: Rect { w: (tw * pct as f32 / 100.0).max(3.0 * s), ..bar }, radius: 1.5 * s, color });
            y += 14.0 * s;
            if warn {
                let text = "Cerca de compactarse";
                out.push(label(left, y, text.into(), Face::Sans, 11.5 * s, false, WARM, tw));
                // Only between turns: while it waits, Enter would answer the request.
                if phase == Some(status::Phase::Done) {
                    let x = left + self.fonts.run(text, Face::Sans, 11.5 * s, false).width + 12.0 * s;
                    let link = "Compactar ahora ›";
                    let w = self.fonts.run(link, Face::Sans, 11.5 * s, false).width;
                    out.push(label(x, y, link.into(), Face::Sans, 11.5 * s, false, theme::ACCENT, w + s));
                    self.ui_hits.push((Rect { x, y, w, h: 18.0 * s }, UiHit::Compact(id)));
                }
                y += 24.0 * s;
            }
        }
        for l in &limits {
            let color = if l.near() { WARM } else { theme::MUTED };
            out.push(label(left, y, format!("Límite {}", l.name()), Face::Sans, 11.5 * s, false, color, 64.0 * s));
            out.push(label(left + 64.0 * s, y, l.status(now), Face::Sans, 11.5 * s, false, color, 124.0 * s));
            let bar = Rect { x: left + 192.0 * s, y: y + 6.0 * s, w: tw - 192.0 * s, h: 3.0 * s };
            out.push(Chrome::Round { rect: bar, radius: 1.5 * s, color: HAIRLINE });
            let color = if l.near() { WARM } else { theme::ACCENT };
            out.push(Chrome::Round { rect: Rect { w: (bar.w * l.used as f32 / 100.0).max(3.0 * s), ..bar }, radius: 1.5 * s, color });
            y += 19.0 * s;
        }
        top
    }

    /// Title and Resumen / Cambios switch, fixed at the top of the panel. Returns its bottom.
    fn panel_header(&mut self, out: &mut Vec<Chrome>, x0: f32, pw: f32) -> f32 {
        let s = self.scale();
        let left = x0 + 18.0 * s;
        let tw = pw - 36.0 * s;
        let title = self.tabs.active().name.clone().unwrap_or_else(|| self.pane_label(self.focused_id()));
        let mut y = BAR_H * s;
        let title_px = 16.0 * s;
        match &self.renaming {
            // Renaming the active tab: its edit buffer, with the IME preedit and the caret.
            Some((i, buf, c)) if *i == self.tabs.active => {
                let text = format!("{}{}{}", &buf[..*c], self.preedit, &buf[*c..]);
                let cw = self.fonts.run(&text[..c + self.preedit.len()], Face::Sans, title_px, true).width.min(tw);
                out.push(Chrome::Rect { rect: Rect { x: left + cw + s, y, w: 2.0 * s, h: title_px * 1.3 }, color: theme::ACCENT });
                out.push(label(left, y, text, Face::Sans, title_px, true, theme::FOREGROUND, tw));
            }
            _ => out.push(label(left, y, title, Face::Sans, title_px, true, theme::FOREGROUND, tw)),
        }
        self.ui_hits.push((Rect { x: left, y: y - 4.0 * s, w: tw, h: 28.0 * s }, UiHit::PanelTitle));
        y += 30.0 * s;
        // Resumen / Cambios switch.
        let mut x = left;
        for (name, changes) in [("Resumen", false), ("Cambios", true)] {
            let on = self.panel_changes == changes;
            let w = self.fonts.run(name, Face::Sans, 12.5 * s, on).width;
            out.push(label(x, y, name.into(), Face::Sans, 12.5 * s, on, if on { theme::FOREGROUND } else { theme::MUTED }, w + s));
            if on {
                out.push(Chrome::Round { rect: Rect { x, y: y + 21.0 * s, w, h: 2.0 * s }, radius: s, color: theme::ACCENT });
            }
            self.ui_hits.push((Rect { x: x - 4.0 * s, y: y - 4.0 * s, w: w + 8.0 * s, h: 28.0 * s }, UiHit::PanelTab(changes)));
            x += w + 18.0 * s;
        }
        y += 23.0 * s;
        out.push(Chrome::Rect { rect: Rect { x: x0, y, w: pw, h: s }, color: HAIRLINE });
        y
    }

    /// What scrolls between the panel's header and its footer, from `y`. Returns its end.
    fn panel_body(&mut self, out: &mut Vec<Chrome>, x0: f32, pw: f32, mut y: f32) -> f32 {
        let s = self.scale();
        let left = x0 + 18.0 * s;
        let tw = pw - 36.0 * s;
        let id = self.focused_id();
        let Some(pane) = self.panes.get(&id) else { return y };
        let ctx = pane.ctx.clone();
        let (agent, phase, ask, last, model) = (pane.agent_name(), pane.agent.map(|c| c.phase), pane.ask.clone(), pane.last_message.clone(), pane.model.clone());
        let (ci_fetching, ci_notice) = (pane.ci_fetching, pane.ci_notice.clone());

        let section = |out: &mut Vec<Chrome>, y: &mut f32, t: &str| {
            out.push(label(left, *y, t.to_uppercase(), Face::Sans, 10.5 * s, true, theme::MUTED, tw));
            *y += 20.0 * s;
        };
        let Some(ctx) = ctx else {
            out.push(label(left, y, "Fuera de un repo git".into(), Face::Sans, 12.5 * s, false, theme::MUTED, tw));
            return y + 18.0 * s;
        };

        if self.panel_changes {
            return self.changes_list(out, &ctx, left, tw, y, 30);
        }

        // Paso: rail with circles.
        section(out, &mut y, "Paso");
        let step = ctx.step();
        let stages: Vec<(usize, String)> = [
            (0, "Spec".to_string()),
            (1, match (step, &ctx.spec) {
                (context::Step::Tasks(d, t), _) => format!("Tareas {d}/{t}"),
                (_, Some(sp)) if sp.total > 0 => format!("{}/{}", sp.done, sp.total),
                _ => "Tareas".into(),
            }),
            (2, "PR".into()),
            (3, "Review".into()),
            (4, "Merge".into()),
        ]
        .into_iter()
        .filter(|(k, _)| ctx.spec.is_some() || *k >= 2)
        .collect();
        let n = stages.len();
        let (inset, cy) = (16.0 * s, y + 10.0 * s);
        let gap = (tw - 2.0 * inset) / (n.max(2) - 1) as f32;
        let cur = stages.iter().position(|(k, _)| *k == step.index()).unwrap_or(0);
        out.push(Chrome::Rect { rect: Rect { x: left + inset, y: cy - s, w: tw - 2.0 * inset, h: 2.0 * s }, color: HAIRLINE });
        out.push(Chrome::Rect { rect: Rect { x: left + inset, y: cy - s, w: gap * cur as f32, h: 2.0 * s }, color: SUCCESS });
        for (i, (_, name)) in stages.iter().enumerate() {
            let cx = left + inset + gap * i as f32;
            let circle = |d: f32, color: Rgb| Chrome::Round { rect: Rect { x: cx - d / 2.0, y: cy - d / 2.0, w: d, h: d }, radius: d / 2.0, color };
            match i.cmp(&cur) {
                std::cmp::Ordering::Less => out.push(circle(14.0 * s, SUCCESS)),
                std::cmp::Ordering::Equal => {
                    out.push(circle(24.0 * s, mix(theme::ACCENT, PANEL, 0.18)));
                    out.push(circle(14.0 * s, theme::ACCENT));
                    out.push(circle(9.0 * s, PANEL));
                }
                std::cmp::Ordering::Greater => {
                    out.push(circle(14.0 * s, HAIRLINE));
                    out.push(circle(10.0 * s, PANEL));
                }
            }
            let px = 10.5 * s;
            let lw = self.fonts.run(name, Face::Sans, px, i == cur).width;
            let color = if i == cur { theme::FOREGROUND } else { theme::MUTED };
            out.push(label(cx - lw / 2.0, cy + 14.0 * s, name.clone(), Face::Sans, px, i == cur, color, lw + s));
        }
        y += 50.0 * s;
        if let Some(sp) = &ctx.spec {
            out.push(label(left, y, format!("openspec · {}", sp.change), Face::Sans, 11.5 * s, false, theme::MUTED, tw));
            y += 24.0 * s;
        }

        // Claude.
        section(out, &mut y, agent);
        if let Some(m) = model.filter(|_| phase.is_some()) {
            out.push(label(left, y, m, Face::Sans, 11.5 * s, false, theme::MUTED, tw));
            y += 24.0 * s;
        }
        let body_px = 12.5 * s;
        let line_h = 18.0 * s;
        // Only a real Claude message opens in the viewer, not the placeholder.
        let openable = phase.is_some() || last.is_some();
        let (pill, text) = match (phase, ask, last) {
            (Some(status::Phase::Waiting), ask, _) => (Some(("te espera", WARM)), ask.map(|a| format!("Pide permiso: {a}"))),
            (_, _, Some(msg)) => (None, Some(msg)),
            (Some(status::Phase::Done), _, None) => (Some(("lista", SUCCESS)), None),
            (Some(_), _, None) => (Some(("trabajando", theme::ACCENT)), None),
            (None, _, None) => (None, Some("Sin agente en este panel.".into())),
        };
        let mut lines = text.as_ref().map(|t| self.wrap_md(t, body_px, tw - 24.0 * s)).unwrap_or_default();
        let cut = lines.len() > 8;
        lines.truncate(8);
        if cut
            && let Some(l) = lines.last_mut() {
                let x = l.last().map_or(0.0, |w| {
                    let (face, bold) = md_face(w.style);
                    w.x + self.fonts.run(&w.text, face, body_px, bold).width
                });
                l.push(MdWord { x, text: "…".into(), style: markdown::Style::Plain, url: None });
            }
        let more_h = if cut { 24.0 * s } else { 0.0 };
        let card_h = 20.0 * s + lines.len() as f32 * line_h + if pill.is_some() { 24.0 * s } else { 0.0 } + more_h;
        out.push(Chrome::Round { rect: Rect { x: left, y, w: tw, h: card_h }, radius: 12.0 * s, color: CARD });
        let mut cy = y + 10.0 * s;
        if let Some((t, c)) = pill {
            self.pill(out, left + 12.0 * s, cy, t, c, CARD);
            cy += 24.0 * s;
        }
        self.draw_md(out, &lines, left + 12.0 * s, cy, body_px, line_h, tw - 24.0 * s);
        if cut {
            let more_y = cy + lines.len() as f32 * line_h + 6.0 * s;
            out.push(label(left + 12.0 * s, more_y, "Ver completo ›".into(), Face::Sans, 12.0 * s, false, theme::ACCENT, tw - 24.0 * s));
        }
        // After the card's own links, so a click on one of them still opens it.
        if text.is_some() && openable {
            self.ui_hits.push((Rect { x: left, y, w: tw, h: card_h }, UiHit::ClaudeMessage));
        }
        self.panel_text = text;
        y += card_h + 16.0 * s;

        // PR / MR: this branch's (even if merged) first, then the newest open ones.
        let gitlab = ctx.provider == Some(context::Provider::GitLab);
        let total = ctx.open.total;
        let count = match total {
            0 => String::new(),
            n if n >= context::PR_LIST_LIMIT => format!(" · {n}+ abiertos"),
            1 => " · 1 abierto".into(),
            n => format!(" · {n} abiertos"),
        };
        section(out, &mut y, &format!("{}{count}", if gitlab { "Merge requests" } else { "Pull requests" }));
        let mine = match &ctx.pr {
            context::PrInfo::Found(pr) => Some(pr),
            _ => None,
        };
        // Same PR by number: the branch's copy carries CI, the list's does not.
        let is_mine = |pr: &context::Pr| mine.is_some_and(|m| m.number == pr.number);
        let mut rows: Vec<&context::Pr> = mine.filter(|m| !ctx.open.list.iter().any(|p| p.number == m.number)).into_iter().collect();
        for pr in &ctx.open.list {
            if rows.len() < context::PR_LIST_SHOWN {
                rows.push(if is_mine(pr) { mine.unwrap() } else { pr });
            }
        }
        if rows.is_empty() {
            let msg = match &ctx.pr {
                context::PrInfo::Error(e) => e.clone(),
                context::PrInfo::Unknown => "Remote sin GitHub/GitLab".to_string(),
                _ => "Sin PR/MR abiertos".to_string(),
            };
            out.push(label(left, y, msg, Face::Sans, 12.0 * s, false, theme::MUTED, tw));
            y += 30.0 * s;
        }
        for pr in rows {
            let color = match pr.state {
                context::PrState::Open => theme::ACCENT,
                context::PrState::Approved => SUCCESS,
                context::PrState::ChangesRequested => WARM,
                context::PrState::Draft => theme::MUTED,
                context::PrState::Merged => MERGED,
                context::PrState::Closed => ERROR,
            };
            // Below the branch PR's title, when its CI failed: why it was not sent, and the link.
            let mut ci_lines: Vec<(String, Rgb, bool)> = vec![];
            if is_mine(pr) && !pr.failed.is_empty() {
                ci_lines.extend(ci_notice.clone().map(|n| (n, WARM, false)));
                if ci_fetching {
                    ci_lines.push(("Buscando el log…".into(), theme::MUTED, false));
                } else if phase.is_some() {
                    ci_lines.push((format!("Enviar a {agent} ›"), theme::ACCENT, true));
                }
            }
            let card_h = 20.0 * s + 24.0 * s + line_h + 20.0 * s * ci_lines.len() as f32;
            out.push(Chrome::Round { rect: Rect { x: left, y, w: tw, h: card_h }, radius: 12.0 * s, color: CARD });
            let mut pw = self.pill(out, left + 12.0 * s, y + 10.0 * s, &format!("{} {}", pr.number, pr.state.label()), color, CARD);
            if let Some(ci) = pr.ci {
                let (t, c) = match ci {
                    context::Ci::Passed => ("✓ CI", SUCCESS),
                    context::Ci::Failed => ("✗ CI", WARM),
                    context::Ci::Running => ("● CI", theme::ACCENT),
                };
                pw += 6.0 * s + self.pill(out, left + 18.0 * s + pw, y + 10.0 * s, t, c, CARD);
            }
            if is_mine(pr) {
                out.push(label(left + 20.0 * s + pw, y + 13.0 * s, "esta rama".into(), Face::Sans, 11.0 * s, false, theme::MUTED, tw - pw - 32.0 * s));
            }
            for (i, (text, color, sends)) in ci_lines.into_iter().enumerate() {
                let ly = y + 56.0 * s + 20.0 * s * i as f32;
                if sends {
                    let w = self.fonts.run(&text, Face::Sans, 11.5 * s, false).width;
                    // Before the card's own link, which covers it.
                    self.ui_hits.push((Rect { x: left + 12.0 * s, y: ly, w, h: 18.0 * s }, UiHit::SendCi(id)));
                }
                out.push(label(left + 12.0 * s, ly, text, Face::Sans, 11.5 * s, false, color, tw - 24.0 * s));
            }
            if links::is_web(&pr.url) {
                self.ui_hits.push((Rect { x: left, y, w: tw, h: card_h }, UiHit::Link(self.links.len())));
                self.links.push(pr.url.clone());
            }
            out.push(label(left + 12.0 * s, y + 34.0 * s, pr.title.clone(), Face::Sans, body_px, false, theme::FOREGROUND, tw - 24.0 * s));
            y += card_h + 8.0 * s;
        }
        // More open than shown: link to the full list.
        let shown_open = ctx.open.list.len().min(context::PR_LIST_SHOWN);
        if total > shown_open {
            let text = format!("Ver los {}{} abiertos", total, if total >= context::PR_LIST_LIMIT { "+" } else { "" });
            let w = self.fonts.run(&text, Face::Sans, 12.0 * s, false).width;
            out.push(label(left, y, text, Face::Sans, 12.0 * s, false, theme::ACCENT, tw));
            self.ui_hits.push((Rect { x: left, y, w, h: 18.0 * s }, UiHit::OpenPrs));
            y += 26.0 * s;
        }
        y += 8.0 * s;

        section(out, &mut y, "Cambios");
        self.changes_list(out, &ctx, left, tw, y, 3)
    }

    /// Change summary plus up to `limit` files, from `y`. Returns its end.
    fn changes_list(&mut self, out: &mut Vec<Chrome>, ctx: &context::Context, left: f32, tw: f32, mut y: f32, limit: usize) -> f32 {
        let s = self.scale();
        let Some(c) = &ctx.changes else {
            out.push(label(left, y, "—".into(), Face::Sans, 12.0 * s, false, theme::MUTED, tw));
            return y + 18.0 * s;
        };
        if c.total_files == 0 {
            out.push(label(left, y, "Sin cambios".into(), Face::Sans, 12.0 * s, false, theme::MUTED, tw));
            return y + 18.0 * s;
        }
        let px = 12.5 * s;
        let unit = if c.total_files == 1 { "archivo" } else { "archivos" };
        let mut x = left;
        for (t, color, bold) in [
            (format!("{} {unit}", c.total_files), theme::FOREGROUND, true),
            (format!("+{}", c.added), SUCCESS, true),
            (format!("−{}", c.removed), ERROR, true),
        ] {
            let w = self.fonts.run(&t, Face::Sans, px, bold).width;
            out.push(label(x, y, t, Face::Sans, px, bold, color, w + s));
            x += w + 8.0 * s;
        }
        y += 22.0 * s;
        if let Some(n) = c.unpushed.filter(|n| *n > 0) {
            out.push(label(left, y, format!("{n} commits sin push"), Face::Sans, 12.0 * s, false, WARM, tw));
            y += 22.0 * s;
        }
        let mpx = 11.5 * s;
        for (i, f) in c.files.iter().take(limit).enumerate() {
            self.ui_hits.push((Rect { x: left, y, w: tw, h: 20.0 * s }, UiHit::DiffFile(i)));
            out.push(label(left, y, format!("+{}", f.added), Face::Mono, mpx, false, SUCCESS, 44.0 * s));
            out.push(label(left + 44.0 * s, y, format!("−{}", f.removed), Face::Mono, mpx, false, ERROR, 40.0 * s));
            // Keep the end of long paths: the file name matters most.
            let path_w = tw - 86.0 * s;
            let mut path = f.path.clone();
            while path.chars().count() > 1 && self.fonts.run(&path, Face::Mono, mpx, false).width > path_w {
                path = format!("…{}", path.chars().skip(2).collect::<String>());
            }
            out.push(label(left + 86.0 * s, y, path, Face::Mono, mpx, false, theme::MUTED, path_w));
            y += 20.0 * s;
        }
        y
    }

    fn toggle_usage(&mut self) {
        self.usage_open = !self.usage_open;
        if self.usage_open {
            self.load_usage(self.usage_range);
        }
        self.window.request_redraw();
    }

    /// Compute the summary off the UI thread; the thread exits when done.
    fn load_usage(&mut self, range: usage::Range) {
        self.usage_range = range;
        self.usage_loading = true;
        let proxy = self.proxy.clone();
        let _ = std::thread::Builder::new().name("usage".into()).spawn(move || {
            let summary = usage::compute(range);
            let _ = proxy.send_event(UserEvent::Usage(range, Box::new(summary)));
        });
        self.window.request_redraw();
    }

    /// Full-window usage dashboard.
    fn usage_chrome(&mut self, out: &mut Vec<Chrome>) {
        let s = self.scale();
        let size = self.window.inner_size();
        let (w, h) = (size.width as f32, size.height as f32);
        out.push(Chrome::Rect { rect: Rect { x: 0.0, y: 0.0, w, h }, color: GUTTER });
        let m = 28.0 * s;
        let cw = w - 2.0 * m;
        let mut y = BAR_H * s;

        // Header: title, period, range switch, esc.
        out.push(label(m, y, "Uso de Claude Code".into(), Face::Sans, 18.0 * s, true, theme::FOREGROUND, cw / 2.0));
        let period = self.usage.as_ref().map_or(String::new(), |u| {
            let from = if u.days <= 1 { "hoy".to_string() } else { short_date(u.first_day) };
            if u.days <= 1 { from } else { format!("{from} – hoy") }
        });
        out.push(label(m, y + 26.0 * s, period, Face::Sans, 12.5 * s, false, theme::MUTED, cw / 2.0));
        let ranges = [(usage::Range::Days(7), "7 días"), (usage::Range::Days(30), "30 días"), (usage::Range::Days(90), "90 días"), (usage::Range::All, "Todo")];
        let px = 12.5 * s;
        let widths: Vec<f32> = ranges.iter().map(|(_, t)| self.fonts.run(t, Face::Sans, px, false).width + 24.0 * s).collect();
        let esc_w = self.fonts.run("esc", Face::Sans, 11.0 * s, false).width + 16.0 * s;
        let seg_w: f32 = widths.iter().sum::<f32>() + 6.0 * s;
        let seg_x = w - m - esc_w - 12.0 * s - seg_w;
        out.push(Chrome::Round { rect: Rect { x: seg_x, y: y + 2.0 * s, w: seg_w, h: 30.0 * s }, radius: 9.0 * s, color: CARD });
        let mut x = seg_x + 3.0 * s;
        for ((range, t), tw) in ranges.iter().zip(&widths) {
            let on = *range == self.usage_range;
            let r = Rect { x, y: y + 5.0 * s, w: *tw, h: 24.0 * s };
            if on {
                out.push(Chrome::Round { rect: r, radius: 7.0 * s, color: SELECTED });
            }
            out.push(label(x + 12.0 * s, r.y + (r.h - px * 1.3) / 2.0, (*t).into(), Face::Sans, px, on, if on { theme::FOREGROUND } else { theme::MUTED }, *tw));
            self.ui_hits.push((r, UiHit::Range(*range)));
            x += tw;
        }
        let esc = Rect { x: w - m - esc_w, y: y + 7.0 * s, w: esc_w, h: 20.0 * s };
        out.push(Chrome::Round { rect: esc, radius: 6.0 * s, color: CARD });
        out.push(label(esc.x + 8.0 * s, esc.y + (esc.h - 11.0 * s * 1.3) / 2.0, "esc".into(), Face::Sans, 11.0 * s, false, theme::MUTED, esc_w));
        self.ui_hits.push((esc, UiHit::CloseUsage));
        y += 60.0 * s;

        let Some(u) = self.usage.clone() else {
            out.push(label(m, y, "Leyendo transcripts…".into(), Face::Sans, 13.0 * s, false, theme::MUTED, cw));
            return;
        };
        if self.usage_loading {
            out.push(label(m + cw / 2.0 - 60.0 * s, BAR_H * s + 30.0 * s, "actualizando…".into(), Face::Sans, 11.5 * s, false, theme::MUTED, 120.0 * s));
        }

        // KPI cards.
        let gap = 14.0 * s;
        let card_w = (cw - 3.0 * gap) / 4.0;
        let card_h = 124.0 * s;
        let cards = [
            ("Tokens de entrada", usage::human(u.input.value), format!("{:.0}% desde caché", u.cache_share * 100.0), &u.input),
            ("Tokens de salida", usage::human(u.output.value), format!("{} por turno", usage::human(u.per_turn)), &u.output),
            ("Tareas", usage::human(u.tasks.value), format!("{} turnos", usage::human(u.turns as f64)), &u.tasks),
            ("Tiempo de agente", usage::duration(u.agent_hours.value), format!("hasta {} a la vez", u.max_concurrent), &u.agent_hours),
        ];
        for (i, (title, value, sub, kpi)) in cards.into_iter().enumerate() {
            let x = m + i as f32 * (card_w + gap);
            let r = Rect { x, y, w: card_w, h: card_h };
            out.push(Chrome::Round { rect: r, radius: 12.0 * s, color: PANEL });
            let pad = 16.0 * s;
            out.push(label(x + pad, y + 14.0 * s, title.to_uppercase(), Face::Sans, 10.5 * s, true, theme::MUTED, card_w - 2.0 * pad));
            if let Some(d) = usage::delta(kpi) {
                let (t, c) = if d >= 0.0 { (format!("+{d:.0}%"), SUCCESS) } else { (format!("{d:.0}%"), ERROR) };
                let pw = self.fonts.run(&t, Face::Sans, 10.5 * s, true).width + 14.0 * s;
                self.pill(out, x + card_w - pad - pw, y + 12.0 * s, &t, c, PANEL);
            }
            out.push(label(x + pad, y + 32.0 * s, value, Face::Sans, 30.0 * s, false, theme::FOREGROUND, card_w - 2.0 * pad));
            out.push(label(x + pad, y + 74.0 * s, sub, Face::Sans, 12.0 * s, false, theme::MUTED, card_w - 2.0 * pad));
            spark(out, &kpi.series, Rect { x: x + pad, y: y + 96.0 * s, w: card_w - 2.0 * pad, h: 18.0 * s }, mix(theme::MUTED, PANEL, 0.75), s);
        }
        y += card_h + 26.0 * s;

        // Tokens per day (60%) and heatmap (40%).
        let row_h = 190.0 * s;
        let left_w = (cw - gap) * 0.58;
        let right_x = m + left_w + 2.0 * gap;
        let right_w = cw - left_w - 2.0 * gap;
        let per_day = u.input.value / u.days.max(1) as f64;
        section_head(self, out, m, y, left_w, "Tokens por día", &format!("{} de {} días con actividad · {}/día", u.active_days, u.days, usage::human(per_day)), s);
        let busiest = (0..7).flat_map(|d| (0..24).map(move |hr| (d, hr))).max_by_key(|&(d, hr)| u.heat[d][hr]).unwrap_or((0, 0));
        let busy = if u.heat[busiest.0][busiest.1] > 0 { format!("más activo {} {} h", WEEKDAYS[busiest.0], busiest.1) } else { String::new() };
        section_head(self, out, right_x, y, right_w, "Cuándo trabajan", &busy, s);
        let top = y + 30.0 * s;
        self.tokens_chart(out, &u, Rect { x: m, y: top, w: left_w, h: row_h - 30.0 * s });
        self.heatmap(out, &u, Rect { x: right_x, y: top, w: right_w, h: row_h - 30.0 * s });
        y += row_h + 24.0 * s;

        // Models and projects.
        let half = (cw - 2.0 * gap) / 2.0;
        let models: Vec<usage::Row> = u.models.iter().map(|r| usage::Row { name: usage::model_name(&r.name), ..r.clone() }).collect();
        section_head(self, out, m, y, half, "Modelos", &format!("{} modelos", u.models_total), s);
        section_head(self, out, m + half + 2.0 * gap, y, half, "Proyectos", &format!("{} proyectos", u.projects_total), s);
        y += 30.0 * s;
        self.usage_table(out, &models, Rect { x: m, y, w: half, h: h - y - 16.0 * s }, "tareas", usage::human, theme::ACCENT);
        self.usage_table(out, &u.projects, Rect { x: m + half + 2.0 * gap, y, w: half, h: h - y - 16.0 * s }, "tiempo", |v| usage::duration(v / 3600.0), mix(theme::FOREGROUND, GUTTER, 0.55));
    }

    fn tokens_chart(&mut self, out: &mut Vec<Chrome>, u: &usage::Summary, r: Rect) {
        let s = self.scale();
        let max_in = u.daily_in.iter().copied().max().unwrap_or(0).max(1) as f32;
        let max_out = u.daily_out.iter().copied().max().unwrap_or(0).max(1) as f32;
        let label_w = 64.0 * s;
        let plot = Rect { x: r.x + label_w, y: r.y, w: r.w - label_w, h: r.h - 22.0 * s };
        let mid = plot.y + plot.h * 0.66;
        let (up, down) = (plot.h * 0.64, plot.h * 0.32);
        out.push(label(r.x, plot.y, usage::human(max_in as f64), Face::Sans, 13.0 * s, true, theme::FOREGROUND, label_w));
        out.push(label(r.x, plot.y + 18.0 * s, "entrada".into(), Face::Sans, 11.5 * s, false, theme::MUTED, label_w));
        out.push(label(r.x, mid + 6.0 * s, usage::human(max_out as f64), Face::Sans, 13.0 * s, true, theme::FOREGROUND, label_w));
        out.push(label(r.x, mid + 24.0 * s, "salida".into(), Face::Sans, 11.5 * s, false, theme::ACCENT, label_w));
        let n = u.days.max(1) as f32;
        let slot = plot.w / n;
        let bar = (slot * 0.68).max(1.0);
        for (i, (a, b)) in u.daily_in.iter().zip(&u.daily_out).enumerate() {
            let x = plot.x + i as f32 * slot + (slot - bar) / 2.0;
            let hi = (*a as f32 / max_in * up).max(if *a > 0 { s } else { 0.0 });
            let ho = (*b as f32 / max_out * down).max(if *b > 0 { s } else { 0.0 });
            out.push(Chrome::Rect { rect: Rect { x, y: mid - hi, w: bar, h: hi }, color: [0x3D, 0x50, 0x59] });
            out.push(Chrome::Rect { rect: Rect { x, y: mid + s, w: bar, h: ho }, color: theme::ACCENT });
        }
        out.push(Chrome::Rect { rect: Rect { x: plot.x, y: mid, w: plot.w, h: s }, color: HAIRLINE });
        let ly = plot.y + plot.h + 6.0 * s;
        let px = 11.0 * s;
        out.push(label(plot.x, ly, short_date(u.first_day), Face::Sans, px, false, theme::MUTED, 80.0 * s));
        if u.days > 2 {
            let mid_day = u.first_day + (u.days / 2) as i64;
            let t = short_date(mid_day);
            let tw = self.fonts.run(&t, Face::Sans, px, false).width;
            out.push(label(plot.x + (u.days / 2) as f32 * slot + slot / 2.0 - tw / 2.0, ly, t, Face::Sans, px, false, theme::MUTED, tw + s));
        }
        let tw = self.fonts.run("hoy", Face::Sans, px, false).width;
        out.push(label(plot.x + plot.w - tw, ly, "hoy".into(), Face::Sans, px, false, theme::MUTED, tw + s));
    }

    fn heatmap(&mut self, out: &mut Vec<Chrome>, u: &usage::Summary, r: Rect) {
        let s = self.scale();
        let label_w = 18.0 * s;
        let cell = ((r.w - label_w) / 24.0).min((r.h - 40.0 * s) / 7.0).floor();
        let g = (cell * 0.12).max(s).round();
        let max = u.heat.iter().flatten().copied().max().unwrap_or(0).max(1) as f32;
        let px = 10.5 * s;
        for (d, row) in u.heat.iter().enumerate() {
            let y = r.y + d as f32 * cell;
            out.push(label(r.x, y + (cell - px * 1.3) / 2.0, WEEKDAYS[d][..1].to_uppercase(), Face::Sans, px, false, theme::MUTED, label_w));
            for (hr, v) in row.iter().enumerate() {
                let color = if *v == 0 { CARD } else { mix(theme::FOREGROUND, CARD, 0.15 + 0.85 * (*v as f32 / max).powf(0.6)) };
                let c = Rect { x: r.x + label_w + hr as f32 * cell, y, w: cell - g, h: cell - g };
                out.push(Chrome::Round { rect: c, radius: 2.0 * s, color });
            }
        }
        let ly = r.y + 7.0 * cell + 4.0 * s;
        for hr in [0, 6, 12, 18] {
            out.push(label(r.x + label_w + hr as f32 * cell, ly, hr.to_string(), Face::Sans, px, false, theme::MUTED, 30.0 * s));
        }
        // Legend: less → more.
        let lx = r.x + label_w + 24.0 * cell - 4.0 * (cell * 0.6 + 2.0 * s) - 70.0 * s;
        out.push(label(lx, ly + 16.0 * s, "menos".into(), Face::Sans, px, false, theme::MUTED, 40.0 * s));
        for i in 0..4 {
            let color = mix(theme::FOREGROUND, CARD, 0.15 + 0.85 * (i as f32 / 3.0).powf(0.6));
            let x = lx + 38.0 * s + i as f32 * (cell * 0.6 + 2.0 * s);
            out.push(Chrome::Round { rect: Rect { x, y: ly + 19.0 * s, w: cell * 0.6, h: cell * 0.6 }, radius: 2.0 * s, color });
        }
        out.push(label(lx + 42.0 * s + 4.0 * (cell * 0.6 + 2.0 * s), ly + 16.0 * s, "más".into(), Face::Sans, px, false, theme::MUTED, 30.0 * s));
    }

    #[allow(clippy::too_many_arguments)]
    fn usage_table(&mut self, out: &mut Vec<Chrome>, rows: &[usage::Row], r: Rect, third: &str, fmt: impl Fn(f64) -> String, bar_color: Rgb) {
        let s = self.scale();
        let px = 12.5 * s;
        let col = 72.0 * s;
        let (c3, c2, c1) = (r.x + r.w, r.x + r.w - col, r.x + r.w - 2.0 * col);
        let name_w = r.w * 0.36;
        let bar_x = r.x + name_w + 8.0 * s;
        let bar_max = (c1 - col - bar_x).max(10.0 * s);
        let right = |fonts: &mut Fonts, out: &mut Vec<Chrome>, x_end: f32, y: f32, t: String, color: Rgb, px: f32| {
            let tw = fonts.run(&t, Face::Sans, px, false).width;
            out.push(label(x_end - tw, y, t, Face::Sans, px, false, color, tw + 1.0));
        };
        let hy = r.y;
        for (x, t) in [(c1, "entrada"), (c2, "salida"), (c3, third)] {
            right(&mut self.fonts, out, x, hy, t.into(), theme::MUTED, 11.0 * s);
        }
        let mut y = hy + 22.0 * s;
        for row in rows {
            if y + 22.0 * s > r.y + r.h {
                break;
            }
            let rest = row.name.ends_with(" más");
            out.push(label(r.x, y, row.name.clone(), Face::Sans, px, false, if rest { theme::MUTED } else { theme::FOREGROUND }, name_w));
            let bw = (row.share as f32 * bar_max).max(3.0 * s);
            out.push(Chrome::Round { rect: Rect { x: bar_x, y: y + 6.0 * s, w: bw, h: 6.0 * s }, radius: 3.0 * s, color: if rest { HAIRLINE } else { bar_color } });
            right(&mut self.fonts, out, c1, y, usage::human(row.input as f64), theme::FOREGROUND, px);
            right(&mut self.fonts, out, c2, y, usage::human(row.output as f64), theme::FOREGROUND, px);
            right(&mut self.fonts, out, c3, y, fmt(row.third), theme::MUTED, px);
            y += 25.0 * s;
        }
    }

    fn toggle_diff(&mut self) {
        if self.diff.take().is_some() {
            self.window.request_redraw();
        } else {
            self.open_diff(None);
        }
    }

    /// Open the diff of the focused pane's repo at `want` (else the first file); no-op outside git.
    fn open_diff(&mut self, want: Option<String>) {
        let Some(repo) = self.focused().ctx.as_ref().map(|c| c.repo.clone()) else { return };
        match self.diff.as_mut() {
            Some(v) if v.repo == repo && v.data.is_some() => {
                let i = want.and_then(|w| v.data.as_ref()?.files.iter().position(|f| f.path == w));
                if let Some(i) = i {
                    self.diff_select(i);
                }
            }
            _ => {
                let pane = self.focused_id();
                self.diff = Some(DiffView { repo, data: None, loading: false, file: 0, scroll: 0.0, list_scroll: 0.0, want, pane, sel: None, field: None, notice: None })
            }
        }
        self.load_diff();
    }

    /// Recompute the diff off the UI thread, keeping the selected file.
    fn load_diff(&mut self) {
        let Some(v) = self.diff.as_mut() else { return };
        v.loading = true;
        if v.want.is_none() {
            v.want = v.data.as_ref().and_then(|d| d.files.get(v.file)).map(|f| f.path.clone());
        }
        let (repo, proxy) = (v.repo.clone(), self.proxy.clone());
        let _ = std::thread::Builder::new().name("diff".into()).spawn(move || {
            let d = diff::load(&repo);
            let _ = proxy.send_event(UserEvent::Diff(repo, Box::new(d)));
        });
        self.window.request_redraw();
    }

    fn diff_loaded(&mut self, repo: PathBuf, d: Box<diff::Diff>) {
        let Some(v) = self.diff.as_mut().filter(|v| v.repo == repo) else { return };
        let shown = v.data.as_ref().and_then(|d| d.files.get(v.file)).map(|f| f.path.clone());
        let i = v.want.take().and_then(|w| d.files.iter().position(|f| f.path == w)).unwrap_or(0);
        let same = shown.as_deref() == d.files.get(i).map(|f| f.path.as_str());
        v.data = Some(d);
        v.loading = false;
        v.sel = None;
        v.field = None;
        if same {
            v.file = i;
        } else {
            self.diff_select(i);
        }
        self.window.request_redraw();
    }

    /// Viewer areas: the file list and the diff rows (under the file header).
    fn diff_geom(&self) -> (Rect, Rect) {
        let s = self.scale();
        let r = self.content_rect();
        let top = r.y + DIFF_HEAD_H * s;
        let list_w = DIFF_LIST_W * s;
        let list = Rect { x: r.x, y: top + 6.0 * s, w: list_w, h: r.y + r.h - top - 12.0 * s };
        let body_y = top + DIFF_FILE_H * s;
        let body = Rect { x: r.x + list_w + s, y: body_y, w: r.w - list_w - s, h: r.y + r.h - body_y - 8.0 * s - DIFF_FOOT_H * s };
        (list, body)
    }

    fn diff_select(&mut self, i: usize) {
        let s = self.scale();
        let list = self.diff_geom().0;
        let Some(v) = self.diff.as_mut() else { return };
        let n = v.data.as_ref().map_or(0, |d| d.files.len());
        if n == 0 {
            return;
        }
        v.file = i.min(n - 1);
        v.scroll = 0.0;
        v.sel = None;
        v.field = None;
        v.list_scroll = diff::reveal(v.list_scroll, v.file, DIFF_LIST_ROW_H * s, list.h);
        self.window.request_redraw();
    }

    /// Scroll the diff rows, or the file list, by `dy` pixels.
    fn diff_scroll(&mut self, dy: f32, list: bool) {
        let s = self.scale();
        let (lr, body) = self.diff_geom();
        let Some(v) = self.diff.as_mut() else { return };
        let Some(d) = v.data.as_deref() else { return };
        if list {
            v.list_scroll = diff::clamp(v.list_scroll + dy, d.files.len(), DIFF_LIST_ROW_H * s, lr.h);
        } else {
            let rows = d.files.get(v.file).map_or(0, diff::rows);
            v.scroll = diff::clamp(v.scroll + dy, rows, DIFF_ROW_H * s, body.h);
        }
        self.window.request_redraw();
    }

    /// Keys while the viewer is open (no Cmd).
    fn diff_key(&mut self, key: &Key, text: Option<&str>) {
        let mods = self.mods;
        if let Some(field) = self.diff.as_mut().and_then(|v| v.field.as_mut()) {
            match input::edit_line(field, key, text, mods) {
                input::Edit::Commit => self.diff_save_comment(),
                input::Edit::Cancel => {
                    if let Some(v) = self.diff.as_mut() {
                        v.field = None;
                    }
                }
                input::Edit::Continue => {}
            }
            self.window.request_redraw();
            return;
        }
        let row = DIFF_ROW_H * self.scale();
        let page = (self.diff_geom().1.h / row).floor().max(1.0) * row;
        let file = self.diff.as_ref().map_or(0, |v| v.file);
        match key {
            Key::Named(NamedKey::Escape) => self.toggle_diff(),
            Key::Named(NamedKey::ArrowDown) => self.diff_scroll(row, false),
            Key::Named(NamedKey::ArrowUp) => self.diff_scroll(-row, false),
            Key::Named(NamedKey::Space) => self.diff_scroll(if self.mods.shift_key() { -page } else { page }, false),
            Key::Named(NamedKey::PageDown) => self.diff_scroll(page, false),
            Key::Named(NamedKey::PageUp) => self.diff_scroll(-page, false),
            Key::Named(NamedKey::Home) => self.diff_scroll(f32::MIN, false),
            Key::Named(NamedKey::End) => self.diff_scroll(f32::MAX, false),
            Key::Character(c) => match c.as_str() {
                "j" => self.diff_scroll(row, false),
                "k" => self.diff_scroll(-row, false),
                "n" => self.diff_select(file + 1),
                "p" => self.diff_select(file.saturating_sub(1)),
                "r" => self.load_diff(),
                "c" => self.diff_comment(),
                "u" => self.diff_undo_comment(),
                "s" => self.diff_send(),
                "v" => self.diff_view_file(),
                _ => {}
            },
            _ => {}
        }
    }

    /// Cmd+E: open the PR dashboard on "Míos", or close it.
    fn toggle_prs(&mut self) {
        if self.prs.take().is_some() {
            self.window.request_redraw();
        } else {
            self.open_prs(prs::Section::Mine);
        }
    }

    /// The focused pane's repository, else its directory.
    fn focused_dir(&self) -> Option<PathBuf> {
        let pane = self.focused();
        pane.ctx.as_ref().map(|c| c.repo.clone()).or_else(|| pane.session.cwd())
    }

    /// Open the dashboard on `section` (or switch to it), reusing a fresh list for the same repo.
    fn open_prs(&mut self, section: prs::Section) {
        if self.prs.is_some() {
            self.prs_section(section);
            return;
        }
        let dir = self.focused_dir();
        let range = self.prs_range;
        let cached = self.prs_cache.as_ref().filter(|(at, d, r, _)| at.elapsed() < PRS_FRESH && *d == dir && *r == range);
        self.prs = Some(PrsView {
            section,
            sel: 0,
            scroll: 0.0,
            preview_scroll: 0.0,
            data: cached.map(|(.., d)| d.clone()),
            fetched: cached.map(|(at, ..)| *at),
            loading: false,
            details: HashMap::new(),
            loading_detail: None,
            notice: None,
            wrapped: None,
        });
        if cached.is_some() {
            self.prs_select(0);
        } else {
            self.load_prs();
        }
        self.window.request_redraw();
    }

    /// Fetch the lists off the UI thread; the old rows stay while it runs.
    fn load_prs(&mut self) {
        let Some(v) = self.prs.as_mut() else { return };
        if v.loading {
            return;
        }
        v.loading = true;
        let dir = self.focused_dir();
        let panes: Vec<PathBuf> = self.panes.values().filter_map(|p| p.ctx.as_ref().map(|c| c.repo.clone())).collect();
        let (proxy, range) = (self.proxy.clone(), self.prs_range);
        let _ = std::thread::Builder::new().name("prs".into()).spawn(move || {
            let dash = prs::load(dir.as_deref(), &panes, range);
            let _ = proxy.send_event(UserEvent::Prs(dir, range, Box::new(dash)));
        });
        self.window.request_redraw();
    }

    fn prs_loaded(&mut self, dir: Option<PathBuf>, range: prs::Range, dash: prs::Dashboard) {
        self.prs_cache = Some((Instant::now(), dir, range, dash.clone()));
        let Some(v) = self.prs.as_mut() else { return };
        v.loading = false;
        // An answer for a range no longer chosen: a newer request is on its way.
        if range != self.prs_range {
            self.load_prs();
            return;
        }
        // Keep the selected PR selected across a refresh.
        let url = v.data.as_ref().and_then(|d| d.rows[v.section.index()].get(v.sel)).map(|r| r.url.clone());
        let sel = url.and_then(|u| dash.rows[v.section.index()].iter().position(|r| r.url == u)).unwrap_or(0);
        v.data = Some(dash);
        v.fetched = Some(Instant::now());
        v.loading = false;
        v.details.clear();
        v.wrapped = None;
        self.prs_select(sel);
    }

    /// Rows of the dashboard's current section.
    fn prs_rows(&self) -> &[prs::Row] {
        self.prs.as_ref().and_then(|v| v.data.as_ref().map(|d| d.rows[v.section.index()].as_slice())).unwrap_or(&[])
    }

    /// Choose the date range and fetch again.
    fn prs_set_range(&mut self, range: prs::Range) {
        if range == self.prs_range {
            return;
        }
        self.prs_range = range;
        if let Some(v) = self.prs.as_mut() {
            v.scroll = 0.0;
            v.sel = 0;
        }
        self.load_prs();
    }

    fn prs_section(&mut self, section: prs::Section) {
        let Some(v) = self.prs.as_mut() else { return };
        if v.section != section {
            v.section = section;
            v.scroll = 0.0;
            self.prs_select(0);
        }
        self.window.request_redraw();
    }

    /// Select row `i` (clamped), keep it in view, and ask for its details.
    fn prs_select(&mut self, i: usize) {
        let n = self.prs_rows().len();
        let row_h = PRS_ROW_H * self.scale();
        let list_h = self.prs_list().h;
        let Some(v) = self.prs.as_mut() else { return };
        let i = i.min(n.saturating_sub(1));
        if i != v.sel {
            v.preview_scroll = 0.0;
        }
        v.sel = i;
        v.scroll = diff::reveal(v.scroll, i, row_h, list_h);
        v.notice = None;
        self.window.request_redraw();
        let Some(url) = self.prs_rows().get(i).map(|r| r.url.clone()) else { return };
        let v = self.prs.as_ref().expect("checked above");
        if v.details.contains_key(&url) || v.loading_detail.as_ref() == Some(&url) {
            return;
        }
        // Holding j/k must not start one process per row: fetch once the selection rests.
        let proxy = self.proxy.clone();
        let _ = std::thread::Builder::new().name("pr-detail-due".into()).spawn(move || {
            std::thread::sleep(Duration::from_millis(150));
            let _ = proxy.send_event(UserEvent::PrDetailDue(url));
        });
    }

    /// Fetch a row's details if it is still the selected one.
    fn prs_fetch_detail(&mut self, url: String) {
        let Some(row) = self.prs.as_ref().and_then(|v| self.prs_rows().get(v.sel)).filter(|r| r.url == url).cloned() else { return };
        let Some(v) = self.prs.as_mut() else { return };
        if v.details.contains_key(&url) || v.loading_detail.as_ref() == Some(&url) {
            return;
        }
        v.loading_detail = Some(url.clone());
        let proxy = self.proxy.clone();
        let _ = std::thread::Builder::new().name("pr-detail".into()).spawn(move || {
            let detail = prs::detail(&row);
            let _ = proxy.send_event(UserEvent::PrDetail(url, detail));
        });
    }

    /// Dashboard areas: the table and the preview.
    fn prs_geom(&self) -> (Rect, Rect) {
        let s = self.scale();
        let r = self.content_rect();
        let top = r.y + DIFF_HEAD_H * s + s;
        let h = r.y + r.h - top;
        if r.w / s >= PRS_WIDE {
            let tw = (r.w * 0.56).floor();
            (Rect { x: r.x, y: top, w: tw, h }, Rect { x: r.x + tw + s, y: top, w: r.w - tw - s, h })
        } else {
            let th = (h * 0.5).floor();
            (Rect { x: r.x, y: top, w: r.w, h: th }, Rect { x: r.x, y: top + th + s, w: r.w, h: h - th - s })
        }
    }

    /// Messages shown above the rows: loading, provider errors, not in a repo, empty.
    fn prs_messages(&self) -> Vec<(String, Rgb)> {
        let Some(v) = self.prs.as_ref() else { return vec![] };
        let Some(d) = v.data.as_ref() else {
            return vec![("Cargando…".into(), theme::MUTED)];
        };
        let name = |p: context::Provider| if p == context::Provider::GitHub { "GitHub" } else { "GitLab" };
        let mut out = vec![];
        if v.section == prs::Section::Repo && d.repo.is_none() {
            out.push(("Fuera de un repo con GitHub/GitLab".to_string(), theme::MUTED));
        }
        for (p, e) in &d.errors {
            if v.section != prs::Section::Repo || d.repo.as_ref().is_some_and(|(rp, _)| rp == p) {
                out.push((format!("{}: {e}", name(*p)), WARM));
            }
        }
        if out.is_empty() && d.rows[v.section.index()].is_empty() {
            out.push(("Sin PR/MR abiertos".into(), theme::MUTED));
        }
        out
    }

    /// Where the rows go: the table under its messages, above the notice line.
    fn prs_list(&self) -> Rect {
        let s = self.scale();
        let table = self.prs_geom().0;
        let top = table.y + PRS_CHIPS_H * s + 8.0 * s + self.prs_messages().len() as f32 * 22.0 * s;
        Rect { x: table.x, y: top, w: table.w, h: (table.y + table.h - 30.0 * s - top).max(0.0) }
    }

    /// Scroll the table (whole rows) or the preview by `dy` pixels.
    fn prs_scroll(&mut self, dy: f32, preview: bool) {
        let s = self.scale();
        let n = self.prs_rows().len();
        let (list_h, preview_h) = (self.prs_list().h, self.prs_geom().1.h - 32.0 * s);
        let Some(v) = self.prs.as_mut() else { return };
        if preview {
            let rows = v.wrapped.as_ref().map_or(0, |(.., l)| l.len());
            v.preview_scroll = diff::clamp(v.preview_scroll + dy, rows, DOC_LINE_H * s, preview_h);
        } else {
            let row_h = PRS_ROW_H * s;
            let to = diff::clamp(v.scroll + dy, n, row_h, list_h);
            v.scroll = (to / row_h).round() * row_h;
        }
        self.window.request_redraw();
    }

    /// Keys while the dashboard is open (no Cmd).
    fn prs_key(&mut self, key: &Key) {
        let sel = self.prs.as_ref().map_or(0, |v| v.sel);
        let page = (self.prs_geom().1.h * 0.8).max(DOC_LINE_H * self.scale());
        let row = self.prs_rows().get(sel).cloned();
        match key {
            Key::Named(NamedKey::Escape) => self.toggle_prs(),
            Key::Named(NamedKey::ArrowDown) => self.prs_select(sel + 1),
            Key::Named(NamedKey::ArrowUp) => self.prs_select(sel.saturating_sub(1)),
            Key::Named(NamedKey::Tab) => {
                let i = self.prs.as_ref().map_or(0, |v| v.section.index());
                let next = if self.mods.shift_key() { (i + 2) % 3 } else { (i + 1) % 3 };
                self.prs_section(prs::Section::ALL[next]);
            }
            Key::Named(NamedKey::Space) => self.prs_scroll(if self.mods.shift_key() { -page } else { page }, true),
            Key::Named(NamedKey::PageDown) => self.prs_scroll(page, true),
            Key::Named(NamedKey::PageUp) => self.prs_scroll(-page, true),
            Key::Named(NamedKey::Enter) => {
                if let Some(r) = row {
                    links::open(&r.url);
                }
            }
            Key::Character(c) => match c.as_str() {
                "j" => self.prs_select(sel + 1),
                "k" => self.prs_select(sel.saturating_sub(1)),
                "r" => self.load_prs(),
                "f" => self.prs_set_range(self.prs_range.next()),
                "o" => {
                    if let Some(r) = row {
                        links::open(&r.url);
                    }
                }
                "y" => {
                    if let Some(r) = row {
                        let ok = self.clipboard.as_mut().is_some_and(|cb| cb.set_text(r.url.clone()).is_ok());
                        self.prs_notice(if ok { format!("URL copiada: {}", r.url) } else { "No se pudo copiar la URL".into() }, !ok);
                    }
                }
                "c" => {
                    if let Some(r) = row {
                        self.prs_checkout(&r);
                    }
                }
                _ => {}
            },
            _ => {}
        }
    }

    fn prs_notice(&mut self, text: String, error: bool) {
        if let Some(v) = self.prs.as_mut() {
            v.notice = Some((text, error));
        }
        self.window.request_redraw();
    }

    /// "c": the row's branch in a worktree of a clone open in some pane, off the UI thread.
    fn prs_checkout(&mut self, row: &prs::Row) {
        if row.fork {
            self.prs_notice("Este PR viene de un fork: su rama no está en origin".into(), true);
            return;
        }
        let clone = self.prs.as_ref().and_then(|v| v.data.as_ref()?.clone_of(row)).map(std::path::Path::to_path_buf);
        let Some(repo) = clone else {
            self.prs_notice(format!("Abre un panel en {} para hacer checkout", row.repo), true);
            return;
        };
        self.prs_notice(format!("Creando worktree de {}…", row.branch), false);
        let (branch, proxy) = (row.branch.clone(), self.proxy.clone());
        let _ = std::thread::Builder::new().name("pr-checkout".into()).spawn(move || {
            let result = worktree::ensure_remote(&repo, &branch);
            let _ = proxy.send_event(UserEvent::PrCheckout(branch, result));
        });
    }

    /// The PR dashboard, drawn instead of the pane cards.
    fn prs_chrome(&mut self, out: &mut Vec<Chrome>) {
        let s = self.scale();
        let r = self.content_rect();
        out.push(Chrome::Round { rect: r, radius: 12.0 * s, color: theme::BACKGROUND });
        let (table, preview) = self.prs_geom();
        let list = self.prs_list();
        let messages = self.prs_messages();
        let rows: Vec<prs::Row> = self.prs_rows().to_vec();
        // Taken out while drawing so `self` stays free for measuring text.
        let Some(mut v) = self.prs.take() else { return };
        let esc = self.esc_button(out, r, UiHit::ClosePrs);

        // Header: section tabs with counts, then the refresh state.
        let head_px = 13.0 * s;
        let hy = r.y + (DIFF_HEAD_H * s - head_px * 1.3) / 2.0;
        let mut x = r.x + 16.0 * s;
        for (i, sec) in prs::Section::ALL.into_iter().enumerate() {
            let text = match &v.data {
                Some(d) => format!("{} {}", sec.title(), d.rows[i].len()),
                None => sec.title().to_string(),
            };
            let on = v.section == sec;
            let w = self.fonts.run(&text, Face::Sans, head_px, on).width;
            out.push(label(x, hy, text, Face::Sans, head_px, on, if on { theme::FOREGROUND } else { theme::MUTED }, w + s));
            if on {
                out.push(Chrome::Round { rect: Rect { x, y: r.y + DIFF_HEAD_H * s - 3.0 * s, w, h: 2.0 * s }, radius: s, color: theme::ACCENT });
            }
            self.ui_hits.push((Rect { x: x - 6.0 * s, y: r.y, w: w + 12.0 * s, h: DIFF_HEAD_H * s }, UiHit::PrsTab(i)));
            x += w + 22.0 * s;
        }
        let state = match (v.loading, v.fetched) {
            (true, _) => "Actualizando…".to_string(),
            (false, Some(at)) => format!("{} · r actualiza", prs::ago(1_000_000 - at.elapsed().as_secs() as i64, 1_000_000).replace("ahora", "recién")),
            _ => String::new(),
        };
        let sw = self.fonts.run(&state, Face::Sans, 11.5 * s, false).width;
        if esc.x - 14.0 * s - sw > x {
            out.push(label(esc.x - 14.0 * s - sw, hy + s, state, Face::Sans, 11.5 * s, false, theme::MUTED, sw + s));
        }
        out.push(Chrome::Rect { rect: Rect { x: r.x, y: r.y + DIFF_HEAD_H * s, w: r.w, h: s }, color: HAIRLINE });
        if preview.x > table.x {
            out.push(Chrome::Rect { rect: Rect { x: preview.x - s, y: table.y, w: s, h: table.h }, color: HAIRLINE });
        } else {
            out.push(Chrome::Rect { rect: Rect { x: table.x, y: preview.y - s, w: table.w, h: s }, color: HAIRLINE });
        }

        // Date range chips.
        let (cy, cpx) = (table.y + 10.0 * s, 11.5 * s);
        let mut cx = table.x + 16.0 * s;
        let lw = self.fonts.run("Actualizados en", Face::Sans, cpx, false).width;
        out.push(label(cx, cy + 3.0 * s, "Actualizados en".into(), Face::Sans, cpx, false, theme::MUTED, lw + s));
        cx += lw + 10.0 * s;
        for (i, range) in prs::Range::ALL.into_iter().enumerate() {
            let on = range == self.prs_range;
            let w = self.fonts.run(range.label(), Face::Sans, cpx, on).width + 16.0 * s;
            let chip = Rect { x: cx, y: cy, w, h: 21.0 * s };
            out.push(Chrome::Round { rect: chip, radius: 10.5 * s, color: if on { mix(theme::ACCENT, theme::BACKGROUND, 0.22) } else { CARD } });
            out.push(label(cx + 8.0 * s, cy + 3.0 * s, range.label().into(), Face::Sans, cpx, on, if on { theme::FOREGROUND } else { theme::MUTED }, w));
            self.ui_hits.push((chip, UiHit::PrsRange(i)));
            cx += w + 6.0 * s;
        }

        // Messages, then the rows.
        let mut y = table.y + PRS_CHIPS_H * s + 8.0 * s;
        for (text, color) in messages {
            out.push(label(table.x + 16.0 * s, y, text, Face::Sans, 12.5 * s, false, color, table.w - 32.0 * s));
            y += 22.0 * s;
        }
        let now = prs::now();
        let row_h = PRS_ROW_H * s;
        v.scroll = diff::clamp(v.scroll, rows.len(), row_h, list.h);
        for i in diff::visible(v.scroll, rows.len(), row_h, list.h) {
            let ry = list.y + i as f32 * row_h - v.scroll;
            if ry < list.y - 0.5 || ry + row_h > list.y + list.h + 0.5 {
                continue;
            }
            let row = &rows[i];
            let rect = Rect { x: table.x + 8.0 * s, y: ry, w: table.w - 16.0 * s, h: row_h - 4.0 * s };
            if i == v.sel {
                out.push(Chrome::Round { rect, radius: 8.0 * s, color: SELECTED });
            }
            let (left, right) = (rect.x + 10.0 * s, rect.x + rect.w - 10.0 * s);
            // Line 1: provider, repo, number and author; the update time on the right.
            let l1 = ry + 6.0 * s;
            let mark = if row.provider == context::Provider::GitHub { "GH" } else { "GL" };
            out.push(label(left, l1 + s, mark.into(), Face::Mono, 10.5 * s, true, theme::MUTED, 24.0 * s));
            let when = prs::ago(row.updated, now);
            let ww = self.fonts.run(&when, Face::Sans, 11.5 * s, false).width;
            out.push(label(right - ww, l1, when, Face::Sans, 11.5 * s, false, theme::MUTED, ww + s));
            let meta = format!("{} {} · {}", row.repo, row.number, row.author);
            out.push(label(left + 26.0 * s, l1, meta, Face::Sans, 11.5 * s, false, theme::MUTED, right - ww - left - 40.0 * s));
            // Line 2: CI, title; state and line counts on the right.
            let l2 = ry + 24.0 * s;
            let (ci, ci_color) = match row.ci {
                Some(context::Ci::Passed) => ("✓", SUCCESS),
                Some(context::Ci::Failed) => ("✗", WARM),
                Some(context::Ci::Running) => ("●", theme::ACCENT),
                None => ("", theme::MUTED),
            };
            out.push(label(left, l2, ci.into(), Face::Sans, 12.5 * s, true, ci_color, 20.0 * s));
            let state_color = match row.state {
                context::PrState::Approved => SUCCESS,
                context::PrState::ChangesRequested => WARM,
                context::PrState::Draft => theme::MUTED,
                _ => theme::ACCENT,
            };
            let counts = [(format!("+{}", row.added), SUCCESS), (format!("−{}", row.removed), ERROR)];
            let mut rx = right;
            for (t, c) in counts.into_iter().rev() {
                let w = self.fonts.run(&t, Face::Mono, 11.0 * s, false).width;
                rx -= w;
                out.push(label(rx, l2 + s, t, Face::Mono, 11.0 * s, false, c, w + s));
                rx -= 8.0 * s;
            }
            let st = row.state.label();
            let stw = self.fonts.run(st, Face::Sans, 11.5 * s, false).width;
            rx -= stw;
            out.push(label(rx, l2, st.into(), Face::Sans, 11.5 * s, false, state_color, stw + s));
            out.push(label(left + 18.0 * s, l2, row.title.clone(), Face::Sans, 12.5 * s, i == v.sel, theme::FOREGROUND, rx - left - 32.0 * s));
            self.ui_hits.push((rect, UiHit::PrsRow(i)));
        }

        // Notice line under the table, then the key hints.
        let ny = table.y + table.h - 24.0 * s;
        let (text, color) = match &v.notice {
            Some((t, true)) => (t.clone(), WARM),
            Some((t, false)) => (t.clone(), theme::ACCENT),
            None => ("clic o ⏎ abrir · ↑↓ elegir · y copiar URL · c checkout · f fechas · ⇥ sección".into(), theme::MUTED),
        };
        out.push(label(table.x + 16.0 * s, ny, text, Face::Sans, 11.5 * s, false, color, table.w - 32.0 * s));

        // Preview of the selected row.
        if let Some(row) = rows.get(v.sel) {
            let (px, line_h) = (DOC_PX * s, DOC_LINE_H * s);
            let body = Rect { x: preview.x + 20.0 * s, y: preview.y + 16.0 * s, w: preview.w - 40.0 * s, h: preview.h - 32.0 * s };
            let detail = v.details.get(&row.url);
            let key = format!("{}|{}", row.url, detail.is_some());
            if v.wrapped.as_ref().is_none_or(|(k, w, _)| *k != key || *w != body.w) {
                let md = prs::preview_md(row, detail, now);
                v.wrapped = Some((key, body.w, self.wrap_md(&md, px, body.w)));
            }
            let (key, w, lines) = v.wrapped.take().expect("just set");
            v.preview_scroll = diff::clamp(v.preview_scroll, lines.len(), line_h, body.h);
            let range = diff::visible(v.preview_scroll, lines.len(), line_h, body.h);
            self.draw_md(out, &lines[range], body.x, body.y, px, line_h, body.w);
            v.wrapped = Some((key, w, lines));
        }
        self.prs = Some(v);
    }

    /// Paste `text` into pane `id` and press Enter: a prompt for the program there.
    fn type_prompt(&mut self, id: PaneId, text: &str) {
        let Some(pane) = self.panes.get(&id) else { return };
        let bracketed = pane.session.term.lock().mode().contains(TermMode::BRACKETED_PASTE);
        self.send_paste(id, text, bracketed);
        self.panes[&id].session.write(b"\r".to_vec());
        self.window.request_redraw();
    }

    /// Why a CI failure cannot be sent to this pane now: while Claude waits, Enter would answer it.
    fn ci_blocked(&self, id: PaneId) -> Option<String> {
        match self.panes.get(&id).and_then(|p| p.agent) {
            None => Some("Aquí ya no hay un agente abierto".into()),
            Some(a) if a.phase == status::Phase::Waiting => Some(format!("{} espera tu respuesta", a.agent.name())),
            Some(_) => None,
        }
    }

    /// Fetch the log of the pane's failed CI; `UserEvent::CiPrompt` sends it.
    fn fetch_ci(&mut self, id: PaneId) {
        let blocked = self.ci_blocked(id);
        self.window.request_redraw();
        let Some(pane) = self.panes.get_mut(&id) else { return };
        pane.ci_notice = blocked;
        let Some(context::Context { repo, pr: context::PrInfo::Found(pr), .. }) = pane.ctx.as_deref() else { return };
        if pane.ci_fetching || pane.ci_notice.is_some() {
            return;
        }
        let (repo, number, failed, proxy) = (repo.clone(), pr.number.clone(), pr.failed.clone(), self.proxy.clone());
        pane.ci_fetching = true;
        let _ = std::thread::Builder::new().name("ci-log".into()).spawn(move || {
            let _ = proxy.send_event(UserEvent::CiPrompt(id, ci::fetch(&repo, &number, &failed)));
        });
    }

    /// A button or a text from the Telegram chat, for the pane of the push it answers.
    fn remote_reply(&mut self, r: notify::Incoming) {
        let cfg = self.config.notify.clone();
        // Falling back to the last push would let an "ok" to an alert approve a request.
        if r.to.is_some_and(notify::is_alert) {
            notify::confirm(&cfg, r.to, None, "Ese aviso no es de una sesión");
            return;
        }
        let is_button = r.callback.is_some();
        // A button belongs to its message; a text to the push it replies to, else the last one.
        let message = r.to.filter(|m| self.pushes.contains_key(m)).or(if is_button { None } else { self.last_push });
        let Some((message, (pane, since))) = message.and_then(|m| self.pushes.get(&m).map(|p| (m, *p))) else {
            notify::confirm(&cfg, None, r.callback, "No sé a qué pestaña va: responde a un aviso");
            return;
        };
        let Some(state) = self.panes.get(&pane).and_then(|p| p.agent) else {
            notify::confirm(&cfg, None, r.callback, "Esa sesión ya no está abierta");
            return;
        };
        let tab = self.tabs.list.iter().position(|t| t.root.leaves().contains(&pane)).map(|i| self.tab_title(i)).unwrap_or_else(|| self.pane_label(pane));
        let waiting = state.phase == status::Phase::Waiting;
        let same = waiting && state.since == since;
        self.remote_at = Some(Instant::now());
        // Waiting on a newer request the user has not seen: type nothing, show it now.
        if waiting && !same {
            let shown = self.pushes.values().any(|&(p, s)| p == pane && s == state.since);
            let note = if shown { format!("{tab} espera otro pedido: responde a su aviso") } else { format!("{tab} espera otro pedido: te lo mando") };
            notify::confirm(&cfg, None, r.callback, &note);
            if !shown {
                self.push_now(pane);
            }
            return;
        }
        let reply = match r.reply {
            notify::Reply::Text(t) if same => notify::quick(&t).unwrap_or(notify::Reply::Text(t)),
            other => other,
        };
        match reply {
            notify::Reply::Approve | notify::Reply::Reject if !same => {
                notify::confirm(&cfg, None, r.callback, "Ya no está esperando");
                notify::drop_buttons(&cfg, message);
            }
            notify::Reply::Approve => {
                // "1" is the first option of Claude Code's permission prompt (yes).
                self.panes[&pane].session.write(b"1".to_vec());
                notify::confirm(&cfg, None, r.callback, "Aprobado");
                notify::drop_buttons(&cfg, message);
            }
            notify::Reply::Reject => {
                self.panes[&pane].session.write(b"\x1b".to_vec());
                notify::confirm(&cfg, None, r.callback, "Rechazado");
                notify::drop_buttons(&cfg, message);
            }
            notify::Reply::Text(text) => {
                if waiting {
                    // Reject the request, then the text is Claude's instruction.
                    self.panes[&pane].session.write(b"\x1b".to_vec());
                    let proxy = self.proxy.clone();
                    let _ = std::thread::Builder::new().name("remote-type".into()).spawn(move || {
                        std::thread::sleep(Duration::from_millis(600));
                        let _ = proxy.send_event(UserEvent::RemoteType(pane, text));
                    });
                    if same {
                        notify::drop_buttons(&cfg, message);
                    }
                } else {
                    self.type_prompt(pane, &text);
                }
                notify::confirm(&cfg, None, None, &format!("Enviado a {tab}"));
            }
        }
        self.window.request_redraw();
    }

    /// Take in a report of an agent's limits, and push the ones that got near.
    fn merge_limits(&mut self, new: limits::Limits) {
        let before = self.limits.clone();
        let near = self.limits.merge(new);
        if !near.is_empty() && self.away() {
            for (agent, w) in near {
                notify::alert(&self.config.notify, notify::limit_message(agent.name(), &w.name(), &w.status(epoch_now())));
            }
        }
        if self.limits != before {
            self.window.request_redraw();
        }
    }

    /// Nobody is looking at Cardumen: focused but untouched for the whole delay counts too.
    fn away(&self) -> bool {
        !self.window_focused || notify::idle_secs() >= self.config.notify.after as f64
    }

    /// Send the push for pane `id`'s current waiting/done state (once per state).
    fn push_now(&mut self, id: PaneId) {
        let Some(pane) = self.panes.get(&id) else { return };
        let Some(state) = pane.agent else { return };
        if !self.pushed.insert((id, state.since)) {
            return;
        }
        if self.pushed.len() > 200 {
            self.pushed.clear();
            self.pushed.insert((id, state.since));
        }
        notify::log(&format!("panel {id:?}: enviando"));
        let waiting = state.phase == status::Phase::Waiting;
        let tab = self.tabs.list.iter().position(|t| t.root.leaves().contains(&id)).map(|i| self.tab_title(i)).unwrap_or_else(|| self.pane_label(id));
        // Waiting: what the tool asks. Done: Claude's closing message, the question it may end with.
        let about = if waiting { pane.about.as_deref() } else { pane.last_message.as_deref() };
        let text = notify::message(pane.agent_name(), &tab, if waiting { Some(pane.ask.as_deref().unwrap_or("")) } else { None }, about);
        notify::send(&self.config.notify, self.proxy.clone(), id, state.since, text, waiting);
    }

    /// The selected file of the diff viewer.
    fn diff_file(&self) -> Option<&diff::File> {
        let v = self.diff.as_ref()?;
        v.data.as_ref()?.files.get(v.file)
    }

    /// Click on diff row `i`: select it, or extend the selection with Shift.
    fn diff_click_line(&mut self, i: usize) {
        let shift = self.mods.shift_key();
        let Some(v) = self.diff.as_mut() else { return };
        v.sel = match v.sel {
            Some((anchor, _)) if shift => Some((anchor, i)),
            _ => Some((i, i)),
        };
        v.notice = None;
        self.window.request_redraw();
    }

    /// The selected lines of the current file (hunk headers left out).
    fn diff_selected(&self) -> Vec<diff::Line> {
        let (Some(v), Some(f)) = (self.diff.as_ref(), self.diff_file()) else { return vec![] };
        let Some((a, b)) = v.sel else { return vec![] };
        let (a, b) = (a.min(b), a.max(b));
        f.lines.iter().skip(a).take(b - a + 1).filter(|l| matches!(l.kind, diff::Kind::Add | diff::Kind::Del | diff::Kind::Ctx)).cloned().collect()
    }

    fn diff_notice(&mut self, text: &str, error: bool) {
        if let Some(v) = self.diff.as_mut() {
            v.notice = Some((text.to_string(), error));
        }
        self.window.request_redraw();
    }

    /// "c": a comment field for the selection.
    fn diff_comment(&mut self) {
        if self.diff_selected().is_empty() {
            self.diff_notice("Elige una línea con un clic (Shift+clic para un rango)", true);
            return;
        }
        if let Some(v) = self.diff.as_mut() {
            v.field = Some(String::new());
            v.notice = None;
        }
        self.window.request_redraw();
    }

    fn diff_save_comment(&mut self) {
        let lines = self.diff_selected();
        let path = self.diff_file().map(|f| f.path.clone());
        let Some(v) = self.diff.as_mut() else { return };
        let text = v.field.take().unwrap_or_default();
        if text.trim().is_empty() || lines.is_empty() {
            return;
        }
        let Some(path) = path else { return };
        v.sel = None;
        let repo = v.repo.clone();
        self.comments.entry(repo).or_default().push(review::Comment { path, lines, text: text.trim().to_string() });
        self.window.request_redraw();
    }

    fn diff_undo_comment(&mut self) {
        let Some(repo) = self.diff.as_ref().map(|v| v.repo.clone()) else { return };
        if let Some(list) = self.comments.get_mut(&repo) {
            list.pop();
            if list.is_empty() {
                self.comments.remove(&repo);
            }
        }
        self.window.request_redraw();
    }

    /// "s": every comment as one prompt to the pane the viewer came from.
    fn diff_send(&mut self) {
        let Some((repo, pane)) = self.diff.as_ref().map(|v| (v.repo.clone(), v.pane)) else { return };
        let Some(comments) = self.comments.get(&repo).filter(|c| !c.is_empty()) else {
            self.diff_notice("No hay comentarios para enviar", true);
            return;
        };
        if self.panes.get(&pane).is_none_or(|p| p.agent.is_none()) {
            self.diff_notice("Ese panel no tiene un agente abierto", true);
            return;
        }
        let prompt = review::prompt(comments);
        let bracketed = self.panes[&pane].session.term.lock().mode().contains(TermMode::BRACKETED_PASTE);
        self.send_paste(pane, &prompt, bracketed);
        self.panes[&pane].session.write(b"\r".to_vec());
        self.comments.remove(&repo);
        self.diff = None;
        self.jump_to(pane);
        self.window.request_redraw();
    }

    /// "v": the selected file's working-tree version, at the selected or top line.
    fn diff_view_file(&mut self) {
        let s = self.scale();
        let Some(v) = self.diff.as_ref() else { return };
        let Some(f) = self.diff_file() else { return };
        if f.status == diff::Status::Deleted {
            self.diff_notice("El archivo fue eliminado", true);
            return;
        }
        let top = (v.scroll / (DIFF_ROW_H * s)) as usize;
        let row = v.sel.map_or(top, |(a, b)| a.min(b));
        let line = f.lines.iter().skip(row).find_map(|l| l.new);
        let path = v.repo.join(&f.path);
        self.diff = None;
        self.open_file(path, line);
    }

    /// The "esc" button at the right of an overlay's header; returns its rect.
    fn esc_button(&mut self, out: &mut Vec<Chrome>, r: Rect, hit: UiHit) -> Rect {
        let s = self.scale();
        let esc_w = self.fonts.run("esc", Face::Sans, 11.0 * s, false).width + 16.0 * s;
        let esc = Rect { x: r.x + r.w - 14.0 * s - esc_w, y: r.y + (DIFF_HEAD_H * s - 20.0 * s) / 2.0, w: esc_w, h: 20.0 * s };
        out.push(Chrome::Round { rect: esc, radius: 6.0 * s, color: CARD });
        out.push(label(esc.x + 8.0 * s, esc.y + (esc.h - 11.0 * s * 1.3) / 2.0, "esc".into(), Face::Sans, 11.0 * s, false, theme::MUTED, esc_w));
        self.ui_hits.push((esc, hit));
        esc
    }

    /// Show a Markdown file instead of the pane cards.
    fn open_doc(&mut self, path: PathBuf) {
        // shortcut: files past 1 MiB show a notice instead of paging; page them if a real doc hits it.
        let text = match std::fs::metadata(&path) {
            Ok(m) if m.len() > 1 << 20 => "Archivo demasiado grande para mostrarlo aquí.".into(),
            _ => std::fs::read_to_string(&path).unwrap_or_else(|e| format!("No se pudo leer el archivo: {e}")),
        };
        self.open_text(path.to_string_lossy().into_owned(), text);
    }

    /// Show Markdown text instead of the pane cards.
    fn open_text(&mut self, title: String, text: String) {
        self.doc = Some(DocView { title, text, scroll: 0.0, wrapped: None, code: None });
        self.window.request_redraw();
    }

    /// Show a text file read-only, at `line` (1-based) when given.
    fn open_file(&mut self, path: PathBuf, line: Option<u32>) {
        let name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        let mut view = CodeView { lines: vec![], lang: code::lang(&name), target: None, notice: None };
        match std::fs::metadata(&path) {
            Ok(m) if m.len() > 1 << 20 => view.notice = Some("Archivo demasiado grande".into()),
            Ok(_) => match std::fs::read(&path) {
                Ok(bytes) if bytes[..bytes.len().min(8192)].contains(&0) => view.notice = Some("Archivo binario".into()),
                Ok(bytes) => view.lines = String::from_utf8_lossy(&bytes).lines().map(|l| l.replace('\t', "    ")).collect(),
                Err(e) => view.notice = Some(format!("No se pudo leer el archivo: {e}")),
            },
            Err(e) => view.notice = Some(format!("No se pudo leer el archivo: {e}")),
        }
        view.target = line.map(|l| (l.max(1) - 1) as usize).filter(|&l| l < view.lines.len());
        // The asked line a third of the way down.
        let row_h = DIFF_ROW_H * self.scale();
        let body_h = self.doc_body().h;
        let scroll = view.target.map_or(0.0, |t| diff::clamp((t as f32 - (body_h / row_h / 3.0).floor()) * row_h, view.lines.len(), row_h, body_h));
        let title = path.to_string_lossy().into_owned();
        self.doc = Some(DocView { title, text: String::new(), scroll, wrapped: None, code: Some(view) });
        self.window.request_redraw();
    }

    /// Row height and row count of what the viewer shows.
    fn doc_rows(&self) -> (f32, usize) {
        let s = self.scale();
        match self.doc.as_ref() {
            Some(DocView { code: Some(c), .. }) => (DIFF_ROW_H * s, c.lines.len()),
            Some(v) => (DOC_LINE_H * s, v.wrapped.as_ref().map_or(0, |(_, l)| l.len())),
            None => (DOC_LINE_H * s, 0),
        }
    }

    fn close_doc(&mut self) {
        self.doc = None;
        self.window.request_redraw();
    }

    /// Where the document's lines go: under the header, with margins.
    fn doc_body(&self) -> Rect {
        let s = self.scale();
        let r = self.content_rect();
        let top = r.y + DIFF_HEAD_H * s + 12.0 * s;
        Rect { x: r.x + 24.0 * s, y: top, w: r.w - 48.0 * s, h: r.y + r.h - top - 12.0 * s }
    }

    fn doc_scroll(&mut self, dy: f32) {
        let ((row_h, rows), body_h) = (self.doc_rows(), self.doc_body().h);
        let Some(v) = self.doc.as_mut() else { return };
        v.scroll = diff::clamp(v.scroll + dy, rows, row_h, body_h);
        self.window.request_redraw();
    }

    /// Keys while the document is open (no Cmd).
    fn doc_key(&mut self, key: &Key) {
        let row = self.doc_rows().0;
        let page = (self.doc_body().h / row).floor().max(1.0) * row;
        match key {
            Key::Named(NamedKey::Escape) => self.close_doc(),
            Key::Named(NamedKey::ArrowDown) => self.doc_scroll(row),
            Key::Named(NamedKey::ArrowUp) => self.doc_scroll(-row),
            Key::Named(NamedKey::Space) => self.doc_scroll(if self.mods.shift_key() { -page } else { page }),
            Key::Named(NamedKey::PageDown) => self.doc_scroll(page),
            Key::Named(NamedKey::PageUp) => self.doc_scroll(-page),
            Key::Named(NamedKey::Home) => self.doc_scroll(f32::MIN),
            Key::Named(NamedKey::End) => self.doc_scroll(f32::MAX),
            Key::Character(c) if c == "j" => self.doc_scroll(row),
            Key::Character(c) if c == "k" => self.doc_scroll(-row),
            _ => {}
        }
    }

    /// The Markdown viewer, drawn instead of the pane cards.
    fn doc_chrome(&mut self, out: &mut Vec<Chrome>) {
        let s = self.scale();
        let r = self.content_rect();
        let body = self.doc_body();
        out.push(Chrome::Round { rect: r, radius: 12.0 * s, color: theme::BACKGROUND });
        // Taken out while drawing so `self` stays free for measuring text.
        let Some(mut v) = self.doc.take() else { return };
        let esc = self.esc_button(out, r, UiHit::CloseDoc);
        let hy = r.y + (DIFF_HEAD_H * s - 13.0 * s * 1.3) / 2.0;
        out.push(label(r.x + 16.0 * s, hy, v.title.clone(), Face::Sans, 13.0 * s, true, theme::FOREGROUND, esc.x - r.x - 30.0 * s));
        out.push(Chrome::Rect { rect: Rect { x: r.x, y: r.y + DIFF_HEAD_H * s, w: r.w, h: s }, color: HAIRLINE });

        if let Some(c) = v.code.as_ref() {
            self.code_rows(out, c, v.scroll, body);
            self.doc = Some(v);
            return;
        }
        let (px, line_h) = (DOC_PX * s, DOC_LINE_H * s);
        if v.wrapped.as_ref().is_none_or(|(w, _)| *w != body.w) {
            v.wrapped = Some((body.w, self.wrap_md(&v.text, px, body.w)));
        }
        let lines = v.wrapped.take().map(|(_, l)| l).unwrap_or_default();
        let range = diff::visible(v.scroll, lines.len(), line_h, body.h);
        self.draw_md(out, &lines[range], body.x, body.y, px, line_h, body.w);
        v.wrapped = Some((body.w, lines));
        self.doc = Some(v);
    }

    /// A file's visible lines: gutter, highlighted text, the asked line on a band.
    fn code_rows(&mut self, out: &mut Vec<Chrome>, c: &CodeView, scroll: f32, body: Rect) {
        let s = self.scale();
        if let Some(n) = &c.notice {
            out.push(label(body.x, body.y + 4.0 * s, n.clone(), Face::Sans, 12.5 * s, false, theme::MUTED, body.w));
            return;
        }
        let (px, rh) = (12.0 * s, DIFF_ROW_H * s);
        let cw = self.fonts.run("0", Face::Mono, px, false).width.max(1.0);
        let digits = c.lines.len().to_string().len().max(3);
        let text_x = body.x + (digits + 2) as f32 * cw;
        let max_chars = ((body.x + body.w - text_x) / cw) as usize;
        let ty = (rh - px * 1.3) / 2.0;
        let range = diff::visible(scroll, c.lines.len(), rh, body.h);
        let first = range.start;
        for i in range {
            let y = body.y + (i - first) as f32 * rh;
            if c.target == Some(i) {
                out.push(Chrome::Rect { rect: Rect { x: body.x - 8.0 * s, y, w: body.w + 16.0 * s, h: rh }, color: mix(theme::ACCENT, theme::BACKGROUND, 0.14) });
            }
            out.push(label(body.x, y + ty, format!("{:>digits$}", i + 1), Face::Mono, px, false, theme::MUTED, digits as f32 * cw + s));
            let line = &c.lines[i];
            let mut col = 0;
            for (kind, r) in code::spans(line, c.lang) {
                if col >= max_chars {
                    break;
                }
                let text = &line[r];
                let n = text.chars().count();
                let color = match kind {
                    code::Kind::Code => theme::FOREGROUND,
                    code::Kind::Str => SUCCESS,
                    code::Kind::Comment => theme::MUTED,
                };
                // The last visible span is cut with "…" at the right edge.
                let room = (max_chars - col) as f32 * cw;
                out.push(label(text_x + col as f32 * cw, y + ty, text.to_string(), Face::Mono, px, false, color, room));
                col += n;
            }
        }
    }

    /// Wrapped Markdown lines from (x, y) down; web links get an underline and a hit-box.
    #[allow(clippy::too_many_arguments)]
    fn draw_md(&mut self, out: &mut Vec<Chrome>, lines: &[Vec<MdWord>], x: f32, mut y: f32, px: f32, line_h: f32, max_w: f32) {
        let s = self.scale();
        for l in lines {
            for w in l {
                let (face, bold) = md_face(w.style);
                let color = match w.style {
                    markdown::Style::Plain => BODY,
                    markdown::Style::Bold => theme::FOREGROUND,
                    markdown::Style::Code | markdown::Style::Link => theme::ACCENT,
                };
                let wx = x + w.x;
                if let Some(url) = w.url.as_ref().filter(|u| links::is_web(u)) {
                    let ww = self.fonts.run(&w.text, face, px, bold).width;
                    out.push(Chrome::Rect { rect: Rect { x: wx, y: y + line_h - 3.0 * s, w: ww, h: s }, color });
                    self.ui_hits.push((Rect { x: wx, y, w: ww, h: line_h }, UiHit::Link(self.links.len())));
                    self.links.push(url.clone());
                }
                out.push(label(wx, y, w.text.clone(), face, px, bold, color, max_w - w.x));
            }
            y += line_h;
        }
    }

    /// The diff viewer, drawn instead of the pane cards.
    fn diff_chrome(&mut self, out: &mut Vec<Chrome>) {
        let s = self.scale();
        let r = self.content_rect();
        let (list, body) = self.diff_geom();
        out.push(Chrome::Round { rect: r, radius: 12.0 * s, color: theme::BACKGROUND });
        // Taken out while drawing so `self` stays free for measuring text.
        let Some(v) = self.diff.take() else { return };

        // Header: title, totals, notices, esc.
        let hy = r.y + (DIFF_HEAD_H * s - 13.0 * s * 1.3) / 2.0;
        let mut x = r.x + 16.0 * s;
        let tw = self.fonts.run("Diff", Face::Sans, 13.0 * s, true).width;
        out.push(label(x, hy, "Diff".into(), Face::Sans, 13.0 * s, true, theme::FOREGROUND, tw + s));
        x += tw + 12.0 * s;
        if let Some(d) = v.data.as_deref() {
            let (a, rm) = d.files.iter().fold((0, 0), |(a, rm), f| (a + f.added, rm + f.removed));
            let unit = if d.files.len() == 1 { "archivo" } else { "archivos" };
            for (t, color) in [(format!("{} {unit}", d.files.len()), theme::MUTED), (format!("+{a}"), SUCCESS), (format!("−{rm}"), ERROR)] {
                let w = self.fonts.run(&t, Face::Sans, 12.5 * s, false).width;
                out.push(label(x, hy + s, t, Face::Sans, 12.5 * s, false, color, w + s));
                x += w + 8.0 * s;
            }
            if d.truncated {
                x += self.pill(out, x + 4.0 * s, hy, "diff truncado", WARM, theme::BACKGROUND) + 8.0 * s;
            }
        }
        if v.loading && v.data.is_some() {
            out.push(label(x + 4.0 * s, hy + s, "actualizando…".into(), Face::Sans, 11.5 * s, false, theme::MUTED, 120.0 * s));
        }
        let esc = self.esc_button(out, r, UiHit::CloseDiff);
        let hint = "j k  línea · n p  archivo · r  actualizar";
        let hw = self.fonts.run(hint, Face::Sans, 11.0 * s, false).width;
        if esc.x - hw - 14.0 * s > x + 100.0 * s {
            out.push(label(esc.x - hw - 14.0 * s, hy + 1.5 * s, hint.into(), Face::Sans, 11.0 * s, false, theme::MUTED, hw + s));
        }
        let head_bottom = r.y + DIFF_HEAD_H * s;
        out.push(Chrome::Rect { rect: Rect { x: r.x, y: head_bottom, w: r.w, h: s }, color: HAIRLINE });

        let message = |out: &mut Vec<Chrome>, t: String, color: Rgb| {
            out.push(label(r.x + 18.0 * s, head_bottom + 16.0 * s, t, Face::Sans, 12.5 * s, false, color, r.w - 36.0 * s));
        };
        let d = match v.data.as_deref() {
            None => {
                message(out, "Calculando diff…".into(), theme::MUTED);
                self.diff = Some(v);
                return;
            }
            Some(d) if d.error.is_some() => {
                message(out, d.error.clone().unwrap_or_default(), ERROR);
                self.diff = Some(v);
                return;
            }
            Some(d) if d.files.is_empty() => {
                message(out, "Sin cambios".into(), theme::MUTED);
                self.diff = Some(v);
                return;
            }
            Some(d) => d,
        };
        out.push(Chrome::Rect { rect: Rect { x: list.x + list.w, y: head_bottom, w: s, h: r.y + r.h - head_bottom }, color: HAIRLINE });

        // File list.
        let row_h = DIFF_LIST_ROW_H * s;
        let range = diff::visible(v.list_scroll, d.files.len(), row_h, list.h);
        let first = range.start;
        for i in range {
            let f = &d.files[i];
            let row = Rect { x: list.x + 6.0 * s, y: list.y + (i - first) as f32 * row_h, w: list.w - 12.0 * s, h: row_h - 2.0 * s };
            let on = i == v.file;
            if on {
                out.push(Chrome::Round { rect: row, radius: 8.0 * s, color: SELECTED });
            }
            let (dir, name) = f.path.rsplit_once('/').unwrap_or(("", &f.path));
            let inner = row.w - 20.0 * s;
            out.push(label(row.x + 10.0 * s, row.y + 4.0 * s, name.into(), Face::Sans, 12.5 * s, on, theme::FOREGROUND, inner));
            let counts = if f.binary { vec![("bin".to_string(), theme::MUTED)] } else { vec![(format!("+{}", f.added), SUCCESS), (format!("−{}", f.removed), ERROR)] };
            let mut cx = row.x + row.w - 10.0 * s;
            for (t, color) in counts.into_iter().rev() {
                let w = self.fonts.run(&t, Face::Mono, 11.0 * s, false).width;
                cx -= w;
                out.push(label(cx, row.y + 22.0 * s, t, Face::Mono, 11.0 * s, false, color, w + s));
                cx -= 6.0 * s;
            }
            let status = match f.status {
                diff::Status::Added => "nuevo",
                diff::Status::Deleted => "eliminado",
                diff::Status::Renamed => "renombrado",
                diff::Status::Modified => "",
            };
            let sub = [status, dir].iter().filter(|t| !t.is_empty()).copied().collect::<Vec<_>>().join(" · ");
            out.push(label(row.x + 10.0 * s, row.y + 22.0 * s, sub, Face::Sans, 11.0 * s, false, theme::MUTED, cx - row.x - 14.0 * s));
            self.ui_hits.push((row, UiHit::DiffRow(i)));
        }

        // Selected file: header, then its rows.
        let f = &d.files[v.file.min(d.files.len() - 1)];
        let fy = head_bottom + (DIFF_FILE_H * s - 12.5 * s * 1.3) / 2.0;
        let note = match (&f.from, f.status) {
            (Some(from), _) => format!("renombrado desde {from}"),
            (_, diff::Status::Added) => "archivo nuevo".into(),
            (_, diff::Status::Deleted) => "eliminado".into(),
            _ => String::new(),
        };
        let pw = self.fonts.run(&f.path, Face::Mono, 12.0 * s, true).width.min(body.w * 0.6);
        out.push(label(body.x + 16.0 * s, fy, f.path.clone(), Face::Mono, 12.0 * s, true, theme::FOREGROUND, pw));
        out.push(label(body.x + 28.0 * s + pw, fy + s, note, Face::Sans, 11.5 * s, false, theme::MUTED, body.w - pw - 44.0 * s));
        out.push(Chrome::Rect { rect: Rect { x: body.x, y: body.y - s, w: body.w, h: s }, color: HAIRLINE });

        let px = 12.0 * s;
        let rh = DIFF_ROW_H * s;
        let cw = self.fonts.run("0", Face::Mono, px, false).width.max(1.0);
        let digits = f.lines.iter().filter_map(|l| l.old.max(l.new)).max().unwrap_or(0).to_string().len().max(3);
        let old_x = body.x + 8.0 * s;
        let new_x = old_x + (digits + 1) as f32 * cw;
        let gutter_end = new_x + digits as f32 * cw + 8.0 * s;
        let sign_x = gutter_end + 6.0 * s;
        let text_x = sign_x + 2.0 * cw;
        let text_w = body.x + body.w - text_x - 12.0 * s;
        let max_chars = (text_w / cw) as usize + 1;
        let ty = (rh - px * 1.3) / 2.0;
        let rows = diff::rows(f);
        let comments = self.comments.get(&v.repo).cloned().unwrap_or_default();
        let sel = v.sel.map(|(a, b)| a.min(b)..=a.max(b));
        let range = diff::visible(v.scroll, rows, rh, body.h);
        let first = range.start;
        for i in range {
            let y = body.y + (i - first) as f32 * rh;
            let Some(l) = f.lines.get(i) else {
                // Past the lines: the truncation notice, or why there are none.
                let (t, color) = if f.truncated && (i > 0 || !f.lines.is_empty()) {
                    ("diff truncado", WARM)
                } else if f.binary {
                    ("Archivo binario", theme::MUTED)
                } else if f.status == diff::Status::Renamed {
                    ("Renombrado sin cambios de contenido", theme::MUTED)
                } else {
                    ("Sin cambios de contenido", theme::MUTED)
                };
                out.push(label(old_x, y + ty, t.into(), Face::Sans, 12.0 * s, false, color, body.w - 24.0 * s));
                continue;
            };
            let full = Rect { x: body.x, y, w: body.w, h: rh };
            let num = |n: Option<u32>| n.map_or(String::new(), |n| format!("{n:>digits$}"));
            let (sign, tint) = match l.kind {
                diff::Kind::Hunk => {
                    out.push(Chrome::Rect { rect: full, color: mix(theme::ACCENT, theme::BACKGROUND, 0.07) });
                    out.push(label(old_x, y + ty, l.text.clone(), Face::Mono, px, false, theme::MUTED, body.w - 20.0 * s));
                    continue;
                }
                diff::Kind::NoNewline => {
                    out.push(label(text_x, y + ty, "sin salto de línea al final".into(), Face::Sans, 11.5 * s, false, theme::MUTED, text_w));
                    continue;
                }
                diff::Kind::Add => ("+", Some(SUCCESS)),
                diff::Kind::Del => ("−", Some(ERROR)),
                diff::Kind::Ctx => ("", None),
            };
            if let Some(c) = tint {
                out.push(Chrome::Rect { rect: full, color: mix(c, theme::BACKGROUND, 0.12) });
                out.push(Chrome::Rect { rect: Rect { w: gutter_end - body.x, ..full }, color: mix(c, theme::BACKGROUND, 0.2) });
                out.push(label(sign_x, y + ty, sign.into(), Face::Mono, px, false, c, 2.0 * cw));
            }
            if sel.as_ref().is_some_and(|r| r.contains(&i)) {
                out.push(Chrome::Rect { rect: full, color: mix(theme::ACCENT, theme::BACKGROUND, 0.22) });
            }
            if comments.iter().any(|c| c.covers(&f.path, l)) {
                out.push(label(body.x + 1.0 * s, y + ty, "●".into(), Face::Sans, 8.0 * s, false, theme::ACCENT, 8.0 * s));
            }
            self.ui_hits.push((full, UiHit::DiffLine(i)));
            out.push(label(old_x, y + ty, num(l.old), Face::Mono, px, false, theme::MUTED, digits as f32 * cw + s));
            out.push(label(new_x, y + ty, num(l.new), Face::Mono, px, false, theme::MUTED, digits as f32 * cw + s));
            let text: String = l.text.replace('\t', "    ").chars().take(max_chars).collect();
            if !text.trim().is_empty() {
                out.push(label(text_x, y + ty, text, Face::Mono, px, false, if tint.is_some() { theme::FOREGROUND } else { BODY }, text_w));
            }
        }

        // Footer: the comment field, else the last notice, else the comments, else hints.
        let foot = Rect { x: body.x, y: body.y + body.h + 4.0 * s, w: body.w, h: DIFF_FOOT_H * s };
        out.push(Chrome::Rect { rect: Rect { h: s, ..foot }, color: HAIRLINE });
        let fy = foot.y + (foot.h - 12.0 * s * 1.3) / 2.0;
        let fx = foot.x + 16.0 * s;
        if let Some(field) = &v.field {
            // `v` is out of `self.diff` while drawing: count from the selection itself.
            let n = sel.clone().map_or(0, |r| f.lines.iter().skip(*r.start()).take(r.end() - r.start() + 1).filter(|l| matches!(l.kind, diff::Kind::Add | diff::Kind::Del | diff::Kind::Ctx)).count());
            let prompt = format!("Comentario ({n} {}): ", if n == 1 { "línea" } else { "líneas" });
            let pw = self.fonts.run(&prompt, Face::Sans, 12.0 * s, true).width;
            out.push(label(fx, fy, prompt, Face::Sans, 12.0 * s, true, theme::ACCENT, pw + s));
            let text = format!("{field}{}", self.preedit);
            let tw = self.fonts.run(&text, Face::Sans, 12.0 * s, false).width.min(foot.w - pw - 60.0 * s);
            out.push(label(fx + pw, fy, text, Face::Sans, 12.0 * s, false, theme::FOREGROUND, foot.w - pw - 60.0 * s));
            out.push(Chrome::Rect { rect: Rect { x: fx + pw + tw + s, y: fy, w: 2.0 * s, h: 12.0 * s * 1.3 }, color: theme::ACCENT });
        } else {
            let (text, color) = match (&v.notice, comments.last()) {
                (Some((t, true)), _) => (t.clone(), WARM),
                (Some((t, false)), _) => (t.clone(), theme::ACCENT),
                (None, Some(last)) => {
                    let n = comments.len();
                    let to = self.panes.get(&v.pane).map_or("Agente", Pane::agent_name);
                    (format!("{n} {} · {} · s enviar a {to} · u deshacer", if n == 1 { "comentario" } else { "comentarios" }, last.text), theme::FOREGROUND)
                }
                (None, None) => ("clic elige línea (Shift+clic rango) · c comentar · v ver archivo".into(), theme::MUTED),
            };
            out.push(label(fx, fy, text, Face::Sans, 12.0 * s, false, color, foot.w - 32.0 * s));
        }
        self.diff = Some(v);
    }

    /// Activate the tab holding `id` and focus it.
    fn jump_to(&mut self, id: PaneId) {
        if let Some(i) = self.tabs.list.iter().position(|t| t.root.contains(id)) {
            self.commit_rename();
            self.tabs.select(i);
            self.tabs.active_mut().focused = id;
            self.after_tab_change();
        }
    }

    /// Cmd+J: the session waiting longest, then the next one on each press, then the unread ones.
    fn jump_waiting(&mut self) {
        let panes = self.panes.iter().filter(|(_, p)| p.waiting() || p.unread()).filter_map(|(id, p)| Some((*id, p.unread(), p.agent?.since))).collect();
        if let Some(id) = status::next_waiting(panes, self.focused_id()) {
            self.jump_to(id);
        }
    }

    fn toggle_switcher(&mut self) {
        self.switcher = match self.switcher.take() {
            None if !self.overlay() && !self.usage_open => {
                let sel = if self.tabs.active < SWITCHER_ROWS { self.tabs.active } else { 0 };
                let repo = self.focused().session.cwd().and_then(|d| worktree::main_root(&d));
                let changes = repo.as_deref().map(worktree::changes).unwrap_or_default();
                if let Some(repo) = repo.clone() {
                    let proxy = self.proxy.clone();
                    let _ = std::thread::Builder::new().name("merged".into()).spawn(move || {
                        let merged = worktree::merged(&repo);
                        let _ = proxy.send_event(UserEvent::Merged(repo, merged));
                    });
                }
                Some(Switcher { query: String::new(), sel, rows: vec![], repo, changes, starting: None, merged: vec![], cleaning: None })
            }
            _ => None,
        };
        self.window.request_redraw();
    }

    /// Tabs matching the switcher's query, best first (tab order on ties), at most `SWITCHER_ROWS`.
    fn switcher_items(&self) -> Vec<SwitchItem> {
        let query = self.switcher.as_ref().map_or("", |sw| sw.query.as_str());
        let waiting = |id: &PaneId| self.panes.get(id).is_some_and(|p| p.agent.is_some_and(|c| c.phase == status::Phase::Waiting));
        let mut scored: Vec<(i32, SwitchItem)> = (0..self.tabs.list.len())
            .filter_map(|i| {
                let tab = &self.tabs.list[i];
                let (title, project) = (self.tab_title(i), project_name(self.panes.get(&tab.focused).and_then(|p| p.session.cwd())));
                let score = fuzzy::score(query, &format!("{title} {project}"))?;
                Some((score, SwitchItem { title, project, waiting: tab.root.leaves().iter().any(waiting), target: Target::Tab(i) }))
            })
            .collect();
        scored.sort_by_key(|(score, _)| -score);
        // Then changes not open in any pane yet.
        if let Some((repo, sw)) = self.switcher.as_ref().and_then(|sw| Some((sw.repo.as_ref()?, sw))) {
            let cwds: Vec<PathBuf> = self.panes.values().filter_map(|p| p.session.cwd()).collect();
            let project = folder_name(Some(repo.clone()));
            let mut new: Vec<(i32, SwitchItem)> = sw
                .changes
                .iter()
                .filter(|c| !cwds.iter().any(|d| d.starts_with(worktree::path(repo, c))))
                .filter_map(|c| {
                    let title = format!("Nuevo · {c}");
                    let score = fuzzy::score(query, &format!("{title} {project}"))?;
                    Some((score, SwitchItem { title, project: project.clone(), waiting: false, target: Target::Change(c.clone()) }))
                })
                .collect();
            new.sort_by_key(|(score, _)| -score);
            scored.extend(new);
            // Last, worktrees to clean up.
            let clean = sw.merged.iter().filter_map(|m| {
                let title = format!("Limpiar · {}", m.branch);
                let score = fuzzy::score(query, &format!("{title} {project}"))?;
                Some((score, SwitchItem { title, project: project.clone(), waiting: false, target: Target::Clean(m.branch.clone()) }))
            });
            let mut clean: Vec<(i32, SwitchItem)> = clean.collect();
            clean.sort_by_key(|(score, _)| -score);
            scored.extend(clean);
        }
        scored.into_iter().map(|(_, item)| item).take(SWITCHER_ROWS).collect()
    }

    /// Create or reuse the change's worktree off the UI thread; `UserEvent::Worktree` opens its tab.
    fn start_change(&mut self, change: String) {
        let Some(sw) = self.switcher.as_mut() else { return };
        let Some(repo) = sw.repo.clone() else { return };
        if sw.starting.as_ref().is_some_and(|(c, err)| *c == change && err.is_none()) {
            return;
        }
        sw.starting = Some((change.clone(), None));
        let proxy = self.proxy.clone();
        let _ = std::thread::Builder::new().name("worktree".into()).spawn(move || {
            let result = worktree::ensure(&repo, &change);
            let _ = proxy.send_event(UserEvent::Worktree(change, result));
        });
    }

    /// Remove a merged worktree off the UI thread; `UserEvent::Cleaned` tells how it went.
    fn clean_worktree(&mut self, branch: String) {
        let Some(sw) = self.switcher.as_mut() else { return };
        let (Some(repo), Some(m)) = (sw.repo.clone(), sw.merged.iter().find(|m| m.branch == branch).cloned()) else { return };
        sw.cleaning = Some((branch.clone(), Cleaning::Running));
        let proxy = self.proxy.clone();
        let _ = std::thread::Builder::new().name("clean".into()).spawn(move || {
            let _ = proxy.send_event(UserEvent::Cleaned(branch, worktree::remove(&repo, &m)));
        });
    }

    /// Lines under the row being cleaned up: what goes away, or why it did not. Up to `max_w` wide.
    fn cleaning_lines(&mut self, px: f32, max_w: f32) -> Vec<String> {
        let Some((sw, (branch, state))) = self.switcher.as_ref().and_then(|sw| Some((sw, sw.cleaning.as_ref()?))) else { return vec![] };
        let text = match state {
            Cleaning::Running => return vec![],
            Cleaning::Failed(e) => format!("No se borró: {e}"),
            Cleaning::Confirm => {
                let ignored = sw.merged.iter().find(|m| m.branch == *branch).map(|m| m.ignored.as_slice()).unwrap_or_default();
                // Files come first, so it is folders that are left out of a long list.
                let more = ignored.len().saturating_sub(12);
                let mut names = ignored[..ignored.len() - more].join(", ");
                if more > 0 {
                    names.push_str(&format!(" y {more} más"));
                }
                let also = if names.is_empty() { String::new() } else { format!("\nTambién se borran: {names}") };
                format!("Borra .claude/worktrees/{branch} y la rama local {branch}{also}")
            }
        };
        let mut lines = vec![];
        for part in text.lines() {
            let mut line = String::new();
            for word in part.split(' ') {
                let longer = if line.is_empty() { word.to_string() } else { format!("{line} {word}") };
                if !line.is_empty() && self.fonts.run(&longer, Face::Sans, px, false).width > max_w {
                    lines.push(std::mem::replace(&mut line, word.to_string()));
                } else {
                    line = longer;
                }
            }
            lines.push(line);
        }
        lines
    }

    /// A new tab in `dir` named `name` that runs `command`, if any, once its shell is ready.
    fn open_tab_running(&mut self, dir: PathBuf, name: String, command: Option<&str>) {
        let id = self.take_id();
        self.tabs.open(id);
        if !self.spawn_pane(id, false, Some(dir)) {
            self.tabs.remove_pane(id);
            self.relayout();
            return;
        }
        self.tabs.active_mut().name = Some(name);
        if let Some(command) = command {
            self.startup.push((id, format!("{command}\r"), Instant::now() + Duration::from_secs(5)));
        }
        self.relayout();
        self.after_tab_change();
    }

    /// Open row `i` of the switcher (if it exists) and close it.
    fn switcher_open(&mut self, i: usize) {
        match self.switcher_items().into_iter().nth(i).map(|item| item.target) {
            Some(Target::Tab(tab)) => {
                self.switcher = None;
                self.jump_to(self.tabs.list[tab].focused);
            }
            Some(Target::Change(change)) => self.start_change(change),
            // Only asks: Enter on the row that is asking confirms (see `switcher_key`).
            Some(Target::Clean(branch)) => {
                if let Some(sw) = self.switcher.as_mut().filter(|sw| !matches!(sw.cleaning, Some((_, Cleaning::Running)))) {
                    sw.sel = i;
                    sw.cleaning = Some((branch, Cleaning::Confirm));
                }
            }
            None => {}
        }
    }

    /// Switcher keys; nothing reaches the pane while it is open.
    fn switcher_key(&mut self, key: &Key, text: Option<&str>) {
        let items = self.switcher_items();
        let n = items.len();
        let Some(sw) = self.switcher.as_mut() else { return };
        if let Some((branch, Cleaning::Confirm)) = sw.cleaning.clone() {
            sw.cleaning = None;
            self.window.request_redraw();
            // The question must still be on the selected row.
            let asking = items.get(sw.sel).is_some_and(|i| matches!(&i.target, Target::Clean(b) if *b == branch));
            match key {
                Key::Named(NamedKey::Enter) if asking => return self.clean_worktree(branch),
                Key::Named(NamedKey::Escape) => return,
                _ => {}
            }
        }
        match key {
            Key::Named(NamedKey::ArrowUp) => sw.sel = sw.sel.saturating_sub(1),
            Key::Named(NamedKey::ArrowDown) => sw.sel = (sw.sel + 1).min(n.saturating_sub(1)),
            Key::Named(NamedKey::Enter) => {
                let i = sw.sel;
                self.switcher_open(i);
            }
            Key::Named(NamedKey::Escape) => self.switcher = None,
            _ => {
                let before = sw.query.clone();
                input::edit_line(&mut sw.query, key, text, self.mods);
                if sw.query != before {
                    sw.sel = 0;
                }
            }
        }
        self.window.request_redraw();
    }

    /// Recompute the path popup from the focused pane's cursor row; called on every redraw.
    fn refresh_popup(&mut self) {
        let old = self.popup.take();
        // Something else is on top or has the keyboard.
        if self.overlay() || self.usage_open || self.switcher.is_some() || self.search.is_some() || self.renaming.is_some() || self.pending_paste.is_some() {
            return;
        }
        let pane = self.focused();
        let (request, cursor) = {
            let term = pane.session.term.lock();
            let row = pane.agent.is_none().then(|| complete::cursor_row(&term)).flatten();
            (row.and_then(|row| complete::parse_line(&row)), term.grid().cursor.point)
        };
        if request.as_ref().map(|r| &r.prefix) != self.popup_dismissed.as_ref() {
            self.popup_dismissed = None;
        }
        let Some(request) = request.filter(|_| self.popup_dismissed.is_none()) else { return };
        let session = &self.focused().session;
        if !session::in_foreground(session.pid()) {
            return;
        }
        let (Some(cwd), Some(home)) = (session.cwd(), std::env::var_os("HOME")) else { return };
        let items = complete::candidates(&request.prefix, complete::entries(&complete::resolve(&request.dir, &cwd, Path::new(&home)), request.files));
        if items.is_empty() {
            return;
        }
        let anchor = (cursor.column.0.saturating_sub(request.prefix.chars().count()), cursor.line.0.max(0) as usize);
        let (sel, rows) = old.filter(|o| o.request == request && o.items == items).map_or((None, vec![]), |o| (o.sel, o.rows));
        self.popup = Some(Popup { request, items, sel, rows, anchor });
    }

    /// Type row `i` of the popup into the shell and close it.
    fn popup_fill(&mut self, i: usize) {
        let Some(popup) = self.popup.take() else { return };
        let Some(name) = popup.items.get(i) else { return };
        self.focused().session.write(complete::type_bytes(&popup.request.prefix, name));
        self.reset_blink();
        self.window.request_redraw();
    }

    /// Popup keys: true when the popup took the key. `Other` keys fall through to the
    /// shell and drop the selection, so typing keeps filtering.
    fn popup_key(&mut self, key: &Key) -> bool {
        // The line may have changed since the last redraw.
        self.refresh_popup();
        let Some(popup) = self.popup.as_mut() else { return false };
        let key = match key {
            _ if !self.mods.is_empty() => complete::PopupKey::Other,
            Key::Named(NamedKey::Tab) => complete::PopupKey::Tab,
            Key::Named(NamedKey::ArrowUp) => complete::PopupKey::Up,
            Key::Named(NamedKey::ArrowDown) => complete::PopupKey::Down,
            Key::Named(NamedKey::Enter) => complete::PopupKey::Enter,
            Key::Named(NamedKey::Escape) => complete::PopupKey::Esc,
            _ => complete::PopupKey::Other,
        };
        let taken = match complete::next_sel(popup.sel, popup.items.len(), key) {
            complete::SelStep::Select(sel) => {
                popup.sel = sel;
                true
            }
            complete::SelStep::Fill(i) => {
                self.popup_fill(i);
                true
            }
            complete::SelStep::Dismiss => {
                self.popup_dismissed = Some(popup.request.prefix.clone());
                self.popup = None;
                true
            }
            complete::SelStep::Pass => {
                popup.sel = None;
                false
            }
        };
        if taken {
            self.window.request_redraw();
        }
        taken
    }

    /// The list of names under the cursor, drawn over the focused pane.
    fn popup_chrome(&mut self) -> Vec<Chrome> {
        let mut out = vec![];
        let Some(popup) = self.popup.as_ref() else { return out };
        let s = self.scale();
        let prect = self.focused().rect;
        let (ox, oy) = self.grid_origin(prect);
        let (cw, ch) = (self.fonts.cell_w, self.fonts.cell_h);
        let (px, row_h) = (13.0 * s, 28.0 * s);
        let items = popup.items.clone();
        let (sel, anchor) = (popup.sel, popup.anchor);
        let widest = items.iter().map(|n| self.fonts.run(n, Face::Sans, px, false).width).fold(0.0, f32::max);
        let w = (widest + 56.0 * s).max(140.0 * s).min(prect.w);
        let h = items.len() as f32 * row_h + 8.0 * s;
        let x = (ox + anchor.0 as f32 * cw).min(prect.x + prect.w - w).max(prect.x);
        let below = oy + (anchor.1 + 1) as f32 * ch;
        let y = if below + h <= prect.y + prect.h { below } else { (oy + anchor.1 as f32 * ch - h).max(prect.y) };
        out.push(Chrome::Round { rect: Rect { x: x - s, y: y - s, w: w + 2.0 * s, h: h + 2.0 * s }, radius: 9.0 * s, color: HAIRLINE });
        out.push(Chrome::Round { rect: Rect { x, y, w, h }, radius: 8.0 * s, color: PANEL });
        let mut rows = vec![];
        let mut ry = y + 4.0 * s;
        for (i, name) in items.iter().enumerate() {
            let row = Rect { x: x + 4.0 * s, y: ry, w: w - 8.0 * s, h: row_h };
            if sel == Some(i) {
                out.push(Chrome::Round { rect: row, radius: 6.0 * s, color: SELECTED });
            }
            let ty = ry + (row_h - px * 1.3) / 2.0;
            let folder = name.strip_suffix('/');
            let (icon, name) = (if folder.is_some() { "\u{f07b}" } else { "\u{f15b}" }, folder.unwrap_or(name));
            out.push(label(x + 10.0 * s, ty, icon.into(), Face::Mono, px, false, theme::MUTED, 20.0 * s));
            let nw = self.fonts.run(name, Face::Sans, px, false).width;
            out.push(label(x + 30.0 * s, ty, name.to_string(), Face::Sans, px, sel == Some(i), theme::FOREGROUND, w - 40.0 * s));
            if folder.is_some() {
                out.push(label(x + 30.0 * s + nw, ty, "/".into(), Face::Sans, px, false, theme::MUTED, 12.0 * s));
            }
            rows.push(row);
            ry += row_h;
        }
        if let Some(popup) = self.popup.as_mut() {
            popup.rows = rows;
        }
        out
    }

    /// The switcher box, drawn over the panes.
    fn switcher_chrome(&mut self) -> Vec<Chrome> {
        let mut out = vec![];
        if self.switcher.is_none() {
            return out;
        }
        let items = self.switcher_items();
        let s = self.scale();
        let area = self.content_rect();
        let w = (520.0 * s).min(area.w - 40.0 * s);
        let (field_h, row_h) = (40.0 * s, 32.0 * s);
        let (note_px, note_h) = (12.0 * s, 18.0 * s);
        let notes = self.cleaning_lines(note_px, w - 46.0 * s);
        let cleaning = self.switcher.as_ref().and_then(|sw| sw.cleaning.clone());
        let is_cleaning = |item: &SwitchItem| matches!((&item.target, &cleaning), (Target::Clean(b), Some((c, _))) if b == c);
        let notes_h = if items.iter().any(is_cleaning) { note_h * notes.len() as f32 + 6.0 * s } else { 0.0 };
        let h = field_h + 12.0 * s + row_h * items.len().max(1) as f32 + notes_h;
        let (x, y) = (area.x + (area.w - w) / 2.0, area.y + 24.0 * s);
        out.push(Chrome::Round { rect: Rect { x: x - s, y: y - s, w: w + 2.0 * s, h: h + 2.0 * s }, radius: 13.0 * s, color: HAIRLINE });
        out.push(Chrome::Round { rect: Rect { x, y, w, h }, radius: 12.0 * s, color: PANEL });
        let px = 13.5 * s;
        let Some(sw) = self.switcher.as_ref() else { return out };
        let (query, sel, starting) = (sw.query.clone(), sw.sel, sw.starting.clone());
        let (text, color) = if query.is_empty() && self.preedit.is_empty() {
            ("Ir a una pestaña…".to_string(), theme::MUTED)
        } else {
            (format!("{query}{}", self.preedit), theme::FOREGROUND)
        };
        out.push(label(x + 16.0 * s, y + (field_h - px * 1.3) / 2.0, text, Face::Sans, px, false, color, w - 32.0 * s));
        out.push(Chrome::Rect { rect: Rect { x, y: y + field_h, w, h: s }, color: HAIRLINE });
        let sel = sel.min(items.len().saturating_sub(1));
        let mut rows = vec![];
        let mut ry = y + field_h + 6.0 * s;
        if items.is_empty() {
            out.push(label(x + 16.0 * s, ry + (row_h - px * 1.3) / 2.0, "Sin resultados".into(), Face::Sans, px, false, theme::MUTED, w - 32.0 * s));
        }
        for (i, item) in items.iter().enumerate() {
            let extra = if is_cleaning(item) { notes_h } else { 0.0 };
            let row = Rect { x: x + 6.0 * s, y: ry, w: w - 12.0 * s, h: row_h + extra };
            if i == sel {
                out.push(Chrome::Round { rect: row, radius: 8.0 * s, color: CARD });
            }
            let ty = ry + (row_h - px * 1.3) / 2.0;
            if item.waiting {
                let d = 7.0 * s;
                out.push(Chrome::Round { rect: Rect { x: x + 16.0 * s, y: ry + (row_h - d) / 2.0, w: d, h: d }, radius: d / 2.0, color: WARM });
            }
            // A change being started shows "creando…" or git's error instead of the project.
            let note = match (&item.target, &starting) {
                (Target::Change(c), Some((sc, err))) if c == sc => Some(err.clone().map_or(("creando…".to_string(), theme::MUTED), |e| (e, WARM))),
                (Target::Clean(_), _) if is_cleaning(item) => match &cleaning {
                    Some((_, Cleaning::Confirm)) => Some(("⏎ borra · Esc cancela".to_string(), WARM)),
                    Some((_, Cleaning::Running)) => Some(("Limpiando…".to_string(), theme::MUTED)),
                    _ => None,
                },
                _ => None,
            };
            let (right, rcolor) = note.unwrap_or((item.project.clone(), theme::MUTED));
            let pw = self.fonts.run(&right, Face::Sans, 12.0 * s, false).width.min(w * 0.5);
            out.push(label(x + 30.0 * s, ty, item.title.clone(), Face::Sans, px, i == sel, theme::FOREGROUND, w - pw - 60.0 * s));
            out.push(label(x + w - 16.0 * s - pw, ty + s, right, Face::Sans, 12.0 * s, false, rcolor, pw + s));
            if is_cleaning(item) {
                for (n, line) in notes.iter().enumerate() {
                    out.push(label(x + 30.0 * s, ry + row_h + note_h * n as f32, line.clone(), Face::Sans, note_px, false, WARM, w - 46.0 * s));
                }
            }
            rows.push(row);
            ry += row_h + extra;
        }
        if let Some(sw) = self.switcher.as_mut() {
            sw.rows = rows;
        }
        out
    }

    fn update_title(&self) {
        if !self.tabs.list.is_empty() {
            self.window.set_title(&self.tab_title(self.tabs.active));
        }
    }

    /// Everything around the terminals: sidebar, panel, pill tabs, pane cards.
    /// Also records hit-boxes for clicks.
    fn chrome(&mut self) -> Vec<Chrome> {
        let s = self.scale();
        let width = self.window.inner_size().width as f32;
        let mut out = vec![];
        self.ui_hits.clear();
        self.links.clear();
        self.sidebar_chrome(&mut out);
        self.panel_chrome(&mut out);
        if self.diff.is_some() {
            self.diff_chrome(&mut out);
        } else if self.doc.is_some() {
            self.doc_chrome(&mut out);
        } else if self.prs.is_some() {
            self.prs_chrome(&mut out);
        } else {
            self.panes_chrome(&mut out);
        }

        self.tab_hits.clear();
        let n = self.tabs.list.len() as f32;
        let room = width - self.panel_w() - self.tabs_x() - PLUS_W * s - 2.0 * PAD * s;
        let tab_w = (room / n).min(TAB_MAX_W * s).floor();
        self.tab_w = tab_w;
        let (top, h) = (6.0 * s, BAR_H * s - 10.0 * s);
        let px = 12.5 * s;
        let text_y = top + (h - px * 1.3) / 2.0;
        let mut dragged_chrome = vec![];
        self.animating = false;
        let first_x = self.tabs_x();
        let last_x = first_x + (n - 1.0).max(0.0) * tab_w;
        for i in 0..self.tabs.list.len() {
            let slot_x = first_x + i as f32 * tab_w;
            let tab_id = self.tabs.list[i].id;
            let drag = self.dragging_tab.as_ref().filter(|d| d.moving && d.index == i);
            let x = match drag {
                Some(d) => (self.mouse.x as f32 - d.grab).clamp(first_x, last_x),
                None => {
                    // Ease towards the slot; Warp-like slide when tabs swap places.
                    let cur = self.tab_x.get(&tab_id).copied().unwrap_or(slot_x);
                    let next = cur + (slot_x - cur) * 0.35;
                    if (slot_x - next).abs() < 0.5 {
                        slot_x
                    } else {
                        self.animating = true;
                        next
                    }
                }
            };
            self.tab_x.insert(tab_id, x);
            let first = out.len();
            let rect = Rect { x, y: top, w: tab_w - 4.0 * s, h };
            let slot = Rect { x: slot_x, ..rect };
            let active = i == self.tabs.active;
            let hovered = self.hovered_tab == Some(i);
            if active || drag.is_some() {
                out.push(Chrome::Round { rect, radius: 8.0 * s, color: SELECTED });
            } else if hovered {
                out.push(Chrome::Round { rect, radius: 8.0 * s, color: CARD });
            }
            let show_close = active || hovered;
            let close_w = 22.0 * s;
            let mut text_x = x + TAB_PAD * s;
            let mut max_w = rect.w - 2.0 * TAB_PAD * s - if show_close { close_w } else { 0.0 };
            // The caret's byte offset in `text`, with the IME preedit inserted there.
            let (text, caret) = match &self.renaming {
                Some((j, buf, c)) if *j == i => (format!("{}{}{}", &buf[..*c], self.preedit, &buf[*c..]), Some(c + self.preedit.len())),
                _ => (self.tab_title(i), None),
            };
            let editing = caret.is_some();
            if let Some(color) = self.tab_dot(i).filter(|_| !editing) {
                out.push(Chrome::Round { rect: Rect { x: text_x, y: top + h / 2.0 - 3.5 * s, w: 7.0 * s, h: 7.0 * s }, radius: 3.5 * s, color });
                text_x += 13.0 * s;
                max_w -= 13.0 * s;
            }
            if let Some(c) = caret {
                // Caret at the cursor (clamped to the tab), in the accent colour.
                let tw = self.fonts.run(&text[..c], Face::Sans, px, active).width.min(max_w);
                out.push(Chrome::Rect { rect: Rect { x: text_x + tw + s, y: text_y, w: 2.0 * s, h: px * 1.3 }, color: theme::ACCENT });
            }
            out.push(label(text_x, text_y, text, Face::Sans, px, active, if active { theme::FOREGROUND } else { theme::MUTED }, max_w));
            if show_close {
                let cx = x + rect.w - close_w - 4.0 * s;
                out.push(label(cx + 6.0 * s, top + (h - 14.0 * s * 1.3) / 2.0, "×".into(), Face::Sans, 14.0 * s, false, theme::MUTED, close_w));
                // Close target goes first so it wins over the tab body.
                let slot_cx = slot_x + rect.w - close_w - 4.0 * s;
                self.tab_hits.push((Rect { x: slot_cx, y: top, w: close_w, h }, TabHit::Close(i)));
            }
            self.tab_hits.push((slot, TabHit::Tab(i)));
            if drag.is_some() {
                // The dragged tab is drawn last, on top of the others.
                dragged_chrome = out.split_off(first);
            }
        }
        out.extend(dragged_chrome);
        let ids: Vec<u64> = self.tabs.list.iter().map(|t| t.id).collect();
        self.tab_x.retain(|id, _| ids.contains(id));
        let plus_x = first_x + n * tab_w;
        out.push(label(plus_x + 8.0 * s, top + (h - 16.0 * s * 1.3) / 2.0, "+".into(), Face::Sans, 16.0 * s, false, theme::MUTED, PLUS_W * s));
        self.tab_hits.push((Rect { x: plus_x, y: top, w: PLUS_W * s, h }, TabHit::New));
        out
    }

    /// Rounded cards for the active tab's panes, with a header and a focus ring when split.
    fn panes_chrome(&mut self, out: &mut Vec<Chrome>) {
        let s = self.scale();
        let (rects, _) = self.tab_layout(self.tabs.active);
        let split = rects.len() > 1;
        let focused = self.focused_id();
        for (id, r) in rects {
            if split && id == focused {
                let g = 1.5 * s;
                out.push(Chrome::Round { rect: Rect { x: r.x - g, y: r.y - g, w: r.w + 2.0 * g, h: r.h + 2.0 * g }, radius: 12.0 * s + g, color: theme::ACCENT });
            }
            out.push(Chrome::Round { rect: r, radius: 12.0 * s, color: theme::BACKGROUND });
            let px = 12.0 * s;
            let hy = r.y + (HEADER_H * s - px * 1.3) / 2.0;
            let close_w = 22.0 * s;
            let mut x = r.x + 12.0 * s;
            let mut max = r.x + r.w - close_w - 8.0 * s;
            // Paste confirmation, in the same spot as the find bar.
            if let Some((_, _, n)) = self.pending_paste.as_ref().filter(|p| p.0 == id) {
                let text = format!("Pegar {n} {} sin protección · Enter pega · Esc cancela", if *n == 1 { "línea" } else { "líneas" });
                let bw = (self.fonts.run(&text, Face::Sans, px, false).width + 16.0 * s).min(max - x);
                let (bx, by, bh) = (max - bw, r.y + 4.0 * s, HEADER_H * s - 8.0 * s);
                out.push(Chrome::Round { rect: Rect { x: bx, y: by, w: bw, h: bh }, radius: 6.0 * s, color: mix(WARM, CARD, 0.16) });
                out.push(label(bx + 8.0 * s, hy, text, Face::Sans, px, false, WARM, bw - 16.0 * s));
                max = bx - 8.0 * s;
            }
            // Find bar in the header, right-aligned, where no cells are drawn.
            if let Some(q) = self.search.as_ref().filter(|q| q.pane == id) {
                let bw = (260.0 * s).min(max - x);
                let (bx, by, bh) = (max - bw, r.y + 4.0 * s, HEADER_H * s - 8.0 * s);
                out.push(Chrome::Round { rect: Rect { x: bx, y: by, w: bw, h: bh }, radius: 6.0 * s, color: CARD });
                let (text, color) = if q.query.is_empty() && self.preedit.is_empty() {
                    ("Buscar…".to_string(), theme::MUTED)
                } else {
                    (format!("{}{}", q.query, self.preedit), theme::FOREGROUND)
                };
                let note = if q.missing { "sin resultados" } else { "" };
                let nw = if note.is_empty() { 0.0 } else { self.fonts.run(note, Face::Sans, 11.0 * s, false).width + 10.0 * s };
                out.push(label(bx + 8.0 * s, hy, text, Face::Sans, px, false, color, bw - 16.0 * s - nw));
                if !note.is_empty() {
                    out.push(label(bx + bw - nw, hy + s, note.into(), Face::Sans, 11.0 * s, false, WARM, nw));
                }
                max = bx - 8.0 * s;
            }
            let title = self.pane_label(id);
            let tw = self.fonts.run(&title, Face::Sans, px, true).width.min(max - x);
            out.push(label(x, hy, title, Face::Sans, px, true, theme::FOREGROUND, max - x));
            x += tw + 10.0 * s;
            if let Some(branch) = self.panes.get(&id).and_then(|p| p.ctx.as_ref()).and_then(|c| c.branch.clone())
                && x + 40.0 * s < max {
                    out.push(label(x, hy + s, "\u{e0a0}".into(), Face::Mono, 11.0 * s, false, theme::MUTED, 14.0 * s));
                    out.push(label(x + 14.0 * s, hy + s, branch, Face::Sans, 11.5 * s, false, theme::MUTED, max - x - 14.0 * s));
                }
            let cx = r.x + r.w - close_w - 6.0 * s;
            out.push(label(cx + 6.0 * s, r.y + (HEADER_H * s - 14.0 * s * 1.3) / 2.0, "×".into(), Face::Sans, 14.0 * s, false, theme::MUTED, close_w));
            self.ui_hits.push((Rect { x: cx, y: r.y, w: close_w, h: HEADER_H * s }, UiHit::ClosePane(id)));
        }
    }

    fn pane_at(&self, x: f32, y: f32) -> Option<PaneId> {
        self.tab_layout(self.tabs.active).0.into_iter().find(|(_, r)| r.contains(x, y)).map(|(id, _)| id)
    }

    /// The gap between panes under a point: its index in the layout, direction and rect.
    fn divider_at(&self, x: f32, y: f32) -> Option<(usize, Dir, Rect)> {
        if self.overlay() || self.usage_open || self.switcher.is_some() {
            return None;
        }
        let gaps = self.tab_layout(self.tabs.active).1;
        gaps.into_iter().enumerate().find(|(_, (_, r))| r.contains(x, y)).map(|(i, (dir, r))| (i, dir, r))
    }

    /// Grid point under the mouse inside `id` (line adjusted for scrollback).
    fn point_in(&self, id: PaneId) -> (Point, Side, usize, usize) {
        let pane = &self.panes[&id];
        let (ox, oy) = self.grid_origin(pane.rect);
        let ws = self.grid_size(pane.rect);
        let x = (self.mouse.x as f32 - ox) / self.fonts.cell_w;
        let y = (self.mouse.y as f32 - oy) / self.fonts.cell_h;
        let col = (x.max(0.0) as usize).min(ws.num_cols as usize - 1);
        let line = (y.max(0.0) as usize).min(ws.num_lines as usize - 1);
        let side = if x.fract() < 0.5 { Side::Left } else { Side::Right };
        let offset = pane.session.term.lock().grid().display_offset() as i32;
        (Point::new(Line(line as i32 - offset), Column(col)), side, col, line)
    }

    /// Hand cursor over panel links, and over terminal URLs while Cmd is held; resize arrows
    /// over the gap between panes.
    fn update_pointer(&mut self) {
        let (x, y) = (self.mouse.x as f32, self.mouse.y as f32);
        let cmd_pane = (self.mods.super_key() && !self.overlay() && !self.usage_open).then(|| self.pane_at(x, y)).flatten();
        let url = cmd_pane.is_some_and(|id| self.url_at(id).is_some());
        let image = if url { None } else { cmd_pane.and_then(|id| self.file_at(id, links::image_path_at)) };
        let doc = !url && image.is_none() && cmd_pane.is_some_and(|id| self.file_at(id, links::md_path_at).is_some() || self.any_file_at(id).is_some_and(|(p, _)| !links::is_image(&p)));
        let over_link = url || image.is_some() || doc || self.ui_hits.iter().any(|(r, h)| matches!(h, UiHit::Link(_) | UiHit::ClaudeMessage | UiHit::Compact(_) | UiHit::SendCi(_) | UiHit::OpenPrs | UiHit::PrsTab(_) | UiHit::PrsRow(_) | UiHit::PrsRange(_)) && r.contains(x, y));
        self.hover_image(image);
        let divider = self.dragging_divider.as_ref().map(|d| d.dir).or_else(|| self.divider_at(x, y).map(|d| d.1));
        let icon = match divider {
            Some(Dir::Right) => CursorIcon::ColResize,
            Some(Dir::Down) => CursorIcon::RowResize,
            None if over_link => CursorIcon::Pointer,
            None => CursorIcon::Default,
        };
        if icon != self.pointer {
            self.pointer = icon;
            self.window.set_cursor(icon);
        }
    }

    /// Cmd+F: open the find bar on the focused pane, or close it (clearing the match).
    fn toggle_search(&mut self) {
        match self.search.take() {
            Some(s) => {
                if let Some(p) = self.panes.get(&s.pane) {
                    p.session.term.lock().selection = None;
                }
            }
            None if !self.overlay() && !self.usage_open => self.search = Some(search::Search::new(self.focused_id())),
            None => {}
        }
        self.window.request_redraw();
    }

    fn search_step(&mut self, dir: Direction, again: bool) {
        let Some(s) = self.search.as_mut() else { return };
        let Some(pane) = self.panes.get(&s.pane) else {
            self.search = None;
            return;
        };
        search::step(&mut pane.session.term.lock(), s, dir, again);
        self.window.request_redraw();
    }

    /// Show, keep or drop the image preview for the path now under the mouse.
    fn hover_image(&mut self, path: Option<PathBuf>) {
        if self.preview.as_ref().map(|p| &p.path) == path.as_ref() {
            return;
        }
        let had_image = self.preview.as_ref().is_some_and(|p| p.size.is_some());
        self.renderer.set_preview(None);
        self.preview = path.map(|path| {
            let max = (PREVIEW_MAX * self.scale()) as u32;
            let proxy = self.proxy.clone();
            let p = path.clone();
            std::thread::spawn(move || {
                // Skip huge files: decoding them would cost seconds and hundreds of MB.
                let img = std::fs::metadata(&p).ok().filter(|m| m.len() <= 64 << 20).and_then(|_| image::open(&p).ok()).map(|i| {
                    let i = if i.width() <= max && i.height() <= max { i } else { i.thumbnail(max, max) };
                    let i = i.to_rgba8();
                    (i.width(), i.height(), i.into_raw())
                });
                let _ = proxy.send_event(UserEvent::Preview(p, img));
            });
            Preview { path, anchor: (self.mouse.x as f32, self.mouse.y as f32), size: None }
        });
        if had_image {
            self.window.request_redraw();
        }
    }

    /// Where the preview is drawn: below-right of where the hover started, kept inside the window.
    fn preview_rect(&self) -> Option<Rect> {
        let p = self.preview.as_ref()?;
        let (w, h) = p.size.map(|(w, h)| (w as f32, h as f32))?;
        let size = self.window.inner_size();
        let (sw, sh, gap) = (size.width as f32, size.height as f32, 16.0 * self.scale());
        let x = if p.anchor.0 + gap + w + gap <= sw { p.anchor.0 + gap } else { (p.anchor.0 - gap - w).max(gap) };
        let y = (p.anchor.1 + gap).min(sh - h - gap).max(gap);
        Some(Rect { x, y, w, h })
    }

    /// An existing file named under the mouse in pane `id` (as `find` picks it
    /// from the line), resolved against `~` or the shell's working directory.
    fn file_at(&self, id: PaneId, find: fn(&str, usize) -> Option<String>) -> Option<PathBuf> {
        let (text, col) = self.line_at(id)?;
        self.resolve_file(id, find(&text, col)?)
    }

    /// Any existing file named under the mouse, with the `:line` that followed it.
    fn any_file_at(&self, id: PaneId) -> Option<(PathBuf, Option<u32>)> {
        let (text, col) = self.line_at(id)?;
        let (raw, line) = links::any_path_at(&text, col)?;
        Some((self.resolve_file(id, raw)?, line))
    }

    /// `raw` as typed in pane `id` (relative, `~/` or absolute), if it is a regular file.
    fn resolve_file(&self, id: PaneId, raw: String) -> Option<PathBuf> {
        let path = match raw.strip_prefix("~/") {
            Some(rest) => PathBuf::from(std::env::var_os("HOME")?).join(rest),
            None => PathBuf::from(raw),
        };
        let path = if path.is_absolute() { path } else { self.panes.get(&id)?.session.cwd()?.join(path) };
        path.is_file().then_some(path)
    }

    /// The web URL under the mouse in pane `id`: an OSC 8 hyperlink, or one
    /// found in the text of the (soft-wrapped) line.
    fn url_at(&self, id: PaneId) -> Option<String> {
        let (point, ..) = self.point_in(id);
        if let Some(h) = self.panes.get(&id)?.session.term.lock().grid()[point].hyperlink() {
            return links::is_web(h.uri()).then(|| h.uri().to_string());
        }
        let (text, col) = self.line_at(id)?;
        links::url_at(&text, col)
    }

    /// Text of the (soft-wrapped) line under the mouse in pane `id`, and the
    /// char index of the mouse column in it.
    fn line_at(&self, id: PaneId) -> Option<(String, usize)> {
        use alacritty_terminal::grid::Dimensions;
        use alacritty_terminal::term::cell::Flags;
        let (point, ..) = self.point_in(id);
        let term = self.panes.get(&id)?.session.term.lock();
        let grid = term.grid();
        let last = Column(term.columns() - 1);
        let wraps = |l: i32| grid[Line(l)][last].flags.contains(Flags::WRAPLINE);
        let (mut top, mut bottom) = (point.line.0, point.line.0);
        while top > term.topmost_line().0 && wraps(top - 1) {
            top -= 1;
        }
        while bottom < term.bottommost_line().0 && wraps(bottom) {
            bottom += 1;
        }
        let (mut text, mut col) = (String::new(), None);
        for l in top..=bottom {
            for c in 0..term.columns() {
                let p = Point::new(Line(l), Column(c));
                if grid[p].flags.contains(Flags::WIDE_CHAR_SPACER) {
                    continue;
                }
                if p == point {
                    col = Some(text.chars().count());
                }
                text.push(grid[p].c);
            }
        }
        Some((text, col?))
    }

    fn reset_blink(&mut self) {
        self.cursor_on = true;
        self.next_blink = Instant::now() + BLINK;
    }

    fn mouse_report(&self, id: PaneId, button: u8, pressed: bool, motion: bool) {
        let (_, _, col, line) = self.point_in(id);
        let session = &self.panes[&id].session;
        let mode = *session.term.lock().mode();
        let mut code = button + if motion { 32 } else { 0 };
        if self.mods.shift_key() {
            code += 4;
        }
        if self.mods.alt_key() {
            code += 8;
        }
        if self.mods.control_key() {
            code += 16;
        }
        let bytes = if mode.contains(TermMode::SGR_MOUSE) {
            format!("\x1b[<{code};{};{}{}", col + 1, line + 1, if pressed { 'M' } else { 'm' }).into_bytes()
        } else {
            let code = if pressed { code } else { 3 + (code & !3) };
            vec![0x1b, b'[', b'M', 32 + code, 32 + (col as u8).saturating_add(1), 32 + (line as u8).saturating_add(1)]
        };
        session.write(bytes);
    }

    fn mouse_mode(&self, id: PaneId) -> bool {
        !self.mods.shift_key() && self.panes[&id].session.term.lock().mode().intersects(TermMode::MOUSE_MODE)
    }

    fn copy(&mut self) {
        let text = self.focused().session.term.lock().selection_to_string();
        if let (Some(text), Some(cb)) = (text, self.clipboard.as_mut()) {
            let _ = cb.set_text(text);
        }
    }

    fn paste(&mut self) {
        let Some(cb) = self.clipboard.as_mut() else { return };
        let text = cb.get_text().ok();
        if let Some(text) = text {
            self.paste_text(&text);
        } else if cb.get_image().is_ok() {
            // Image-only clipboard (a screenshot): Ctrl+V makes Claude Code attach it.
            self.panes[&self.focused_id()].session.write(vec![0x16]);
        }
    }

    fn paste_text(&mut self, text: &str) {
        let id = self.focused_id();
        let bracketed = self.panes[&id].session.term.lock().mode().contains(TermMode::BRACKETED_PASTE);
        if let Some(lines) = input::unprotected_lines(text, bracketed) {
            // Each line break would run a command at once: ask first.
            self.pending_paste = Some((id, text.to_string(), lines));
            self.window.request_redraw();
            return;
        }
        self.send_paste(id, text, bracketed);
    }

    fn send_paste(&mut self, id: PaneId, text: &str, bracketed: bool) {
        let Some(pane) = self.panes.get(&id) else { return };
        let session = &pane.session;
        let bytes = if bracketed {
            // Strip any end marker inside the text so it cannot break out of the paste.
            format!("\x1b[200~{}\x1b[201~", text.replace("\x1b[201~", ""))
        } else {
            text.replace("\r\n", "\r").replace('\n', "\r")
        };
        session.write(bytes.into_bytes());
        session.term.lock().scroll_display(Scroll::Bottom);
    }

    fn scroll(&mut self, id: PaneId, lines: i32) {
        if lines == 0 {
            return;
        }
        let session = &self.panes[&id].session;
        let mode = *session.term.lock().mode();
        if mode.intersects(TermMode::MOUSE_MODE) && !self.mods.shift_key() && self.over_prompt_box(id, lines > 0) {
            // Claude Code's long prompt scrolls only with arrows; the wheel would scroll the chat.
            let key = if lines > 0 { "A" } else { "B" };
            let prefix = if mode.contains(TermMode::APP_CURSOR) { "\x1bO" } else { "\x1b[" };
            session.write(format!("{prefix}{key}").repeat(lines.unsigned_abs().min(10) as usize).into_bytes());
        } else if mode.intersects(TermMode::MOUSE_MODE) && !self.mods.shift_key() {
            let button = if lines > 0 { 64 } else { 65 };
            for _ in 0..lines.unsigned_abs().min(10) {
                self.mouse_report(id, button, true, false);
            }
        } else if mode.contains(TermMode::ALT_SCREEN | TermMode::ALTERNATE_SCROLL) {
            let key = if lines > 0 { "A" } else { "B" };
            let prefix = if mode.contains(TermMode::APP_CURSOR) { "\x1bO" } else { "\x1b[" };
            session.write(format!("{prefix}{key}").repeat(lines.unsigned_abs() as usize).into_bytes());
        } else {
            session.term.lock().scroll_display(Scroll::Delta(lines));
            self.window.request_redraw();
        }
    }

    /// The mouse is over Claude Code's prompt box and it has hidden text that way.
    fn over_prompt_box(&self, id: PaneId, up: bool) -> bool {
        use alacritty_terminal::grid::Dimensions;
        let (.., line) = self.point_in(id);
        let term = self.panes[&id].session.term.lock();
        let offset = term.grid().display_offset() as i32;
        let rows: Vec<String> = (0..term.screen_lines() as i32)
            .map(|l| term.grid()[Line(l - offset)].into_iter().map(|c| c.c).collect())
            .collect();
        input::prompt_box_scrolls(&rows, line, up)
    }

    fn set_font_size(&mut self, points: f32) {
        self.font_points = points.clamp(6.0, 72.0);
        self.fonts.set_size(self.font_points, self.scale());
        self.renderer.clear_glyphs();
        for p in self.panes.values_mut() {
            p.rect = Rect::default(); // force a PTY resize: the cell size changed
        }
        self.relayout();
    }

    fn focus(&mut self, id: PaneId) {
        if self.focused_id() != id {
            self.tabs.active_mut().focused = id;
            self.reset_blink();
            self.update_title();
            self.window.request_redraw();
        }
    }

    /// Cmd shortcuts. Returns true when the key was consumed.
    fn shortcut(&mut self, key: &Key, plain: &Key, physical: PhysicalKey, event_loop: &ActiveEventLoop) -> bool {
        let m = self.mods;
        if m.control_key() && !m.super_key() && *key == Key::Named(NamedKey::Tab) {
            self.tabs.cycle(!m.shift_key());
            self.after_tab_change();
            return true;
        }
        if !m.super_key() {
            return false;
        }
        if m.shift_key() && !m.alt_key() {
            let a = self.tabs.active;
            let to = match key {
                Key::Named(NamedKey::ArrowLeft) => a.checked_sub(1),
                Key::Named(NamedKey::ArrowRight) => Some(a + 1),
                _ => None,
            };
            if let Some(to) = to {
                self.tabs.move_tab(a, to);
                self.window.request_redraw();
                return true;
            }
        }
        if m.alt_key() {
            let arrow = match key {
                Key::Named(NamedKey::ArrowLeft) => Arrow::Left,
                Key::Named(NamedKey::ArrowRight) => Arrow::Right,
                Key::Named(NamedKey::ArrowUp) => Arrow::Up,
                Key::Named(NamedKey::ArrowDown) => Arrow::Down,
                _ => return false,
            };
            let (rects, _) = self.tab_layout(self.tabs.active);
            if let Some(id) = layout::neighbour(&rects, self.focused_id(), arrow) {
                self.focus(id);
            }
            return true;
        }
        match physical {
            PhysicalKey::Code(KeyCode::BracketLeft) if m.shift_key() => {
                self.tabs.cycle(false);
                self.after_tab_change();
                return true;
            }
            PhysicalKey::Code(KeyCode::BracketRight) if m.shift_key() => {
                self.tabs.cycle(true);
                self.after_tab_change();
                return true;
            }
            _ => {}
        }
        if let Some(a) = key_action(plain, m) {
            self.act(a, event_loop);
            return true;
        }
        let Key::Character(c) = plain else { return false };
        match c.as_str() {
            d @ ("1" | "2" | "3" | "4" | "5" | "6" | "7" | "8") => {
                self.tabs.select(d.parse::<usize>().unwrap() - 1);
                self.after_tab_change();
            }
            "9" => {
                self.tabs.select(self.tabs.list.len() - 1);
                self.after_tab_change();
            }
            _ => return false,
        }
        true
    }

    /// Run a menu action, respecting what the UI is showing: the menu's key
    /// equivalents reach AppKit before winit, so this gate replaces the one the
    /// keyboard handler used to have per mode.
    fn act(&mut self, action: Action, event_loop: &ActiveEventLoop) {
        use Action::*;
        match action {
            Quit => return event_loop.exit(),
            Settings | HelpShortcuts | HelpRepo | HelpIssue => {}
            _ if self.usage_open => {
                if action == Usage {
                    self.toggle_usage();
                }
                return;
            }
            _ if self.renaming.is_some() || self.pending_paste.is_some() => return,
            _ if self.switcher.is_some() => {
                match action {
                    Switcher => self.switcher = None,
                    Paste => {
                        let text = self.clipboard.as_mut().and_then(|cb| cb.get_text().ok()).unwrap_or_default();
                        if let Some(sw) = self.switcher.as_mut() {
                            sw.query.push_str(text.lines().next().unwrap_or(""));
                            sw.sel = 0;
                        }
                    }
                    _ => {}
                }
                self.window.request_redraw();
                return;
            }
            _ if self.search.is_some() => {
                match action {
                    Find => self.toggle_search(),
                    Paste => {
                        let text = self.clipboard.as_mut().and_then(|cb| cb.get_text().ok()).unwrap_or_default();
                        if let Some(s) = self.search.as_mut() {
                            s.query.push_str(text.lines().next().unwrap_or(""));
                        }
                        self.search_step(Direction::Left, false);
                    }
                    _ => {}
                }
                return;
            }
            // Pasting into a shell hidden behind the diff, file or PR view.
            Paste if self.overlay() => return,
            _ => {}
        }
        match action {
            Copy => self.copy(),
            Paste => self.paste(),
            NewTab => self.new_tab(),
            ClosePane => {
                if self.close_pane(self.focused_id()) {
                    event_loop.exit();
                }
            }
            SplitRight => self.split(Dir::Right),
            SplitDown => self.split(Dir::Down),
            Find => self.toggle_search(),
            Switcher => self.toggle_switcher(),
            JumpWaiting => self.jump_waiting(),
            Rename => self.start_rename(self.tabs.active),
            Sidebar => {
                self.sidebar = !self.sidebar;
                self.relayout();
            }
            Panel => {
                self.panel = !self.panel;
                self.relayout();
            }
            Usage => self.toggle_usage(),
            Diff => self.toggle_diff(),
            Prs => self.toggle_prs(),
            FontBigger => self.set_font_size(self.font_points + 1.0),
            FontSmaller => self.set_font_size(self.font_points - 1.0),
            FontReset => self.set_font_size(self.config.font.size),
            Settings => {
                let Some(p) = config::path() else { return };
                // shortcut: a missing config opens the folder; bundle.sh --install creates the file.
                let mut open = std::process::Command::new("open");
                if p.exists() { open.arg("-t").arg(&p) } else { open.arg(p.parent().unwrap_or(&p)) };
                let _ = open.spawn();
            }
            HelpShortcuts => links::open(concat!(env!("CARGO_PKG_REPOSITORY"), "#atajos")),
            HelpRepo => links::open(env!("CARGO_PKG_REPOSITORY")),
            HelpIssue => links::open(concat!(env!("CARGO_PKG_REPOSITORY"), "/issues/new")),
            Quit => {}
        }
    }

    fn start_rename(&mut self, i: usize) {
        self.commit_rename();
        self.tabs.select(i);
        let current = self.tabs.list[i].name.clone().unwrap_or_else(|| self.tab_title(i));
        let end = current.len();
        self.renaming = Some((i, current, end));
        self.window.request_redraw();
    }

    /// Save the edited name; an empty name goes back to the automatic title.
    fn commit_rename(&mut self) {
        if let Some((i, name, _)) = self.renaming.take() {
            if let Some(tab) = self.tabs.list.get_mut(i) {
                let name = name.trim();
                tab.name = (!name.is_empty()).then(|| name.to_string());
            }
            self.update_title();
            self.window.request_redraw();
        }
    }

    /// Window structure for the session file; directories only when `with_cwd`
    /// (reading them is a syscall per pane).
    fn snapshot(&self, with_cwd: bool) -> session_file::Saved {
        let cwd = |id: PaneId| if with_cwd { self.panes.get(&id).and_then(|p| p.session.cwd()) } else { None };
        let claude = |id: PaneId| self.panes.get(&id).and_then(|p| p.conversation.clone());
        session_file::Saved { cell: Some([self.fonts.cell_w, self.fonts.cell_h]), limits: self.limits.clone(), window: self.frame, ..session_file::capture(&self.tabs, cwd, claude, self.sidebar, self.panel) }
    }

    fn update_frame(&mut self) {
        if self.window.fullscreen().is_none()
            && let Ok(at) = self.window.outer_position()
        {
            let scale = self.window.scale_factor();
            let (at, size) = (at.to_logical::<f64>(scale), self.window.inner_size().to_logical::<f64>(scale));
            self.frame = Some(session_file::Frame { x: at.x, y: at.y, w: size.width, h: size.height });
        }
    }

    fn save_session(&self) {
        let Some(path) = session_file::path() else { return };
        if let Err(e) = session_file::store(&path, &self.snapshot(true)) {
            eprintln!("cardumen: cannot save session to {}: {e}", path.display());
        }
    }

    /// Rebuild the saved tabs, one new shell per pane. False when there was
    /// nothing usable to restore.
    fn restore_session(&mut self, saved: session_file::Saved, tabs: Tabs, panes: Vec<session_file::RestoredPane>) -> bool {
        if tabs.list.is_empty() {
            return false;
        }
        // Flags first: pane grids are sized from the final content rect.
        self.sidebar = saved.sidebar;
        self.panel = saved.panel;
        let active_id = tabs.active().id;
        self.tabs = tabs;
        let mut banner = true;
        for (id, cwd, conversation) in panes {
            // spawn_pane lays out the active tab, so visit each pane's tab.
            let Some(t) = self.tabs.list.iter().position(|t| t.root.contains(id)) else { continue };
            self.tabs.active = t;
            if self.spawn_pane(id, banner, cwd) {
                banner = false;
                // Typed without Enter: the user decides which ones to resume.
                if let Some(command) = conversation.as_ref().and_then(|c| c.resume_command()) {
                    self.startup.push((id, command, Instant::now() + Duration::from_secs(5)));
                }
                if let Some(p) = self.panes.get_mut(&id) {
                    p.conversation = conversation;
                }
            } else {
                self.tabs.remove_pane(id);
            }
        }
        if self.tabs.list.is_empty() {
            return false;
        }
        let active = self.tabs.list.iter().position(|t| t.id == active_id);
        self.tabs.active = active.unwrap_or(self.tabs.active).min(self.tabs.list.len() - 1);
        self.relayout();
        true
    }

    fn after_tab_change(&mut self) {
        self.reset_blink();
        self.update_title();
        self.window.request_redraw();
    }
}

/// Cmd+<key> as a menu action; None for keys that stay keyboard-only.
fn key_action(plain: &Key, mods: ModifiersState) -> Option<Action> {
    use Action::*;
    if !mods.super_key() || mods.alt_key() || mods.control_key() {
        return None;
    }
    let Key::Character(c) = plain else { return None };
    let shift = mods.shift_key();
    Some(match c.to_lowercase().as_str() {
        "c" => Copy,
        "v" => Paste,
        "q" => Quit,
        "t" => NewTab,
        "w" => ClosePane,
        "d" if shift => SplitDown,
        "d" => SplitRight,
        "f" => Find,
        "p" => Switcher,
        "j" => JumpWaiting,
        "r" if shift => Rename,
        "b" => Sidebar,
        "i" => Panel,
        "u" => Usage,
        "g" => Diff,
        "e" => Prs,
        "=" | "+" => FontBigger,
        "-" => FontSmaller,
        "0" => FontReset,
        "," => Settings,
        _ => return None,
    })
}

impl ApplicationHandler<UserEvent> for App {
    fn resumed(&mut self, event_loop: &ActiveEventLoop) {
        if self.state.is_some() {
            return;
        }
        let saved = session_file::path().and_then(|p| session_file::load(&p));
        let screens: Vec<_> = event_loop
            .available_monitors()
            .map(|m| {
                let (at, size) = (m.position().to_logical(m.scale_factor()), m.size().to_logical(m.scale_factor()));
                session_file::Frame { x: at.x, y: at.y, w: size.width, h: size.height }
            })
            .collect();
        let frame = saved.as_ref().and_then(|s| s.window?.fit(&screens));
        let size = frame.map_or(LogicalSize::new(1320.0, 820.0), |f| LogicalSize::new(f.w, f.h));
        let mut attrs = Window::default_attributes()
            .with_title("cardumen")
            .with_inner_size(size)
            .with_titlebar_transparent(true)
            .with_fullsize_content_view(true)
            .with_title_hidden(true)
            .with_option_as_alt(match self.config.meta_option {
                config::MetaOption::None => OptionAsAlt::None,
                config::MetaOption::Left => OptionAsAlt::OnlyLeft,
                config::MetaOption::Right => OptionAsAlt::OnlyRight,
            });
        if let Some(f) = frame {
            attrs = attrs.with_position(LogicalPosition::new(f.x, f.y));
        }
        let window = Arc::new(event_loop.create_window(attrs).expect("create window"));
        self.menu = Some(menu::install());
        // Without IME, macOS dead keys (´ + e) never compose into é.
        window.set_ime_allowed(true);
        // Shells first: their dotfiles take longer than loading fonts and the GPU, so
        // both run at once. Needs the cell size the last run saved; a first run or a
        // font change spawns after fonts, in restore_session.
        let scale = window.scale_factor() as f32;
        let home = std::env::var_os("HOME").map(PathBuf::from);
        let mut next_id = 0;
        let restored = saved.map(|saved| {
            let (tabs, panes) = session_file::rebuild(&saved, &mut next_id, home.as_deref());
            (saved, tabs, panes)
        });
        let mut prespawned = HashMap::new();
        if let Some((saved, tabs, panes)) = &restored
            && let Some([cw, ch]) = saved.cell {
                let content = content_rect(window.inner_size(), scale, saved.sidebar, saved.panel);
                let rects: HashMap<PaneId, Rect> = tabs
                    .list
                    .iter()
                    .flat_map(|t| {
                        let (mut panes, mut dividers) = (vec![], vec![]);
                        t.root.layout(content, DIVIDER * scale, &mut panes, &mut dividers);
                        panes
                    })
                    .collect();
                let mut banner = self.config.welcome;
                for (id, cwd, _) in panes {
                    let Some(&rect) = rects.get(id) else { continue };
                    let size = grid_size(rect, scale, cw, ch);
                    let text = banner.then(|| banner_text(&window, &self.config, &self.config.font.family, self.config.font.size, size.num_cols));
                    match Session::spawn(size, self.config.scrollback, Listener(self.proxy.clone(), *id), text, cwd.clone(), pane_env(&self.socket, *id)) {
                        Ok(session) => {
                            banner = false;
                            prespawned.insert(*id, session);
                        }
                        Err(e) => eprintln!("cardumen: cannot start shell: {e}"),
                    }
                }
            }
        let fonts = Fonts::new(&self.config.font.family, self.config.font.size, scale);
        let renderer = Renderer::new(window.clone());
        let mut st = State {
            window,
            renderer,
            fonts,
            config: self.config.clone(),
            proxy: self.proxy.clone(),
            clipboard: arboard::Clipboard::new().ok(),
            font_points: self.config.font.size,
            panes: HashMap::new(),
            tabs: Tabs::default(),
            next_id,
            tab_hits: vec![],
            mods: ModifiersState::empty(),
            window_focused: true,
            cursor_on: true,
            next_blink: Instant::now() + BLINK,
            mouse: PhysicalPosition::new(0.0, 0.0),
            selecting: None,
            last_click: None,
            scroll_px: 0.0,
            pressed_button: None,
            renaming: None,
            preedit: String::new(),
            last_tab_click: None,
            last_title_click: None,
            dragging_tab: None,
            dragging_divider: None,
            tab_x: HashMap::new(),
            animating: false,
            occluded: false,
            hovered_tab: None,
            tab_w: 0.0,
            socket: self.socket.clone(),
            sidebar: true,
            sidebar_hits: vec![],
            next_tick: Instant::now(),
            panel: true,
            panel_changes: false,
            panel_scroll: 0.0,
            panel_max: 0.0,
            panel_view: (0, false),
            usage_open: false,
            usage_range: usage::Range::Days(30),
            usage: None,
            usage_loading: false,
            footer_hover: false,
            ui_hits: vec![],
            links: vec![],
            panel_text: None,
            prs: None,
            pushes: HashMap::new(),
            last_push: None,
            limits: restored.as_ref().map(|(saved, ..)| saved.limits.clone()).unwrap_or_default(),
            pushed: HashSet::new(),
            remote_at: None,
            comments: HashMap::new(),
            prs_cache: None,
            prs_range: prs::Range::default(),
            pointer: CursorIcon::Default,
            preview: None,
            meta_alt: false,
            search: None,
            pending_paste: None,
            switcher: None,
            popup: None,
            popup_dismissed: None,
            startup: vec![],
            badge: 0,
            diff: None,
            doc: None,
            ctx_tx: {
                let proxy = self.proxy.clone();
                context::spawn(move |u| proxy.send_event(UserEvent::Context(u)).is_ok(), session::cwd_of)
            },
            saved_shape: None,
            frame: None,
            prespawned,
            visible_sent: vec![],
            save_at: None,
        };
        if !restored.is_some_and(|(saved, tabs, panes)| st.restore_session(saved, tabs, panes)) {
            st.new_tab();
        }
        if st.tabs.list.is_empty() {
            event_loop.exit();
            return;
        }
        self.state = Some(st);
    }

    fn user_event(&mut self, event_loop: &ActiveEventLoop, event: UserEvent) {
        // The last tab just closed and the app is quitting: events still queued
        // (a redraw, a mouse move) must not look up the active tab.
        let Some(st) = self.state.as_mut().filter(|st| !st.tabs.list.is_empty()) else { return };
        let (id, event) = match event {
            UserEvent::Term(id, event) => (id, event),
            UserEvent::Worktree(change, result) => {
                let mine = st.switcher.as_ref().is_some_and(|sw| sw.starting.as_ref().is_some_and(|(c, _)| *c == change));
                match result {
                    Ok(dir) => {
                        if mine {
                            st.switcher = None;
                        }
                        st.open_tab_running(dir, change, Some("claude"));
                    }
                    Err(e) => {
                        if let Some(sw) = st.switcher.as_mut().filter(|_| mine) {
                            sw.starting = Some((change, Some(e)));
                        }
                        st.window.request_redraw();
                    }
                }
                return;
            }
            UserEvent::Merged(repo, merged) => {
                if let Some(sw) = st.switcher.as_mut().filter(|sw| sw.repo.as_ref() == Some(&repo)) {
                    sw.merged = merged;
                    st.window.request_redraw();
                }
                return;
            }
            UserEvent::Cleaned(branch, result) => {
                if let Some(sw) = st.switcher.as_mut().filter(|sw| sw.cleaning.as_ref().is_some_and(|(b, _)| *b == branch)) {
                    sw.cleaning = result.err().map(|e| (branch.clone(), Cleaning::Failed(e)));
                    if sw.cleaning.is_none() {
                        sw.merged.retain(|m| m.branch != branch);
                    }
                    st.window.request_redraw();
                }
                return;
            }
            UserEvent::Preview(path, img) => {
                if let (Some(p), Some((w, h, rgba))) = (st.preview.as_mut().filter(|p| p.path == path), img) {
                    p.size = Some((w, h));
                    st.renderer.set_preview(Some((w, h, &rgba)));
                    st.window.request_redraw();
                }
                return;
            }
            UserEvent::Usage(range, summary) => {
                if range == st.usage_range {
                    st.usage = Some(summary);
                    st.usage_loading = false;
                    st.window.request_redraw();
                }
                return;
            }
            UserEvent::Diff(repo, d) => {
                st.diff_loaded(repo, d);
                return;
            }
            UserEvent::Prs(dir, range, dash) => {
                st.prs_loaded(dir, range, *dash);
                return;
            }
            UserEvent::PrDetailDue(url) => {
                st.prs_fetch_detail(url);
                return;
            }
            UserEvent::PrDetail(url, detail) => {
                if let Some(v) = st.prs.as_mut() {
                    if v.loading_detail.as_ref() == Some(&url) {
                        v.loading_detail = None;
                    }
                    v.details.insert(url, detail);
                    st.window.request_redraw();
                }
                return;
            }
            UserEvent::NotifyDue(id, since) => {
                // Still in the same waiting/done state, and nobody is looking at Cardumen.
                if st.panes.get(&id).and_then(|p| p.agent).is_none_or(|c| c.since != since) {
                    notify::log(&format!("panel {id:?}: ya cambió de estado, sin aviso"));
                    return;
                }
                if !notify::enabled(&st.config.notify) {
                    return;
                }
                if !st.away() {
                    notify::log(&format!("panel {id:?}: Cardumen tiene el foco y estás ahí, sin aviso"));
                    return;
                }
                st.push_now(id);
                return;
            }
            UserEvent::NotifySent(pane, since, message) => {
                st.pushes.insert(message, (pane, since));
                st.last_push = Some(message);
                // Only recent pushes can be answered.
                if st.pushes.len() > 50 {
                    let oldest = *st.pushes.keys().min().unwrap_or(&message);
                    st.pushes.remove(&oldest);
                }
                return;
            }
            UserEvent::NotifyReply(reply) => {
                st.remote_reply(reply);
                return;
            }
            UserEvent::Menu(id) => {
                if let Some(a) = Action::from_id(&id) {
                    st.act(a, event_loop);
                }
                return;
            }
            UserEvent::CiPrompt(id, prompt) => {
                // Claude may have asked for something while the log was on its way.
                let prompt = st.ci_blocked(id).map_or(prompt, Err);
                let Some(pane) = st.panes.get_mut(&id) else { return };
                pane.ci_fetching = false;
                match prompt {
                    Ok(text) => st.type_prompt(id, &text),
                    Err(e) => pane.ci_notice = Some(e),
                }
                st.window.request_redraw();
                return;
            }
            UserEvent::RemoteType(pane, text) => {
                st.type_prompt(pane, &text);
                return;
            }
            UserEvent::PrCheckout(branch, result) => {
                match result {
                    Ok(dir) => {
                        st.prs = None;
                        st.open_tab_running(dir, branch, None);
                    }
                    Err(e) => {
                        if let Some(v) = st.prs.as_mut() {
                            v.notice = Some((e, true));
                        }
                        st.window.request_redraw();
                    }
                }
                return;
            }
            UserEvent::Context(update) => {
                match update {
                    context::Update::Context(id, ctx) => {
                        let looking = st.window_focused && st.focused_id() == id;
                        if let Some(p) = st.panes.get_mut(&id) {
                            // An idle session goes back to unread; a working one gets its own when it ends.
                            let turned_red = ctx.as_deref().is_some_and(|c| context::ci_turned_red(&mut p.ci, c));
                            if turned_red && !looking && p.agent.is_some_and(|c| c.phase == status::Phase::Done) {
                                p.seen = false;
                            }
                            p.ci_notice = None;
                            p.ctx = ctx;
                        }
                    }
                    context::Update::Transcript(id, t) => {
                        if let Some(p) = st.panes.get_mut(&id) {
                            p.last_message = t.text.or(p.last_message.take());
                            p.model = t.model.or(p.model.take());
                            p.context_tokens = t.context.or(p.context_tokens);
                            p.generated = t.generated.or(p.generated);
                            p.window = t.window.or(p.window);
                        }
                        st.merge_limits(t.limits);
                    }
                }
                st.window.request_redraw();
                return;
            }
            UserEvent::Limits(new) => {
                st.merge_limits(new);
                return;
            }
            UserEvent::Status(id, phase, hook) => {
                let looking = st.window_focused && st.focused_id() == id;
                let Some(pane) = st.panes.get_mut(&id) else { return };
                match phase {
                    Some(status::Phase::Waiting) => {
                        pane.ask = hook.ask.clone();
                        pane.about = hook.about.clone();
                    }
                    _ => {
                        pane.ask = None;
                        pane.about = None;
                    }
                }
                if !hook.subagent {
                    pane.window = hook.window.or(pane.window);
                    pane.conversation = session_file::Conversation::follow(pane.conversation.take(), hook.agent, hook.transcript.clone(), hook.bypass);
                }
                if phase.is_none() {
                    pane.conversation = None;
                    // The session ended (also on /clear): its numbers are not the next one's.
                    (pane.window, pane.context_tokens, pane.generated) = (None, None, None);
                } else if let Some(path) = hook.transcript.clone().filter(|_| !hook.subagent || hook.agent == agent::Agent::Claude) {
                    // A Codex subagent has its own transcript; Claude's hooks give the session's.
                    let _ = st.ctx_tx.send(context::Request::Transcript(id, hook.agent, path));
                }
                if matches!(phase, Some(status::Phase::Done | status::Phase::Waiting)) {
                    let _ = st.ctx_tx.send(context::Request::Refresh(id));
                }
                let prev = pane.agent.map(|c| c.phase);
                // SessionStart only fills in a missing state: after a compaction mid-turn it stays working.
                let phase = if hook.start && prev.is_some() { prev } else { phase };
                if prev != phase {
                    let since = Instant::now();
                    pane.agent = phase.map(|phase| status::State { agent: hook.agent, phase, since });
                    let notify = &st.config.notify;
                    let wanted = match phase {
                        Some(status::Phase::Waiting) => true,
                        Some(status::Phase::Done) => notify.done,
                        _ => false,
                    };
                    // A session that only started ended no turn: nothing to read or push.
                    if wanted && !hook.start && notify::enabled(notify) {
                        notify::log(&format!("panel {id:?}: {phase:?}, aviso en {} s si sigue igual", notify.after));
                        // Answering from the phone: no delay for a while.
                        let talking = st.remote_at.is_some_and(|t| t.elapsed() < notify::CONVERSATION);
                        let after = if talking { Duration::ZERO } else { Duration::from_secs(notify.after) };
                        let proxy = st.proxy.clone();
                        let _ = std::thread::Builder::new().name("notify-due".into()).spawn(move || {
                            std::thread::sleep(after);
                            let _ = proxy.send_event(UserEvent::NotifyDue(id, since));
                        });
                    }
                    pane.seen = looking || hook.start || !matches!(phase, Some(status::Phase::Waiting | status::Phase::Done));
                    if phase == Some(status::Phase::Waiting) && !st.window_focused {
                        st.window.request_user_attention(Some(winit::window::UserAttentionType::Informational));
                    }
                }
                st.window.request_redraw();
                return;
            }
        };
        if let Event::Exit | Event::ChildExit(_) = event {
            if st.close_pane(id) {
                event_loop.exit();
            }
            return;
        }
        let Some(pane) = st.panes.get_mut(&id) else { return };
        match event {
            Event::Wakeup | Event::CursorBlinkingChange | Event::MouseCursorDirty => st.window.request_redraw(),
            Event::Title(t) => {
                pane.title = Some(t);
                st.update_title();
                st.window.request_redraw();
            }
            Event::ResetTitle => {
                pane.title = None;
                st.update_title();
                st.window.request_redraw();
            }
            Event::ClipboardStore(_, text) => {
                if let Some(cb) = st.clipboard.as_mut() {
                    let _ = cb.set_text(text);
                }
            }
            // OSC 52 reads are ignored, with no reply: any program's output (a `cat`,
            // a log) could otherwise read the clipboard and send it away.
            Event::ClipboardLoad(..) => {}
            Event::ColorRequest(index, format) => {
                let rgb = match index {
                    256 => theme::FOREGROUND,
                    257 => theme::BACKGROUND,
                    258 => theme::ACCENT,
                    i if i < 256 => theme::indexed(i as u8),
                    _ => theme::FOREGROUND,
                };
                let reply = format(alacritty_terminal::vte::ansi::Rgb { r: rgb[0], g: rgb[1], b: rgb[2] });
                pane.session.write(reply.into_bytes());
            }
            Event::PtyWrite(text) => pane.session.write(text.into_bytes()),
            Event::TextAreaSizeRequest(format) => {
                let size = st.grid_size(st.panes[&id].rect);
                st.panes[&id].session.write(format(size).into_bytes());
            }
            Event::Bell => st.window.request_user_attention(None),
            Event::Exit | Event::ChildExit(_) => unreachable!("handled above"),
        }
    }

    fn window_event(&mut self, event_loop: &ActiveEventLoop, _id: WindowId, event: WindowEvent) {
        // The last tab just closed and the app is quitting: events still queued
        // (a redraw, a mouse move) must not look up the active tab.
        let Some(st) = self.state.as_mut().filter(|st| !st.tabs.list.is_empty()) else { return };
        match event {
            WindowEvent::CloseRequested => event_loop.exit(),
            WindowEvent::Resized(size) => {
                st.renderer.resize(size.width, size.height);
                st.relayout();
            }
            WindowEvent::ScaleFactorChanged { .. } => {
                let points = st.font_points;
                st.set_font_size(points);
            }
            WindowEvent::ModifiersChanged(m) => {
                st.mods = m.state();
                st.meta_alt = match st.config.meta_option {
                    config::MetaOption::None => false,
                    config::MetaOption::Left => m.lalt_state() == ModifiersKeyState::Pressed,
                    config::MetaOption::Right => m.ralt_state() == ModifiersKeyState::Pressed,
                };
                st.update_pointer();
            }
            WindowEvent::Focused(focused) => {
                st.window_focused = focused;
                if focused {
                    let _ = st.ctx_tx.send(context::Request::Focused);
                }
                let session = &st.focused().session;
                if session.term.lock().mode().contains(TermMode::FOCUS_IN_OUT) {
                    session.write(if focused { &b"\x1b[I"[..] } else { &b"\x1b[O"[..] });
                }
                st.reset_blink();
                st.window.request_redraw();
            }
            // Finder drag: paste the escaped path, which Claude Code turns into an attachment.
            WindowEvent::DroppedFile(path) if !st.overlay() && !st.usage_open && st.renaming.is_none() => {
                st.paste_text(&format!("{} ", input::shell_escape(&path.to_string_lossy())));
                st.window.request_redraw();
            }
            WindowEvent::Ime(Ime::Preedit(text, _)) => {
                st.preedit = text;
                st.window.request_redraw();
            }
            WindowEvent::Ime(Ime::Disabled) => {
                st.preedit.clear();
                st.window.request_redraw();
            }
            WindowEvent::Ime(Ime::Commit(text)) => {
                st.preedit.clear();
                if let Some((_, buf, c)) = st.renaming.as_mut() {
                    let add: String = text.chars().filter(|c| !c.is_control()).collect();
                    buf.insert_str(*c, &add);
                    *c += add.len();
                } else if let Some(field) = st.diff.as_mut().and_then(|v| v.field.as_mut()) {
                    field.extend(text.chars().filter(|c| !c.is_control()));
                } else if let Some(sw) = st.switcher.as_mut() {
                    sw.query.extend(text.chars().filter(|c| !c.is_control()));
                    sw.sel = 0;
                } else if let Some(s) = st.search.as_mut() {
                    s.query.extend(text.chars().filter(|c| !c.is_control()));
                    st.search_step(Direction::Left, false);
                } else if !st.overlay() && !st.usage_open && st.pending_paste.is_none() {
                    let session = &st.panes[&st.focused_id()].session;
                    session.write(text.into_bytes());
                    let mut term = session.term.lock();
                    term.scroll_display(Scroll::Bottom);
                    term.selection = None;
                    drop(term);
                    st.reset_blink();
                }
                st.window.request_redraw();
            }
            WindowEvent::KeyboardInput { event, .. } if event.state == ElementState::Pressed => {
                if let Some(a) = key_action(&event.key_without_modifiers(), st.mods) {
                    st.act(a, event_loop);
                    return;
                }
                if st.usage_open {
                    if event.logical_key == Key::Named(NamedKey::Escape) {
                        st.toggle_usage();
                    }
                    return;
                }
                if let Some((_, buf, c)) = st.renaming.as_mut() {
                    match input::edit_at(buf, c, &event.logical_key, event.text.as_deref(), st.mods) {
                        input::Edit::Continue => st.window.request_redraw(),
                        input::Edit::Commit => st.commit_rename(),
                        input::Edit::Cancel => {
                            st.renaming = None;
                            st.window.request_redraw();
                        }
                    }
                    return;
                }
                if let Some((id, text, _)) = st.pending_paste.as_ref() {
                    match &event.logical_key {
                        Key::Named(NamedKey::Enter) => {
                            let (id, text) = (*id, text.clone());
                            st.pending_paste = None;
                            st.send_paste(id, &text, false);
                        }
                        Key::Named(NamedKey::Escape) => st.pending_paste = None,
                        _ => {}
                    }
                    st.window.request_redraw();
                    return;
                }
                if st.switcher.is_some() {
                    // Holding Enter must not answer the question it just opened.
                    if event.repeat && event.logical_key == Key::Named(NamedKey::Enter) {
                        return;
                    }
                    st.switcher_key(&event.logical_key, event.text.as_deref());
                    return;
                }
                if st.search.is_some() {
                    let Some(s) = st.search.as_mut() else { return };
                    let before = s.query.clone();
                    match input::edit_line(&mut s.query, &event.logical_key, event.text.as_deref(), st.mods) {
                        // Enter: older match (up); Shift+Enter: newer.
                        input::Edit::Commit => st.search_step(if st.mods.shift_key() { Direction::Right } else { Direction::Left }, true),
                        input::Edit::Cancel => st.toggle_search(),
                        input::Edit::Continue if s.query != before => st.search_step(Direction::Left, false),
                        input::Edit::Continue => {}
                    }
                    return;
                }
                if st.overlay() {
                    let plain = event.key_without_modifiers();
                    if st.mods.super_key() {
                        // Tab and pane keys that are not in the menu; act() gates the rest.
                        st.shortcut(&event.logical_key, &plain, event.physical_key, event_loop);
                    } else if st.diff.is_some() {
                        st.diff_key(&event.logical_key, event.text.as_deref());
                    } else if st.doc.is_some() {
                        st.doc_key(&event.logical_key);
                    } else {
                        st.prs_key(&event.logical_key);
                    }
                    return;
                }
                if st.popup.is_some() && st.popup_key(&event.logical_key) {
                    return;
                }
                let plain = event.key_without_modifiers();
                if st.shortcut(&event.logical_key, &plain, event.physical_key, event_loop) {
                    return;
                }
                let session = &st.panes[&st.focused_id()].session;
                let app_cursor = session.term.lock().mode().contains(TermMode::APP_CURSOR);
                let meta = st.meta_alt;
                if let Some(bytes) = input::encode(&event.logical_key, &plain, event.text.as_deref(), st.mods, app_cursor, meta) {
                    session.write(bytes);
                    let mut term = session.term.lock();
                    term.scroll_display(Scroll::Bottom);
                    term.selection = None;
                    drop(term);
                    st.reset_blink();
                    st.window.request_redraw();
                }
            }
            WindowEvent::CursorMoved { position, .. } => {
                st.mouse = position;
                st.update_pointer();
                let (x, y, s) = (position.x as f32, position.y as f32, st.scale());
                let hovered = st.tab_hits.iter().find_map(|(r, h)| match h {
                    TabHit::Tab(i) | TabHit::Close(i) if r.contains(x, y) => Some(*i),
                    _ => None,
                });
                if hovered != st.hovered_tab {
                    st.hovered_tab = hovered;
                    st.window.request_redraw();
                }
                // Hover state of the sidebar's "Uso" button.
                let in_footer = x < st.sidebar_w() && y > st.window.inner_size().height as f32 - 52.0 * s;
                if in_footer != st.footer_hover {
                    st.footer_hover = in_footer;
                    st.window.request_redraw();
                }
                if let Some(d) = &st.dragging_divider {
                    let at = if d.dir == Dir::Right { x } else { y };
                    let (to, index) = (at - d.grab, d.index);
                    if d.tab == st.tabs.active().id {
                        let area = st.content_rect();
                        st.tabs.active_mut().root.move_divider(area, DIVIDER * s, index, to, (MIN_PANE.0 * s, MIN_PANE.1 * s));
                        st.relayout();
                    }
                    return;
                }
                let tabs_x = st.tabs_x();
                if let Some(drag) = st.dragging_tab.as_mut() {
                    if !drag.moving && (x - drag.press_x).abs() > 4.0 * s {
                        drag.moving = true;
                        st.renaming = None;
                    }
                    if drag.moving && st.tab_w > 0.0 {
                        // Swap once the dragged tab's centre crosses into a neighbour's slot.
                        let n = st.tabs.list.len();
                        let centre = x - drag.grab + st.tab_w / 2.0 - tabs_x;
                        let to = ((centre / st.tab_w).floor().max(0.0) as usize).min(n - 1);
                        let from = drag.index;
                        drag.index = to;
                        if to != from {
                            st.tabs.move_tab(from, to);
                        }
                        st.window.request_redraw();
                    }
                    return;
                }
                if let Some(id) = st.selecting {
                    let (point, side, _, _) = st.point_in(id);
                    if let Some(sel) = st.panes[&id].session.term.lock().selection.as_mut() {
                        sel.update(point, side);
                    }
                    st.window.request_redraw();
                } else if let Some((id, b)) = st.pressed_button
                    && st.panes.get(&id).is_some_and(|p| {
                        p.session.term.lock().mode().intersects(TermMode::MOUSE_DRAG | TermMode::MOUSE_MOTION)
                    }) {
                        st.mouse_report(id, b, true, true);
                    }
            }
            WindowEvent::MouseInput { state, button, .. } => {
                let pressed = state == ElementState::Pressed;
                let (x, y) = (st.mouse.x as f32, st.mouse.y as f32);
                if !pressed && button == MouseButton::Left && st.dragging_divider.take().is_some() {
                    st.update_pointer();
                    return;
                }
                if pressed && st.switcher.is_some() {
                    // A row opens its tab; anywhere else closes the switcher.
                    match st.switcher.as_ref().and_then(|sw| sw.rows.iter().position(|r| r.contains(x, y))) {
                        Some(i) => st.switcher_open(i),
                        None => st.switcher = None,
                    }
                    st.window.request_redraw();
                    return;
                }
                if pressed && button == MouseButton::Left
                    && let Some(i) = st.popup.as_ref().and_then(|p| p.rows.iter().position(|r| r.contains(x, y)))
                {
                    st.popup_fill(i);
                    return;
                }
                if pressed && button == MouseButton::Left {
                    let hit = st.ui_hits.iter().find(|(r, _)| r.contains(x, y)).map(|(_, h)| *h);
                    // A click anywhere but the title being edited keeps the new name.
                    if hit.is_some() && !matches!(hit, Some(UiHit::PanelTitle)) {
                        st.commit_rename();
                    }
                    match hit {
                        Some(UiHit::Range(range)) => {
                            st.load_usage(range);
                            return;
                        }
                        Some(UiHit::CloseUsage | UiHit::OpenUsage) => {
                            st.toggle_usage();
                            return;
                        }
                        Some(UiHit::DiffFile(i)) => {
                            let path = st.focused().ctx.as_ref().and_then(|c| c.changes.as_ref()?.files.get(i)).map(|f| f.path.clone());
                            if path.is_some() {
                                st.open_diff(path);
                            }
                            return;
                        }
                        Some(UiHit::DiffRow(i)) => {
                            st.diff_select(i);
                            return;
                        }
                        Some(UiHit::DiffLine(i)) => {
                            st.diff_click_line(i);
                            return;
                        }
                        Some(UiHit::CloseDiff) => {
                            st.toggle_diff();
                            return;
                        }
                        Some(UiHit::CloseDoc) => {
                            st.close_doc();
                            return;
                        }
                        Some(UiHit::PanelTab(c)) => {
                            st.panel_changes = c;
                            st.window.request_redraw();
                            return;
                        }
                        Some(UiHit::Link(i)) => {
                            if let Some(url) = st.links.get(i) {
                                links::open(url);
                            }
                            return;
                        }
                        Some(UiHit::ClosePane(id)) => {
                            if st.close_pane(id) {
                                event_loop.exit();
                            }
                            return;
                        }
                        Some(UiHit::PanelTitle) => {
                            let now = Instant::now();
                            let double = st.last_title_click.is_some_and(|t| now - t < MULTI_CLICK);
                            st.last_title_click = Some(now);
                            if double && st.renaming.is_none() {
                                st.start_rename(st.tabs.active);
                            }
                            return;
                        }
                        Some(UiHit::Compact(id)) => {
                            st.commit_rename();
                            // The state may have changed since the link was drawn.
                            if st.panes.get(&id).and_then(|p| p.agent).is_some_and(|c| c.phase == status::Phase::Done) {
                                st.type_prompt(id, "/compact");
                            }
                            return;
                        }
                        Some(UiHit::SendCi(id)) => {
                            st.commit_rename();
                            st.fetch_ci(id);
                            return;
                        }
                        Some(UiHit::OpenPrs) => {
                            st.commit_rename();
                            st.open_prs(prs::Section::Repo);
                            return;
                        }
                        Some(UiHit::PrsTab(i)) => {
                            st.prs_section(prs::Section::ALL[i]);
                            return;
                        }
                        Some(UiHit::PrsRow(i)) => {
                            st.prs_select(i);
                            if let Some(url) = st.prs_rows().get(i).map(|r| r.url.clone()) {
                                links::open(&url);
                            }
                            return;
                        }
                        Some(UiHit::PrsRange(i)) => {
                            st.prs_set_range(prs::Range::ALL[i]);
                            return;
                        }
                        Some(UiHit::ClosePrs) => {
                            st.toggle_prs();
                            return;
                        }
                        Some(UiHit::ClaudeMessage) => {
                            st.commit_rename();
                            if let Some(text) = st.panel_text.clone() {
                                let title = format!("{} · {}", st.focused().agent_name(), st.tab_title(st.tabs.active));
                                st.open_text(title, text);
                            }
                            return;
                        }
                        None => {}
                    }
                }
                if st.usage_open || (pressed && st.overlay() && st.content_rect().contains(x, y)) {
                    return;
                }
                if pressed && button == MouseButton::Left
                    && let Some((index, dir, r)) = st.divider_at(x, y)
                {
                    st.commit_rename();
                    let grab = if dir == Dir::Right { x - r.x } else { y - r.y };
                    st.dragging_divider = Some(DividerDrag { tab: st.tabs.active().id, index, dir, grab });
                    return;
                }
                if pressed && button == MouseButton::Left && x < st.sidebar_w() {
                    if let Some(id) = st.sidebar_hits.iter().find(|(r, _)| r.contains(x, y)).map(|(_, id)| *id) {
                        st.jump_to(id);
                    } else if y < BAR_H * st.scale() {
                        let _ = st.window.drag_window();
                    }
                    return;
                }
                if pressed && button == MouseButton::Middle && y < BAR_H * st.scale() {
                    // Middle click closes a tab, as in browsers.
                    if let Some(TabHit::Tab(i) | TabHit::Close(i)) = st.tab_hits.iter().find(|(r, _)| r.contains(x, y)).map(|(_, h)| h) {
                        let i = *i;
                        st.commit_rename();
                        if st.close_tab(i) {
                            event_loop.exit();
                        }
                    }
                    return;
                }
                if pressed && button == MouseButton::Left && y < BAR_H * st.scale() {
                    match st.tab_hits.iter().find(|(r, _)| r.contains(x, y)).map(|(_, h)| h) {
                        Some(TabHit::Tab(i)) => {
                            let i = *i;
                            let now = Instant::now();
                            let double = st.last_tab_click.is_some_and(|(t, j)| j == i && now - t < MULTI_CLICK);
                            st.last_tab_click = Some((now, i));
                            let slot_x = st.tabs_x() + i as f32 * st.tab_w;
                            st.dragging_tab = Some(TabDrag { index: i, press_x: x, grab: x - slot_x, moving: false });
                            if double {
                                st.start_rename(i);
                            } else if st.renaming.as_ref().is_none_or(|(j, ..)| *j != i) {
                                st.commit_rename();
                                st.tabs.select(i);
                                st.after_tab_change();
                            }
                        }
                        Some(TabHit::Close(i)) => {
                            let i = *i;
                            st.commit_rename();
                            if st.close_tab(i) {
                                event_loop.exit();
                            }
                        }
                        Some(TabHit::New) => st.new_tab(),
                        None => {
                            let _ = st.window.drag_window();
                        }
                    }
                    return;
                }
                if pressed {
                    st.commit_rename();
                }
                if !pressed {
                    if st.dragging_tab.take().is_some_and(|d| d.moving) {
                        st.window.request_redraw();
                    }
                    // Copy on select: whatever was just selected goes to the clipboard.
                    if let Some(id) = st.selecting.take() {
                        let text = st.panes.get(&id).and_then(|p| p.session.term.lock().selection_to_string());
                        if let (Some(text), Some(cb)) = (text.filter(|t| !t.is_empty()), st.clipboard.as_mut()) {
                            let _ = cb.set_text(text);
                        }
                    }
                    if let Some((id, code)) = st.pressed_button.take()
                        && st.panes.contains_key(&id) {
                            st.mouse_report(id, code, false, false);
                        }
                    return;
                }
                let Some(id) = st.pane_at(x, y) else { return };
                st.focus(id);
                if pressed && button == MouseButton::Left && st.mods.super_key() {
                    if let Some(url) = st.url_at(id) {
                        links::open(&url);
                        return;
                    }
                    if let Some(path) = st.file_at(id, links::md_path_at) {
                        st.open_doc(path);
                        return;
                    }
                    // Images keep their hover preview; the viewer is for text.
                    if let Some((path, line)) = st.any_file_at(id).filter(|(p, _)| !links::is_image(p)) {
                        if path.extension().is_some_and(|e| e == "md" || e == "markdown") {
                            st.open_doc(path);
                        } else {
                            st.open_file(path, line);
                        }
                        return;
                    }
                }
                let code = match button {
                    MouseButton::Left => 0,
                    MouseButton::Middle => 1,
                    MouseButton::Right => 2,
                    _ => return,
                };
                if st.mouse_mode(id) {
                    st.pressed_button = Some((id, code));
                    st.mouse_report(id, code, true, false);
                    return;
                }
                if button != MouseButton::Left {
                    return;
                }
                let (point, side, _, _) = st.point_in(id);
                let now = Instant::now();
                let clicks = match st.last_click {
                    Some((t, p, n)) if now - t < MULTI_CLICK && p == point => n % 3 + 1,
                    _ => 1,
                };
                st.last_click = Some((now, point, clicks));
                let ty = match clicks {
                    2 => SelectionType::Semantic,
                    3 => SelectionType::Lines,
                    _ => SelectionType::Simple,
                };
                st.panes[&id].session.term.lock().selection = Some(Selection::new(ty, point, side));
                st.selecting = Some(id);
                st.window.request_redraw();
            }
            WindowEvent::CursorLeft { .. } => {
                st.hover_image(None);
                if st.hovered_tab.take().is_some() {
                    st.window.request_redraw();
                }
            }
            WindowEvent::MouseWheel { .. } if st.usage_open => {}
            WindowEvent::MouseWheel { delta, .. } if st.mouse.x as f32 >= st.window.inner_size().width as f32 - st.panel_w() => {
                let dy = match delta {
                    MouseScrollDelta::LineDelta(_, y) => -y * 3.0 * DOC_LINE_H * st.scale(),
                    MouseScrollDelta::PixelDelta(p) => -p.y as f32,
                };
                let to = (st.panel_scroll + dy).clamp(0.0, st.panel_max);
                if to != st.panel_scroll {
                    st.panel_scroll = to;
                    st.window.request_redraw();
                }
            }
            WindowEvent::MouseWheel { delta, .. } if st.doc.is_some() && st.content_rect().contains(st.mouse.x as f32, st.mouse.y as f32) => {
                let dy = match delta {
                    MouseScrollDelta::LineDelta(_, y) => -y * 3.0 * DOC_LINE_H * st.scale(),
                    MouseScrollDelta::PixelDelta(p) => -p.y as f32,
                };
                st.doc_scroll(dy);
            }
            WindowEvent::MouseWheel { delta, .. } if st.diff.is_none() && st.prs.is_some() && st.content_rect().contains(st.mouse.x as f32, st.mouse.y as f32) => {
                let dy = match delta {
                    MouseScrollDelta::LineDelta(_, y) => -y * 3.0 * DOC_LINE_H * st.scale(),
                    MouseScrollDelta::PixelDelta(p) => -p.y as f32,
                };
                let preview = st.prs_geom().1;
                st.prs_scroll(dy, preview.contains(st.mouse.x as f32, st.mouse.y as f32));
            }
            WindowEvent::MouseWheel { delta, .. } if st.diff.is_some() && st.content_rect().contains(st.mouse.x as f32, st.mouse.y as f32) => {
                let dy = match delta {
                    MouseScrollDelta::LineDelta(_, y) => -y * 3.0 * DIFF_ROW_H * st.scale(),
                    MouseScrollDelta::PixelDelta(p) => -p.y as f32,
                };
                let list = st.diff_geom().0;
                st.diff_scroll(dy, (st.mouse.x as f32) < list.x + list.w);
            }
            WindowEvent::MouseWheel { delta, .. } => {
                let lines = match delta {
                    MouseScrollDelta::LineDelta(_, y) => (y * 3.0) as i32,
                    MouseScrollDelta::PixelDelta(p) => {
                        st.scroll_px += p.y;
                        let ch = st.fonts.cell_h as f64;
                        let n = (st.scroll_px / ch).trunc();
                        st.scroll_px -= n * ch;
                        n as i32
                    }
                };
                let id = st.pane_at(st.mouse.x as f32, st.mouse.y as f32).unwrap_or(st.focused_id());
                st.scroll(id, lines);
            }
            WindowEvent::Occluded(occluded) => {
                st.occluded = occluded;
                if !occluded {
                    st.window.request_redraw();
                }
            }
            // An animation must not spin the loop while nothing can be shown.
            WindowEvent::RedrawRequested if st.occluded => {}
            WindowEvent::RedrawRequested => {
                st.refresh_popup();
                if st.usage_open {
                    st.ui_hits.clear();
                    let mut chrome = vec![];
                    st.usage_chrome(&mut chrome);
                    st.renderer.render(&[], &chrome, &[], &mut st.fonts, GUTTER, None);
                    return;
                }
                let chrome = st.chrome();
                let mut overlay = st.switcher_chrome();
                overlay.extend(st.popup_chrome());
                // Hit-boxes were rebuilt: the hand cursor follows panel changes under a still mouse.
                st.update_pointer();
                let focused = st.focused_id();
                let (rects, _) = st.tab_layout(st.tabs.active);
                let frames: Vec<(Frame, (f32, f32))> = rects
                    .iter()
                    .filter(|_| !st.overlay())
                    .filter_map(|(id, rect)| {
                        let pane = st.panes.get(id)?;
                        let is_focused = *id == focused;
                        let term = pane.session.term.lock();
                        let mut frame = Frame::capture(&term, st.window_focused && is_focused, !is_focused || st.cursor_on);
                        let origin = st.grid_origin(*rect);
                        if is_focused && st.renaming.is_none() && st.search.is_none() && st.switcher.is_none() {
                            if !st.preedit.is_empty() {
                                frame.overlay_preedit(&st.preedit);
                            }
                            // Lets macOS place the accent popup next to the cursor.
                            if let Some(c) = &frame.cursor {
                                let (cw, ch) = (st.fonts.cell_w, st.fonts.cell_h);
                                let pos = PhysicalPosition::new(origin.0 + c.col as f32 * cw, origin.1 + c.line as f32 * ch);
                                st.window.set_ime_cursor_area(pos, winit::dpi::PhysicalSize::new(cw, ch));
                            }
                        }
                        Some((frame, origin))
                    })
                    .collect();
                let refs: Vec<(&Frame, (f32, f32))> = frames.iter().map(|(f, o)| (f, *o)).collect();
                let preview = st.preview_rect();
                if st.renderer.render(&refs, &chrome, &overlay, &mut st.fonts, GUTTER, preview) || st.animating {
                    st.window.request_redraw();
                }
                if let Some(t) = self.startup_log.take() {
                    eprintln!("first frame: {}", t.elapsed().as_millis());
                }
            }
            _ => {}
        }
    }

    fn about_to_wait(&mut self, event_loop: &ActiveEventLoop) {
        let Some(st) = self.state.as_mut() else { return };
        // The last tab just closed and the app is quitting: nothing to focus.
        if st.tabs.list.is_empty() || !st.panes.contains_key(&st.focused_id()) {
            return;
        }
        let blinking = st.window_focused && st.focused().session.term.lock().cursor_style().blinking;
        // Elapsed times in the sidebar change every minute, and limits expire; refresh twice a minute.
        let now = Instant::now();
        if now >= st.next_tick {
            st.next_tick = now + Duration::from_secs(30);
            if (st.sidebar || st.panel) && (st.limits != limits::Limits::default() || st.panes.values().any(|p| p.agent.is_some())) {
                st.window.request_redraw();
            }
        }
        // New change tabs and restored conversations: type the command once zsh is at its
        // prompt (it turns on bracketed paste there).
        if !st.startup.is_empty() {
            let panes = &st.panes;
            st.startup.retain(|(id, cmd, deadline)| {
                let Some(p) = panes.get(id) else { return false };
                let ready = p.session.term.lock().mode().contains(TermMode::BRACKETED_PASTE) || now >= *deadline;
                if ready {
                    p.session.write(cmd.clone().into_bytes());
                }
                !ready
            });
        }
        // Only on-screen panes poll git; tell the worker when that set changes.
        let visible = st.tabs.active().root.leaves();
        // Keys must not go to a find bar that is no longer on screen.
        if st.search.as_ref().is_some_and(|q| !visible.contains(&q.pane)) {
            st.toggle_search();
        }
        if visible != st.visible_sent {
            let _ = st.ctx_tx.send(context::Request::Visible(visible.clone()));
            st.visible_sent = visible;
        }
        // Any structural change (tabs, splits, names, focus, sidebar/panel) schedules a save.
        // Dock badge: Claude sessions that finished or ask for something, not yet looked at.
        if st.window_focused {
            let focused = st.focused_id();
            if let Some(p) = st.panes.get_mut(&focused).filter(|p| !p.seen) {
                p.seen = true;
                st.window.request_redraw();
            }
        }
        let waiting = st.panes.values().filter(|p| !p.seen && p.agent.is_some()).count();
        if waiting != st.badge {
            st.badge = waiting;
            dock::set_badge(waiting);
        }
        st.update_frame();
        let shape = st.snapshot(false);
        if st.saved_shape.as_ref() != Some(&shape) {
            st.saved_shape = Some(shape);
            st.save_at = Some(now + SAVE_DELAY);
        }
        if st.save_at.is_some_and(|t| now >= t) {
            st.save_at = None;
            st.save_session();
        }
        let next_tick = st.save_at.map_or(st.next_tick, |t| t.min(st.next_tick));
        if !blinking {
            st.cursor_on = true;
            event_loop.set_control_flow(ControlFlow::WaitUntil(next_tick));
            return;
        }
        if Instant::now() >= st.next_blink {
            st.cursor_on = !st.cursor_on;
            st.next_blink = Instant::now() + BLINK;
            st.window.request_redraw();
        }
        event_loop.set_control_flow(ControlFlow::WaitUntil(st.next_blink.min(next_tick)));
    }

    /// Cmd+Q, window close, or the last tab closed (which deletes the file).
    fn exiting(&mut self, _event_loop: &ActiveEventLoop) {
        if let Some(st) = self.state.as_ref() {
            st.save_session();
        }
    }
}

const WEEKDAYS: [&str; 7] = ["lun", "mar", "mié", "jue", "vie", "sáb", "dom"];
const MONTHS: [&str; 12] = ["ene", "feb", "mar", "abr", "may", "jun", "jul", "ago", "sep", "oct", "nov", "dic"];

/// Day number (days since 1970-01-01) → "23 oct".
fn short_date(day: i64) -> String {
    // Civil from days (Howard Hinnant).
    let z = day + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    format!("{d} {}", MONTHS[(m - 1) as usize])
}

/// Section title on the left, muted info on the right, hairline between.
#[allow(clippy::too_many_arguments)]
fn section_head(st: &mut State, out: &mut Vec<Chrome>, x: f32, y: f32, w: f32, title: &str, info: &str, s: f32) {
    let px = 10.5 * s;
    let t = title.to_uppercase();
    let tw = st.fonts.run(&t, Face::Sans, px, true).width;
    let iw = st.fonts.run(info, Face::Sans, 11.5 * s, false).width;
    out.push(label(x, y, t, Face::Sans, px, true, theme::MUTED, w));
    out.push(label(x + w - iw, y - s, info.into(), Face::Sans, 11.5 * s, false, theme::MUTED, iw + s));
    let line_x = x + tw + 10.0 * s;
    let line_w = w - tw - iw - 20.0 * s;
    if line_w > 0.0 {
        out.push(Chrome::Rect { rect: Rect { x: line_x, y: y + px * 0.65, w: line_w, h: s }, color: HAIRLINE });
    }
}

/// Mini bar chart of a series.
fn spark(out: &mut Vec<Chrome>, series: &[f64], r: Rect, color: Rgb, s: f32) {
    let max = series.iter().copied().fold(0.0, f64::max);
    if series.is_empty() || max <= 0.0 {
        return;
    }
    let slot = r.w / series.len() as f32;
    let bar = (slot * 0.65).max(1.0);
    for (i, v) in series.iter().enumerate() {
        let h = (*v / max) as f32 * r.h;
        if h > 0.0 {
            let h = h.max(s);
            out.push(Chrome::Rect { rect: Rect { x: r.x + i as f32 * slot, y: r.y + r.h - h, w: bar, h }, color });
        }
    }
}

struct Preview {
    path: PathBuf,
    /// Mouse position when the hover started; the preview stays there.
    anchor: (f32, f32),
    /// Pixel size once decoded and uploaded.
    size: Option<(u32, u32)>,
}

/// Largest preview side, in points.
const PREVIEW_MAX: f32 = 320.0;

/// One positioned word of the panel's Markdown.
struct MdWord {
    x: f32,
    text: String,
    style: markdown::Style,
    url: Option<String>,
}

fn md_face(style: markdown::Style) -> (Face, bool) {
    match style {
        markdown::Style::Plain | markdown::Style::Link => (Face::Sans, false),
        markdown::Style::Bold => (Face::Sans, true),
        markdown::Style::Code => (Face::Mono, false),
    }
}

/// The part of `r` between `top` and `bottom`; no height when it is outside.
fn clip_y(r: Rect, top: f32, bottom: f32) -> Rect {
    let y = r.y.max(top);
    Rect { y, h: ((r.y + r.h).min(bottom) - y).max(0.0), ..r }
}

fn epoch_now() -> i64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs() as i64)
}

#[allow(clippy::too_many_arguments)]
fn label(x: f32, y: f32, text: String, face: Face, px: f32, bold: bool, color: Rgb, max_w: f32) -> Chrome {
    Chrome::Label { x, y, text, face, px, bold, color, max_w }
}

/// `color` at `alpha` over `base`, as an opaque colour.
fn mix(color: Rgb, base: Rgb, alpha: f32) -> Rgb {
    [0, 1, 2].map(|i| (color[i] as f32 * alpha + base[i] as f32 * (1.0 - alpha)).round() as u8)
}

fn folder_name(cwd: Option<PathBuf>) -> String {
    let home = std::env::var_os("HOME").map(PathBuf::from);
    match cwd {
        Some(p) if Some(&p) == home.as_ref() => "~".into(),
        Some(p) => p.file_name().map_or("/".into(), |n| n.to_string_lossy().into_owned()),
        None => "zsh".into(),
    }
}

/// Name of the git repository containing `cwd`, else the folder name.
fn project_name(cwd: Option<PathBuf>) -> String {
    let Some(dir) = cwd else { return "zsh".into() };
    match dir.ancestors().find(|d| d.join(".git").exists()) {
        Some(root) => folder_name(Some(root.to_path_buf())),
        None => folder_name(Some(dir)),
    }
}

/// Launched from Finder, stderr goes nowhere: keep panics where they can be read.
fn log_panics() {
    let Some(home) = std::env::var_os("HOME") else { return };
    let dir = PathBuf::from(home).join("Library/Logs/Cardumen");
    let default = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        let bt = std::backtrace::Backtrace::force_capture();
        let when = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs());
        let thread = std::thread::current().name().unwrap_or("?").to_string();
        let _ = std::fs::create_dir_all(&dir);
        if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(dir.join("panic.log")) {
            use std::io::Write;
            let _ = writeln!(f, "--- unix {when} · v{} · thread {thread}\n{info}\n{bt}", env!("CARGO_PKG_VERSION"));
        }
        default(info);
    }));
}

fn main() {
    let started = Instant::now();
    log_panics();
    let config = config::load();
    let event_loop = EventLoop::<UserEvent>::with_user_event().build().expect("event loop");
    let proxy = event_loop.create_proxy();
    menu::forward(proxy.clone());
    let socket = status::socket_path();
    if let Err(e) = status::listen(socket.clone(), proxy.clone()) {
        eprintln!("cardumen: status socket unavailable ({e}); the sidebar will not show the agents' states");
    }
    let startup_log = std::env::var_os("CARDUMEN_STARTUP_LOG").map(|_| started);
    let mut app = App { socket: socket.clone(), config, proxy, state: None, startup_log, menu: None };
    event_loop.run_app(&mut app).expect("run");
    let _ = std::fs::remove_file(socket);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn clicks_stop_at_the_panel_edges() {
        let clip = |y, h| {
            let r = clip_y(Rect { x: 5.0, y, w: 7.0, h }, 100.0, 200.0);
            assert_eq!((r.x, r.w), (5.0, 7.0));
            (r.y, r.h)
        };
        assert_eq!(clip(120.0, 30.0), (120.0, 30.0));
        assert_eq!(clip(90.0, 30.0), (100.0, 20.0));
        assert_eq!(clip(190.0, 30.0), (190.0, 10.0));
        assert_eq!(clip(50.0, 300.0), (100.0, 100.0));
        for (y, h) in [(20.0, 30.0), (200.0, 30.0), (250.0, 30.0)] {
            assert_eq!(clip(y, h).1, 0.0, "{y}");
        }
    }

    #[test]
    fn key_action_maps_cmd_keys() {
        use menu::Action;
        let cmd = ModifiersState::SUPER;
        let shift = ModifiersState::SUPER | ModifiersState::SHIFT;
        let k = |s: &str| Key::Character(s.into());
        assert_eq!(key_action(&k("t"), cmd), Some(Action::NewTab));
        assert_eq!(key_action(&k("d"), cmd), Some(Action::SplitRight));
        assert_eq!(key_action(&k("d"), shift), Some(Action::SplitDown));
        assert_eq!(key_action(&k("r"), cmd), None);
        assert_eq!(key_action(&k("r"), shift), Some(Action::Rename));
        assert_eq!(key_action(&k(","), cmd), Some(Action::Settings));
        assert_eq!(key_action(&k("="), cmd), Some(Action::FontBigger));
        assert_eq!(key_action(&k("+"), cmd), Some(Action::FontBigger));
        assert_eq!(key_action(&k("1"), cmd), None);
        assert_eq!(key_action(&k("t"), ModifiersState::empty()), None);
    }

    #[test]
    fn grid_from_saved_cell_matches_live_layout() {
        // What the early spawn computes from the saved cell size must equal what
        // State::grid_size gives once fonts load with that same cell size.
        let s = 2.0;
        let content = content_rect(PhysicalSize::new(2640, 1640), s, true, false);
        assert_eq!(content.x, (SIDEBAR_W + GUTTER_W) * s);
        let g = grid_size(content, s, 16.0, 36.0);
        assert_eq!(g.num_cols, ((content.w - 2.0 * PAD * s) / 16.0).floor() as u16);
        assert_eq!(g.num_lines, ((content.h - (HEADER_H + PAD) * s) / 36.0).floor() as u16);
        assert!(g.num_cols > 40 && g.num_lines > 10);
        assert_eq!((g.cell_width, g.cell_height), (16, 36));
    }

    #[test]
    fn dates_and_mix() {
        assert_eq!(short_date(0), "1 ene");
        assert_eq!(short_date(20_781), "24 nov"); // 2026-11-24
        assert_eq!(mix([255, 0, 0], [0, 0, 0], 0.5), [128, 0, 0]);
    }
}
