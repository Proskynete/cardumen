//! PR/MR dashboard across repos: GitHub through `gh api graphql`, GitLab through
//! `glab api graphql`. One list query per provider; details on demand.
//! Pure parsers first, then the functions that run the CLIs (off the UI thread).
use std::path::{Path, PathBuf};
use std::time::Duration;

use serde_json::Value;

use crate::context::{self, Ci, PrState, Provider};

/// Rows per provider and section.
pub const LIMIT: usize = 30;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Section {
    Mine,
    Review,
    Repo,
}

impl Section {
    pub const ALL: [Section; 3] = [Section::Mine, Section::Review, Section::Repo];

    pub fn title(self) -> &'static str {
        match self {
            Section::Mine => "Míos",
            Section::Review => "Por revisar",
            Section::Repo => "Este repo",
        }
    }

    pub fn index(self) -> usize {
        self as usize
    }
}

#[derive(Clone, PartialEq, Debug)]
pub struct Row {
    pub provider: Provider,
    /// `owner/name` or `group/sub/project`.
    pub repo: String,
    /// `#42` on GitHub, `!17` on GitLab.
    pub number: String,
    pub title: String,
    pub author: String,
    pub url: String,
    pub state: PrState,
    pub ci: Option<Ci>,
    pub added: u64,
    pub removed: u64,
    /// Unix seconds of the last update; 0 when unknown.
    pub updated: i64,
    /// Source branch.
    pub branch: String,
    /// The source branch lives in another repository (a fork).
    pub fork: bool,
}

/// Everything the dashboard lists, per section, plus each provider's failure.
#[derive(Clone, Default, Debug)]
pub struct Dashboard {
    pub rows: [Vec<Row>; 3],
    /// A provider that could not list, with the reason shown in its place.
    pub errors: Vec<(Provider, String)>,
    /// The focused pane's repository: provider and path, when it is on GitHub/GitLab.
    pub repo: Option<(Provider, String)>,
    /// Local clones open in some pane: host, repository path and main checkout.
    pub clones: Vec<(String, String, PathBuf)>,
}

impl Dashboard {
    /// The clone of `row`'s repository, if a pane has one open.
    pub fn clone_of(&self, row: &Row) -> Option<&Path> {
        let host = host_of(&row.url)?;
        self.clones.iter().find(|(h, p, _)| *h == host && p.eq_ignore_ascii_case(&row.repo)).map(|(_, _, dir)| dir.as_path())
    }
}

/// Details of one PR/MR, for the preview.
#[derive(Clone, Default, PartialEq, Debug)]
pub struct Detail {
    pub body: String,
    /// Check or job name and its state; `None` = skipped, manual or neutral.
    pub checks: Vec<(String, Option<Ci>)>,
    /// Reviewer and their review state, in Spanish.
    pub reviewers: Vec<(String, String)>,
    pub comments: u64,
}

// ---------------------------------------------------------------- remotes

/// `git@github.com:o/r.git`, `ssh://git@host:22/g/p`, `https://host/g/p.git` → (host, path).
pub fn slug(remote: &str) -> Option<(String, String)> {
    let r = remote.trim().trim_end_matches('/');
    let r = r.strip_suffix(".git").unwrap_or(r);
    let (host, path) = if let Some(rest) = r.split_once("://").map(|(_, rest)| rest) {
        let (auth_host, path) = rest.split_once('/')?;
        (auth_host.rsplit('@').next()?.split(':').next()?, path)
    } else {
        let (auth_host, path) = r.split_once(':')?;
        (auth_host.rsplit('@').next()?, path)
    };
    let path = path.trim_matches('/');
    (!host.is_empty() && path.contains('/')).then(|| (host.to_lowercase(), path.to_string()))
}

/// The host of a web URL.
pub fn host_of(url: &str) -> Option<String> {
    let rest = url.split_once("://")?.1;
    Some(rest.split('/').next()?.split('@').next_back()?.to_lowercase())
}

// ---------------------------------------------------------------- time

/// ISO 8601 with `Z` or `±hh:mm` → unix seconds.
pub fn parse_time(s: &str) -> Option<i64> {
    let base = crate::usage::parse_ts(s)?;
    let tail = s.get(19..).unwrap_or("");
    let tail = tail.trim_start_matches(|c: char| c == '.' || c.is_ascii_digit());
    let offset = match tail.as_bytes().first() {
        Some(b'+' | b'-') => {
            let sign = if tail.starts_with('-') { -1 } else { 1 };
            let h: i64 = tail.get(1..3)?.parse().ok()?;
            let m: i64 = tail.get(4..6).and_then(|m| m.parse().ok()).unwrap_or(0);
            sign * (h * 3600 + m * 60)
        }
        _ => 0,
    };
    Some(base - offset)
}

/// "hace 5 min", "hace 3 h", "hace 2 d", "hace 3 sem", "hace 4 meses", "hace 2 años".
pub fn ago(then: i64, now: i64) -> String {
    if then <= 0 {
        return String::new();
    }
    let d = (now - then).max(0);
    match d {
        0..60 => "ahora".into(),
        60..3600 => format!("hace {} min", d / 60),
        3600..86_400 => format!("hace {} h", d / 3600),
        86_400..604_800 => format!("hace {} d", d / 86_400),
        604_800..2_592_000 => format!("hace {} sem", d / 604_800),
        2_592_000..31_536_000 => match d / 2_592_000 {
            1 => "hace 1 mes".into(),
            n => format!("hace {n} meses"),
        },
        _ => match d / 31_536_000 {
            1 => "hace 1 año".into(),
            n => format!("hace {n} años"),
        },
    }
}

// ---------------------------------------------------------------- date range

/// Last-update filter of the dashboard.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum Range {
    Week,
    Month,
    Quarter,
    Year,
    #[default]
    All,
}

impl Range {
    pub const ALL: [Range; 5] = [Range::Week, Range::Month, Range::Quarter, Range::Year, Range::All];

    pub fn label(self) -> &'static str {
        match self {
            Range::Week => "7 días",
            Range::Month => "30 días",
            Range::Quarter => "90 días",
            Range::Year => "1 año",
            Range::All => "Todo",
        }
    }

    pub fn next(self) -> Range {
        let i = Range::ALL.iter().position(|r| *r == self).unwrap_or(0);
        Range::ALL[(i + 1) % Range::ALL.len()]
    }

    fn days(self) -> Option<i64> {
        match self {
            Range::Week => Some(7),
            Range::Month => Some(30),
            Range::Quarter => Some(90),
            Range::Year => Some(365),
            Range::All => None,
        }
    }

    /// "2026-11-15": the first day included, counted back from `now` (unix seconds, UTC).
    pub fn since(self, now: i64) -> Option<String> {
        Some(date(now - self.days()? * 86_400))
    }
}

/// Unix seconds → "YYYY-MM-DD" (UTC).
fn date(t: i64) -> String {
    // Civil from days (Howard Hinnant).
    let z = t.div_euclid(86_400) + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = yoe + era * 400 + i64::from(m <= 2);
    format!("{y:04}-{m:02}-{d:02}")
}

pub fn now() -> i64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs() as i64)
}

// ---------------------------------------------------------------- queries

const GH_FIELDS: &str = "fragment F on PullRequest { number title url isDraft updatedAt additions deletions reviewDecision headRefName isCrossRepository repository { nameWithOwner } author { login } commits(last: 1) { nodes { commit { statusCheckRollup { state } } } } }";

const GL_FIELDS: &str = "fragment F on MergeRequest { iid title webUrl draft updatedAt approved sourceBranch project { fullPath archived } sourceProject { fullPath } author { username } headPipeline { status } diffStatsSummary { additions deletions } }";

/// A value that is safe inside a GraphQL string literal.
fn plain(s: &str) -> bool {
    !s.is_empty() && s.chars().all(|c| c.is_alphanumeric() || matches!(c, '/' | '-' | '_' | '.'))
}

/// One search per section; `repo` adds "Este repo"; `since` ("YYYY-MM-DD") keeps recent updates.
pub fn gh_query(repo: Option<&str>, since: Option<&str>) -> String {
    let updated = since.map_or(String::new(), |d| format!(" updated:>={d}"));
    let search = |alias: &str, filter: &str| format!("{alias}: search(query: \"is:pr is:open archived:false {filter}{updated} sort:updated-desc\", type: ISSUE, first: {LIMIT}) {{ nodes {{ ...F }} }}");
    let mut q = format!("query {{ {} {}", search("mine", "author:@me"), search("review", "review-requested:@me"));
    if let Some(r) = repo.filter(|r| plain(r)) {
        q.push(' ');
        q.push_str(&search("repo", &format!("repo:{r}")));
    }
    format!("{q} }} {GH_FIELDS}")
}

pub fn gl_query(project: Option<&str>, since: Option<&str>) -> String {
    let updated = since.map_or(String::new(), |d| format!(", updatedAfter: \"{d}T00:00:00Z\""));
    let list = |field: &str| format!("{field}(state: opened, first: {LIMIT}, sort: UPDATED_DESC{updated}) {{ nodes {{ ...F }} }}");
    let mut q = format!("query {{ currentUser {{ {} {} }}", list("authoredMergeRequests"), list("reviewRequestedMergeRequests"));
    if let Some(p) = project.filter(|p| plain(p)) {
        q.push_str(&format!(" project(fullPath: \"{p}\") {{ {} }}", list("mergeRequests")));
    }
    format!("{q} }} {GL_FIELDS}")
}

// ---------------------------------------------------------------- parsers

/// `data` of a GraphQL answer, or its first error message.
fn data(json: &str) -> Result<Value, String> {
    let v: Value = serde_json::from_str(json).map_err(|_| "respuesta no válida".to_string())?;
    match &v["data"] {
        Value::Null => Err(v["errors"][0]["message"].as_str().unwrap_or("respuesta sin datos").to_string()),
        d => Ok(d.clone()),
    }
}

/// GitHub rollup state of the last commit.
fn gh_rollup(state: Option<&str>) -> Option<Ci> {
    match state? {
        "SUCCESS" => Some(Ci::Passed),
        "FAILURE" | "ERROR" => Some(Ci::Failed),
        "PENDING" | "EXPECTED" => Some(Ci::Running),
        _ => None,
    }
}

/// GitLab pipeline or job status (GraphQL spells it in capitals; REST in lower case).
fn gl_status(status: Option<&str>) -> Option<Ci> {
    match status?.to_ascii_uppercase().as_str() {
        "SUCCESS" => Some(Ci::Passed),
        "FAILED" | "CANCELED" | "CANCELLED" => Some(Ci::Failed),
        "RUNNING" | "PENDING" | "CREATED" | "PREPARING" | "WAITING_FOR_RESOURCE" | "SCHEDULED" | "WAITING_FOR_CALLBACK" => Some(Ci::Running),
        _ => None,
    }
}

fn gh_row(v: &Value) -> Option<Row> {
    let state = match (v["isDraft"].as_bool().unwrap_or(false), v["reviewDecision"].as_str()) {
        (true, _) => PrState::Draft,
        (_, Some("APPROVED")) => PrState::Approved,
        (_, Some("CHANGES_REQUESTED")) => PrState::ChangesRequested,
        _ => PrState::Open,
    };
    let rollup = v["commits"]["nodes"][0]["commit"]["statusCheckRollup"]["state"].as_str();
    Some(Row {
        provider: Provider::GitHub,
        repo: v["repository"]["nameWithOwner"].as_str()?.to_string(),
        number: format!("#{}", v["number"].as_u64()?),
        title: v["title"].as_str()?.to_string(),
        author: v["author"]["login"].as_str().unwrap_or("?").to_string(),
        url: v["url"].as_str().unwrap_or_default().to_string(),
        state,
        ci: gh_rollup(rollup),
        added: v["additions"].as_u64().unwrap_or(0),
        removed: v["deletions"].as_u64().unwrap_or(0),
        updated: v["updatedAt"].as_str().and_then(parse_time).unwrap_or(0),
        branch: v["headRefName"].as_str().unwrap_or_default().to_string(),
        fork: v["isCrossRepository"].as_bool().unwrap_or(false),
    })
}

fn gl_row(v: &Value) -> Option<Row> {
    if v["project"]["archived"].as_bool() == Some(true) {
        return None;
    }
    let state = if v["draft"].as_bool().unwrap_or(false) {
        PrState::Draft
    } else if v["approved"].as_bool().unwrap_or(false) {
        PrState::Approved
    } else {
        PrState::Open
    };
    let repo = v["project"]["fullPath"].as_str()?.to_string();
    let source = v["sourceProject"]["fullPath"].as_str();
    Some(Row {
        provider: Provider::GitLab,
        number: format!("!{}", v["iid"].as_str().and_then(|s| s.parse::<u64>().ok()).or(v["iid"].as_u64())?),
        title: v["title"].as_str()?.to_string(),
        author: v["author"]["username"].as_str().unwrap_or("?").to_string(),
        url: v["webUrl"].as_str().unwrap_or_default().to_string(),
        state,
        ci: gl_status(v["headPipeline"]["status"].as_str()),
        added: v["diffStatsSummary"]["additions"].as_u64().unwrap_or(0),
        removed: v["diffStatsSummary"]["deletions"].as_u64().unwrap_or(0),
        updated: v["updatedAt"].as_str().and_then(parse_time).unwrap_or(0),
        branch: v["sourceBranch"].as_str().unwrap_or_default().to_string(),
        fork: source.is_some_and(|s| s != repo),
        repo,
    })
}

fn rows(list: &Value, row: fn(&Value) -> Option<Row>) -> Vec<Row> {
    list["nodes"].as_array().map(|a| a.iter().filter_map(row).collect()).unwrap_or_default()
}

/// Sections from a `gh_query` answer.
pub fn parse_gh(json: &str) -> Result<[Vec<Row>; 3], String> {
    let d = data(json)?;
    Ok([rows(&d["mine"], gh_row), rows(&d["review"], gh_row), rows(&d["repo"], gh_row)])
}

/// Sections from a `gl_query` answer.
pub fn parse_gl(json: &str) -> Result<[Vec<Row>; 3], String> {
    let d = data(json)?;
    let user = &d["currentUser"];
    Ok([rows(&user["authoredMergeRequests"], gl_row), rows(&user["reviewRequestedMergeRequests"], gl_row), rows(&d["project"]["mergeRequests"], gl_row)])
}

fn review_state(s: &str) -> String {
    match s {
        "APPROVED" => "aprobó",
        "CHANGES_REQUESTED" | "REQUESTED_CHANGES" => "pidió cambios",
        "COMMENTED" | "REVIEWED" => "comentó",
        "DISMISSED" => "descartada",
        _ => "pendiente",
    }
    .to_string()
}

/// `gh pr view --json body,statusCheckRollup,reviews,reviewRequests,comments`.
pub fn parse_gh_detail(json: &str) -> Option<Detail> {
    let v: Value = serde_json::from_str(json).ok()?;
    let checks = v["statusCheckRollup"]
        .as_array()
        .into_iter()
        .flatten()
        .map(|c| {
            let name = c["name"].as_str().or(c["context"].as_str()).unwrap_or("?").to_string();
            let ci = match (c["status"].as_str(), c["conclusion"].as_str(), c["state"].as_str()) {
                (_, Some("FAILURE" | "TIMED_OUT" | "CANCELLED" | "ACTION_REQUIRED" | "STARTUP_FAILURE"), _) | (_, _, Some("FAILURE" | "ERROR")) => Some(Ci::Failed),
                (_, Some("SUCCESS"), _) | (_, _, Some("SUCCESS")) => Some(Ci::Passed),
                (_, _, Some("PENDING" | "EXPECTED")) => Some(Ci::Running),
                (Some(st), ..) if st != "COMPLETED" => Some(Ci::Running),
                _ => None,
            };
            (name, ci)
        })
        .collect();
    // The latest review per author, then requested reviewers who have not reviewed.
    let mut reviewers: Vec<(String, String)> = vec![];
    for r in v["reviews"].as_array().into_iter().flatten() {
        let who = r["author"]["login"].as_str().unwrap_or("?").to_string();
        let state = review_state(r["state"].as_str().unwrap_or(""));
        match reviewers.iter_mut().find(|(w, _)| *w == who) {
            Some(e) => e.1 = state,
            None => reviewers.push((who, state)),
        }
    }
    for r in v["reviewRequests"].as_array().into_iter().flatten() {
        let Some(who) = r["login"].as_str().or(r["name"].as_str()).or(r["slug"].as_str()) else { continue };
        if !reviewers.iter().any(|(w, _)| w == who) {
            reviewers.push((who.to_string(), "pendiente".into()));
        }
    }
    Some(Detail {
        body: v["body"].as_str().unwrap_or_default().to_string(),
        checks,
        reviewers,
        comments: v["comments"].as_array().map_or(0, |a| a.len() as u64),
    })
}

pub fn gl_detail_query(project: &str, iid: &str) -> Option<String> {
    (plain(project) && iid.chars().all(|c| c.is_ascii_digit())).then(|| {
        format!(
            "query {{ project(fullPath: \"{project}\") {{ mergeRequest(iid: \"{iid}\") {{ description userNotesCount headPipeline {{ jobs(first: 50) {{ nodes {{ name status }} }} }} reviewers {{ nodes {{ username mergeRequestInteraction {{ reviewState approved }} }} }} }} }} }}"
        )
    })
}

pub fn parse_gl_detail(json: &str) -> Option<Detail> {
    let d = data(json).ok()?;
    let mr = &d["project"]["mergeRequest"];
    if mr.is_null() {
        return None;
    }
    let checks = mr["headPipeline"]["jobs"]["nodes"]
        .as_array()
        .into_iter()
        .flatten()
        .map(|j| (j["name"].as_str().unwrap_or("?").to_string(), gl_status(j["status"].as_str())))
        .collect();
    let reviewers = mr["reviewers"]["nodes"]
        .as_array()
        .into_iter()
        .flatten()
        .map(|r| {
            let i = &r["mergeRequestInteraction"];
            let state = if i["approved"].as_bool() == Some(true) { "aprobó".into() } else { review_state(i["reviewState"].as_str().unwrap_or("")) };
            (r["username"].as_str().unwrap_or("?").to_string(), state)
        })
        .collect();
    Some(Detail { body: mr["description"].as_str().unwrap_or_default().to_string(), checks, reviewers, comments: mr["userNotesCount"].as_u64().unwrap_or(0) })
}

// ---------------------------------------------------------------- preview

fn ci_mark(ci: Option<Ci>) -> &'static str {
    match ci {
        Some(Ci::Passed) => "✓",
        Some(Ci::Failed) => "✗",
        Some(Ci::Running) => "●",
        None => "–",
    }
}

/// Checks shown in the preview before "y N más".
const CHECKS_SHOWN: usize = 12;

/// The preview of `row` as Markdown: header, state, reviewers, checks, description.
/// `detail` is `None` while it loads.
pub fn preview_md(row: &Row, detail: Option<&Result<Detail, String>>, now: i64) -> String {
    let mut md = format!("## {}\n\n`{}` · {} · {} · {}\n\n", row.title, row.number, row.repo, row.author, ago(row.updated, now));
    md.push_str(&format!("`{}` · +{} −{}{}\n\n", row.branch, row.added, row.removed, if row.fork { " · desde un fork" } else { "" }));
    let ci = match row.ci {
        Some(c) => format!(" · CI {}", ci_mark(Some(c))),
        None => String::new(),
    };
    md.push_str(&format!("**Estado:** {}{ci}\n\n", row.state.label()));
    match detail {
        None => md.push_str("Cargando…\n"),
        Some(Err(e)) => md.push_str(&format!("No se pudo cargar el detalle: {e}\n")),
        Some(Ok(d)) => {
            let reviewers = if d.reviewers.is_empty() {
                "nadie".to_string()
            } else {
                d.reviewers.iter().map(|(who, st)| format!("{who} ({st})")).collect::<Vec<_>>().join(", ")
            };
            md.push_str(&format!("**Revisores:** {reviewers}\n\n**Comentarios:** {}\n\n", d.comments));
            if !d.checks.is_empty() {
                // Failures first, then running, passed and the rest.
                let rank = |c: &Option<Ci>| match c {
                    Some(Ci::Failed) => 0,
                    Some(Ci::Running) => 1,
                    Some(Ci::Passed) => 2,
                    None => 3,
                };
                let mut checks: Vec<&(String, Option<Ci>)> = d.checks.iter().collect();
                checks.sort_by_key(|(_, c)| rank(c));
                md.push_str("### Checks\n\n");
                for (name, c) in checks.iter().take(CHECKS_SHOWN) {
                    md.push_str(&format!("- {} {name}\n", ci_mark(*c)));
                }
                if checks.len() > CHECKS_SHOWN {
                    md.push_str(&format!("- y {} más\n", checks.len() - CHECKS_SHOWN));
                }
                md.push('\n');
            }
            md.push_str("### Descripción\n\n");
            let body = d.body.trim();
            md.push_str(if body.is_empty() { "Sin descripción." } else { body });
            md.push('\n');
        }
    }
    md
}

// ---------------------------------------------------------------- running the CLIs

const TIMEOUT: Duration = Duration::from_secs(20);

/// A CLI failure as one short line: a missing login reads as such.
fn reason(program: &str, err: String) -> String {
    let lower = err.to_lowercase();
    if lower.contains("401") || lower.contains("no token") || lower.contains("not logged") || lower.contains("auth login") || lower.contains("authentication") {
        format!("{program} no tiene sesión ({program} auth login)")
    } else {
        err
    }
}

fn graphql(program: &str, host: Option<&str>, query: &str) -> Result<String, String> {
    let q = format!("query={query}");
    let mut args = vec!["api", "graphql"];
    if let Some(h) = host {
        args.extend(["--hostname", h]);
    }
    args.extend(["-f", &q]);
    context::run(program, &args, Path::new("/"), TIMEOUT).map_err(|e| reason(program, e))
}

/// The provider and path of `dir`'s `origin`, and its host.
fn origin(dir: &Path) -> Option<(Provider, String, String)> {
    let remote = context::run("git", &["remote", "get-url", "origin"], dir, Duration::from_secs(5)).ok()?;
    let provider = context::provider(&remote)?;
    let (host, path) = slug(&remote)?;
    Some((provider, host, path))
}

/// List all sections. `focused` is the focused pane's directory; `panes` every pane's.
pub fn load(focused: Option<&Path>, panes: &[PathBuf], range: Range) -> Dashboard {
    let since = range.since(now());
    let since = since.as_deref();
    let here = focused.and_then(origin);
    let gl_host = here.as_ref().filter(|(p, ..)| *p == Provider::GitLab).map_or("gitlab.com".to_string(), |(_, h, _)| h.clone());
    let repo_on = |p: Provider| here.as_ref().filter(|(q, ..)| *q == p).map(|(_, _, path)| path.as_str());

    let (gh, gl) = std::thread::scope(|s| {
        let gh = s.spawn(|| graphql("gh", None, &gh_query(repo_on(Provider::GitHub), since)).and_then(|j| parse_gh(&j)));
        let gl = s.spawn(|| graphql("glab", Some(&gl_host), &gl_query(repo_on(Provider::GitLab), since)).and_then(|j| parse_gl(&j)));
        (gh.join().unwrap_or_else(|_| Err("error".into())), gl.join().unwrap_or_else(|_| Err("error".into())))
    });

    let mut dash = Dashboard { repo: here.as_ref().map(|(p, _, path)| (*p, path.clone())), ..Dashboard::default() };
    for (provider, result) in [(Provider::GitHub, gh), (Provider::GitLab, gl)] {
        match result {
            Ok(sections) => {
                for (i, list) in sections.into_iter().enumerate() {
                    dash.rows[i].extend(list);
                }
            }
            Err(e) => dash.errors.push((provider, e)),
        }
    }
    for list in &mut dash.rows {
        list.sort_by_key(|r| std::cmp::Reverse(r.updated));
    }
    let mut seen = vec![];
    for dir in panes {
        let Some(main) = crate::worktree::main_root(dir) else { continue };
        if seen.contains(&main) {
            continue;
        }
        seen.push(main.clone());
        if let Some((_, host, path)) = origin(&main) {
            dash.clones.push((host, path, main));
        }
    }
    dash
}

/// Description, checks and reviewers of one row.
pub fn detail(row: &Row) -> Result<Detail, String> {
    match row.provider {
        Provider::GitHub => {
            let json = context::run("gh", &["pr", "view", &row.url, "--json", "body,statusCheckRollup,reviews,reviewRequests,comments"], Path::new("/"), TIMEOUT).map_err(|e| reason("gh", e))?;
            parse_gh_detail(&json).ok_or_else(|| "respuesta de gh no válida".into())
        }
        Provider::GitLab => {
            let iid = row.number.trim_start_matches('!');
            let query = gl_detail_query(&row.repo, iid).ok_or("MR no válido")?;
            let host = host_of(&row.url);
            let json = graphql("glab", host.as_deref(), &query)?;
            parse_gl_detail(&json).ok_or_else(|| "respuesta de glab no válida".into())
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn remotes() {
        assert_eq!(slug("git@github.com:Proskynete/cardumen.git"), Some(("github.com".into(), "Proskynete/cardumen".into())));
        assert_eq!(slug("https://github.com/Proskynete/cardumen"), Some(("github.com".into(), "Proskynete/cardumen".into())));
        assert_eq!(slug("ssh://git@gitlab.cmpc.cl:2222/qa/sub/app.git"), Some(("gitlab.cmpc.cl".into(), "qa/sub/app".into())));
        assert_eq!(slug("https://user@GitLab.com/g/p.git/"), Some(("gitlab.com".into(), "g/p".into())));
        assert_eq!(slug("/local/path"), None);
        assert_eq!(host_of("https://gitlab.com/g/p/-/merge_requests/4"), Some("gitlab.com".into()));
    }

    #[test]
    fn times() {
        assert_eq!(parse_time("1970-01-01T00:00:00Z"), Some(0));
        assert_eq!(parse_time("1970-01-01T01:00:00+01:00"), Some(0));
        assert_eq!(parse_time("1969-12-31T21:00:00.123-03:00"), Some(0));
        assert_eq!(ago(1000, 1030), "ahora");
        assert_eq!(ago(0, 99), "");
        assert_eq!(ago(1000, 1000 + 5 * 60), "hace 5 min");
        assert_eq!(ago(1000, 1000 + 3 * 3600), "hace 3 h");
        assert_eq!(ago(1000, 1000 + 2 * 86_400), "hace 2 d");
        assert_eq!(ago(1000, 1000 + 21 * 86_400), "hace 3 sem");
        assert_eq!(ago(1000, 1000 + 40 * 86_400), "hace 1 mes");
        assert_eq!(ago(1000, 1000 + 130 * 86_400), "hace 4 meses");
        assert_eq!(ago(1000, 1000 + 400 * 86_400), "hace 1 año");
        assert_eq!(ago(1000, 1000 + 3200 * 86_400), "hace 8 años");
    }

    #[test]
    fn queries() {
        let q = gh_query(Some("Proskynete/cardumen"), None);
        assert!(q.contains("author:@me") && q.contains("review-requested:@me") && q.contains("repo:Proskynete/cardumen"));
        assert!(!gh_query(Some("x\" injected"), None).contains("injected"));
        assert!(!gh_query(None, None).contains("repo:") && !q.contains("updated:"));
        assert!(gl_query(Some("cmpc/qa"), None).contains("project(fullPath: \"cmpc/qa\")"));
        assert!(!gl_query(None, None).contains("project(fullPath") && !gl_query(None, None).contains("updatedAfter"));
        // A date range filters every section of both providers.
        assert_eq!(gh_query(Some("o/r"), Some("2026-11-15")).matches("updated:>=2026-11-15").count(), 3);
        assert_eq!(gl_query(Some("g/p"), Some("2026-11-15")).matches("updatedAfter: \"2026-11-15T00:00:00Z\"").count(), 3);
    }

    #[test]
    fn ranges() {
        let now = parse_time("2026-12-15T21:00:00Z").unwrap();
        assert_eq!(Range::Month.since(now).as_deref(), Some("2026-11-15"));
        assert_eq!(Range::Week.since(now).as_deref(), Some("2026-12-08"));
        assert_eq!(Range::Year.since(now).as_deref(), Some("2025-12-15"));
        assert_eq!(Range::All.since(now), None);
        assert_eq!(date(parse_time("2000-02-29T23:59:59Z").unwrap()), "2000-02-29");
        assert_eq!(date(0), "1970-01-01");
        assert_eq!(Range::All.next(), Range::Week);
        assert_eq!(Range::default(), Range::All);
        assert_eq!(gl_detail_query("g/p", "4x"), None);
    }

    const GH: &str = r#"{"data":{"mine":{"nodes":[
      {"number":103,"title":"docs","url":"https://github.com/P/blog/pull/103","isDraft":false,"updatedAt":"2026-12-08T16:37:52Z","additions":66,"deletions":2,"reviewDecision":null,"headRefName":"docs/videos","isCrossRepository":false,"repository":{"nameWithOwner":"P/blog"},"author":{"login":"P"},"commits":{"nodes":[{"commit":{"statusCheckRollup":null}}]}},
      {"number":7,"title":"wip","url":"https://github.com/P/app/pull/7","isDraft":true,"updatedAt":"2026-12-09T10:00:00Z","additions":1,"deletions":0,"reviewDecision":"REVIEW_REQUIRED","headRefName":"wip","isCrossRepository":true,"repository":{"nameWithOwner":"P/app"},"author":null,"commits":{"nodes":[{"commit":{"statusCheckRollup":{"state":"FAILURE"}}}]}},
      {}
    ]},"review":{"nodes":[
      {"number":9,"title":"ok","url":"u","isDraft":false,"updatedAt":"bad","reviewDecision":"APPROVED","repository":{"nameWithOwner":"o/r"},"author":{"login":"a"},"commits":{"nodes":[{"commit":{"statusCheckRollup":{"state":"PENDING"}}}]}}
    ]}}}"#;

    #[test]
    fn github_rows() {
        let [mine, review, repo] = parse_gh(GH).unwrap();
        assert_eq!(mine.len(), 2, "the empty node is skipped");
        assert_eq!(mine[0].number, "#103");
        assert_eq!((mine[0].state, mine[0].ci, mine[0].added, mine[0].removed), (PrState::Open, None, 66, 2));
        assert_eq!(mine[0].updated, parse_time("2026-12-08T16:37:52Z").unwrap());
        assert_eq!((mine[1].state, mine[1].ci, mine[1].fork, mine[1].author.as_str()), (PrState::Draft, Some(Ci::Failed), true, "?"));
        assert_eq!((review[0].state, review[0].ci, review[0].updated), (PrState::Approved, Some(Ci::Running), 0));
        assert!(repo.is_empty());
    }

    #[test]
    fn graphql_errors() {
        assert_eq!(parse_gh(r#"{"data":null,"errors":[{"message":"Bad credentials"}]}"#).unwrap_err(), "Bad credentials");
        assert!(parse_gh("nope").is_err());
        assert_eq!(reason("glab", "401 Unauthorized".into()), "glab no tiene sesión (glab auth login)");
        assert_eq!(reason("gh", "boom".into()), "boom");
    }

    const GL: &str = r#"{"data":{"currentUser":{"authoredMergeRequests":{"nodes":[
      {"iid":"41","title":"feat","webUrl":"https://gitlab.com/cmpc/qa/-/merge_requests/41","draft":false,"updatedAt":"2026-12-15T19:58:49Z","approved":true,"sourceBranch":"feat/x","project":{"fullPath":"cmpc/qa","archived":false},"sourceProject":{"fullPath":"cmpc/qa"},"author":{"username":"ea"},"headPipeline":{"status":"RUNNING"},"diffStatsSummary":{"additions":310,"deletions":4}},
      {"iid":"2","title":"old","webUrl":"w","draft":false,"updatedAt":"2026-01-01T00:00:00Z","project":{"fullPath":"cmpc/old","archived":true}}
    ]},"reviewRequestedMergeRequests":{"nodes":[
      {"iid":"5","title":"fork","webUrl":"w","draft":true,"updatedAt":"2026-12-01T00:00:00Z","sourceBranch":"b","project":{"fullPath":"g/p"},"sourceProject":{"fullPath":"me/p"},"author":{"username":"x"},"headPipeline":null}
    ]}},"project":null}}"#;

    #[test]
    fn gitlab_rows() {
        let [mine, review, repo] = parse_gl(GL).unwrap();
        assert_eq!(mine.len(), 1, "archived projects are left out");
        let r = &mine[0];
        assert_eq!((r.number.as_str(), r.repo.as_str(), r.branch.as_str()), ("!41", "cmpc/qa", "feat/x"));
        assert_eq!((r.state, r.ci, r.added, r.removed, r.fork), (PrState::Approved, Some(Ci::Running), 310, 4, false));
        assert_eq!((review[0].state, review[0].ci, review[0].fork), (PrState::Draft, None, true));
        assert!(repo.is_empty());
    }

    #[test]
    fn details() {
        let gh = r###"{"body":"## Hi","comments":[{},{}],"reviews":[{"author":{"login":"a"},"state":"COMMENTED"},{"author":{"login":"a"},"state":"APPROVED"}],
          "reviewRequests":[{"login":"b"},{"name":"team"}],
          "statusCheckRollup":[{"name":"test","status":"COMPLETED","conclusion":"SUCCESS"},{"context":"ci/x","state":"PENDING"},{"name":"lint","status":"COMPLETED","conclusion":"FAILURE"},{"name":"skip","status":"COMPLETED","conclusion":"SKIPPED"}]}"###;
        let d = parse_gh_detail(gh).unwrap();
        assert_eq!(d.body, "## Hi");
        assert_eq!(d.comments, 2);
        assert_eq!(d.reviewers, vec![("a".into(), "aprobó".into()), ("b".into(), "pendiente".into()), ("team".into(), "pendiente".into())]);
        assert_eq!(d.checks, vec![("test".into(), Some(Ci::Passed)), ("ci/x".into(), Some(Ci::Running)), ("lint".into(), Some(Ci::Failed)), ("skip".into(), None)]);

        let gl = r#"{"data":{"project":{"mergeRequest":{"description":"d","userNotesCount":10,
          "headPipeline":{"jobs":{"nodes":[{"name":"deploy","status":"MANUAL"},{"name":"test","status":"SUCCESS"}]}},
          "reviewers":{"nodes":[{"username":"duo","mergeRequestInteraction":{"reviewState":"REVIEWED","approved":true}},{"username":"z","mergeRequestInteraction":{"reviewState":"REQUESTED_CHANGES","approved":false}}]}}}}}"#;
        let d = parse_gl_detail(gl).unwrap();
        assert_eq!((d.body.as_str(), d.comments), ("d", 10));
        assert_eq!(d.checks, vec![("deploy".into(), None), ("test".into(), Some(Ci::Passed))]);
        assert_eq!(d.reviewers, vec![("duo".into(), "aprobó".into()), ("z".into(), "pidió cambios".into())]);
        assert_eq!(parse_gl_detail(r#"{"data":{"project":{"mergeRequest":null}}}"#), None);
    }

    #[test]
    fn preview() {
        let row = parse_gl(GL).unwrap()[0][0].clone();
        let now = row.updated + 7200;
        let md = preview_md(&row, None, now);
        assert!(md.starts_with("## feat\n\n`!41` · cmpc/qa · ea · hace 2 h"));
        assert!(md.contains("`feat/x` · +310 −4\n") && md.contains("**Estado:** aprobado · CI ●") && md.ends_with("Cargando…\n"));
        assert!(preview_md(&row, Some(&Err("boom".into())), now).contains("No se pudo cargar el detalle: boom"));
        let mut checks: Vec<(String, Option<Ci>)> = (0..13).map(|i| (format!("job{i}"), Some(Ci::Passed))).collect();
        checks.push(("lint".into(), Some(Ci::Failed)));
        let d = Detail { body: " ".into(), checks, reviewers: vec![], comments: 3 };
        let md = preview_md(&row, Some(&Ok(d)), now);
        assert!(md.contains("**Revisores:** nadie") && md.contains("**Comentarios:** 3"));
        assert!(md.contains("### Checks\n\n- ✗ lint\n- ✓ job0"), "failures first");
        assert!(md.contains("- y 2 más") && md.ends_with("### Descripción\n\nSin descripción.\n"));
    }

    /// Against the real `gh`/`glab` sessions: `cargo test live_load -- --ignored --nocapture`.
    #[test]
    #[ignore = "calls gh and glab over the network"]
    fn live_load() {
        let here = Path::new(env!("CARGO_MANIFEST_DIR"));
        let d = load(Some(here), &[here.to_path_buf()], Range::Month);
        eprintln!("repo {:?}, clones {:?}, errors {:?}", d.repo, d.clones, d.errors);
        for (sec, rows) in Section::ALL.iter().zip(&d.rows) {
            eprintln!("{}: {}", sec.title(), rows.len());
            for r in rows.iter().take(3) {
                eprintln!("  {:?} {} {} {:?} {:?} +{} -{} {} fork={}", r.provider, r.repo, r.number, r.state, r.ci, r.added, r.removed, r.branch, r.fork);
            }
        }
        if let Some(r) = d.rows.iter().flatten().next() {
            eprintln!("detail of {}: {:?}", r.number, detail(r).map(|x| (x.checks.len(), x.reviewers, x.comments, x.body.len())));
        }
        assert!(d.repo.is_some());
        // GitLab details, from a public MR.
        let mr = Row {
            provider: Provider::GitLab,
            repo: "gitlab-org/cli".into(),
            number: "!4713".into(),
            title: String::new(),
            author: String::new(),
            url: "https://gitlab.com/gitlab-org/cli/-/merge_requests/4713".into(),
            state: PrState::Open,
            ci: None,
            added: 0,
            removed: 0,
            updated: 0,
            branch: String::new(),
            fork: false,
        };
        let x = detail(&mr).unwrap();
        eprintln!("gitlab detail: {} checks, reviewers {:?}, {} comments, body {} bytes", x.checks.len(), x.reviewers, x.comments, x.body.len());
        assert!(!x.body.is_empty());
    }

    #[test]
    fn clone_lookup() {
        let dash = Dashboard { clones: vec![("github.com".into(), "Proskynete/cardumen".into(), "/w/cardumen".into())], ..Dashboard::default() };
        let row = |url: &str, repo: &str| Row {
            provider: Provider::GitHub,
            repo: repo.into(),
            number: "#1".into(),
            title: String::new(),
            author: String::new(),
            url: url.into(),
            state: PrState::Open,
            ci: None,
            added: 0,
            removed: 0,
            updated: 0,
            branch: "b".into(),
            fork: false,
        };
        assert_eq!(dash.clone_of(&row("https://github.com/Proskynete/cardumen/pull/1", "proskynete/Cardumen")), Some(Path::new("/w/cardumen")));
        assert_eq!(dash.clone_of(&row("https://gitlab.com/Proskynete/cardumen/-/merge_requests/1", "Proskynete/cardumen")), None);
    }
}
