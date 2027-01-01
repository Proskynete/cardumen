//! One shell: PTY + VT state + the I/O thread. Independent of any window,
//! so tabs and splits can hold several later.
use std::borrow::Cow;
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::Arc;

use alacritty_terminal::event::{Event, EventListener, WindowSize};
use alacritty_terminal::event_loop::{EventLoop, EventLoopSender, Msg};
use alacritty_terminal::grid::Dimensions;
use alacritty_terminal::sync::FairMutex;
use alacritty_terminal::term::{self, Term};
use alacritty_terminal::tty;
use alacritty_terminal::vte::ansi;
use winit::event_loop::EventLoopProxy;

use crate::layout::PaneId;

pub enum UserEvent {
    Term(PaneId, Event),
    /// Claude Code state reported by a hook; `None` = session ended.
    Status(PaneId, Option<crate::status::Claude>, crate::status::Hook),
    /// The limits of an agent's plan, as one of its sessions reports them.
    Limits(crate::limits::Limits),
    Context(crate::context::Update),
    Usage(crate::usage::Range, Box<crate::usage::Summary>),
    Diff(std::path::PathBuf, Box<crate::diff::Diff>),
    /// A decoded image preview (`w`, `h`, RGBA), or `None` when it could not be read.
    Preview(std::path::PathBuf, Option<(u32, u32, Vec<u8>)>),
    /// `worktree::ensure` finished for this change: its directory, or git's error.
    Worktree(String, Result<std::path::PathBuf, String>),
    /// Merged worktrees of this repository that can be removed.
    Merged(std::path::PathBuf, Vec<crate::worktree::Merged>),
    /// `worktree::remove` finished for this branch.
    Cleaned(String, Result<(), String>),
    /// The PR/MR dashboard's lists, for the focused directory they were loaded for.
    Prs(Option<std::path::PathBuf>, crate::prs::Range, Box<crate::prs::Dashboard>),
    /// A dashboard row stayed selected for a moment: fetch its details (by URL).
    PrDetailDue(String),
    /// A dashboard row's details, by URL.
    PrDetail(String, Result<crate::prs::Detail, String>),
    /// `worktree::ensure_remote` finished for this branch.
    PrCheckout(String, Result<std::path::PathBuf, String>),
    /// A pane's waiting/done state started at this instant has lasted `[notify] after`.
    NotifyDue(crate::layout::PaneId, std::time::Instant),
    /// The push for (pane, state) went out as this Telegram message id.
    NotifySent(crate::layout::PaneId, std::time::Instant, i64),
    /// A button or text from the Telegram chat.
    NotifyReply(crate::notify::Incoming),
    /// Type this text into the pane (after the Esc that rejected a request).
    RemoteType(crate::layout::PaneId, String),
    /// The prompt with a failed CI's log for this pane, or why there is none.
    CiPrompt(PaneId, Result<String, String>),
    /// A menu bar item was clicked (its `menu::Action` id).
    Menu(String),
}

#[derive(Clone)]
pub struct Listener(pub EventLoopProxy<UserEvent>, pub PaneId);

impl EventListener for Listener {
    fn send_event(&self, event: Event) {
        let _ = self.0.send_event(UserEvent::Term(self.1, event));
    }
}

#[derive(Clone, Copy)]
pub struct GridSize {
    pub cols: usize,
    pub lines: usize,
}

impl Dimensions for GridSize {
    fn total_lines(&self) -> usize {
        self.lines
    }
    fn screen_lines(&self) -> usize {
        self.lines
    }
    fn columns(&self) -> usize {
        self.cols
    }
}

pub struct Session<L: EventListener = Listener> {
    pub term: Arc<FairMutex<Term<L>>>,
    sender: EventLoopSender,
    pid: u32,
}

/// `$SHELL`, else the login shell from the user database (apps opened from
/// Finder may not inherit `SHELL`), else `/bin/zsh`.
pub fn shell_program() -> String {
    pick_shell(std::env::var("SHELL").ok(), passwd_shell())
}

fn pick_shell(env: Option<String>, passwd: Option<String>) -> String {
    env.filter(|s| !s.is_empty())
        .or(passwd.filter(|s| !s.is_empty()))
        .unwrap_or_else(|| "/bin/zsh".into())
}

fn passwd_shell() -> Option<String> {
    // SAFETY: getpwuid returns static storage or null; we copy the string out immediately.
    unsafe {
        let pw = libc::getpwuid(libc::getuid());
        if pw.is_null() || (*pw).pw_shell.is_null() {
            return None;
        }
        Some(std::ffi::CStr::from_ptr((*pw).pw_shell).to_string_lossy().into_owned())
    }
}

/// Apps launched from the Dock get no locale; without one zsh mangles UTF-8.
fn needs_lang(vars: &[Option<String>]) -> bool {
    vars.iter().all(|v| v.as_deref().is_none_or(str::is_empty))
}

impl<L: EventListener + Clone + Send + 'static> Session<L> {
    pub fn spawn(
        size: WindowSize,
        scrollback: usize,
        listener: L,
        banner: Option<String>,
        cwd: Option<PathBuf>,
        extra_env: Vec<(String, String)>,
    ) -> std::io::Result<Self> {
        let mut env = HashMap::from([
            ("TERM".to_string(), "xterm-256color".to_string()),
            ("COLORTERM".to_string(), "truecolor".to_string()),
            ("TERM_PROGRAM".to_string(), "cardumen".to_string()),
        ]);
        env.extend(extra_env);
        let locale = ["LANG", "LC_ALL", "LC_CTYPE"].map(|k| std::env::var(k).ok());
        if needs_lang(&locale) {
            env.insert("LANG".into(), "en_US.UTF-8".into());
        }
        let options = tty::Options {
            shell: Some(tty::Shell::new(shell_program(), vec!["-l".into()])),
            working_directory: cwd.or_else(|| std::env::var_os("HOME").map(Into::into)),
            drain_on_exit: false,
            env,
        };
        let grid = GridSize { cols: size.num_cols as usize, lines: size.num_lines as usize };
        let config = term::Config {
            scrolling_history: scrollback,
            default_cursor_style: ansi::CursorStyle { shape: ansi::CursorShape::Beam, blinking: true },
            ..Default::default()
        };
        let mut term = Term::new(config, &grid, listener.clone());
        if let Some(banner) = banner {
            ansi::Processor::<ansi::StdSyncHandler>::new().advance(&mut term, banner.as_bytes());
        }
        let term = Arc::new(FairMutex::new(term));
        let pty = tty::new(&options, size, 0)?;
        let pid = pty.child().id();
        let event_loop = EventLoop::new(term.clone(), listener, pty, false, false)?;
        let sender = event_loop.channel();
        event_loop.spawn();
        Ok(Self { term, sender, pid })
    }

    pub fn write(&self, bytes: impl Into<Cow<'static, [u8]>>) {
        let _ = self.sender.send(Msg::Input(bytes.into()));
    }

    pub fn pid(&self) -> u32 {
        self.pid
    }

    /// The shell's current directory (what `pwd` prints at the prompt).
    pub fn cwd(&self) -> Option<PathBuf> {
        cwd_of(self.pid)
    }

    pub fn resize(&self, size: WindowSize) {
        self.term.lock().resize(GridSize { cols: size.num_cols as usize, lines: size.num_lines as usize });
        let _ = self.sender.send(Msg::Resize(size));
    }
}

/// Current directory of a process.
pub fn cwd_of(pid: u32) -> Option<PathBuf> {
    let size = std::mem::size_of::<libc::proc_vnodepathinfo>() as i32;
    // SAFETY: proc_pidinfo fills at most `size` bytes of the zeroed struct we own;
    // vip_path is a NUL-terminated C string inside it.
    unsafe {
        let mut info: libc::proc_vnodepathinfo = std::mem::zeroed();
        let n = libc::proc_pidinfo(pid as i32, libc::PROC_PIDVNODEPATHINFO, 0, (&raw mut info).cast(), size);
        if n != size {
            return None;
        }
        let path = std::ffi::CStr::from_ptr(info.pvi_cdir.vip_path.as_ptr().cast());
        Some(PathBuf::from(path.to_string_lossy().into_owned()))
    }
}

/// Whether the process's group owns its terminal: at the prompt, the shell does; while
/// a child runs (vim, Claude Code, `cat`), that child does.
pub fn in_foreground(pid: u32) -> bool {
    let size = std::mem::size_of::<libc::proc_bsdinfo>() as i32;
    // SAFETY: proc_pidinfo fills at most `size` bytes of the zeroed struct we own.
    unsafe {
        let mut info: libc::proc_bsdinfo = std::mem::zeroed();
        let n = libc::proc_pidinfo(pid as i32, libc::PROC_PIDTBSDINFO, 0, (&raw mut info).cast(), size);
        n == size && info.pbi_pgid == info.e_tpgid
    }
}

/// Current directories of every process we can ask about.
pub fn all_cwds() -> Vec<PathBuf> {
    // Room for processes born meanwhile.
    // SAFETY: with no buffer it only returns the number of processes.
    let n = unsafe { libc::proc_listallpids(std::ptr::null_mut(), 0) }.max(0) as usize + 64;
    let mut pids = vec![0i32; n];
    // SAFETY: fills at most the given bytes of a buffer we own.
    let got = unsafe { libc::proc_listallpids(pids.as_mut_ptr().cast(), (n * size_of::<i32>()) as i32) };
    pids.truncate(got.max(0) as usize);
    pids.into_iter().filter_map(|p| cwd_of(p as u32)).collect()
}

impl<L: EventListener> Drop for Session<L> {
    fn drop(&mut self) {
        let _ = self.sender.send(Msg::Shutdown);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use alacritty_terminal::term::TermMode;
    use std::sync::mpsc;
    use std::time::{Duration, Instant};

    #[derive(Clone)]
    struct Probe(mpsc::Sender<String>);
    impl EventListener for Probe {
        fn send_event(&self, e: Event) {
            let name = match e {
                Event::Exit => "exit",
                Event::ChildExit(_) => "child-exit",
                _ => return,
            };
            let _ = self.0.send(name.into());
        }
    }

    fn size(cols: u16, lines: u16) -> WindowSize {
        WindowSize { num_cols: cols, num_lines: lines, cell_width: 8, cell_height: 16 }
    }

    /// The user's dotfiles (oh-my-zsh, prompts, plugins) make each login shell take
    /// seconds and timing-dependent; tests run zsh with an empty `.zshrc` instead.
    /// The file must exist, or zsh opens its new-user wizard and eats the input.
    fn plain_shell() -> Vec<(String, String)> {
        let dir = std::env::temp_dir().join(format!("cardumen-test-zdotdir-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join(".zshrc"), "").unwrap();
        vec![("ZDOTDIR".into(), dir.to_string_lossy().into_owned())]
    }

    fn start(cols: u16) -> (Session<Probe>, mpsc::Receiver<String>) {
        let (tx, rx) = mpsc::channel();
        let s = Session::spawn(size(cols, 24), 1000, Probe(tx), Some("BANNER\r\n".into()), None, plain_shell()).unwrap();
        (s, rx)
    }

    fn screen(s: &Session<Probe>) -> String {
        let term = s.term.lock();
        let mut out = String::new();
        let mut last = None;
        for cell in term.grid().display_iter() {
            if last.is_some_and(|l| l != cell.point.line) {
                out.push('\n');
            }
            last = Some(cell.point.line);
            out.push(cell.c);
        }
        out
    }

    fn wait(what: &str, timeout: u64, mut ok: impl FnMut() -> bool) {
        let end = Instant::now() + Duration::from_secs(timeout);
        while !ok() {
            assert!(Instant::now() < end, "timed out waiting for {what}");
            std::thread::sleep(Duration::from_millis(50));
        }
    }

    /// Wait until the login shell is interactive (zsh enables bracketed paste at its prompt).
    fn ready(s: &Session<Probe>) {
        wait("prompt", 15, || s.term.lock().mode().contains(TermMode::BRACKETED_PASTE));
    }

    #[test]
    fn shell_and_locale_fallbacks() {
        assert_eq!(pick_shell(Some("/bin/bash".into()), Some("/bin/zsh".into())), "/bin/bash");
        assert_eq!(pick_shell(Some(String::new()), Some("/opt/homebrew/bin/fish".into())), "/opt/homebrew/bin/fish");
        assert_eq!(pick_shell(None, None), "/bin/zsh");
        assert!(needs_lang(&[None, Some(String::new()), None]));
        assert!(!needs_lang(&[None, None, Some("UTF-8".into())]));
    }

    #[test]
    fn banner_then_shell_output() {
        let (s, _rx) = start(80);
        assert!(screen(&s).starts_with("BANNER"));
        ready(&s);
        s.write(b"echo cardumen-$((40+2))\r".to_vec());
        wait("echo output", 10, || screen(&s).contains("cardumen-42"));
    }

    #[test]
    fn vim_uses_alternate_screen_and_restores() {
        let (s, _rx) = start(80);
        ready(&s);
        s.write(b"vim -u NONE -N\r".to_vec());
        wait("vim alt screen", 10, || s.term.lock().mode().contains(TermMode::ALT_SCREEN));
        s.write(b"\x1b:q!\r".to_vec());
        wait("vim exit", 10, || !s.term.lock().mode().contains(TermMode::ALT_SCREEN));
    }

    #[test]
    fn resize_reaches_the_shell() {
        let (s, _rx) = start(80);
        ready(&s);
        s.resize(size(57, 20));
        s.write(b"echo cols=$(tput cols)\r".to_vec());
        wait("tput cols", 10, || screen(&s).contains("cols=57"));
    }

    #[test]
    fn scrollback_keeps_history() {
        let (s, _rx) = start(80);
        ready(&s);
        s.write(b"for i in {1..200}; do echo line$i; done\r".to_vec());
        wait("output", 10, || screen(&s).contains("line200"));
        let term = s.term.lock();
        assert!(term.grid().history_size() > 150, "history {}", term.grid().history_size());
    }

    #[test]
    fn ctrl_c_interrupts() {
        let (s, _rx) = start(80);
        ready(&s);
        s.write(b"sleep 30\r".to_vec());
        std::thread::sleep(Duration::from_millis(300));
        s.write(vec![3u8]);
        s.write(b"echo after-int\r".to_vec());
        wait("prompt after ^C", 5, || screen(&s).contains("after-int"));
    }

    #[test]
    fn starts_in_cwd_and_tracks_cd() {
        let (tx, _rx) = mpsc::channel();
        let s = Session::spawn(size(80, 24), 100, Probe(tx), None, Some("/usr".into()), plain_shell()).unwrap();
        ready(&s);
        assert_eq!(s.cwd().unwrap(), PathBuf::from("/usr"));
        s.write(b"cd /tmp\r".to_vec());
        wait("cd", 5, || s.cwd().is_some_and(|p| p.ends_with("tmp")));
    }

    #[test]
    fn exit_ends_session() {
        let (s, rx) = start(80);
        ready(&s);
        s.write(b"exit\r".to_vec());
        let ev = rx.recv_timeout(Duration::from_secs(10)).expect("exit event");
        assert!(ev == "exit" || ev == "child-exit", "{ev}");
    }

    #[test]
    fn claude_code_starts() {
        if std::process::Command::new("which").arg("claude").output().map_or(true, |o| !o.status.success()) {
            return;
        }
        let (s, _rx) = start(100);
        ready(&s);
        s.write(b"claude\r".to_vec());
        // Its UI (or the folder-trust prompt) names "Claude"; quit with two ^C.
        wait("claude UI", 30, || screen(&s).contains("Claude"));
        s.write(vec![3u8]);
        std::thread::sleep(Duration::from_millis(200));
        s.write(vec![3u8]);
    }

    #[test]
    fn foreground_follows_the_shell() {
        let (s, _rx) = start(80);
        ready(&s);
        assert!(in_foreground(s.pid()), "idle shell owns the tty");
        s.write(b"cat\n".to_vec());
        wait("cat in foreground", 5, || !in_foreground(s.pid()));
        s.write(vec![0x03]);
        wait("shell back", 5, || in_foreground(s.pid()));
    }

    /// The path popup's trigger, end to end against a real shell: the cursor row parses,
    /// the shell is in the foreground, and the names in its cwd are listed.
    #[test]
    fn path_popup_trigger_reads_a_real_prompt() {
        let dir = std::env::temp_dir().join(format!("cardumen-test-cd-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("Desktop/My Folder")).unwrap();
        std::fs::create_dir_all(dir.join(".hidden")).unwrap();
        std::fs::write(dir.join("Des.txt"), "").unwrap();
        std::fs::write(dir.join("Desktop/My Folder/my notes.md"), "").unwrap();
        let (tx, rx) = mpsc::channel();
        let s = Session::spawn(size(80, 24), 1000, Probe(tx), None, Some(dir.clone()), plain_shell()).unwrap();
        let _ = rx;
        ready(&s);
        s.write(b"cd Des".to_vec());
        wait("echo", 5, || screen(&s).contains("cd Des"));
        let request = crate::complete::cursor_row(&s.term.lock()).and_then(|row| crate::complete::parse_line(&row)).expect("cd request");
        assert_eq!(request.prefix, "Des");
        assert!(in_foreground(s.pid()));
        let cwd = s.cwd().unwrap();
        let list = |r: &crate::complete::Request| crate::complete::candidates(&r.prefix, crate::complete::entries(&crate::complete::resolve(&r.dir, &cwd, &dir), r.files));
        assert_eq!(list(&request), ["Desktop/"]);
        // Fill it in, then the folder inside it, and run the command.
        s.write(crate::complete::type_bytes(&request.prefix, "Desktop/"));
        wait("first folder", 5, || screen(&s).contains("cd Desktop/"));
        let request = crate::complete::cursor_row(&s.term.lock()).and_then(|row| crate::complete::parse_line(&row)).expect("request for the subfolder");
        assert_eq!(list(&request), ["My Folder/"]);
        s.write(crate::complete::type_bytes(&request.prefix, "My Folder/"));
        s.write(b"\r".to_vec());
        wait("cd done", 5, || s.cwd().is_some_and(|c| c.ends_with("Desktop/My Folder")));
        // `ls` takes files, here one with a space in its name.
        s.write(b"ls -1 my".to_vec());
        wait("ls echo", 5, || screen(&s).contains("ls -1 my"));
        let request = crate::complete::cursor_row(&s.term.lock()).and_then(|row| crate::complete::parse_line(&row)).expect("ls request");
        let here = crate::complete::entries(&s.cwd().unwrap(), request.files);
        assert_eq!(crate::complete::candidates(&request.prefix, here), ["my notes.md"]);
        s.write(crate::complete::type_bytes(&request.prefix, "my notes.md"));
        wait("file filled in", 5, || screen(&s).contains("ls -1 my\\ notes.md"));
        s.write(b"\r".to_vec());
        wait("ls output", 5, || screen(&s).lines().any(|l| l.trim_end() == "my notes.md"));
        let _ = std::fs::remove_dir_all(&dir);
    }
}
