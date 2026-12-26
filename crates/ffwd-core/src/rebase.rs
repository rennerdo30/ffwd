//! Interactive rebase without an editor: ffwd builds the todo list from
//! the user's plan and hands it to `git rebase -i` through
//! `GIT_SEQUENCE_EDITOR`. Rewording runs `git commit --amend -F <file>`
//! after the pick, squash keeps Git's combined message (`GIT_EDITOR=true`),
//! so Git never waits for an editor. HEAD is saved under
//! `refs/ffwd/backup/` first (AGENTS.md rule 8); conflicts stop the rebase
//! like the CLI, and Local Changes continues or aborts it.

use crate::git::Git;
use crate::refops::{OpError, conflicts, in_progress, run};

type R = Result<String, OpError>;

/// The most commits one plan may hold.
pub const MAX_COMMITS: usize = 500;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Action {
    Pick,
    /// Keep the commit with this new subject and its old description, or,
    /// when it has several lines, with this whole message.
    Reword(String),
    /// Stop after this commit, so that it can be changed or taken apart.
    Edit,
    /// Fold into the commit before it, keeping both messages.
    Squash,
    /// Fold into the commit before it, keeping its message only.
    Fixup,
    Drop,
}

impl Action {
    pub fn name(&self) -> &'static str {
        match self {
            Action::Pick => "pick",
            Action::Reword(_) => "reword",
            Action::Edit => "edit",
            Action::Squash => "squash",
            Action::Fixup => "fixup",
            Action::Drop => "drop",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Step {
    /// Full SHA.
    pub sha: String,
    pub subject: String,
    pub action: Action,
}

/// The commits to rebase, and onto what.
#[derive(Clone, Debug, Default)]
pub struct Planned {
    /// `None`: from the root.
    pub base: Option<String>,
    /// Oldest first.
    pub steps: Vec<Step>,
    /// The user's Git moves the branches in between along
    /// (`rebase.updateRefs`).
    pub update_refs: bool,
}

/// Another branch that points at a commit of the plan and moves along.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Along {
    pub branch: String,
    /// The commit it is at, a step of the plan.
    pub sha: String,
}

/// The commits from `from` (included) up to HEAD, oldest first, as picks.
/// Refuses merges in the range (they need `--rebase-merges`) and more
/// than [`MAX_COMMITS`] commits.
pub fn plan(git: &Git, from: &str) -> Result<Planned, OpError> {
    let from_sha = run(git, &["rev-parse", "--verify", &format!("{from}^{{commit}}")])?;
    if run(git, &["merge-base", "--is-ancestor", &from_sha, "HEAD"]).is_err() {
        return Err(OpError::Failed("That commit is not part of the current branch".into()));
    }
    // The base is the parent; a root commit rebases with --root.
    let base = run(git, &["rev-parse", "--verify", "--quiet", &format!("{from_sha}^")]).ok();
    let range = match &base {
        Some(b) => format!("{b}..HEAD"),
        None => "HEAD".into(),
    };
    let merges = run(git, &["rev-list", "--merges", "--count", &range])?;
    if merges.trim() != "0" {
        return Err(OpError::Failed(format!(
            "The range has {} merge commit(s); interactive rebase here keeps history linear",
            merges.trim()
        )));
    }
    let out = run(git, &["log", "--reverse", "--format=%H%x1f%s", &range])?;
    let steps: Vec<Step> = out
        .lines()
        .filter_map(|l| l.split_once('\x1f'))
        .map(|(sha, s)| Step { sha: sha.to_string(), subject: s.to_string(), action: Action::Pick })
        .collect();
    if steps.len() > MAX_COMMITS {
        return Err(OpError::Failed(format!("More than {MAX_COMMITS} commits; pick a later commit")));
    }
    let update_refs = run(git, &["config", "--type=bool", "--get", "rebase.updateRefs"]).is_ok_and(|v| v == "true");
    Ok(Planned { base, steps, update_refs })
}

/// What to do with several commits at once.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Together {
    /// Fold them into the oldest of them.
    Squash,
    Drop,
}

/// Prepares a plan that squashes or drops the commits `chosen` (full SHAs).
/// Squashed ones move next to the oldest of them; the rest keep their order.
pub fn prepare(steps: Vec<Step>, chosen: &[String], what: Together) -> Result<Vec<Step>, String> {
    let is_chosen = |s: &Step| chosen.contains(&s.sha);
    let n = steps.iter().filter(|s| is_chosen(s)).count();
    if n < chosen.len() {
        let gone = chosen.len() - n;
        let are = if gone == 1 { "is" } else { "are" };
        return Err(format!("{gone} of these commits {are} not on the current branch"));
    }
    let Some(first) = steps.iter().position(is_chosen) else { return Ok(steps) };
    let act = |mut s: Step, a: Action| {
        s.action = a;
        s
    };
    if what == Together::Drop {
        let mark = |s: Step| if is_chosen(&s) { act(s, Action::Drop) } else { s };
        return Ok(steps.into_iter().map(mark).collect());
    }
    let (mut group, mut rest): (Vec<Step>, Vec<Step>) = steps.into_iter().partition(is_chosen);
    let folded: Vec<Step> = group.split_off(1).into_iter().map(|s| act(s, Action::Squash)).collect();
    // Everything before the oldest chosen one stays before it.
    let after = rest.split_off(first);
    Ok([rest, group, folded, after].concat())
}

/// The whole message for a reworded commit.
fn message(git: &Git, sha: &str, new: &str) -> Result<String, OpError> {
    let new = new.trim_end();
    let old = if new.contains('\n') { String::new() } else { run(git, &["log", "-1", "--format=%b", sha])? };
    Ok(if old.is_empty() { format!("{new}\n") } else { format!("{new}\n\n{old}\n") })
}

/// The plan's files, next to Git's own state.
fn plan_dir(git: &Git) -> Result<std::path::PathBuf, OpError> {
    let gitdir = run(git, &["rev-parse", "--path-format=absolute", "--git-dir"])?;
    Ok(std::path::Path::new(&gitdir).join("ffwd-rebase"))
}

/// Removes the plan's files once the rebase is over. While it is stopped,
/// Git still needs the messages.
pub fn tidy(git: &Git) {
    if in_progress(git) != Some("rebase")
        && let Ok(dir) = plan_dir(git)
    {
        let _ = std::fs::remove_dir_all(dir);
    }
}

/// Why a plan cannot run, if it cannot.
pub fn check(steps: &[Step]) -> Option<String> {
    let kept: Vec<&Step> = steps.iter().filter(|s| s.action != Action::Drop).collect();
    if kept.is_empty() {
        return Some("Every commit would be dropped; use a reset instead".into());
    }
    if matches!(kept[0].action, Action::Squash | Action::Fixup) {
        return Some("The oldest kept commit has nothing to fold into".into());
    }
    if steps.iter().any(|s| matches!(&s.action, Action::Reword(m) if m.trim().is_empty())) {
        return Some("A reworded commit needs a message".into());
    }
    None
}

/// A path the editor commands can use (`sh` on every platform Git runs on).
fn sh_path(p: &std::path::Path) -> String {
    format!("'{}'", p.to_string_lossy().replace('\\', "/").replace('\'', "'\\''"))
}

/// Runs the plan (oldest first) on top of `base` (`None`: from the root). The
/// branches in `along` follow their commits, also into the commit that those
/// are folded into.
pub fn run_plan(git: &Git, base: Option<&str>, steps: &[Step], along: &[Along]) -> R {
    if let Some(why) = check(steps) {
        return Err(OpError::Failed(why));
    }
    let secs = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs());
    let backup = format!("refs/ffwd/backup/rebase-i-{secs}");
    run(git, &["update-ref", &backup, "HEAD"])?;
    let dir = plan_dir(git)?;
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).map_err(|e| OpError::Failed(format!("cannot write the plan: {e}")))?;
    let mut todo = String::new();
    let mut follow: Vec<&str> = Vec::new();
    for (i, s) in steps.iter().enumerate() {
        let a = match &s.action {
            Action::Reword(_) => "pick",
            other => other.name(),
        };
        todo.push_str(&format!("{a} {}\n", s.sha));
        if let Action::Reword(m) = &s.action {
            let f = dir.join(format!("msg-{i}.txt"));
            std::fs::write(&f, message(git, &s.sha, m)?)
                .map_err(|e| OpError::Failed(format!("cannot write the plan: {e}")))?;
            todo.push_str(&format!("exec git commit --amend --allow-empty --only -q -F {}\n", sh_path(&f)));
        }
        follow.extend(along.iter().filter(|a| a.sha == s.sha).map(|a| a.branch.as_str()));
        let folds = steps.get(i + 1).is_some_and(|n| matches!(n.action, Action::Squash | Action::Fixup));
        if !folds {
            for b in follow.drain(..) {
                todo.push_str(&format!("update-ref refs/heads/{b}\n"));
            }
        }
    }
    let todo_file = dir.join("todo");
    std::fs::write(&todo_file, &todo).map_err(|e| OpError::Failed(format!("cannot write the plan: {e}")))?;
    let mut args = vec!["rebase", "-i", "--autostash"];
    match base {
        Some(b) => args.push(b),
        None => args.push("--root"),
    }
    let mut cmd = git.command(&args);
    cmd.env("GIT_SEQUENCE_EDITOR", format!("cp {}", sh_path(&todo_file)))
        .env("GIT_EDITOR", "true")
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped());
    let t = std::time::Instant::now();
    let out = cmd.output().map_err(|e| OpError::Failed(format!("could not start git: {e}")))?;
    crate::git::note(&args, out.status.code(), &out.stderr, t);
    tidy(git);
    if out.status.success() {
        // At an edit stop Git says that all is well, too.
        if let Some(s) = stop(git) {
            return Ok(s.sentence());
        }
        return Ok(format!("Rebased {} commit{}", steps.len(), if steps.len() == 1 { "" } else { "s" }));
    }
    if let Some(c) = conflicts(git, "git rebase --abort") {
        return Err(c);
    }
    let err = String::from_utf8_lossy(&out.stderr);
    let why = err
        .lines()
        .map(str::trim)
        .rfind(|l| l.starts_with("fatal:") || l.starts_with("error:"))
        .or(err.lines().map(str::trim).rfind(|l| !l.is_empty()))
        .unwrap_or("git reported an error")
        .trim_start_matches("fatal: ")
        .trim_start_matches("error: ")
        .to_string();
    Err(OpError::Failed(format!("{why}. The old tip is kept as {backup}")))
}

/// Where a rebase stands that has stopped.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Stop {
    /// The commit it stopped at, as it was before.
    pub sha: String,
    pub short: String,
    pub subject: String,
    /// Which of the commits it is, counted from 1.
    pub nr: usize,
    pub of: usize,
    /// It stopped to let the user change this commit, not at conflicts.
    pub edit: bool,
    /// The commit was taken apart, and nothing is committed since.
    pub apart: bool,
    /// Files of the commit that are in no commit any more, since it was
    /// changed. Git goes on without a word about them.
    pub missing: Vec<String>,
}

impl Stop {
    fn sentence(&self) -> String {
        format!("Stopped at {} \"{}\": change it, then continue", self.short, self.subject)
    }
}

fn state_dir(git: &Git) -> Option<std::path::PathBuf> {
    let dir = run(git, &["rev-parse", "--path-format=absolute", "--git-path", "rebase-merge"]).ok()?;
    Some(std::path::PathBuf::from(dir)).filter(|d| d.is_dir())
}

fn read(dir: &std::path::Path, name: &str) -> Option<String> {
    std::fs::read_to_string(dir.join(name)).ok().map(|s| s.trim().to_string()).filter(|s| !s.is_empty())
}

/// The commit a stopped rebase is at; `None` when none is stopped.
pub fn stop(git: &Git) -> Option<Stop> {
    let dir = state_dir(git)?;
    let sha = read(&dir, "stopped-sha").or_else(|| read(&dir, "amend"))?;
    // Only commits count: ffwd's plan has lines of its own between them.
    let commits = |name: &str| {
        let is = |l: &&str| matches!(l.split(' ').next(), Some("pick" | "edit" | "reword" | "squash" | "fixup"));
        read(&dir, name).map_or(0, |t| t.lines().filter(is).count())
    };
    let (nr, left) = (commits("done"), commits("git-rebase-todo"));
    // Git writes the commit there that may be amended.
    let made = read(&dir, "amend");
    let apart = made.as_ref().is_some_and(|m| {
        let at = |rev: &str| run(git, &["rev-parse", "--verify", "--quiet", rev]).ok();
        let before = at(&format!("{m}^"));
        before.is_some() && before == at("HEAD")
    });
    let edit = made.is_some() && conflicts(git, "").is_none();
    let missing = match &made {
        Some(m) if edit && !apart => {
            let args = ["diff", "--name-only", "--no-renames", "--diff-filter=D", "-z", m, "HEAD"];
            run(git, &args).unwrap_or_default()
        }
        _ => String::new(),
    };
    let line = run(git, &["log", "-1", "--format=%H%x1f%h%x1f%s", &sha]).ok()?;
    let mut f = line.splitn(3, '\x1f');
    let (sha, short, subject) = (f.next()?, f.next()?, f.next()?);
    Some(Stop {
        sha: sha.into(),
        short: short.into(),
        subject: subject.into(),
        nr,
        of: nr + left,
        edit,
        apart,
        missing: missing.split('\0').filter(|p| !p.is_empty()).map(String::from).collect(),
    })
}

/// The branch a stopped rebase rewrites, and where it was before.
pub fn origin(git: &Git) -> Option<(String, String)> {
    let dir = state_dir(git)?;
    let branch = read(&dir, "head-name")?.strip_prefix("refs/heads/")?.to_string();
    Some((branch, read(&dir, "orig-head")?))
}

/// The other branches that a stopped rebase will move, and where they are.
pub fn moving(git: &Git) -> Vec<(String, String)> {
    let text = state_dir(git).and_then(|d| read(&d, "update-refs")).unwrap_or_default();
    let lines: Vec<&str> = text.lines().collect();
    // Three lines each: the ref, its old commit and its new one.
    let (groups, _) = lines.as_chunks::<3>();
    groups.iter().filter_map(|g| Some((g[0].strip_prefix("refs/heads/")?.to_string(), g[1].to_string()))).collect()
}

/// Takes the commit apart at which the rebase stopped: its changes are
/// uncommitted, to be committed in parts.
pub fn split(git: &Git) -> R {
    let fail = |m: &str| Err(OpError::Failed(m.into()));
    let Some(s) = stop(git).filter(|s| s.edit) else { return fail("no commit is being edited") };
    if s.apart {
        return fail("it is taken apart already");
    }
    if !run(git, &["status", "--porcelain", "--untracked-files=no"])?.is_empty() {
        return fail("commit or discard your changes first: they would mix with those of the commit");
    }
    if run(git, &["rev-parse", "--verify", "--quiet", "HEAD^"]).is_err() {
        return fail("the first commit cannot be taken apart");
    }
    run(git, &["reset", "-q", "HEAD^"])?;
    Ok(format!("{} is taken apart: commit its changes in parts, then continue", s.short))
}

/// Goes on after a commit was edited. `stage`: take the unstaged changes
/// along. `message`: what the commit is to say from now on.
pub fn go_on(git: &Git, stage: bool, message: Option<&str>) -> R {
    let Some(s) = stop(git).filter(|s| s.edit) else {
        return crate::conflict::continue_op(git, "rebase").map_err(OpError::Failed);
    };
    if s.apart {
        // Git would go on, and with it the commit would be gone: its new
        // files are only files that Git does not know.
        if !run(git, &["status", "--porcelain"])?.is_empty() {
            return Err(OpError::Failed(format!(
                "{} is taken apart and not committed again. Commit its changes first, or discard them to leave it out",
                s.short
            )));
        }
    } else {
        if stage {
            run(git, &["add", "-u"])?;
        } else if run(git, &["diff-files", "--quiet"]).is_err() && !run(git, &["diff", "--name-only"])?.is_empty() {
            return Err(OpError::Failed("some changes are not staged: stage or discard them first".into()));
        }
        let staged = run(git, &["diff-index", "--quiet", "--cached", "HEAD"]).is_err();
        let says = run(git, &["log", "-1", "--format=%B"])?;
        let new = message.map(str::trim).filter(|m| !m.is_empty() && *m != says.trim());
        // Git amends by itself only as long as the commit is untouched.
        if let Some(m) = new {
            let args = ["commit", "--amend", "--allow-empty", "--cleanup=whitespace", "-q", "-F", "-"];
            git.run_with(&args, Some(m.as_bytes()), &[], 1 << 20).map_err(crate::refops::why)?;
        } else if staged {
            run(git, &["commit", "--amend", "--allow-empty", "--no-edit", "-q"])?;
        }
    }
    let done = run(git, &["rebase", "--continue"]);
    tidy(git);
    if let Err(e) = done {
        return Err(conflicts(git, "git rebase --abort").unwrap_or(e));
    }
    Ok(stop(git).map_or_else(|| "The rebase is done".into(), |s| s.sentence()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    fn repo(name: &str) -> (PathBuf, Git) {
        let dir = std::env::temp_dir().join(format!("ffwd-rebase-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let g = Git { root: dir.clone() };
        for a in [
            &["init", "-q", "-b", "main"][..],
            &["config", "user.name", "ffwd test"],
            &["config", "user.email", "test@example.invalid"],
            &["config", "commit.gpgsign", "false"],
            &["config", "core.autocrlf", "false"],
        ] {
            g.output(a).unwrap();
        }
        for (f, m) in [("a", "one"), ("b", "two"), ("c", "three"), ("d", "four")] {
            std::fs::write(dir.join(f), f).unwrap();
            g.output(&["add", "."]).unwrap();
            g.output(&["commit", "-q", "-m", m]).unwrap();
        }
        (dir, g)
    }

    fn subjects(g: &Git) -> Vec<String> {
        String::from_utf8(g.output(&["log", "--format=%s"]).unwrap()).unwrap().lines().map(String::from).collect()
    }

    #[test]
    fn reorder_reword_squash_fixup_drop() {
        let (dir, g) = repo("all");
        let second = String::from_utf8(g.output(&["rev-parse", "HEAD~2"]).unwrap()).unwrap().trim().to_string();
        let Planned { base, mut steps, .. } = plan(&g, &second).unwrap();
        assert!(base.is_some());
        assert_eq!(steps.iter().map(|s| s.subject.as_str()).collect::<Vec<_>>(), ["two", "three", "four"]);
        // four first, reworded; then two; three folds into two; nothing dropped yet.
        steps.swap(0, 2); // four, three, two
        steps.swap(1, 2); // four, two, three
        steps[0].action = Action::Reword("four, reworded".into());
        steps[2].action = Action::Fixup;
        let old = g.output(&["rev-parse", "HEAD"]).unwrap();
        assert_eq!(run_plan(&g, base.as_deref(), &steps, &[]).unwrap(), "Rebased 3 commits");
        let kept = g.output(&["for-each-ref", "--format=%(objectname)", "refs/ffwd/backup/rebase-i-*"]).unwrap();
        assert_eq!(kept, old, "the old tip is kept");
        assert_eq!(subjects(&g), ["two", "four, reworded", "one"]);
        for f in ["a", "b", "c", "d"] {
            assert!(dir.join(f).exists(), "{f} is kept");
        }
        // Drop the newest and squash: the files follow.
        let Planned { base, mut steps, .. } = plan(&g, "HEAD~1").unwrap();
        steps[1].action = Action::Drop;
        run_plan(&g, base.as_deref(), &steps, &[]).unwrap();
        assert_eq!(subjects(&g), ["four, reworded", "one"]);
        assert!(!dir.join("b").exists() && !dir.join("c").exists(), "the dropped commit's files are gone");
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// A new subject does not cost the description.
    #[test]
    fn rewording_keeps_the_description() {
        let (dir, g) = repo("body");
        std::fs::write(dir.join("d"), "more").unwrap();
        g.output(&["commit", "-q", "-am", "five\n\nWhy it was done.\n\n- one\n- two"]).unwrap();
        let Planned { base, mut steps, .. } = plan(&g, "HEAD").unwrap();
        steps[0].action = Action::Reword("five, reworded".into());
        run_plan(&g, base.as_deref(), &steps, &[]).unwrap();
        let m = String::from_utf8(g.output(&["log", "-1", "--format=%B"]).unwrap()).unwrap();
        assert_eq!(m.trim_end(), "five, reworded\n\nWhy it was done.\n\n- one\n- two");
        // A message of several lines is the whole message.
        let Planned { base, mut steps, .. } = plan(&g, "HEAD").unwrap();
        steps[0].action = Action::Reword("six\n\nAnother reason.".into());
        run_plan(&g, base.as_deref(), &steps, &[]).unwrap();
        let m = String::from_utf8(g.output(&["log", "-1", "--format=%B"]).unwrap()).unwrap();
        assert_eq!(m.trim_end(), "six\n\nAnother reason.");
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// The rebase stops with conflicts, is continued, and still rewords
    /// what comes after them.
    #[test]
    fn rewording_after_a_conflict() {
        let (dir, g) = repo("late");
        for (text, m) in [("one\n", "x one"), ("two\n", "x two"), ("three\n", "x three")] {
            std::fs::write(dir.join("x"), text).unwrap();
            g.output(&["add", "."]).unwrap();
            g.output(&["commit", "-q", "-m", m]).unwrap();
        }
        let Planned { base, mut steps, .. } = plan(&g, "HEAD~2").unwrap();
        steps[1].action = Action::Drop;
        steps[2].action = Action::Reword("x three, reworded".into());
        let stopped = run_plan(&g, base.as_deref(), &steps, &[]);
        assert!(matches!(stopped, Err(OpError::Conflicts { files: 1, .. })), "{stopped:?}");
        crate::conflict::save_resolved(&g, "x", "three\n").unwrap();
        crate::conflict::continue_op(&g, "rebase").unwrap();
        assert_eq!(subjects(&g)[..2], ["x three, reworded", "x one"]);
        assert_eq!(crate::refops::in_progress(&g), None);
        assert!(!dir.join(".git/ffwd-rebase").exists(), "nothing is left behind");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn prepares_several_at_once() {
        let steps = |s: &str| -> Vec<Step> {
            s.split(' ').map(|n| Step { sha: n.into(), subject: n.into(), action: Action::Pick }).collect()
        };
        let show = |v: Vec<Step>| v.iter().map(|s| format!("{} {}", s.action.name(), s.sha)).collect::<Vec<_>>();
        let chosen = |s: &str| s.split(' ').map(String::from).collect::<Vec<_>>();
        let v = prepare(steps("a b c d e"), &chosen("b e d"), Together::Squash).unwrap();
        assert_eq!(show(v), ["pick a", "pick b", "squash d", "squash e", "pick c"]);
        let v = prepare(steps("a b c d e"), &chosen("e a"), Together::Drop).unwrap();
        assert_eq!(show(v), ["drop a", "pick b", "pick c", "pick d", "drop e"]);
        let e = prepare(steps("a b"), &chosen("b x"), Together::Squash).unwrap_err();
        assert_eq!(e, "1 of these commits is not on the current branch");
    }

    #[test]
    fn checks_plans_and_refuses_merges() {
        let s = |a: Action| Step { sha: "x".into(), subject: "s".into(), action: a };
        assert!(check(&[s(Action::Squash), s(Action::Pick)]).is_some(), "nothing to fold into");
        assert!(check(&[s(Action::Drop), s(Action::Fixup)]).is_some(), "the first kept one cannot fold");
        assert!(check(&[s(Action::Drop)]).is_some());
        assert!(check(&[s(Action::Reword(" ".into()))]).is_some());
        assert!(check(&[s(Action::Pick), s(Action::Squash)]).is_none());
        let (dir, g) = repo("merges");
        g.output(&["switch", "-q", "-c", "side", "HEAD~1"]).unwrap();
        std::fs::write(dir.join("e"), "e").unwrap();
        g.output(&["add", "."]).unwrap();
        g.output(&["commit", "-q", "-m", "side"]).unwrap();
        g.output(&["switch", "-q", "main"]).unwrap();
        g.output(&["merge", "-q", "--no-ff", "--no-edit", "side"]).unwrap();
        assert!(matches!(plan(&g, "HEAD~2"), Err(OpError::Failed(m)) if m.contains("merge")));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn root_and_conflicts() {
        let (dir, g) = repo("root");
        let root = String::from_utf8(g.output(&["rev-list", "--max-parents=0", "HEAD"]).unwrap()).unwrap();
        let Planned { base, mut steps, .. } = plan(&g, root.trim()).unwrap();
        assert!(base.is_none() && steps.len() == 4);
        steps[3].action = Action::Squash; // four into three: keeps both messages
        run_plan(&g, None, &steps, &[]).unwrap();
        assert_eq!(subjects(&g), ["three", "two", "one"]);
        let body = String::from_utf8(g.output(&["log", "-1", "--format=%B"]).unwrap()).unwrap();
        assert!(body.contains("three") && body.contains("four"), "{body}");
        // Swapping two commits that touch the same line stops with conflicts.
        std::fs::write(dir.join("a"), "x").unwrap();
        g.output(&["commit", "-q", "-am", "x"]).unwrap();
        std::fs::write(dir.join("a"), "y").unwrap();
        g.output(&["commit", "-q", "-am", "y"]).unwrap();
        let Planned { base, mut steps, .. } = plan(&g, "HEAD~1").unwrap();
        steps.swap(0, 1);
        let e = run_plan(&g, base.as_deref(), &steps, &[]).unwrap_err();
        assert!(matches!(e, OpError::Conflicts { .. }), "{e}");
        g.output(&["rebase", "--abort"]).unwrap();
        assert_eq!(subjects(&g)[0], "y", "abort restores the branch");
        let _ = std::fs::remove_dir_all(&dir);
    }

    fn rev(g: &Git, r: &str) -> String {
        run(g, &["rev-parse", r]).unwrap()
    }

    fn body(g: &Git, r: &str) -> String {
        run(g, &["log", "-1", "--format=%B", r]).unwrap()
    }

    /// Stops at "two" (`edit`), with "three" and "four" to come.
    fn at_two(name: &str) -> (PathBuf, Git, String) {
        let (dir, g) = repo(name);
        let two = rev(&g, "HEAD~2");
        let Planned { base, mut steps, .. } = plan(&g, &two).unwrap();
        steps[0].action = Action::Edit;
        let m = run_plan(&g, base.as_deref(), &steps, &[]).unwrap();
        assert_eq!(m, format!("Stopped at {} \"two\": change it, then continue", &two[..7]));
        (dir, g, two)
    }

    /// An edit stop is a stop, not the end; changing files and the message
    /// there changes that commit, and the rest follows.
    #[test]
    fn edit_a_commit_on_the_way() {
        let (dir, g, two) = at_two("edit");
        let s = stop(&g).unwrap();
        assert_eq!((s.sha.as_str(), s.subject.as_str(), s.nr, s.of), (two.as_str(), "two", 1, 3));
        assert!(s.edit && !s.apart);
        assert_eq!(origin(&g).map(|o| o.0).as_deref(), Some("main"));
        // Unstaged changes are not left behind without a word.
        std::fs::write(dir.join("b"), "changed").unwrap();
        assert!(go_on(&g, false, None).is_err());
        assert!(stop(&g).is_some(), "still there");
        assert_eq!(go_on(&g, true, Some("two, better\n\nand why\n#1 too")).unwrap(), "The rebase is done");
        assert_eq!(subjects(&g), ["four", "three", "two, better", "one"]);
        assert_eq!(body(&g, "HEAD~2"), "two, better\n\nand why\n#1 too");
        assert_eq!(run(&g, &["show", "HEAD:b"]).unwrap(), "changed");
        assert!(stop(&g).is_none() && origin(&g).is_none());
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Amended by hand, and then changed once more: both stay.
    #[test]
    fn an_amended_commit_can_change_again() {
        let (dir, g, _) = at_two("again");
        std::fs::write(dir.join("b"), "once").unwrap();
        g.output(&["commit", "-qa", "--amend", "-m", "two, amended"]).unwrap();
        std::fs::write(dir.join("b"), "twice").unwrap();
        g.output(&["add", "."]).unwrap();
        go_on(&g, false, None).unwrap();
        assert_eq!(subjects(&g), ["four", "three", "two, amended", "one"]);
        assert_eq!(run(&g, &["show", "HEAD:b"]).unwrap(), "twice");
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// One commit becomes two. Going on before anything is committed would
    /// lose it: the file is new, so Git sees nothing amiss.
    #[test]
    fn take_a_commit_apart() {
        let (dir, g, _) = at_two("apart");
        std::fs::write(dir.join("b2"), "b2").unwrap();
        g.output(&["add", "."]).unwrap();
        assert!(split(&g).unwrap_err().to_string().contains("commit or discard your changes first"));
        g.output(&["commit", "-q", "--amend", "--no-edit"]).unwrap();
        // Amended: it is the new commit that is taken apart.
        split(&g).unwrap();
        assert!(stop(&g).unwrap().apart && dir.join("b2").exists());
        assert!(go_on(&g, false, None).is_err());
        let _ = std::fs::remove_dir_all(&dir);

        let (dir, g, _) = at_two("apart2");
        assert!(split(&g).unwrap().contains("is taken apart"));
        assert!(stop(&g).unwrap().apart && dir.join("b").exists());
        assert!(split(&g).is_err());
        let e = go_on(&g, false, None).unwrap_err().to_string();
        assert!(e.contains("not committed again"), "{e}");
        assert!(stop(&g).is_some());
        g.output(&["add", "b"]).unwrap();
        g.output(&["commit", "-q", "-m", "two, first half"]).unwrap();
        std::fs::write(dir.join("b2"), "b2").unwrap();
        g.output(&["add", "b2"]).unwrap();
        g.output(&["commit", "-q", "-m", "two, second half"]).unwrap();
        assert!(!stop(&g).unwrap().apart);
        assert!(stop(&g).unwrap().missing.is_empty(), "all of it is committed again");
        go_on(&g, false, None).unwrap();
        assert_eq!(subjects(&g), ["four", "three", "two, second half", "two, first half", "one"]);
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Two stops in one plan: the first leads to the second.
    /// Only a part is committed again: the rest is named.
    #[test]
    fn what_is_in_no_commit_any_more() {
        let (dir, g, _) = at_two("missing");
        assert!(stop(&g).unwrap().missing.is_empty());
        std::fs::write(dir.join("b ä"), "b2").unwrap();
        g.output(&["add", "."]).unwrap();
        g.output(&["commit", "-q", "--amend", "--no-edit"]).unwrap();
        split(&g).unwrap();
        assert!(stop(&g).unwrap().missing.is_empty(), "that is another case: nothing is committed");
        g.output(&["add", "b ä"]).unwrap();
        g.output(&["commit", "-q", "-m", "a part"]).unwrap();
        assert_eq!(stop(&g).unwrap().missing, ["b"]);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn from_one_stop_to_the_next() {
        let (dir, g) = repo("stops");
        let Planned { base, mut steps, .. } = plan(&g, "HEAD~2").unwrap();
        steps[0].action = Action::Edit;
        steps[1].action = Action::Reword("three, new".into());
        steps[2].action = Action::Edit;
        run_plan(&g, base.as_deref(), &steps, &[]).unwrap();
        let m = go_on(&g, false, None).unwrap();
        assert!(m.starts_with("Stopped at ") && m.contains("\"four\""), "{m}");
        assert_eq!(stop(&g).map(|s| (s.nr, s.of)), Some((3, 3)));
        assert_eq!(go_on(&g, false, None).unwrap(), "The rebase is done");
        assert_eq!(subjects(&g), ["four", "three, new", "two", "one"]);
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Branches in between follow their commits: through a rewording, into
    /// the commit theirs is folded into, and back to the one below when
    /// theirs is dropped. One undo takes all of them back.
    #[test]
    fn branches_move_along() {
        let (dir, g) = repo("along");
        let at = |r: &str| rev(&g, r);
        for (b, r) in [("one", "HEAD~3"), ("two", "HEAD~2"), ("three", "HEAD~1"), ("same", "HEAD~1")] {
            g.output(&["branch", b, r]).unwrap();
        }
        assert!(!plan(&g, "HEAD~2").unwrap().update_refs);
        g.output(&["config", "rebase.updateRefs", "yes"]).unwrap();
        let Planned { base, mut steps, update_refs } = plan(&g, "HEAD~2").unwrap();
        assert!(update_refs);
        steps[0].action = Action::Reword("two, new".into());
        steps[2].action = Action::Fixup; // four into three
        let along: Vec<Along> =
            ["two", "three", "same"].iter().map(|b| Along { branch: b.to_string(), sha: at(b) }).collect();
        let before = crate::undo::branches(&g);
        let start = crate::undo::position(&g);
        run_plan(&g, base.as_deref(), &steps, &along).unwrap();
        assert_eq!(subjects(&g), ["three", "two, new", "one"]);
        assert_eq!((at("two"), at("three"), at("same")), (at("HEAD~1"), at("HEAD"), at("HEAD")));
        assert_eq!(at("one"), at("HEAD~2"), "it was not part of it");
        let p = crate::undo::point(&g, start, "the rebase", crate::undo::Back::Files).unwrap().with_others(&g, &before);
        assert_eq!(p.others.len(), 3);
        assert_eq!(crate::undo::undo(&g, &p).unwrap(), "Undone: the rebase");
        assert_eq!(crate::undo::branches(&g), before);
        // Work on one of them since then is left alone.
        let r = crate::undo::reversed(&p);
        g.output(&["branch", "-f", "two", "one"]).unwrap();
        let m = crate::undo::undo(&g, &r).unwrap();
        assert_eq!(m, "Redone: the rebase. Moved on since, so left alone: two");
        assert_eq!((at("three"), at("two")), (at("HEAD"), at("one")));
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// While it is stopped, ffwd knows which branches will move.
    #[test]
    fn branches_on_the_way_through_a_stop() {
        let (dir, g) = repo("way");
        g.output(&["branch", "part", "HEAD~2"]).unwrap();
        let was = rev(&g, "part");
        let Planned { base, mut steps, .. } = plan(&g, "HEAD~2").unwrap();
        steps[0].action = Action::Edit;
        run_plan(&g, base.as_deref(), &steps, &[Along { branch: "part".into(), sha: was.clone() }]).unwrap();
        assert_eq!(moving(&g), [("part".to_string(), was.clone())]);
        std::fs::write(dir.join("b"), "changed").unwrap();
        go_on(&g, true, None).unwrap();
        assert_eq!(rev(&g, "part"), rev(&g, "HEAD~2"));
        assert_ne!(rev(&g, "part"), was);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
