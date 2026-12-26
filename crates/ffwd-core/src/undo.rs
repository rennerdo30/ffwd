//! Undo for history operations (FF-72): merge, rebase, cherry-pick, revert
//! and reset move a branch from one commit to another. Going back is a reset,
//! done only while the branch still is where the operation left it, and only
//! in ways that keep uncommitted work.

use crate::git::Git;
use crate::refops::{OpError, backup_head, in_progress, run};

/// How the index and the files follow the branch back.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Back {
    /// The files go back too; local changes stay, or git refuses.
    Files,
    /// Only the branch moves (undoing a soft reset).
    Branch,
    /// The branch and the index move (undoing a mixed reset).
    Index,
}

/// Where a branch was before and after an operation.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Point {
    pub branch: String,
    pub before: String,
    pub after: String,
    /// In a sentence: "the rebase onto main".
    pub what: String,
    pub how: Back,
    /// This point takes back an undo.
    pub redo: bool,
    /// Other branches that moved with it.
    pub others: Vec<Other>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Other {
    pub branch: String,
    pub before: String,
    pub after: String,
}

/// Every local branch and its commit.
pub fn branches(git: &Git) -> Vec<(String, String)> {
    let out = run(git, &["for-each-ref", "--format=%(objectname) %(refname:lstrip=2)", "refs/heads"]);
    let out = out.unwrap_or_default();
    out.lines().filter_map(|l| l.split_once(' ')).map(|(id, name)| (name.to_string(), id.to_string())).collect()
}

impl Point {
    /// With the branches that were elsewhere `before`.
    pub fn with_others(mut self, git: &Git, before: &[(String, String)]) -> Point {
        let now: std::collections::HashMap<String, String> = branches(git).into_iter().collect();
        let moved = before.iter().filter(|(b, _)| *b != self.branch).filter_map(|(b, was)| {
            let after = now.get(b).filter(|n| *n != was)?;
            Some(Other { branch: b.clone(), before: was.clone(), after: after.clone() })
        });
        self.others = moved.collect();
        self
    }
}

/// The checked-out branch and its commit; `None` when detached or empty.
pub fn position(git: &Git) -> Option<(String, String)> {
    let branch = crate::push::current(git).ok()?;
    Some((branch, run(git, &["rev-parse", "--verify", "--quiet", "HEAD"]).ok()?))
}

/// The way back after an operation that started at `start`; `None` when it
/// moved nothing or left another branch checked out.
pub fn point(git: &Git, start: Option<(String, String)>, what: &str, how: Back) -> Option<Point> {
    let (branch, before) = start?;
    let (now, after) = position(git)?;
    (now == branch && before != after).then(|| Point {
        branch,
        before,
        after,
        what: what.into(),
        how,
        redo: false,
        others: Vec::new(),
    })
}

/// Files whose staged and unstaged versions both differ: resetting the index
/// would lose the staged one, which exists nowhere else.
fn partly_staged(git: &Git) -> Option<String> {
    let staged = run(git, &["diff", "--cached", "--name-only"]).ok()?;
    let unstaged = run(git, &["diff", "--name-only"]).ok()?;
    let unstaged: std::collections::HashSet<&str> = unstaged.lines().collect();
    staged.lines().find(|f| unstaged.contains(f)).map(str::to_string)
}

/// Moves the branch back. Refuses, changing nothing, when it moved on since
/// or when uncommitted work would be lost.
pub fn undo(git: &Git, p: &Point) -> Result<String, OpError> {
    let fail = |m: String| Err(OpError::Failed(m));
    if let Some(k) = in_progress(git) {
        return fail(format!("a {k} is stopped halfway: finish or abort it first"));
    }
    match position(git) {
        Some((b, _)) if b != p.branch => return fail(format!("{} is not checked out any more", p.branch)),
        Some((_, at)) if at == p.after => {}
        _ => return fail(format!("{} has moved on since. The Reflog shows where it was", p.branch)),
    }
    if p.how != Back::Branch
        && let Some(f) = partly_staged(git)
    {
        return fail(format!("{f} is partly staged, which this would lose: commit or stash it first"));
    }
    backup_head(git, "undo")?;
    let mode = match p.how {
        Back::Files => "--keep",
        Back::Branch => "--soft",
        Back::Index => "--mixed",
    };
    match run(git, &["reset", "-q", mode, &p.before]) {
        Ok(_) => {
            let done = if p.redo { "Redone" } else { "Undone" };
            // Each only from where it was left: later work on it stays.
            let stays: Vec<&str> = p
                .others
                .iter()
                .filter(|o| {
                    run(git, &["update-ref", &format!("refs/heads/{}", o.branch), &o.before, &o.after]).is_err()
                })
                .map(|o| o.branch.as_str())
                .collect();
            Ok(match stays[..] {
                [] => format!("{done}: {}", p.what),
                _ => format!("{done}: {}. Moved on since, so left alone: {}", p.what, stays.join(", ")),
            })
        }
        Err(e)
            if matches!(e, OpError::InTheWay(_))
                || ["not uptodate", "would be overwritten"].iter().any(|w| e.to_string().contains(w)) =>
        {
            fail("you have changes in files this would touch: commit or stash them first".into())
        }
        Err(e) => Err(e),
    }
}

/// The way back from the undo itself.
pub fn reversed(p: &Point) -> Point {
    let back = |o: &Other| Other { branch: o.branch.clone(), before: o.after.clone(), after: o.before.clone() };
    let others = p.others.iter().map(back).collect();
    Point { before: p.after.clone(), after: p.before.clone(), redo: !p.redo, others, ..p.clone() }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::refops::{MergeMode, ResetMode, checkout, create_branch, merge, rebase, reset};
    use std::path::PathBuf;

    fn repo(name: &str) -> (PathBuf, Git) {
        let dir = std::env::temp_dir().join(format!("ffwd-undo-{name}-{}", std::process::id()));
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
        for f in ["a", "b", "c"] {
            commit(&g, f);
        }
        (dir, g)
    }

    fn commit(g: &Git, f: &str) {
        std::fs::write(g.root.join(f), f).unwrap();
        g.output(&["add", "."]).unwrap();
        g.output(&["commit", "-q", "-m", f]).unwrap();
    }

    fn status(g: &Git) -> String {
        run(g, &["status", "--porcelain"]).unwrap()
    }

    fn text(g: &Git, f: &str) -> String {
        std::fs::read_to_string(g.root.join(f)).unwrap_or_default()
    }

    /// Every kind of reset comes back to where it started, with the same
    /// index and files, and can be redone.
    #[test]
    fn resets_come_back() {
        for (mode, how) in
            [(ResetMode::Soft, Back::Branch), (ResetMode::Mixed, Back::Index), (ResetMode::Hard, Back::Files)]
        {
            let (dir, g) = repo(&format!("reset-{mode:?}"));
            let start = position(&g);
            reset(&g, "HEAD~2", mode).unwrap();
            let after = status(&g);
            let p = point(&g, start.clone(), "the reset", how).unwrap();
            assert_eq!(undo(&g, &p).unwrap(), "Undone: the reset");
            assert_eq!((position(&g), status(&g)), (start, String::new()), "{mode:?}");
            assert_eq!((text(&g, "b"), text(&g, "c")), ("b".into(), "c".into()));
            let r = reversed(&p);
            assert_eq!(undo(&g, &r).unwrap(), "Redone: the reset");
            assert_eq!(status(&g), after, "{mode:?}: redone");
            let _ = std::fs::remove_dir_all(&dir);
        }
    }

    #[test]
    fn rebase_and_merge_come_back_and_keep_local_changes() {
        let (dir, g) = repo("rebase");
        create_branch(&g, "topic", "HEAD~1", true).unwrap();
        commit(&g, "t");
        let start = position(&g);
        rebase(&g, "main").unwrap();
        let p = point(&g, start.clone(), "the rebase", Back::Files).unwrap();
        // Work that has nothing to do with it survives.
        std::fs::write(dir.join("a"), "edited").unwrap();
        std::fs::write(dir.join("new"), "new").unwrap();
        undo(&g, &p).unwrap();
        assert_eq!(position(&g), start);
        assert_eq!((text(&g, "a"), text(&g, "new"), dir.join("c").exists()), ("edited".into(), "new".into(), false));
        g.output(&["checkout", "-q", "--", "a"]).unwrap();
        checkout(&g, "main").unwrap();
        let start = position(&g);
        merge(&g, "topic", MergeMode::NoFastForward).unwrap();
        let p = point(&g, start.clone(), "the merge", Back::Files).unwrap();
        undo(&g, &p).unwrap();
        assert_eq!((position(&g), dir.join("t").exists()), (start.clone(), false));
        // Nothing moved: nothing to undo.
        assert_eq!(point(&g, start, "nothing", Back::Files), None);
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Refused, and nothing changes: the branch moved on, another branch is
    /// checked out, or uncommitted work is in the way.
    #[test]
    fn refuses_rather_than_lose_work() {
        let (dir, g) = repo("refuse");
        let start = position(&g);
        reset(&g, "HEAD~1", ResetMode::Hard).unwrap();
        let p = point(&g, start, "the reset", Back::Files).unwrap();
        let refused = |why: &str| {
            let was = (position(&g), status(&g));
            let e = undo(&g, &p).unwrap_err().to_string();
            assert!(e.contains(why), "{e}");
            assert_eq!((position(&g), status(&g)), was, "{why}: nothing changed");
        };
        // An untracked file stands where the undo would write one.
        std::fs::write(dir.join("c"), "mine").unwrap();
        refused("changes in files this would touch");
        assert_eq!(text(&g, "c"), "mine");
        std::fs::remove_file(dir.join("c")).unwrap();
        // One version staged, another in the file.
        std::fs::write(dir.join("a"), "staged").unwrap();
        g.output(&["add", "a"]).unwrap();
        std::fs::write(dir.join("a"), "later").unwrap();
        refused("a is partly staged");
        g.output(&["reset", "-q", "--hard"]).unwrap();
        g.output(&["switch", "-q", "-c", "other"]).unwrap();
        refused("main is not checked out");
        g.output(&["switch", "-q", "main"]).unwrap();
        commit(&g, "more");
        refused("main has moved on");
        let _ = std::fs::remove_dir_all(&dir);
    }
}
