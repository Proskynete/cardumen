//! Session context for returning to a session: step, PR/MR, changes, Claude's last words.
//! Pure readers/parsers first; the worker thread at the bottom runs them off the UI thread.
use std::collections::HashMap;
use std::io::{Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::time::{Duration, Instant};

use serde_json::Value;

use crate::agent::Agent;
use crate::limits::Limits;
use crate::layout::PaneId;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Provider {
    GitHub,
    GitLab,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum PrState {
    Draft,
    Open,
    Approved,
    ChangesRequested,
    Merged,
    Closed,
}

impl PrState {
    pub fn label(self) -> &'static str {
        match self {
            PrState::Draft => "draft",
            PrState::Open => "abierto",
            PrState::Approved => "aprobado",
            PrState::ChangesRequested => "cambios pedidos",
            PrState::Merged => "mergeado",
            PrState::Closed => "cerrado",
        }
    }
}

#[derive(Clone, PartialEq, Debug)]
pub struct Pr {
    /// `#42` on GitHub, `!17` on GitLab.
    pub number: String,
    pub title: String,
    pub state: PrState,
    /// Web page of the PR/MR; empty when the CLI did not report one.
    pub url: String,
    /// CI of the branch's PR/MR only; list items leave it `None`.
    pub ci: Option<Ci>,
    /// Its failed checks; GitHub only.
    pub failed: Vec<Check>,
}

/// A check of a PR: its name and its page.
#[derive(Clone, PartialEq, Debug)]
pub struct Check {
    pub name: String,
    pub url: String,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Ci {
    Passed,
    Failed,
    Running,
}

fn gh_check(c: &Value) -> Ci {
    match (c["status"].as_str(), c["conclusion"].as_str(), c["state"].as_str()) {
        (_, Some("FAILURE" | "TIMED_OUT" | "CANCELLED" | "ACTION_REQUIRED" | "STARTUP_FAILURE"), _) | (_, _, Some("FAILURE" | "ERROR")) => Ci::Failed,
        (_, _, Some("PENDING" | "EXPECTED")) => Ci::Running,
        (Some(st), ..) if st != "COMPLETED" => Ci::Running,
        _ => Ci::Passed,
    }
}

/// GitHub `statusCheckRollup`: any failure wins, then anything unfinished; empty is no CI.
fn gh_ci(rollup: &Value) -> Option<Ci> {
    let all: Vec<Ci> = rollup.as_array().filter(|a| !a.is_empty())?.iter().map(gh_check).collect();
    [Ci::Failed, Ci::Running].into_iter().find(|c| all.contains(c)).or(Some(Ci::Passed))
}

/// The failed checks of a `statusCheckRollup`: check runs and commit statuses name things differently.
fn gh_failed(rollup: &Value) -> Vec<Check> {
    let text = |c: &Value, a: &str, b: &str| c[a].as_str().or(c[b].as_str()).unwrap_or_default().to_string();
    let failed = rollup.as_array().into_iter().flatten().filter(|c| gh_check(c) == Ci::Failed);
    failed.map(|c| Check { name: text(c, "name", "context"), url: text(c, "detailsUrl", "targetUrl") }).collect()
}

/// GitLab `head_pipeline.status`; skipped, manual or missing is no CI.
fn glab_ci(mr: &Value) -> Option<Ci> {
    match mr["head_pipeline"]["status"].as_str()? {
        "success" => Some(Ci::Passed),
        "failed" | "canceled" => Some(Ci::Failed),
        "running" | "pending" | "created" | "preparing" | "waiting_for_resource" | "scheduled" => Some(Ci::Running),
        _ => None,
    }
}

/// A failed GitLab pipeline as one check: its jobs are only looked up to send them (`ci`).
fn glab_failed(mr: &Value) -> Vec<Check> {
    let url = mr["head_pipeline"]["web_url"].as_str().filter(|_| glab_ci(mr) == Some(Ci::Failed));
    url.map(|url| Check { name: "Pipeline".into(), url: url.into() }).into_iter().collect()
}

/// Open PRs/MRs of the repository: the newest few, plus how many there are.
#[derive(Clone, PartialEq, Debug, Default)]
pub struct OpenPrs {
    pub list: Vec<Pr>,
    /// Capped at `PR_LIST_LIMIT`.
    pub total: usize,
}

/// Open PRs fetched to count them; at this many the panel shows "100+".
pub const PR_LIST_LIMIT: usize = 100;
/// Open PRs shown in the panel.
pub const PR_LIST_SHOWN: usize = 3;

#[derive(Clone, PartialEq, Debug)]
pub enum PrInfo {
    Unknown,
    None,
    Found(Pr),
    Error(String),
}

#[derive(Clone, PartialEq, Debug)]
pub struct FileStat {
    pub path: String,
    pub added: u32,
    pub removed: u32,
}

#[derive(Clone, PartialEq, Debug, Default)]
pub struct Changes {
    pub files: Vec<FileStat>,
    pub total_files: usize,
    pub added: u32,
    pub removed: u32,
    pub unpushed: Option<u32>,
}

#[derive(Clone, PartialEq, Debug)]
pub struct Spec {
    pub change: String,
    pub done: u32,
    pub total: u32,
    pub has_tasks: bool,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Step {
    Spec,
    Tasks(u32, u32),
    Pr,
    Review,
    Merge,
}

impl Step {
    pub fn label(self) -> String {
        match self {
            Step::Spec => "Spec".into(),
            Step::Tasks(d, t) => format!("Tareas {d}/{t}"),
            Step::Pr => "PR".into(),
            Step::Review => "Review".into(),
            Step::Merge => "Merge".into(),
        }
    }

    pub fn index(self) -> usize {
        match self {
            Step::Spec => 0,
            Step::Tasks(..) => 1,
            Step::Pr => 2,
            Step::Review => 3,
            Step::Merge => 4,
        }
    }
}

#[derive(Clone, PartialEq, Debug)]
pub struct Context {
    pub repo: PathBuf,
    pub branch: Option<String>,
    pub spec: Option<Spec>,
    pub changes: Option<Changes>,
    pub pr: PrInfo,
    pub open: OpenPrs,
    pub provider: Option<Provider>,
}

impl Context {
    pub fn step(&self) -> Step {
        step(self.spec.as_ref(), &self.pr)
    }
}

pub fn step(spec: Option<&Spec>, pr: &PrInfo) -> Step {
    match pr {
        PrInfo::Found(p) if p.state == PrState::Merged => Step::Merge,
        PrInfo::Found(p) if p.state != PrState::Closed => Step::Review,
        _ => match spec {
            Some(s) if !s.has_tasks => Step::Spec,
            Some(s) if s.done < s.total => Step::Tasks(s.done, s.total),
            _ => Step::Pr,
        },
    }
}

pub fn repo_root(dir: &Path) -> Option<PathBuf> {
    dir.ancestors().find(|d| d.join(".git").exists()).map(Path::to_path_buf)
}

/// Branch name from `.git/HEAD`; follows the `gitdir:` file of worktrees.
pub fn branch(repo: &Path) -> Option<String> {
    let dot_git = repo.join(".git");
    let git_dir = if dot_git.is_file() {
        let text = std::fs::read_to_string(&dot_git).ok()?;
        let dir = PathBuf::from(text.trim().strip_prefix("gitdir:")?.trim());
        if dir.is_absolute() { dir } else { repo.join(dir) }
    } else {
        dot_git
    };
    parse_head(&std::fs::read_to_string(git_dir.join("HEAD")).ok()?)
}

pub fn parse_head(head: &str) -> Option<String> {
    let head = head.trim();
    match head.strip_prefix("ref: refs/heads/") {
        Some(branch) => Some(branch.to_string()),
        None if head.len() >= 7 => Some(head[..7].to_string()),
        None => None,
    }
}

/// Most recently modified change under `openspec/changes/` (not `archive`).
pub fn openspec(repo: &Path) -> Option<Spec> {
    let changes = repo.join("openspec/changes");
    let newest = std::fs::read_dir(changes)
        .ok()?
        .flatten()
        .filter(|e| e.file_type().is_ok_and(|t| t.is_dir()) && e.file_name() != "archive")
        .max_by_key(|e| newest_mtime(&e.path()))?;
    let tasks = std::fs::read_to_string(newest.path().join("tasks.md")).ok();
    let (done, total) = tasks.as_deref().map(count_tasks).unwrap_or((0, 0));
    Some(Spec { change: newest.file_name().to_string_lossy().into_owned(), done, total, has_tasks: tasks.is_some() })
}

fn newest_mtime(dir: &Path) -> std::time::SystemTime {
    let own = std::fs::metadata(dir).and_then(|m| m.modified()).unwrap_or(std::time::UNIX_EPOCH);
    std::fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|e| e.metadata().and_then(|m| m.modified()).ok())
        .fold(own, std::cmp::max)
}

pub fn count_tasks(md: &str) -> (u32, u32) {
    md.lines().map(str::trim_start).fold((0, 0), |(d, t), l| {
        if l.starts_with("- [x]") || l.starts_with("- [X]") {
            (d + 1, t + 1)
        } else if l.starts_with("- [ ]") {
            (d, t + 1)
        } else {
            (d, t)
        }
    })
}

pub fn provider(remote: &str) -> Option<Provider> {
    let r = remote.to_lowercase();
    if r.contains("github") {
        Some(Provider::GitHub)
    } else if r.contains("gitlab") {
        Some(Provider::GitLab)
    } else {
        None
    }
}

/// `git diff --numstat` output; binary files (`-`) count as 0/0.
pub fn parse_numstat(out: &str) -> Changes {
    let mut c = Changes::default();
    for line in out.lines() {
        let mut parts = line.splitn(3, '\t');
        let (Some(a), Some(r), Some(path)) = (parts.next(), parts.next(), parts.next()) else { continue };
        let (added, removed) = (a.parse().unwrap_or(0), r.parse().unwrap_or(0));
        c.added += added;
        c.removed += removed;
        c.total_files += 1;
        c.files.push(FileStat { path: path.to_string(), added, removed });
    }
    c.files.sort_by_key(|f| std::cmp::Reverse(f.added + f.removed));
    c.files.truncate(30);
    c
}

/// The branch's PR, with its CI.
pub fn parse_gh(json: &str) -> Option<Pr> {
    let v: Value = serde_json::from_str(json).ok()?;
    let rollup = &v["statusCheckRollup"];
    Some(Pr { ci: gh_ci(rollup), failed: gh_failed(rollup), ..gh_pr(&v)? })
}

/// The branch's MR, with its CI.
pub fn parse_glab(json: &str) -> Option<Pr> {
    let v: Value = serde_json::from_str(json).ok()?;
    Some(Pr { ci: glab_ci(&v), failed: glab_failed(&v), ..glab_mr(&v)? })
}

/// A `gh pr list` / `glab mr list` JSON array: the newest `PR_LIST_SHOWN` and the count.
pub fn parse_list(json: &str, item: fn(&Value) -> Option<Pr>) -> Option<OpenPrs> {
    let v: Value = serde_json::from_str(json).ok()?;
    let all = v.as_array()?;
    let list = all.iter().filter_map(item).take(PR_LIST_SHOWN).collect();
    Some(OpenPrs { list, total: all.len() })
}

fn gh_pr(v: &Value) -> Option<Pr> {
    let state = match (v["state"].as_str()?, v["isDraft"].as_bool().unwrap_or(false), v["reviewDecision"].as_str()) {
        ("MERGED", ..) => PrState::Merged,
        ("CLOSED", ..) => PrState::Closed,
        (_, true, _) => PrState::Draft,
        (_, _, Some("APPROVED")) => PrState::Approved,
        (_, _, Some("CHANGES_REQUESTED")) => PrState::ChangesRequested,
        _ => PrState::Open,
    };
    Some(Pr { number: format!("#{}", v["number"].as_u64()?), title: v["title"].as_str()?.to_string(), state, url: v["url"].as_str().unwrap_or_default().into(), ci: None, failed: vec![] })
}

fn glab_mr(v: &Value) -> Option<Pr> {
    let draft = v["draft"].as_bool().or(v["work_in_progress"].as_bool()).unwrap_or(false);
    let state = match v["state"].as_str()? {
        "merged" => PrState::Merged,
        "closed" | "locked" => PrState::Closed,
        _ if draft => PrState::Draft,
        _ => PrState::Open,
    };
    Some(Pr { number: format!("!{}", v["iid"].as_u64()?), title: v["title"].as_str()?.to_string(), state, url: v["web_url"].as_str().unwrap_or_default().into(), ci: None, failed: vec![] })
}

/// Whether the CI of a branch just turned to failed. `last` keeps the branch and whether it
/// was failed; a lookup that got no answer changes nothing, so one failure tells only once.
pub fn ci_turned_red(last: &mut Option<(Option<String>, bool)>, ctx: &Context) -> bool {
    let failed = match &ctx.pr {
        PrInfo::Found(pr) => pr.ci == Some(Ci::Failed),
        PrInfo::None => false,
        PrInfo::Unknown | PrInfo::Error(_) => return false,
    };
    let before = last.replace((ctx.branch.clone(), failed));
    failed && before == Some((ctx.branch.clone(), false))
}

/// One line for a permission request: tool plus its main argument.
pub fn permission_summary(hook: &Value) -> Option<String> {
    let tool = hook["tool_name"].as_str()?;
    let input = &hook["tool_input"];
    let arg = ["command", "file_path", "url", "pattern", "path", "description", "prompt"]
        .iter()
        .find_map(|k| input[*k].as_str())
        .unwrap_or("");
    // Codex's apply_patch: its first line says nothing, the next one names the file.
    let arg = arg.strip_prefix("*** Begin Patch\n").unwrap_or(arg).trim_start_matches("*** ");
    let arg: String = arg.lines().next().unwrap_or("").chars().take(160).collect();
    Some(if arg.is_empty() { tool.to_string() } else { format!("{tool} · {arg}") })
}

/// What an agent's transcript says last (reads only the tail).
pub fn transcript_tail(agent: Agent, path: &Path) -> Transcript {
    let tail = (|| {
        let mut file = std::fs::File::open(path).ok()?;
        let len = file.metadata().ok()?.len();
        file.seek(SeekFrom::Start(len.saturating_sub(256 * 1024))).ok()?;
        let mut bytes = vec![];
        file.read_to_end(&mut bytes).ok()?;
        Some(String::from_utf8_lossy(&bytes).into_owned())
    })()
    .unwrap_or_default();
    match agent {
        Agent::Claude => Transcript { text: last_text_in(&tail), model: last_model_in(&tail), context: last_context_in(&tail), ..Transcript::default() },
        Agent::Codex => codex_tail(&tail),
    }
}

/// The same from a Codex rollout, which also has the running output total, the size of the
/// context window and the plan's limits.
fn codex_tail(jsonl: &str) -> Transcript {
    let mut t = Transcript::default();
    for v in jsonl.lines().rev().filter_map(|l| serde_json::from_str::<Value>(l).ok()) {
        let p = &v["payload"];
        match (v["type"].as_str(), p["type"].as_str()) {
            (Some("response_item"), Some("message")) if t.text.is_none() && p["role"] == "assistant" => {
                let parts: Vec<&str> = p["content"].as_array().into_iter().flatten().filter_map(|c| c["text"].as_str()).collect();
                t.text = Some(parts.join("\n").trim().to_string()).filter(|s| !s.is_empty());
            }
            (Some("event_msg"), Some("token_count")) => {
                let info = &p["info"];
                t.context = t.context.or(info["last_token_usage"]["input_tokens"].as_u64().filter(|n| *n > 0));
                t.generated = t.generated.or(info["total_token_usage"]["output_tokens"].as_u64());
                t.window = t.window.or(info["model_context_window"].as_u64());
                if t.limits == Limits::default() {
                    t.limits = Limits::read(Agent::Codex, &p["rate_limits"]);
                }
            }
            (Some("turn_context"), _) if t.model.is_none() => {
                let effort = p["effort"].as_str().or(p["collaboration_mode"]["settings"]["reasoning_effort"].as_str());
                t.model = p["model"].as_str().map(|m| effort.map_or(m.to_string(), |e| format!("{m} · {e}")));
            }
            _ => {}
        }
    }
    t
}

#[derive(Default, PartialEq, Debug)]
pub struct Transcript {
    pub text: Option<String>,
    /// "Fable 5.1 · high": the last reply's model and effort.
    pub model: Option<String>,
    /// Prompt size of the last reply: input + cache read + cache creation tokens.
    pub context: Option<u64>,
    /// Output tokens of every reply so far.
    pub generated: Option<u64>,
    /// Size of the context window, when the transcript says it.
    pub window: Option<u64>,
    /// The plan's limits, when the transcript has them.
    pub limits: Limits,
}

/// Prompt size of the last assistant reply with real usage (placeholders carry zeros).
pub fn last_context_in(jsonl: &str) -> Option<u64> {
    jsonl.lines().rev().find_map(|line| {
        let v: Value = serde_json::from_str(line).ok()?;
        if v["type"] != "assistant" {
            return None;
        }
        let u = &v["message"]["usage"];
        let n = ["input_tokens", "cache_read_input_tokens", "cache_creation_input_tokens"].iter().filter_map(|k| u[*k].as_u64()).sum::<u64>();
        (n > 0).then_some(n)
    })
}

/// Running sum of output tokens of one transcript, fed only the bytes added since the last call.
#[derive(Default, Debug)]
pub struct OutputSum {
    offset: u64,
    /// Replies already finished.
    done: u64,
    /// The reply being read: its id and output so far (every line of a reply repeats its usage).
    current: Option<(String, u64)>,
}

impl OutputSum {
    pub fn total(&self) -> u64 {
        self.done + self.current.as_ref().map_or(0, |(_, n)| *n)
    }

    /// Feed complete JSONL lines.
    pub fn feed(&mut self, lines: &str) {
        for line in lines.lines() {
            let Ok(v) = serde_json::from_str::<Value>(line) else { continue };
            if v["type"] != "assistant" {
                continue;
            }
            let (Some(id), Some(out)) = (v["message"]["id"].as_str(), v["message"]["usage"]["output_tokens"].as_u64()) else { continue };
            match self.current.as_mut() {
                Some((cur, n)) if cur == id => *n = out,
                _ => {
                    self.done += self.current.take().map_or(0, |(_, n)| n);
                    self.current = Some((id.to_string(), out));
                }
            }
        }
    }

    /// Read what `path` gained since the last call (from the start if it shrank).
    pub fn update(&mut self, path: &Path) -> Option<u64> {
        let mut file = std::fs::File::open(path).ok()?;
        let len = file.metadata().ok()?.len();
        if len < self.offset {
            *self = OutputSum::default();
        }
        file.seek(SeekFrom::Start(self.offset)).ok()?;
        let mut bytes = vec![];
        file.take(len - self.offset).read_to_end(&mut bytes).ok()?;
        // Only whole lines: a line still being written is read next time.
        let end = bytes.iter().rposition(|&b| b == b'\n').map_or(0, |i| i + 1);
        self.feed(&String::from_utf8_lossy(&bytes[..end]));
        self.offset += end as u64;
        Some(self.total())
    }
}

/// Claude Code compacts models with a bigger window near this size by default (at ~367k):
/// https://code.claude.com/docs/en/model-config#default-auto-compact-thresholds
const AUTO_COMPACT: u64 = 400_000;

/// What the context in use is measured against: the configured size, else the window the
/// hooks reported (200k, or 1M once past that, when they did not), up to `AUTO_COMPACT`
/// while the session has not gone past it.
pub fn context_window(used: u64, configured: Option<u64>, reported: Option<u64>) -> u64 {
    if let Some(w) = configured.filter(|w| *w > 0) {
        return w;
    }
    let size = reported.filter(|w| *w > 0).unwrap_or(if used > 200_000 { 1_000_000 } else { 200_000 });
    if used <= AUTO_COMPACT { size.min(AUTO_COMPACT) } else { size }
}

/// "950", "112k", "1M", "1.2M".
pub fn tokens_short(n: u64) -> String {
    match n {
        0..1_000 => n.to_string(),
        1_000..1_000_000 => format!("{}k", n / 1_000),
        _ if n % 1_000_000 < 50_000 => format!("{}M", n / 1_000_000),
        _ => format!("{:.1}M", n as f64 / 1_000_000.0),
    }
}

pub fn last_model_in(jsonl: &str) -> Option<String> {
    jsonl.lines().rev().find_map(|line| {
        let v: Value = serde_json::from_str(line).ok()?;
        if v["type"] != "assistant" {
            return None;
        }
        let model = model_name(v["message"]["model"].as_str()?);
        Some(match v["effort"].as_str() {
            Some(e) => format!("{model} · {e}"),
            None => model,
        })
    })
}

/// "claude-fable-5-1" → "Fable 5.1"; an id in another shape is shown as is.
pub fn model_name(id: &str) -> String {
    let mut parts = id.strip_prefix("claude-").unwrap_or(id).split('-');
    let (Some(family), Some(major)) = (parts.next(), parts.next()) else { return id.to_string() };
    if family.is_empty() || !major.chars().all(|c| c.is_ascii_digit()) {
        return id.to_string();
    }
    let mut name: String = family[..1].to_uppercase() + &family[1..];
    name.push(' ');
    name.push_str(major);
    // Version parts are 1-2 digits; a date suffix (20261001) is dropped.
    for p in parts.take_while(|p| p.len() <= 2 && p.chars().all(|c| c.is_ascii_digit())) {
        name.push('.');
        name.push_str(p);
    }
    name
}

pub fn last_text_in(jsonl: &str) -> Option<String> {
    jsonl.lines().rev().find_map(|line| {
        let v: Value = serde_json::from_str(line).ok()?;
        if v["type"] != "assistant" {
            return None;
        }
        let text: Vec<&str> = v["message"]["content"]
            .as_array()?
            .iter()
            .filter(|c| c["type"] == "text")
            .filter_map(|c| c["text"].as_str())
            .collect();
        let text = text.join("\n").trim().to_string();
        (!text.is_empty()).then_some(text)
    })
}

/// Run a command with stdin closed and a timeout; `Err` carries a short reason.
/// `PATH` plus Homebrew's bin dirs: launched from Finder, the app gets only
/// `/usr/bin:/bin:/usr/sbin:/sbin`, where `gh` and `glab` are not.
fn tool_path(current: Option<&str>) -> String {
    let mut dirs: Vec<&str> = current.unwrap_or("").split(':').filter(|d| !d.is_empty()).collect();
    for extra in ["/opt/homebrew/bin", "/usr/local/bin"] {
        if !dirs.contains(&extra) {
            dirs.push(extra);
        }
    }
    dirs.join(":")
}

pub fn run(program: &str, args: &[&str], dir: &Path, timeout: Duration) -> Result<String, String> {
    let mut child = Command::new(program)
        .args(args)
        .env("PATH", tool_path(std::env::var("PATH").ok().as_deref()))
        .current_dir(dir)
        .env("GH_PROMPT_DISABLED", "1")
        .env("GLAB_NO_PROMPT", "1")
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| {
            if e.kind() == std::io::ErrorKind::NotFound { format!("{program} no está instalado") } else { e.to_string() }
        })?;
    // Read while it runs: a child that fills the pipe (64 KB, less than many logs) stops.
    let (out, err) = (drain(child.stdout.take()), drain(child.stderr.take()));
    let end = Instant::now() + timeout;
    let status = loop {
        match child.try_wait() {
            Ok(Some(status)) => break status,
            Ok(None) if Instant::now() < end => std::thread::sleep(Duration::from_millis(20)),
            _ => {
                let _ = child.kill();
                let _ = child.wait();
                return Err(format!("{program}: tiempo agotado"));
            }
        }
    };
    let text = |t: std::thread::JoinHandle<Vec<u8>>| String::from_utf8_lossy(&t.join().unwrap_or_default()).into_owned();
    if status.success() { Ok(text(out)) } else { Err(error_line(&text(err))) }
}

fn drain(pipe: Option<impl Read + Send + 'static>) -> std::thread::JoinHandle<Vec<u8>> {
    std::thread::spawn(move || {
        let mut buf = vec![];
        if let Some(mut p) = pipe {
            let _ = p.read_to_end(&mut buf);
        }
        buf
    })
}

/// The line of a failed command's stderr to show: the first one that is not
/// blank, a deprecation warning, or glab's bare ` ERROR ` banner, any of which
/// would hide the real error.
fn error_line(stderr: &str) -> String {
    stderr
        .lines()
        .map(str::trim)
        .find(|l| !l.is_empty() && *l != "ERROR" && !l.to_uppercase().starts_with("DEPRECATION WARNING"))
        .unwrap_or("error")
        .to_string()
}

fn git(repo: &Path, args: &[&str]) -> Option<String> {
    run("git", args, repo, Duration::from_secs(5)).ok()
}

/// What changes are measured against: the merge base with the remote default branch, else `HEAD`.
pub fn diff_base(repo: &Path) -> String {
    ["origin/HEAD", "origin/main", "origin/master"]
        .iter()
        .find_map(|b| git(repo, &["merge-base", "HEAD", b]))
        .map_or_else(|| "HEAD".to_string(), |s| s.trim().to_string())
}

fn changes(repo: &Path) -> Option<Changes> {
    // Working tree against the merge base, so uncommitted work counts too.
    let numstat = git(repo, &["diff", "--numstat", &diff_base(repo)])?;
    let mut c = parse_numstat(&numstat);
    c.unpushed = git(repo, &["rev-list", "--count", "@{u}..HEAD"]).and_then(|s| s.trim().parse().ok());
    Some(c)
}

fn pull_request(repo: &Path, provider: Option<Provider>) -> PrInfo {
    let timeout = Duration::from_secs(15);
    match provider {
        Some(Provider::GitHub) => {
            match run("gh", &["pr", "view", "--json", "number,title,state,isDraft,reviewDecision,url,statusCheckRollup"], repo, timeout) {
                Ok(json) => parse_gh(&json).map_or(PrInfo::Error("respuesta de gh no válida".into()), PrInfo::Found),
                Err(e) if e.contains("no pull requests found") => PrInfo::None,
                Err(e) => PrInfo::Error(e),
            }
        }
        Some(Provider::GitLab) => match run("glab", &["mr", "view", "-F", "json"], repo, timeout) {
            Ok(json) => parse_glab(&json).map_or(PrInfo::Error("respuesta de glab no válida".into()), PrInfo::Found),
            Err(e) if e.to_lowercase().contains("no open merge request") || e.contains("404") => PrInfo::None,
            Err(e) => PrInfo::Error(e),
        },
        None => PrInfo::Unknown,
    }
}

/// Open PRs/MRs of the repo, newest first; empty when the CLI is missing or fails.
fn open_prs(repo: &Path, provider: Option<Provider>) -> OpenPrs {
    let timeout = Duration::from_secs(15);
    let limit = PR_LIST_LIMIT.to_string();
    let (out, item): (_, fn(&Value) -> Option<Pr>) = match provider {
        Some(Provider::GitHub) => (
            run("gh", &["pr", "list", "--state", "open", "--limit", &limit, "--json", "number,title,state,isDraft,reviewDecision,url"], repo, timeout),
            gh_pr,
        ),
        Some(Provider::GitLab) => (run("glab", &["mr", "list", "-F", "json", "--per-page", &limit], repo, timeout), glab_mr),
        None => return OpenPrs::default(),
    };
    out.ok().and_then(|json| parse_list(&json, item)).unwrap_or_default()
}

pub enum Request {
    /// Current panes and their shell pids.
    Panes(Vec<(PaneId, u32)>),
    /// Recompute git data for this pane's repo now (a Claude turn ended).
    Refresh(PaneId),
    /// Panes on screen (the active tab); only these are polled.
    Visible(Vec<PaneId>),
    /// The window got the focus back, maybe from merging a PR in the browser: look up the
    /// PRs of the panes on screen now.
    Focused,
    /// Read the agent's last message, model and numbers from this transcript.
    Transcript(PaneId, Agent, PathBuf),
}

pub enum Update {
    /// `None`: the pane left git, so its last context no longer applies.
    Context(PaneId, Option<Box<Context>>),
    Transcript(PaneId, Transcript),
}

struct RepoState {
    /// Panes that already received the current `ctx`.
    sent: Vec<PaneId>,
    git_at: Option<Instant>,
    pr_at: Option<(Instant, Option<String>)>,
    ctx: Option<Context>,
}

const GIT_EVERY: Duration = Duration::from_secs(5);
const PR_EVERY: Duration = Duration::from_secs(120);
/// Coming back to the window looks up PRs again if the last lookup is older than this.
const FOCUS_EVERY: Duration = Duration::from_secs(5);

/// Start the worker; `send` delivers updates to the UI (returns false to stop).
pub fn spawn(send: impl Fn(Update) -> bool + Send + 'static, cwd_of: fn(u32) -> Option<PathBuf>) -> Sender<Request> {
    let (tx, rx) = channel();
    std::thread::Builder::new()
        .name("context".into())
        .spawn(move || worker(rx, send, cwd_of, |repo, prov| (pull_request(repo, prov), open_prs(repo, prov)), PR_EVERY))
        .expect("spawn context thread");
    tx
}

fn worker(
    rx: Receiver<Request>,
    send: impl Fn(Update) -> bool,
    cwd_of: fn(u32) -> Option<PathBuf>,
    lookup: impl Fn(&Path, Option<Provider>) -> (PrInfo, OpenPrs),
    pr_every: Duration,
) {
    let mut panes: Vec<(PaneId, u32)> = vec![];
    let mut repos: HashMap<PathBuf, RepoState> = HashMap::new();
    // Repo each pane was last seen in.
    let mut last_repo: HashMap<PaneId, PathBuf> = HashMap::new();
    let mut urgent: Vec<PaneId> = vec![];
    let mut visible: Vec<PaneId> = vec![];
    // When to look up a pane's PR again although it is hidden: after a turn, as a push may
    // have started CI, and then while CI runs.
    let mut follow: HashMap<PaneId, Instant> = HashMap::new();
    let mut sums: HashMap<PathBuf, OutputSum> = HashMap::new();
    loop {
        let mut focused = false;
        match rx.recv_timeout(Duration::from_secs(1)) {
            Ok(Request::Panes(p)) => panes = p,
            Ok(Request::Refresh(id)) => {
                urgent.push(id);
                follow.insert(id, Instant::now() + pr_every);
            }
            Ok(Request::Visible(v)) => visible = v,
            Ok(Request::Focused) => focused = true,
            Ok(Request::Transcript(id, agent, path)) => {
                let mut t = transcript_tail(agent, &path);
                if agent == Agent::Claude {
                    t.generated = sums.entry(path.clone()).or_default().update(&path);
                }
                if t != Transcript::default() && !send(Update::Transcript(id, t)) {
                    return;
                }
            }
            Err(std::sync::mpsc::RecvTimeoutError::Timeout) => {}
            Err(_) => return,
        }
        follow.retain(|id, _| panes.iter().any(|(p, _)| p == id));
        let late: Vec<PaneId> = follow.iter().filter(|(_, due)| **due <= Instant::now()).map(|(id, _)| *id).collect();
        // Group on-screen, just-finished and followed panes by repository; a pane that left
        // git is told so once. Other hidden panes keep their last context until shown.
        let mut by_repo: HashMap<PathBuf, Vec<PaneId>> = HashMap::new();
        for &(id, pid) in panes.iter().filter(|(id, _)| visible.contains(id) || urgent.contains(id) || late.contains(id)) {
            let Some(cwd) = cwd_of(pid) else { continue };
            let root = repo_root(&cwd);
            let prev = match &root {
                Some(r) => last_repo.insert(id, r.clone()),
                None => last_repo.remove(&id),
            };
            // Moved: the old repo's context must be sent again if the pane comes back.
            if prev != root && let Some(st) = prev.as_ref().and_then(|p| repos.get_mut(p)) {
                st.sent.retain(|p| *p != id);
            }
            match root {
                Some(root) => by_repo.entry(root).or_default().push(id),
                None => {
                    follow.remove(&id);
                    if prev.is_some() && !send(Update::Context(id, None)) {
                        return;
                    }
                }
            }
        }
        // Repos of hidden panes keep their state, so showing them again does not
        // refetch the PR at once. shortcut: one entry per repo seen this session.
        for (repo, ids) in by_repo {
            let st = repos.entry(repo.clone()).or_insert(RepoState { sent: vec![], git_at: None, pr_at: None, ctx: None });
            // A pane shown again gets the cached context right away.
            if let Some(ctx) = &st.ctx {
                let new: Vec<PaneId> = ids.iter().copied().filter(|id| !st.sent.contains(id)).collect();
                for id in new {
                    if !send(Update::Context(id, Some(Box::new(ctx.clone())))) {
                        return;
                    }
                    st.sent.push(id);
                }
            }
            let forced = ids.iter().any(|id| urgent.contains(id));
            let live = forced || ids.iter().any(|id| visible.contains(id));
            let git_due = live && st.git_at.is_none_or(|t| t.elapsed() >= GIT_EVERY);
            let branch_now = branch(&repo);
            let pr_due = forced
                || st.pr_at.as_ref().is_none_or(|(t, b)| t.elapsed() >= pr_every || live && focused && t.elapsed() >= FOCUS_EVERY || *b != branch_now);
            if !forced && !git_due && !pr_due {
                continue;
            }
            let remote = git(&repo, &["remote", "get-url", "origin"]).unwrap_or_default();
            let prov = provider(&remote);
            let prev = st.ctx.as_ref().map_or((PrInfo::Unknown, OpenPrs::default()), |c| (c.pr.clone(), c.open.clone()));
            let (pr, open) = if pr_due {
                st.pr_at = Some((Instant::now(), branch_now.clone()));
                lookup(&repo, prov)
            } else {
                prev
            };
            if pr_due {
                let running = |pr: &PrInfo| matches!(pr, PrInfo::Found(pr) if pr.ci == Some(Ci::Running));
                // One failed lookup (no network) does not end the wait.
                let keep = running(&pr) || matches!(pr, PrInfo::Error(_)) && st.ctx.as_ref().is_some_and(|c| running(&c.pr));
                for id in &ids {
                    if keep {
                        follow.insert(*id, Instant::now() + pr_every);
                    } else if late.contains(id) {
                        follow.remove(id);
                    }
                }
            }
            let ctx = Context {
                repo: repo.clone(),
                branch: branch_now,
                spec: openspec(&repo),
                changes: changes(&repo),
                pr,
                open,
                provider: prov,
            };
            st.git_at = Some(Instant::now());
            if st.ctx.as_ref() != Some(&ctx) {
                st.ctx = Some(ctx.clone());
                st.sent.clear();
                for id in &ids {
                    if !send(Update::Context(*id, Some(Box::new(ctx.clone())))) {
                        return;
                    }
                    st.sent.push(*id);
                }
            }
        }
        urgent.clear();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn spec(done: u32, total: u32, has_tasks: bool) -> Spec {
        Spec { change: "x".into(), done, total, has_tasks }
    }

    fn pr(state: PrState) -> PrInfo {
        PrInfo::Found(Pr { number: "#1".into(), title: "t".into(), state, url: String::new(), ci: None, failed: vec![] })
    }

    #[test]
    fn pipeline() {
        assert_eq!(step(Some(&spec(0, 0, false)), &PrInfo::None), Step::Spec);
        assert_eq!(step(Some(&spec(7, 12, true)), &PrInfo::None), Step::Tasks(7, 12));
        assert_eq!(step(Some(&spec(12, 12, true)), &PrInfo::None), Step::Pr);
        assert_eq!(step(None, &PrInfo::None), Step::Pr);
        assert_eq!(step(Some(&spec(3, 12, true)), &pr(PrState::Open)), Step::Review);
        assert_eq!(step(None, &pr(PrState::Merged)), Step::Merge);
        assert_eq!(step(None, &pr(PrState::Closed)), Step::Pr);
    }

    #[test]
    fn head_and_tasks() {
        assert_eq!(parse_head("ref: refs/heads/feat/x\n"), Some("feat/x".into()));
        assert_eq!(parse_head("0a09939abcdef"), Some("0a09939".into()));
        assert_eq!(count_tasks("## 1\n- [x] 1.1 a\n  - [ ] 1.2 b\n- [X] c\ntext"), (2, 3));
    }

    #[test]
    fn error_line_skips_deprecation_warnings() {
        let stderr = "DEPRECATION WARNING: The environment variable NO_PROMPT has been deprecated.\n\nno open merge request\n";
        assert_eq!(error_line(stderr), "no open merge request");
        assert_eq!(error_line("  boom  \nmore"), "boom");
        assert_eq!(error_line("DEPRECATION WARNING: x\n"), "error");
        assert_eq!(error_line(""), "error");
        let glab = "          \n   ERROR  \n          \n  404 Not Found.                    \n";
        assert_eq!(error_line(glab), "404 Not Found.");
    }

    #[test]
    fn tool_path_adds_homebrew() {
        assert_eq!(tool_path(Some("/usr/bin:/bin")), "/usr/bin:/bin:/opt/homebrew/bin:/usr/local/bin");
        assert_eq!(tool_path(Some("/opt/homebrew/bin:/usr/bin")), "/opt/homebrew/bin:/usr/bin:/usr/local/bin");
        assert_eq!(tool_path(None), "/opt/homebrew/bin:/usr/local/bin");
    }

    #[test]
    fn polls_only_visible_panes() {
        static ROOT: std::sync::OnceLock<PathBuf> = std::sync::OnceLock::new();
        let root = ROOT.get_or_init(|| std::env::temp_dir().join(format!("cardumen-visible-{}", std::process::id())));
        std::fs::create_dir_all(root).unwrap();
        assert!(Command::new("git").args(["init", "-q"]).current_dir(root).status().unwrap().success());
        fn cwd(_: u32) -> Option<PathBuf> {
            ROOT.get().cloned()
        }
        let (out_tx, out) = channel();
        let tx = spawn(move |u| out_tx.send(u).is_ok(), cwd);
        let next = || match out.recv_timeout(Duration::from_secs(5)) {
            Ok(Update::Context(id, _)) => Some(id),
            _ => None,
        };
        tx.send(Request::Panes(vec![(1, 0), (2, 0)])).unwrap();
        tx.send(Request::Visible(vec![1])).unwrap();
        assert_eq!(next(), Some(1));
        // Pane 2 (same repo) is hidden: nothing for it until it is shown.
        assert_eq!(out.recv_timeout(Duration::from_millis(1500)).ok().map(|_| ()), None);
        tx.send(Request::Visible(vec![2])).unwrap();
        assert_eq!(next(), Some(2));
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn follows_ci_of_a_hidden_pane_until_it_settles() {
        static ROOT: std::sync::OnceLock<PathBuf> = std::sync::OnceLock::new();
        let root = ROOT.get_or_init(|| std::env::temp_dir().join(format!("cardumen-follow-{}", std::process::id())));
        std::fs::create_dir_all(root).unwrap();
        assert!(Command::new("git").args(["init", "-q"]).current_dir(root).status().unwrap().success());
        let (out_tx, out) = channel();
        let (looked_tx, looked) = channel();
        let (tx, rx) = channel();
        // Right after the push CI has not started; then it runs, one lookup fails, and it ends.
        let answers = std::cell::RefCell::new(vec![Some(Ci::Failed), None, Some(Ci::Running), Some(Ci::Running), Some(Ci::Passed)]);
        let lookup = move |_: &Path, _: Option<Provider>| {
            looked_tx.send(()).unwrap();
            let found = |ci| PrInfo::Found(Pr { number: "#1".into(), title: "t".into(), state: PrState::Open, url: String::new(), ci, failed: vec![] });
            let pr = match answers.borrow_mut().pop() {
                Some(None) => PrInfo::Error("sin red".into()),
                Some(ci) => found(ci),
                None => found(Some(Ci::Failed)),
            };
            (pr, OpenPrs::default())
        };
        std::thread::spawn(move || worker(rx, move |u| out_tx.send(u).is_ok(), |_| ROOT.get().cloned(), lookup, Duration::from_millis(100)));
        tx.send(Request::Panes(vec![(1, 0)])).unwrap();
        // Hidden and no turn yet: nothing is looked up.
        assert!(looked.recv_timeout(Duration::from_millis(1200)).is_err());
        tx.send(Request::Refresh(1)).unwrap();
        for i in 0..5 {
            assert!(looked.recv_timeout(Duration::from_secs(5)).is_ok(), "lookup {i}");
        }
        // Failed: it stops.
        assert!(looked.recv_timeout(Duration::from_millis(2500)).is_err());
        let last = out.try_iter().filter_map(|u| if let Update::Context(1, c) = u { c } else { None }).last().unwrap();
        assert!(matches!(last.pr, PrInfo::Found(pr) if pr.ci == Some(Ci::Failed)));
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn focus_looks_up_prs_at_most_every_few_seconds() {
        static ROOT: std::sync::OnceLock<PathBuf> = std::sync::OnceLock::new();
        let root = ROOT.get_or_init(|| std::env::temp_dir().join(format!("cardumen-focus-{}", std::process::id())));
        std::fs::create_dir_all(root).unwrap();
        assert!(Command::new("git").args(["init", "-q"]).current_dir(root).status().unwrap().success());
        let (looked_tx, looked) = channel();
        let (tx, rx) = channel();
        let lookup = move |_: &Path, _: Option<Provider>| {
            looked_tx.send(()).unwrap();
            (PrInfo::None, OpenPrs::default())
        };
        std::thread::spawn(move || worker(rx, |_| true, |_| ROOT.get().cloned(), lookup, PR_EVERY));
        tx.send(Request::Panes(vec![(1, 0)])).unwrap();
        tx.send(Request::Visible(vec![1])).unwrap();
        assert!(looked.recv_timeout(Duration::from_secs(5)).is_ok());
        // Just looked up: switching windows back and forth does not repeat it.
        tx.send(Request::Focused).unwrap();
        assert!(looked.recv_timeout(FOCUS_EVERY).is_err());
        tx.send(Request::Focused).unwrap();
        assert!(looked.recv_timeout(Duration::from_secs(5)).is_ok());
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn a_failure_tells_once() {
        let ctx = |branch: &str, pr: PrInfo| Context { repo: "/r".into(), branch: Some(branch.into()), spec: None, changes: None, pr, open: OpenPrs::default(), provider: None };
        let ci = |ci| match pr(PrState::Open) {
            PrInfo::Found(p) => PrInfo::Found(Pr { ci, ..p }),
            other => other,
        };
        let mut last = None;
        let mut red = |branch: &str, pr: PrInfo| ci_turned_red(&mut last, &ctx(branch, pr));
        // Already failed when first seen: old news.
        assert!(!red("a", ci(Some(Ci::Failed))));
        assert!(!red("a", ci(Some(Ci::Running))));
        assert!(red("a", ci(Some(Ci::Failed))));
        assert!(!red("a", ci(Some(Ci::Failed))));
        assert!(!red("a", PrInfo::Error("sin red".into())));
        assert!(!red("a", ci(Some(Ci::Failed))), "same failure after a lookup error");
        assert!(!red("b", ci(Some(Ci::Failed))), "another branch");
        // CI that failed before it was ever seen running.
        assert!(!red("b", ci(None)));
        assert!(red("b", ci(Some(Ci::Failed))));
    }

    #[test]
    fn run_reads_more_than_a_pipe_holds() {
        let out = run("head", &["-c", "300000", "/dev/zero"], Path::new("/"), Duration::from_secs(5)).unwrap();
        assert_eq!(out.len(), 300_000);
        assert_eq!(run("sleep", &["5"], Path::new("/"), Duration::from_millis(50)), Err("sleep: tiempo agotado".into()));
        assert_eq!(run("sh", &["-c", "echo boom >&2; exit 1"], Path::new("/"), Duration::from_secs(5)), Err("boom".into()));
    }

    #[test]
    fn failed_checks_have_name_and_link() {
        let json = r#"{"number":49,"title":"t","state":"OPEN","statusCheckRollup":[
            {"__typename":"CheckRun","name":"Clippy and tests","status":"COMPLETED","conclusion":"FAILURE","detailsUrl":"https://github.com/o/r/actions/runs/1/job/2"},
            {"__typename":"CheckRun","name":"Lint","status":"COMPLETED","conclusion":"SUCCESS","detailsUrl":"https://github.com/o/r/actions/runs/1/job/3"},
            {"__typename":"StatusContext","context":"Vercel","state":"FAILURE","targetUrl":"https://vercel.com/x"}]}"#;
        let check = |name: &str, url: &str| Check { name: name.into(), url: url.into() };
        assert_eq!(parse_gh(json).unwrap().failed, [check("Clippy and tests", "https://github.com/o/r/actions/runs/1/job/2"), check("Vercel", "https://vercel.com/x")]);
    }

    #[test]
    fn context_follows_the_pane_between_directories() {
        static CWD: std::sync::Mutex<Option<PathBuf>> = std::sync::Mutex::new(None);
        fn cwd(_: u32) -> Option<PathBuf> {
            CWD.lock().unwrap().clone()
        }
        let root = std::env::temp_dir().join(format!("cardumen-moves-{}", std::process::id()));
        let (a, b, outside) = (root.join("a"), root.join("b"), root.join("outside"));
        for dir in [&a, &b, &outside] {
            std::fs::create_dir_all(dir).unwrap();
        }
        for repo in [&a, &b] {
            assert!(Command::new("git").args(["init", "-q"]).current_dir(repo).status().unwrap().success());
        }
        let (out_tx, out) = channel();
        let tx = spawn(move |u| out_tx.send(u).is_ok(), cwd);
        *CWD.lock().unwrap() = Some(a.clone());
        tx.send(Request::Panes(vec![(1, 0)])).unwrap();
        tx.send(Request::Visible(vec![1])).unwrap();
        // Repo of the next update; `None` when the pane is told it left git.
        let next = || match out.recv_timeout(Duration::from_secs(5)) {
            Ok(Update::Context(1, ctx)) => ctx.map(|c| c.repo),
            _ => panic!("no context update"),
        };
        assert_eq!(next(), Some(a.clone()));
        for (dir, repo) in [(&outside, None), (&a, Some(&a)), (&b, Some(&b)), (&a, Some(&a))] {
            *CWD.lock().unwrap() = Some(dir.clone());
            assert_eq!(next(), repo.cloned());
        }
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn this_repo() {
        let repo = repo_root(Path::new(env!("CARGO_MANIFEST_DIR"))).unwrap();
        assert!(branch(&repo).is_some());
    }

    #[test]
    fn openspec_skips_archive() {
        // Fixture dir, not this repo: its active changes come and go.
        let root = std::env::temp_dir().join(format!("cardumen-openspec-{}", std::process::id()));
        let changes = root.join("openspec/changes");
        std::fs::create_dir_all(changes.join("archive/old")).unwrap();
        std::fs::create_dir_all(changes.join("feat-x")).unwrap();
        std::fs::write(changes.join("feat-x/tasks.md"), "- [x] a\n- [ ] b\n").unwrap();
        let spec = openspec(&root).unwrap();
        assert_eq!((spec.change.as_str(), spec.done, spec.total), ("feat-x", 1, 2));
        std::fs::remove_dir_all(changes.join("feat-x")).unwrap();
        assert!(openspec(&root).is_none());
        std::fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn providers_and_numstat() {
        assert_eq!(provider("git@github.com:a/b.git"), Some(Provider::GitHub));
        assert_eq!(provider("https://gitlab.toku.cl/team/app.git"), Some(Provider::GitLab));
        assert_eq!(provider("ssh://git@example.com/x"), None);
        let c = parse_numstat("10\t2\tsrc/a.rs\n-\t-\tlogo.png\n100\t0\tsrc/b.rs\n");
        assert_eq!((c.total_files, c.added, c.removed), (3, 110, 2));
        assert_eq!(c.files[0].path, "src/b.rs");
    }

    #[test]
    fn ci_state() {
        let gh = |rollup: &str| parse_gh(&format!(r#"{{"number":1,"title":"t","state":"OPEN","statusCheckRollup":{rollup}}}"#)).unwrap().ci;
        let run = |status: &str, conclusion: &str| format!(r#"{{"__typename":"CheckRun","status":"{status}","conclusion":"{conclusion}"}}"#);
        let (ok, bad, busy) = (run("COMPLETED", "SUCCESS"), run("COMPLETED", "FAILURE"), run("IN_PROGRESS", ""));
        assert_eq!(gh(&format!("[{ok},{bad},{busy}]")), Some(Ci::Failed));
        assert_eq!(gh(&format!("[{ok},{busy}]")), Some(Ci::Running));
        assert_eq!(gh(&format!(r#"[{ok},{},{{"__typename":"StatusContext","state":"SUCCESS"}}]"#, run("COMPLETED", "SKIPPED"))), Some(Ci::Passed));
        assert_eq!(gh(r#"[{"__typename":"StatusContext","state":"PENDING"}]"#), Some(Ci::Running));
        assert_eq!(gh(r#"[{"__typename":"StatusContext","state":"ERROR"}]"#), Some(Ci::Failed));
        assert_eq!(gh("[]"), None);
        assert_eq!(parse_gh(r#"{"number":1,"title":"t","state":"OPEN"}"#).unwrap().ci, None);
        let gl = |status: &str| parse_glab(&format!(r#"{{"iid":1,"title":"t","state":"opened","head_pipeline":{{"status":"{status}"}}}}"#)).unwrap().ci;
        assert_eq!(gl("running"), Some(Ci::Running));
        assert_eq!(gl("failed"), Some(Ci::Failed));
        assert_eq!(gl("success"), Some(Ci::Passed));
        assert_eq!(gl("manual"), None);
        assert_eq!(parse_glab(r#"{"iid":1,"title":"t","state":"opened"}"#).unwrap().ci, None);
        let failed = |status: &str| parse_glab(&format!(r#"{{"iid":1,"title":"t","state":"opened","head_pipeline":{{"status":"{status}","web_url":"https://gl.dev/a/-/pipelines/7"}}}}"#)).unwrap().failed;
        assert_eq!(failed("failed"), [Check { name: "Pipeline".into(), url: "https://gl.dev/a/-/pipelines/7".into() }]);
        assert_eq!(failed("running"), []);
        // The open list never carries CI.
        let list = parse_list(&format!(r#"[{{"number":1,"title":"t","state":"OPEN","statusCheckRollup":[{bad}]}}]"#), gh_pr).unwrap();
        assert_eq!(list.list[0].ci, None);
    }

    #[test]
    fn pr_json() {
        let gh = r#"{"isDraft":false,"number":42,"reviewDecision":"CHANGES_REQUESTED","state":"OPEN","title":"Add panel","url":"https://github.com/a/b/pull/42"}"#;
        let url = "https://github.com/a/b/pull/42".to_string();
        assert_eq!(parse_gh(gh).unwrap(), Pr { number: "#42".into(), title: "Add panel".into(), state: PrState::ChangesRequested, url, ci: None, failed: vec![] });
        let gh = r#"{"isDraft":true,"number":7,"reviewDecision":"","state":"OPEN","title":"wip"}"#;
        assert_eq!(parse_gh(gh).unwrap().state, PrState::Draft);
        let gl = r#"{"iid":17,"title":"Fix","state":"opened","draft":false,"web_url":"https://gl.dev/a/-/merge_requests/17"}"#;
        assert_eq!(parse_glab(gl).unwrap().url, "https://gl.dev/a/-/merge_requests/17");
        assert_eq!(parse_glab(gl).unwrap().state, PrState::Open);
        assert_eq!(parse_glab(r#"{"iid":3,"title":"x","state":"merged"}"#).unwrap().state, PrState::Merged);
    }

    #[test]
    fn pr_lists_keep_newest_three_and_count() {
        let item = |n: u32| format!(r#"{{"number":{n},"title":"t{n}","state":"OPEN","isDraft":false,"reviewDecision":""}}"#);
        let json = format!("[{}]", (1..=5).rev().map(item).collect::<Vec<_>>().join(","));
        let open = parse_list(&json, gh_pr).unwrap();
        assert_eq!(open.total, 5);
        assert_eq!(open.list.iter().map(|p| p.number.as_str()).collect::<Vec<_>>(), ["#5", "#4", "#3"]);
        let gl = r#"[{"iid":9,"title":"a","state":"opened"},{"iid":8,"title":"b","state":"opened","draft":true}]"#;
        let open = parse_list(gl, glab_mr).unwrap();
        assert_eq!((open.total, open.list[1].state), (2, PrState::Draft));
        assert_eq!(parse_list("[]", gh_pr).unwrap(), OpenPrs::default());
    }

    #[test]
    fn codex_rollout() {
        let rollout = [
            r#"{"type":"turn_context","payload":{"model":"gpt-5-codex","effort":"high","collaboration_mode":{"settings":{"reasoning_effort":null}}}}"#,
            r#"{"type":"response_item","payload":{"type":"message","role":"assistant","content":[{"type":"output_text","text":"Primero."}]}}"#,
            r#"{"type":"event_msg","payload":{"type":"token_count","info":{"total_token_usage":{"output_tokens":67},"last_token_usage":{"input_tokens":12345,"cached_input_tokens":1000},"model_context_window":258400},"rate_limits":{"limit_id":"codex","primary":{"used_percent":37.4,"window_minutes":300,"resets_at":1999999999},"secondary":null}}}"#,
            r#"{"type":"response_item","payload":{"type":"message","role":"assistant","content":[{"type":"output_text","text":"Listo."}]}}"#,
            r#"{"type":"response_item","payload":{"type":"message","role":"user","content":[{"type":"input_text","text":"gracias"}]}}"#,
            r#"{"type":"event_msg","payload":{"type":"token_count","info":null,"rate_limits":null}}"#,
            "{\"cut",
        ];
        let t = codex_tail(&rollout.join("\n"));
        assert_eq!((t.text.as_deref(), t.model.as_deref()), (Some("Listo."), Some("gpt-5-codex · high")));
        assert_eq!((t.context, t.generated, t.window), (Some(12_345), Some(67), Some(258_400)));
        assert_eq!(t.limits.of(Agent::Codex, 0).len(), 1);
        assert_eq!(codex_tail(""), Transcript::default());
        let patch: Value = serde_json::json!({"tool_name":"apply_patch","tool_input":{"command":"*** Begin Patch\n*** Update File: src/a.rs\n@@"}});
        assert_eq!(permission_summary(&patch).as_deref(), Some("apply_patch · Update File: src/a.rs"));
    }

    #[test]
    fn hook_and_transcript() {
        let hook: Value = serde_json::from_str(r#"{"tool_name":"Bash","tool_input":{"command":"git push origin main\nmore"}}"#).unwrap();
        assert_eq!(permission_summary(&hook).unwrap(), "Bash · git push origin main");
        let jsonl = [
            r#"{"type":"assistant","message":{"content":[{"type":"text","text":"first"}]}}"#,
            r#"{"type":"user","message":{"content":"hi"}}"#,
            r#"{"type":"assistant","message":{"content":[{"type":"thinking","thinking":"x"},{"type":"text","text":"Listo. ¿Hago el PR?"}]}}"#,
            r#"{"type":"assistant","message":{"content":[{"type":"tool_use","name":"Bash"}]}}"#,
        ]
        .join("\n");
        assert_eq!(last_text_in(&jsonl).unwrap(), "Listo. ¿Hago el PR?");
        assert_eq!(last_model_in(&jsonl), None);
        let with_model = jsonl + "\n" + r#"{"type":"assistant","effort":"high","message":{"model":"claude-fable-5-1","content":[]}}"#;
        assert_eq!(last_model_in(&with_model).unwrap(), "Fable 5.1 · high");
        assert_eq!(model_name("claude-opus-5-5"), "Opus 5.5");
        assert_eq!(model_name("claude-sonnet-5-5-20261001"), "Sonnet 5.5");
        assert_eq!(model_name("gpt-x"), "gpt-x");
    }

    #[test]
    fn context_and_output_tokens() {
        let reply = |id: &str, input: u64, read: u64, created: u64, out: u64| {
            format!(r#"{{"type":"assistant","message":{{"id":"{id}","usage":{{"input_tokens":{input},"cache_read_input_tokens":{read},"cache_creation_input_tokens":{created},"output_tokens":{out}}}}}}}"#)
        };
        // Two lines of reply a (the second has the final count), then b, then a zero placeholder.
        let jsonl = [reply("a", 2, 90_000, 8_000, 10), reply("a", 2, 90_000, 8_000, 300), r#"{"type":"user"}"#.to_string(), reply("b", 1, 99_000, 999, 50), reply("z", 0, 0, 0, 0)].join("\n");
        assert_eq!(last_context_in(&jsonl), Some(100_000));
        let mut sum = OutputSum::default();
        sum.feed(&jsonl);
        assert_eq!(sum.total(), 350);

        // Incremental from a file: a half-written line waits; a rewrite starts over.
        let path = std::env::temp_dir().join(format!("cardumen-sum-{}.jsonl", std::process::id()));
        std::fs::write(&path, format!("{}\n{}", reply("a", 1, 1, 1, 40), &reply("b", 1, 1, 1, 7)[..20])).unwrap();
        let mut sum = OutputSum::default();
        assert_eq!(sum.update(&path), Some(40));
        std::fs::write(&path, format!("{}\n{}\n", reply("a", 1, 1, 1, 40), reply("b", 1, 1, 1, 7))).unwrap();
        assert_eq!(sum.update(&path), Some(47));
        assert_eq!(sum.update(&path), Some(47), "nothing new, nothing added");
        std::fs::write(&path, format!("{}\n", reply("c", 1, 1, 1, 5))).unwrap();
        assert_eq!(sum.update(&path), Some(5));
        let _ = std::fs::remove_file(&path);

        assert_eq!(tokens_short(950), "950");
        assert_eq!(tokens_short(112_400), "112k");
        assert_eq!(tokens_short(1_000_000), "1M");
        assert_eq!(tokens_short(1_250_000), "1.2M");
    }

    #[test]
    fn context_window_is_where_claude_compacts() {
        let (k200, m1) = (Some(200_000), Some(1_000_000));
        assert_eq!(context_window(100_000, None, k200), 200_000);
        assert_eq!(context_window(180_000, None, m1), 400_000);
        assert_eq!(context_window(367_000, None, m1), 400_000);
        assert_eq!(context_window(520_000, None, m1), 1_000_000);
        // The config wins over both.
        assert_eq!(context_window(350_000, m1, k200), 1_000_000);
        // Hooks of an older Claude Code report no size.
        assert_eq!(context_window(150_000, None, None), 200_000);
        assert_eq!(context_window(350_000, None, None), 400_000);
        assert_eq!(context_window(520_000, None, Some(0)), 1_000_000);
    }

}
