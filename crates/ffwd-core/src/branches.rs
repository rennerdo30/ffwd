//! Keeping many branches in order (FF-36): moving the ones behind their
//! upstream without checking them out, and finding the ones that are done.

use crate::git::{Git, GitError, by_command_line};
use crate::log::Oid;
use crate::refops::{OpError, run, why};
use std::collections::{BTreeMap, HashMap, HashSet};

const FIELD: char = '\u{1f}';

/// Branches that live on after they were merged: never called stale.
const LONG_LIVED: [&str; 6] = ["main", "master", "trunk", "develop", "development", "dev"];

/// A local branch as `for-each-ref` describes it.
struct Local {
    name: String,
    tip: String,
    /// The full name of what it tracks, and how people read it.
    upstream: String,
    shown: String,
    gone: bool,
    /// Checked out here or in another worktree.
    in_use: bool,
}

fn locals(git: &Git, merged_into: Option<&str>) -> Result<Vec<Local>, OpError> {
    let format = "--format=%(refname:lstrip=2)%1f%(objectname)%1f%(upstream)%1f%(upstream:short)%1f%(upstream:track,nobracket)%1f%(worktreepath)";
    let merged = merged_into.map(|m| format!("--merged={m}"));
    let mut args = vec!["for-each-ref", format];
    args.extend(merged.as_deref());
    args.push("refs/heads");
    let out = git.output_limited(&args, 64 << 20).map_err(why)?;
    Ok(String::from_utf8_lossy(&out)
        .lines()
        .filter_map(|l| {
            let f: Vec<&str> = l.split(FIELD).collect();
            let [name, tip, upstream, shown, state, folder] = f[..] else { return None };
            Some(Local {
                name: name.into(),
                tip: tip.into(),
                upstream: upstream.into(),
                shown: shown.into(),
                gone: state == "gone",
                in_use: !folder.is_empty(),
            })
        })
        .collect())
}

fn tip12(t: &str) -> &str {
    t.get(..12).unwrap_or(t)
}

/// Moves `branches` to their upstreams without checking them out. Git does
/// it only where no commit is lost and no worktree has the branch.
pub fn fast_forward(git: &Git, branches: &[String]) -> Result<String, OpError> {
    let wanted: HashSet<&String> = branches.iter().collect();
    let before: Vec<Local> = locals(git, None)?.into_iter().filter(|l| wanted.contains(&l.name)).collect();
    let specs: Vec<String> = before
        .iter()
        .filter(|l| !l.in_use && !l.gone && !l.upstream.is_empty())
        .map(|l| format!("{}:refs/heads/{}", l.upstream, l.name))
        .collect();
    let specs: Vec<&str> = specs.iter().map(String::as_str).collect();
    for part in by_command_line(&specs) {
        let mut args = vec!["fetch", "--no-tags", "--no-prune", "--no-recurse-submodules"];
        args.extend(["--no-write-fetch-head", "."]);
        args.extend(part);
        match git.run_with(&args, None, &[], 1 << 20) {
            // Refused for some of them: the others have moved.
            Ok(_) => {}
            Err(GitError::Failed { stderr, .. }) if stderr.contains("[rejected]") => {}
            Err(e) => return Err(why(e)),
        }
    }
    let after: HashMap<String, String> = locals(git, None)?.into_iter().map(|l| (l.name, l.tip)).collect();
    let (moved, stayed): (Vec<&Local>, Vec<&Local>) =
        before.iter().partition(|l| after.get(&l.name).is_some_and(|tip| *tip != l.tip));
    let stayed: Vec<&str> = stayed.iter().map(|l| l.name.as_str()).collect();
    let back: Vec<String> = moved.iter().map(|l| format!("git branch -f {} {}", l.name, tip12(&l.tip))).collect();
    let back = back.join("; ");
    match moved[..] {
        [] => Err(OpError::Failed(format!("nothing to move without losing commits: {}", stayed.join(", ")))),
        [l] if stayed.is_empty() => {
            let n = run(git, &["rev-list", "--count", &format!("{}..refs/heads/{}", l.tip, l.name)])?;
            let n = if n == "1" { "1 commit".into() } else { format!("{n} commits") };
            Ok(format!("Moved {} by {n} to {}. To go back: {back}", l.name, l.shown))
        }
        _ => {
            let names: Vec<&str> = moved.iter().map(|l| l.name.as_str()).collect();
            let n = if names.len() == 1 { "1 branch".into() } else { format!("{} branches", names.len()) };
            let rest = if stayed.is_empty() { String::new() } else { format!(" Left alone: {}.", stayed.join(", ")) };
            Ok(format!("Moved {n} to their upstream: {}.{rest} To go back: {back}", names.join(", ")))
        }
    }
}

/// Branches that are probably done with.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Stale {
    /// The branch the others are merged into, here or on the remote: `main`.
    pub into: String,
    pub merged: Vec<String>,
    /// Not merged as they are, but deleted on the remote: squashed there,
    /// most likely.
    pub gone: Vec<String>,
}

/// The branch that finished work ends up in, as a full ref and by its name:
/// the remote's default branch, the usual names, else the one that is
/// checked out.
fn default_branch(git: &Git) -> Option<(String, String)> {
    let remote = crate::push::remote_for(git, "").unwrap_or_default();
    let there = format!("refs/remotes/{remote}/");
    let full = run(git, &["symbolic-ref", "--quiet", &format!("{there}HEAD")])
        .ok()
        .into_iter()
        .chain(LONG_LIVED.iter().flat_map(|n| [format!("{there}{n}"), format!("refs/heads/{n}")]))
        .chain(["HEAD".into()])
        .find(|r| run(git, &["rev-parse", "--verify", "--quiet", &format!("{r}^{{commit}}")]).is_ok())?;
    let name = full.strip_prefix(&there).or(full.strip_prefix("refs/heads/")).map(str::to_string);
    let name = name.or_else(|| crate::push::current(git).ok()).unwrap_or_else(|| "HEAD".into());
    Some((full, name))
}

/// Those of `names` that never got a commit: their reflog only says that
/// they were created.
fn never_used(git: &Git, names: &[String]) -> HashSet<String> {
    let full: Vec<String> = names.iter().map(|n| format!("refs/heads/{n}")).collect();
    let full: Vec<&str> = full.iter().map(String::as_str).collect();
    let mut entries: HashMap<String, usize> = HashMap::new();
    for part in by_command_line(&full) {
        let mut args = vec!["log", "--walk-reflogs", "--format=%gD"];
        args.extend(part);
        args.push("--");
        let out = git.output_limited(&args, 64 << 20).unwrap_or_default();
        for l in String::from_utf8_lossy(&out).lines() {
            if let Some((name, _)) = l.strip_prefix("refs/heads/").and_then(|l| l.rsplit_once("@{")) {
                *entries.entry(name.into()).or_default() += 1;
            }
        }
    }
    entries.into_iter().filter(|(_, n)| *n == 1).map(|(name, _)| name).collect()
}

/// Finds the local branches that are merged into the default branch or whose
/// upstream is gone. Never one that is checked out somewhere, a long-lived
/// one, or a new one without commits.
pub fn stale(git: &Git) -> Result<Stale, OpError> {
    let (into, own) = default_branch(git).ok_or_else(|| OpError::Failed("there is no commit yet".into()))?;
    let left_alone = |l: &Local| l.in_use || l.name == own || LONG_LIVED.contains(&l.name.as_str());
    let mut merged: BTreeMap<String, Local> = BTreeMap::new();
    // Merged here and not pushed yet counts, too.
    let here = format!("refs/heads/{own}");
    let here = run(git, &["rev-parse", "--verify", "--quiet", &here]).map(|_| here);
    for m in std::iter::once(&into).chain(here.as_ref().ok().filter(|h| **h != into)) {
        merged.extend(locals(git, Some(m))?.into_iter().filter(|l| !left_alone(l)).map(|l| (l.name.clone(), l)));
    }
    // Created and not used yet is new, not finished.
    let unpushed: Vec<String> = merged.values().filter(|l| l.upstream.is_empty()).map(|l| l.name.clone()).collect();
    for name in never_used(git, &unpushed) {
        merged.remove(&name);
    }
    let gone = locals(git, None)?
        .into_iter()
        .filter(|l| l.gone && !left_alone(l) && !merged.contains_key(&l.name))
        .map(|l| l.name)
        .collect();
    Ok(Stale { into: own, merged: merged.into_keys().collect(), gone })
}

/// Whether every commit of branch `name` is also on another branch, here or
/// on a remote. `git branch -d` only asks the checked-out branch and the
/// upstream.
pub(crate) fn kept_elsewhere(git: &Git, name: &str, tip: &str) -> bool {
    let not = format!("--exclude=refs/heads/{name}");
    let args = ["rev-list", "--max-count=1", tip, "--not", &not, "--glob=refs/heads/", "--remotes"];
    run(git, &args).is_ok_and(|out| out.is_empty() && Oid::from_hex(tip.as_bytes()).is_some())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::refops;
    use std::path::PathBuf;

    fn commit(g: &Git, subject: &str) {
        g.output(&["commit", "-q", "--allow-empty", "-m", subject]).unwrap();
    }

    fn at(g: &Git, r: &str) -> String {
        run(g, &["log", "-1", "--format=%s", r]).unwrap()
    }

    /// A clone of a repository with `main`, whose own commits can be pushed.
    fn repo(name: &str) -> (PathBuf, Git) {
        let base = std::env::temp_dir().join(format!("ffwd-branches-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        std::fs::create_dir_all(&base).unwrap();
        let here = Git { root: base.clone() };
        here.output(&["init", "-q", "--bare", "-b", "main", "hub.git"]).unwrap();
        here.output(&["clone", "-q", "hub.git", "mine"]).unwrap();
        let g = Git { root: base.join("mine") };
        for a in [
            &["config", "user.name", "ffwd test"][..],
            &["config", "user.email", "test@example.invalid"],
            &["config", "commit.gpgsign", "false"],
        ] {
            g.output(a).unwrap();
        }
        g.output(&["switch", "-q", "-C", "main"]).unwrap();
        commit(&g, "first");
        g.output(&["push", "-q", "-u", "origin", "main"]).unwrap();
        g.output(&["remote", "set-head", "origin", "main"]).unwrap();
        (base, g)
    }

    /// Branch `name` at the first commit, with an upstream one commit ahead.
    fn behind(g: &Git, name: &str) {
        g.output(&["switch", "-q", "-c", name, "main"]).unwrap();
        commit(g, &format!("news of {name}"));
        g.output(&["push", "-q", "-u", "origin", name]).unwrap();
        g.output(&["reset", "-q", "--soft", "HEAD~1"]).unwrap();
        g.output(&["switch", "-q", "main"]).unwrap();
    }

    #[test]
    fn branches_move_without_a_checkout() {
        let (base, g) = repo("ff");
        for b in ["a", "b", "own", "busy"] {
            behind(&g, b);
        }
        let m = fast_forward(&g, &["a".into()]).unwrap();
        assert!(m.starts_with("Moved a by 1 commit to origin/a. To go back: git branch -f a "), "{m}");
        assert_eq!((at(&g, "a").as_str(), at(&g, "HEAD").as_str()), ("news of a", "first"));
        // One with a commit of its own and one that is checked out stay.
        g.output(&["switch", "-q", "own"]).unwrap();
        commit(&g, "mine");
        g.output(&["switch", "-q", "busy"]).unwrap();
        let names: Vec<String> = ["b", "own", "busy"].iter().map(|s| s.to_string()).collect();
        let m = fast_forward(&g, &names).unwrap();
        assert!(m.starts_with("Moved 1 branch to their upstream: b. Left alone: busy, own. "), "{m}");
        assert_eq!(at(&g, "b"), "news of b");
        assert_eq!((at(&g, "own").as_str(), at(&g, "busy").as_str()), ("mine", "first"));
        let e = fast_forward(&g, &names[1..]).unwrap_err().to_string();
        assert_eq!(e, "nothing to move without losing commits: busy, own");
        // The way back works as it says.
        let back = m.split("To go back: ").nth(1).unwrap();
        let args: Vec<&str> = back.split(' ').skip(1).collect();
        g.output(&args).unwrap();
        assert_eq!(at(&g, "b"), "first");
        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn stale_branches() {
        let (base, g) = repo("stale");
        let branch = |name: &str| {
            g.output(&["switch", "-q", "-c", name, "main"]).unwrap();
            commit(&g, &format!("work on {name}"));
        };
        // Merged and pushed.
        branch("done");
        g.output(&["switch", "-q", "main"]).unwrap();
        g.output(&["merge", "-q", "--no-ff", "-m", "merge done", "done"]).unwrap();
        g.output(&["push", "-q"]).unwrap();
        // Squashed on the remote, which then deleted it.
        branch("squashed");
        g.output(&["push", "-q", "-u", "origin", "squashed"]).unwrap();
        g.output(&["push", "-q", "origin", "--delete", "squashed"]).unwrap();
        // Still worked on, long-lived, just created, checked out elsewhere.
        branch("open");
        g.output(&["branch", "develop", "main~1"]).unwrap();
        g.output(&["branch", "new", "main"]).unwrap();
        g.output(&["branch", "elsewhere", "main~1"]).unwrap();
        g.output(&["worktree", "add", "-q", "../other", "elsewhere"]).unwrap();
        // Merged here, not pushed yet.
        branch("just-merged");
        g.output(&["switch", "-q", "main"]).unwrap();
        g.output(&["merge", "-q", "--no-ff", "-m", "merge it", "just-merged"]).unwrap();
        g.output(&["switch", "-q", "open"]).unwrap();
        let s = stale(&g).unwrap();
        assert_eq!(s.into, "main");
        assert_eq!(s.merged, ["done", "just-merged"]);
        assert_eq!(s.gone, ["squashed"]);
        // Without a remote, the local branch decides.
        g.output(&["remote", "remove", "origin"]).unwrap();
        let s = stale(&g).unwrap();
        assert_eq!((s.into.as_str(), s.merged.len(), s.gone.len()), ("main", 2, 0));
        let _ = std::fs::remove_dir_all(&base);
    }

    /// A default branch with a folder in its name, and none of the usual ones.
    #[test]
    fn the_default_branch_can_have_any_name() {
        let (base, g) = repo("default");
        g.output(&["push", "-q", "origin", "main:refs/heads/line/next"]).unwrap();
        g.output(&["remote", "set-head", "origin", "line/next"]).unwrap();
        g.output(&["switch", "-q", "-c", "line/next", "--track", "origin/line/next"]).unwrap();
        g.output(&["switch", "-q", "-c", "done"]).unwrap();
        commit(&g, "done");
        g.output(&["push", "-q", "origin", "done:line/next"]).unwrap();
        g.output(&["switch", "-q", "main"]).unwrap();
        let s = stale(&g).unwrap();
        assert_eq!((s.into.as_str(), s.merged), ("line/next", vec!["done".to_string()]));
        // Only a branch with a name of its own.
        g.output(&["remote", "remove", "origin"]).unwrap();
        g.output(&["switch", "-q", "line/next"]).unwrap();
        g.output(&["merge", "-q", "--ff-only", "done"]).unwrap();
        g.output(&["branch", "-D", "-q", "main"]).unwrap();
        let s = stale(&g).unwrap();
        assert_eq!((s.into.as_str(), s.merged), ("line/next", vec!["done".to_string()]));
        let _ = std::fs::remove_dir_all(&base);
    }

    /// "On no other branch" is about all branches, not only the one that is
    /// checked out.
    #[test]
    fn a_merged_branch_is_deleted_from_anywhere() {
        let (base, g) = repo("anywhere");
        g.output(&["switch", "-q", "-c", "side"]).unwrap();
        for b in ["one", "two", "lost"] {
            g.output(&["switch", "-q", "-c", b, "main"]).unwrap();
            commit(&g, b);
        }
        g.output(&["switch", "-q", "main"]).unwrap();
        g.output(&["merge", "-q", "--no-ff", "-m", "merge", "one"]).unwrap();
        g.output(&["merge", "-q", "--no-ff", "-m", "merge", "two"]).unwrap();
        g.output(&["switch", "-q", "side"]).unwrap();
        let m = refops::delete_branch(&g, "one", false).unwrap();
        assert!(m.starts_with("Deleted one."), "{m}");
        let m = refops::delete_many(&g, &["two".into(), "lost".into()], &[], false).unwrap();
        assert!(m.starts_with("Deleted 1 branch. Kept lost: commits on no other branch."), "{m}");
        let _ = std::fs::remove_dir_all(&base);
    }
}
