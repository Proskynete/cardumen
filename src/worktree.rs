//! Start an OpenSpec change in its own git worktree (`.claude/worktrees/<change>`), and
//! remove the worktrees whose PR is merged.
use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::time::Duration;

use crate::{context, session};

/// The main checkout's root, also from inside one of its worktrees (no `git` process).
pub fn main_root(dir: &Path) -> Option<PathBuf> {
    let root = context::repo_root(dir)?;
    let dot_git = root.join(".git");
    if dot_git.is_dir() {
        return Some(root);
    }
    // A worktree's `.git` file points to `<main>/.git/worktrees/<name>`.
    let text = std::fs::read_to_string(&dot_git).ok()?;
    let gitdir = root.join(text.trim().strip_prefix("gitdir:")?.trim());
    gitdir.ancestors().find(|a| a.file_name().is_some_and(|n| n == ".git"))?.parent().map(Path::to_path_buf)
}

/// Active changes (folders in `openspec/changes/` except `archive`), by name.
/// Names git could read as an option or that are not plain words are skipped.
pub fn changes(repo: &Path) -> Vec<String> {
    let mut out: Vec<String> = std::fs::read_dir(repo.join("openspec/changes"))
        .into_iter()
        .flatten()
        .flatten()
        .filter(|e| e.file_type().is_ok_and(|t| t.is_dir()))
        .filter_map(|e| e.file_name().into_string().ok())
        .filter(|n| n != "archive" && valid_name(n))
        .collect();
    out.sort();
    out
}

fn valid_name(name: &str) -> bool {
    !name.starts_with(['-', '.']) && name.chars().all(|c| c.is_alphanumeric() || matches!(c, '-' | '_' | '.'))
}

pub fn path(repo: &Path, change: &str) -> PathBuf {
    repo.join(".claude/worktrees").join(change)
}

fn git(repo: &Path, args: &[&str]) -> Result<String, String> {
    context::run("git", args, repo, Duration::from_secs(20))
}

/// Make sure `<repo>/.claude/worktrees/<change>` exists on branch `<change>`: reuse it,
/// else check out the branch, else create the branch from `HEAD`. Keeps the folder
/// out of `git status` and brings over a change folder that has no commit yet.
pub fn ensure(repo: &Path, change: &str) -> Result<PathBuf, String> {
    if !valid_name(change) {
        return Err(format!("nombre de change no válido: {change}"));
    }
    let dir = path(repo, change);
    exclude(repo, change)?;
    if !dir.join(".git").exists() {
        let target = dir.to_string_lossy().into_owned();
        let branch_exists = git(repo, &["show-ref", "--verify", "--quiet", &format!("refs/heads/{change}")]).is_ok();
        if branch_exists {
            git(repo, &["worktree", "add", &target, change])?;
        } else {
            git(repo, &["worktree", "add", "-b", change, &target, "HEAD"])?;
        }
    }
    // A proposal not committed yet is not in `HEAD`: copy it (the original stays).
    let (src, dst) = (repo.join("openspec/changes").join(change), dir.join("openspec/changes").join(change));
    if src.is_dir() && !dst.exists() {
        copy_dir(&src, &dst).map_err(|e| e.to_string())?;
    }
    Ok(dir)
}

/// Keep `.claude/worktrees/` out of `git status` when the repo does not ignore it.
fn exclude(repo: &Path, name: &str) -> Result<(), String> {
    let rel = format!(".claude/worktrees/{name}");
    if git(repo, &["check-ignore", "-q", &rel]).is_err() {
        let exclude = repo.join(".git/info/exclude");
        let old = std::fs::read_to_string(&exclude).unwrap_or_default();
        let sep = if old.is_empty() || old.ends_with('\n') { "" } else { "\n" };
        std::fs::create_dir_all(repo.join(".git/info")).and_then(|_| std::fs::write(&exclude, format!("{old}{sep}/.claude/worktrees/\n"))).map_err(|e| e.to_string())?;
    }
    Ok(())
}

/// A branch name safe to pass to git and to use as a folder path: may contain `/`.
fn valid_branch(name: &str) -> bool {
    name.split('/').all(|part| valid_name(part) && !part.ends_with(".lock")) && !name.contains("..")
}

/// Check out a PR's source branch from `origin` in `<repo>/.claude/worktrees/<branch>`:
/// reuse the worktree, else fetch the branch and use the local branch if there is one,
/// else create it tracking `origin/<branch>`.
pub fn ensure_remote(repo: &Path, branch: &str) -> Result<PathBuf, String> {
    if !valid_branch(branch) {
        return Err(format!("nombre de rama no válido: {branch}"));
    }
    let dir = path(repo, branch);
    exclude(repo, branch)?;
    if !dir.join(".git").exists() {
        git(repo, &["fetch", "--quiet", "origin", &format!("+refs/heads/{branch}:refs/remotes/origin/{branch}")])?;
        let target = dir.to_string_lossy().into_owned();
        if git(repo, &["show-ref", "--verify", "--quiet", &format!("refs/heads/{branch}")]).is_ok() {
            git(repo, &["worktree", "add", &target, branch])?;
        } else {
            git(repo, &["worktree", "add", "--track", "-b", branch, &target, &format!("origin/{branch}")])?;
        }
    }
    Ok(dir)
}

/// A worktree whose PR is merged, with nothing left to save.
#[derive(Clone, PartialEq, Debug)]
pub struct Merged {
    dir: PathBuf,
    pub branch: String,
    /// Its last commit, the one that was merged.
    head: String,
    /// What git ignores in it, which is deleted too: files first, then folders (`target/`).
    pub ignored: Vec<String>,
}

/// An entry of `git worktree list`; `branch` is empty when detached.
#[derive(Default)]
struct Listed {
    dir: PathBuf,
    branch: String,
    head: String,
    locked: bool,
}

fn listed(repo: &Path) -> Result<Vec<Listed>, String> {
    let mut all: Vec<Listed> = vec![];
    for line in git(repo, &["worktree", "list", "--porcelain"])?.lines() {
        let (key, value) = line.split_once(' ').unwrap_or((line, ""));
        if key == "worktree" {
            all.push(Listed { dir: value.into(), ..Listed::default() });
        }
        let Some(w) = all.last_mut() else { continue };
        match key {
            "HEAD" => w.head = value.into(),
            "branch" => w.branch = value.trim_start_matches("refs/heads/").into(),
            "locked" => w.locked = true,
            _ => {}
        }
    }
    Ok(all)
}

/// Whether `w` is one of ours: inside `.claude/worktrees/` and on a branch.
fn ours(repo: &Path, w: &Listed) -> bool {
    let base = repo.join(".claude/worktrees").canonicalize();
    !w.branch.is_empty() && base.is_ok_and(|b| w.dir != b && w.dir.starts_with(b))
}

/// What git ignores in `w`, or why it cannot be removed. `git worktree remove` alone is not
/// enough: it deletes without a word a nested worktree, files marked skip-worktree and, with
/// `status.showUntrackedFiles=no`, new files.
fn check(repo: &Path, w: &Listed, all: &[Listed]) -> Result<Vec<String>, String> {
    if !ours(repo, w) {
        return Err("no está en .claude/worktrees/".into());
    }
    if w.locked {
        return Err("está bloqueado con git worktree lock".into());
    }
    if all.iter().any(|o| o.dir != w.dir && o.dir.starts_with(&w.dir)) {
        return Err("tiene otro worktree dentro".into());
    }
    if session::all_cwds().iter().any(|d| d.starts_with(&w.dir)) {
        return Err("hay un panel o un proceso dentro".into());
    }
    let mut ignored = vec![];
    for entry in git(&w.dir, &["status", "--porcelain", "-z", "--untracked-files=normal", "--ignored=traditional"])?.split_terminator('\0') {
        ignored.push(entry.strip_prefix("!! ").ok_or("tiene cambios sin guardar")?.to_string());
    }
    // `S` is skip-worktree and lowercase is assume-unchanged: git does not report their changes.
    if git(&w.dir, &["ls-files", "-v"])?.lines().any(|l| l.starts_with(|c: char| c == 'S' || c.is_ascii_lowercase())) {
        return Err("tiene archivos cuyos cambios git no revisa (skip-worktree)".into());
    }
    ignored.sort_by_key(|p| (p.ends_with('/'), p.clone()));
    Ok(ignored)
}

/// Branch and last commit of each PR/MR in a `gh pr list` or `glab mr list` array.
fn heads(json: &str, branch: &str, commit: &str) -> HashSet<(String, String)> {
    let v: serde_json::Value = serde_json::from_str(json).unwrap_or_default();
    let text = |v: &serde_json::Value| v.as_str().map(str::to_string);
    v.as_array().into_iter().flatten().filter_map(|p| Some((text(&p[branch])?, text(&p[commit])?))).collect()
}

/// Worktrees of `repo` that can be removed: their last commit is the one a merged PR/MR had.
/// Squash merges leave no trace in `main`, so only GitHub or GitLab knows. Empty when `gh`
/// or `glab` fails.
pub fn merged(repo: &Path) -> Vec<Merged> {
    let any = listed(repo).is_ok_and(|all| all.iter().any(|w| ours(repo, w)));
    let remote = || git(repo, &["remote", "get-url", "origin"]).unwrap_or_default();
    if !any {
        return vec![];
    }
    // shortcut: the last 100 merged ones; an older one leaves its worktree out of the list.
    let (tool, args, branch, commit): (_, &[&str], _, _) = match context::provider(&remote()) {
        Some(context::Provider::GitHub) => ("gh", &["pr", "list", "--state", "merged", "--limit", "100", "--json", "headRefName,headRefOid"], "headRefName", "headRefOid"),
        Some(context::Provider::GitLab) => ("glab", &["mr", "list", "--merged", "--per-page", "100", "-F", "json"], "source_branch", "sha"),
        None => return vec![],
    };
    let out = context::run(tool, args, repo, Duration::from_secs(15));
    out.map(|json| removable(repo, &heads(&json, branch, commit))).unwrap_or_default()
}

fn removable(repo: &Path, merged: &HashSet<(String, String)>) -> Vec<Merged> {
    let all = listed(repo).unwrap_or_default();
    all.iter()
        .filter(|w| merged.contains(&(w.branch.clone(), w.head.clone())))
        .filter_map(|w| Some(Merged { dir: w.dir.clone(), branch: w.branch.clone(), head: w.head.clone(), ignored: check(repo, w, &all).ok()? }))
        .collect()
}

/// Remove the worktree and its local branch, if everything `m` was offered for still holds.
pub fn remove(repo: &Path, m: &Merged) -> Result<(), String> {
    let all = listed(repo)?;
    let w = all.iter().find(|w| w.dir == m.dir && w.branch == m.branch).ok_or("ya no existe")?;
    if w.head != m.head {
        return Err("tiene commits que no están en el PR mergeado".into());
    }
    if check(repo, w, &all)? != m.ignored {
        return Err("cambió lo que se borraría: vuelve a abrir Cmd+P".into());
    }
    // A big `target/` takes a while, and stopping halfway would leave it half deleted.
    context::run("git", &["worktree", "remove", "--", &m.dir.to_string_lossy()], repo, Duration::from_secs(600))?;
    // -D: after a squash merge git does not see the branch as merged.
    git(repo, &["branch", "-D", "--", &m.branch]).map_err(|e| format!("worktree borrado, pero la rama no: {e}"))?;
    Ok(())
}

fn copy_dir(src: &Path, dst: &Path) -> std::io::Result<()> {
    std::fs::create_dir_all(dst)?;
    for e in std::fs::read_dir(src)? {
        let e = e?;
        let to = dst.join(e.file_name());
        if e.file_type()?.is_dir() {
            copy_dir(&e.path(), &to)?;
        } else {
            std::fs::copy(e.path(), to)?;
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sh(dir: &Path, cmd: &str) -> String {
        let out = std::process::Command::new("sh").args(["-c", cmd]).current_dir(dir).output().unwrap();
        assert!(out.status.success(), "{cmd}: {}", String::from_utf8_lossy(&out.stderr));
        String::from_utf8_lossy(&out.stdout).into_owned()
    }

    #[test]
    fn creates_reuses_and_checks_out() {
        let repo = std::env::temp_dir().join(format!("cardumen-worktree-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&repo);
        std::fs::create_dir_all(repo.join("openspec/changes/archive")).unwrap();
        sh(&repo, "git init -q -b main && git -c user.email=t@t -c user.name=t commit -q --allow-empty -m init");
        // Not committed: only in the main checkout.
        std::fs::create_dir_all(repo.join("openspec/changes/nuevo")).unwrap();
        std::fs::write(repo.join("openspec/changes/nuevo/tasks.md"), "- [ ] 1.1 x\n").unwrap();
        std::fs::create_dir_all(repo.join("openspec/changes/-x")).unwrap();
        assert_eq!(changes(&repo), vec!["nuevo".to_string()]);

        // New branch from HEAD, change folder copied, folder excluded.
        let dir = ensure(&repo, "nuevo").unwrap();
        assert_eq!(sh(&dir, "git branch --show-current").trim(), "nuevo");
        assert!(dir.join("openspec/changes/nuevo/tasks.md").exists());
        assert!(repo.join("openspec/changes/nuevo/tasks.md").exists());
        assert!(!sh(&repo, "git status --porcelain").contains(".claude"));
        assert_eq!(std::fs::read_to_string(repo.join(".git/info/exclude")).unwrap().matches("/.claude/worktrees/").count(), 1);
        // From inside the worktree, the main checkout is found.
        assert_eq!(main_root(&dir.join("openspec")).unwrap().canonicalize().unwrap(), repo.canonicalize().unwrap());

        // Second time: reused, exclude line not repeated.
        assert_eq!(ensure(&repo, "nuevo").unwrap(), dir);
        assert_eq!(std::fs::read_to_string(repo.join(".git/info/exclude")).unwrap().matches("/.claude/worktrees/").count(), 1);

        // Existing branch without a worktree: checked out, not recreated.
        sh(&repo, "git branch otro");
        let other = ensure(&repo, "otro").unwrap();
        assert_eq!(sh(&other, "git branch --show-current").trim(), "otro");

        // Branch busy in another worktree: git's error comes back.
        sh(&repo, "git worktree remove --force .claude/worktrees/otro");
        sh(&dir, "git switch -q otro");
        assert!(ensure(&repo, "otro").is_err());
        assert!(ensure(&repo, "--bad").is_err());
        let _ = std::fs::remove_dir_all(&repo);
    }

    #[test]
    fn removes_only_merged_worktrees_with_nothing_to_save() {
        let repo = std::env::temp_dir().join(format!("cardumen-merged-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&repo);
        std::fs::create_dir_all(&repo).unwrap();
        let repo = repo.canonicalize().unwrap();
        sh(&repo, "git init -q -b main && git config user.email t@t && git config user.name t && echo a > f && printf 'target/\\n*.local.json\\n/.claude/worktrees/\\n' > .gitignore && git add . && git commit -qm init");
        let names = ["ok", "fix/ok", "modificado", "nuevo", "oculto", "despues", "bloqueado", "proceso", "padre", "sin-pr"];
        for n in names {
            sh(&repo, &format!("git worktree add -q -b {n} .claude/worktrees/{n} && cd .claude/worktrees/{n} && git commit -q --allow-empty -m {n}"));
        }
        sh(&repo, "git worktree add -q -b fuera ../$(basename $PWD)-fuera");
        let dir = |n: &str| path(&repo, n);
        let head = |d: &Path| sh(d, "git rev-parse HEAD").trim().to_string();
        let mut prs: HashSet<(String, String)> = names.iter().filter(|n| **n != "sin-pr").map(|n| (n.to_string(), head(&dir(n)))).collect();
        prs.insert(("fuera".into(), head(&repo)));
        prs.insert(("main".into(), head(&repo)));

        // Ignored files are named, files first.
        sh(&dir("ok"), "mkdir target && echo x > target/o && echo x > config.local.json");
        sh(&dir("modificado"), "echo b > f");
        // New files count even if the user hides them from `git status`.
        sh(&repo, "git config status.showUntrackedFiles no");
        sh(&dir("nuevo"), "echo b > g");
        sh(&dir("oculto"), "git update-index --skip-worktree f && echo b > f");
        sh(&dir("despues"), "git commit -q --allow-empty -m mas");
        sh(&repo, "git worktree lock .claude/worktrees/bloqueado");
        sh(&dir("padre"), "git worktree add -q -b hijo .claude/worktrees/hijo");
        let mut inside = std::process::Command::new("sleep").arg("60").current_dir(dir("proceso")).spawn().unwrap();

        let mut found = removable(&repo, &prs);
        found.sort_by(|a, b| b.branch.cmp(&a.branch));
        assert_eq!(found.iter().map(|m| m.branch.as_str()).collect::<Vec<_>>(), ["ok", "fix/ok"]);
        assert_eq!(found[0].ignored, ["config.local.json", "target/"]);
        let _ = inside.kill();
        let _ = inside.wait();

        // What changed since the list was made stops it, and nothing is deleted.
        let ok = &found[0];
        sh(&dir("ok"), "echo b > g");
        assert_eq!(remove(&repo, ok), Err("tiene cambios sin guardar".into()));
        sh(&dir("ok"), "rm g && echo x > otro.local.json");
        assert!(remove(&repo, ok).unwrap_err().starts_with("cambió lo que se borraría"));
        sh(&dir("ok"), "rm otro.local.json && git commit -q --allow-empty -m mas");
        assert!(remove(&repo, ok).unwrap_err().starts_with("tiene commits"));
        sh(&dir("ok"), "git reset -q --hard HEAD~1");
        assert!(dir("ok").join("config.local.json").exists());

        for m in &found {
            remove(&repo, m).unwrap();
        }
        assert!(!dir("ok").exists() && !dir("fix/ok").exists());
        let branches = sh(&repo, "git branch --format='%(refname:short)'");
        let left: Vec<&str> = branches.lines().collect();
        assert!(!left.contains(&"ok") && !left.contains(&"fix/ok"));
        for n in &names[2..] {
            assert!(left.contains(n) && dir(n).join("f").exists(), "{n}");
        }
        assert_eq!(remove(&repo, ok), Err("ya no existe".into()));
        let _ = std::fs::remove_dir_all(repo.with_file_name(format!("{}-fuera", repo.file_name().unwrap().to_string_lossy())));
        let _ = std::fs::remove_dir_all(&repo);
    }

    #[test]
    fn merged_pr_heads() {
        let json = r#"[{"headRefName":"a","headRefOid":"1"},{"headRefName":"b"}]"#;
        assert_eq!(heads(json, "headRefName", "headRefOid"), HashSet::from([("a".to_string(), "1".to_string())]));
        assert!(heads("no json", "headRefName", "headRefOid").is_empty());
        let gitlab = r#"[{"iid":7,"source_branch":"b","sha":"2","squash_commit_sha":"3","merge_commit_sha":"4"}]"#;
        assert_eq!(heads(gitlab, "source_branch", "sha"), HashSet::from([("b".to_string(), "2".to_string())]));
    }

    #[test]
    fn checks_out_a_remote_branch() {
        let base = std::env::temp_dir().join(format!("cardumen-remote-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        let (origin, repo) = (base.join("origin"), base.join("clone"));
        std::fs::create_dir_all(&origin).unwrap();
        sh(&origin, "git init -q -b main && git -c user.email=t@t -c user.name=t commit -q --allow-empty -m init && git branch fix/glab-banner");
        sh(&base, "git clone -q origin clone");

        let dir = ensure_remote(&repo, "fix/glab-banner").unwrap();
        assert_eq!(dir, repo.join(".claude/worktrees/fix/glab-banner"));
        assert_eq!(sh(&dir, "git branch --show-current").trim(), "fix/glab-banner");
        assert_eq!(sh(&dir, "git rev-parse --abbrev-ref @{upstream}").trim(), "origin/fix/glab-banner");
        assert!(!sh(&repo, "git status --porcelain").contains(".claude"));
        // Reused the second time.
        assert_eq!(ensure_remote(&repo, "fix/glab-banner").unwrap(), dir);

        assert!(ensure_remote(&repo, "no-such-branch").is_err());
        assert!(ensure_remote(&repo, "../escape").is_err());
        assert!(ensure_remote(&repo, "a/-x").is_err());
        assert!(valid_branch("feat/qa-findings.v2"));
        let _ = std::fs::remove_dir_all(&base);
    }
}
