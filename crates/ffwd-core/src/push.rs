//! Pushing branches (FF-36, FF-39): where a branch goes that nobody has pushed
//! yet, to another name, to several remotes. Pushing never changes what a
//! branch tracks, unless it tracks nothing or the user asks for it.

use crate::force::rejected;
use crate::git::{Git, GitError};
use crate::refops::{OpError, count_refs, run, why};
use std::collections::HashSet;

type R = Result<String, OpError>;

/// Said when there is nowhere to push to.
pub const NO_REMOTE: &str = "this repository has no remote yet";

/// Git leaves a push to the user when the branch tracks one of another name
/// (`push.default` is `simple`).
pub fn other_name(output: &str) -> bool {
    output.contains("upstream branch of your current branch does not match")
}

/// The branch that is checked out.
pub(crate) fn current(git: &Git) -> R {
    // Not `--short`: with a tag of the same name that says `heads/<name>`.
    run(git, &["symbolic-ref", "--quiet", "HEAD"])
        .ok()
        .and_then(|full| full.strip_prefix("refs/heads/").map(str::to_string))
        .ok_or_else(|| OpError::Failed("no branch is checked out: create one first".into()))
}

/// The remote for a branch that tracks nothing: what the Git settings say,
/// else `origin`, else the first one.
pub fn remote_for(git: &Git, branch: &str) -> R {
    let out = run(git, &["remote"])?;
    let names: Vec<&str> = out.lines().collect();
    let set = |key: &str| run(git, &["config", "--get", key]).ok().filter(|r| names.contains(&r.as_str()));
    set(&format!("branch.{branch}.pushRemote"))
        .or_else(|| set("remote.pushDefault"))
        .or_else(|| set(&format!("branch.{branch}.remote")))
        .or_else(|| names.iter().find(|n| **n == "origin").or(names.first()).map(|n| n.to_string()))
        .ok_or_else(|| OpError::Failed(NO_REMOTE.into()))
}

fn local(name: &str) -> String {
    format!("refs/heads/{name}")
}

fn spec(from: &str, to: &str) -> String {
    format!("refs/heads/{from}:refs/heads/{to}")
}

/// Pushes the checked-out branch under its own name, and tracks that.
pub(crate) fn own_name(git: &Git) -> Result<Vec<String>, OpError> {
    let branch = current(git)?;
    let remote = remote_for(git, &branch)?;
    Ok(vec!["push".into(), "--progress".into(), "--set-upstream".into(), remote, spec(&branch, &branch)])
}

/// Pushes the checked-out branch to what it tracks, whatever that is called.
pub(crate) fn to_upstream(git: &Git) -> Result<Vec<String>, OpError> {
    let branch = current(git)?;
    let get = |what: &str| run(git, &["config", "--get", &format!("branch.{branch}.{what}")]);
    match (get("remote"), get("merge")) {
        (Ok(remote), Ok(to)) if !remote.is_empty() && !to.is_empty() => {
            Ok(vec!["push".into(), "--progress".into(), remote, format!("{}:{to}", local(&branch))])
        }
        _ => own_name(git),
    }
}

/// The local branches that track something that is there.
fn tracking(git: &Git) -> HashSet<String> {
    let format = "--format=%(refname:lstrip=2)%1f%(upstream)%1f%(upstream:track,nobracket)";
    let out = run(git, &["for-each-ref", format, "refs/heads"]).unwrap_or_default();
    out.lines()
        .filter_map(|l| {
            let mut f = l.split('\u{1f}');
            let (name, upstream, state) = (f.next()?, f.next()?, f.next()?);
            (!upstream.is_empty() && state != "gone").then(|| name.to_string())
        })
        .collect()
}

/// Runs a push. Refused since the remote has more: says for which branches.
fn push(git: &Git, args: &[String]) -> Result<(), OpError> {
    let a: Vec<&str> = std::iter::once("push").chain(args.iter().map(String::as_str)).collect();
    match git.run_with(&a, None, &[], 1 << 20) {
        Ok(_) => Ok(()),
        Err(GitError::Failed { stderr, .. }) if rejected(&stderr) => {
            let names: Vec<&str> = stderr
                .lines()
                .filter_map(|l| l.trim().strip_prefix("! [rejected]"))
                .filter_map(|l| l.split(" -> ").next())
                .map(str::trim)
                .collect();
            let (which, lack) =
                if names.len() == 1 { (names[0].to_string(), "lacks") } else { (names.join(", "), "lack") };
            Err(OpError::Failed(format!("the remote has commits that {which} {lack}: pull them in first")))
        }
        Err(e) => Err(why(e)),
    }
}

/// Pushes local branch `name` to `remote`. It tracks that from then on, if it
/// tracks nothing yet.
pub fn branch(git: &Git, remote: &str, name: &str) -> R {
    many(git, remote, &[name.into()], &[])?;
    Ok(format!("Pushed {name} to {remote}"))
}

/// Pushes several branches, each under its own name, and tags to `remote`
/// (FF-36).
pub fn many(git: &Git, remote: &str, branches: &[String], tags: &[String]) -> R {
    if branches.is_empty() && tags.is_empty() {
        return Err(OpError::Failed("nothing selected to push".into()));
    }
    let tracking = tracking(git);
    let (known, new): (Vec<&String>, Vec<&String>) = branches.iter().partition(|b| tracking.contains(*b));
    if !new.is_empty() {
        let mut args = vec!["--set-upstream".to_string(), remote.into()];
        args.extend(new.iter().map(|b| spec(b, b)));
        push(git, &args)?;
    }
    if !known.is_empty() || !tags.is_empty() {
        let mut args = vec![remote.to_string()];
        args.extend(known.iter().map(|b| spec(b, b)));
        args.extend(tags.iter().map(|t| format!("refs/tags/{t}:refs/tags/{t}")));
        push(git, &args)?;
    }
    Ok(format!("Pushed {} to {remote}", count_refs(branches.len(), tags.len())))
}

/// Splits `origin/some/name` into a remote of this repository and a branch
/// name, or says what is wrong with it.
pub fn target<'a>(remotes: impl Iterator<Item = &'a str>, to: &str) -> Result<(String, String), String> {
    let remotes: Vec<&str> = remotes.collect();
    // Remotes can have a slash in their name: the longest one wins.
    let remote = remotes
        .iter()
        .filter(|r| to.strip_prefix(**r).is_some_and(|rest| rest.starts_with('/')))
        .max_by_key(|r| r.len())
        .ok_or_else(|| {
            let usual = remotes.iter().find(|r| **r == "origin").or(remotes.first()).copied().unwrap_or("origin");
            let name = to.rsplit('/').next().filter(|n| !n.is_empty()).unwrap_or("my-branch");
            format!("Start with the remote, such as {usual}/{name}.")
        })?;
    let name = &to[remote.len() + 1..];
    crate::refs::check_ref_name(name)?;
    Ok((remote.to_string(), name.to_string()))
}

/// Pushes local branch `name` to branch `to` of `remote`, and tracks that
/// when `track`.
pub fn to_name(git: &Git, name: &str, remote: &str, to: &str, track: bool) -> R {
    let mut args = Vec::new();
    if track {
        args.push("--set-upstream".to_string());
    }
    args.extend([remote.to_string(), spec(name, to)]);
    push(git, &args)?;
    let tracks = if track { ", which it tracks now" } else { "" };
    Ok(format!("Pushed {name} to {remote}/{to}{tracks}"))
}

/// Pushes local branch `name` to each of `remotes`. One that cannot be
/// reached does not keep the others from getting it.
pub fn everywhere(git: &Git, name: &str, remotes: &[String]) -> R {
    // A branch that tracks nothing yet tracks the usual remote, and no other.
    let usual = remote_for(git, name).unwrap_or_default();
    let tracked = tracking(git).contains(name);
    let mut order: Vec<&String> = remotes.iter().collect();
    order.sort_by_key(|r| **r != usual);
    let (mut done, mut failed) = (Vec::new(), Vec::new());
    for r in order {
        match to_name(git, name, r, name, !tracked && *r == usual) {
            Ok(_) => done.push(r.as_str()),
            Err(e) => failed.push(format!("{r}: {e}")),
        }
    }
    match (done.is_empty(), failed.is_empty()) {
        (true, _) => Err(OpError::Failed(failed.join("; "))),
        (_, true) => Ok(format!("Pushed {name} to {}", done.join(", "))),
        _ => Ok(format!("Pushed {name} to {}. Not to {}", done.join(", "), failed.join("; "))),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::git::Git;
    use crate::ops::{self, Op};
    use std::path::PathBuf;

    /// A repository with one commit on `main` and these empty remotes, none
    /// of which has been pushed to.
    fn repo(name: &str, remotes: &[&str]) -> (PathBuf, Git) {
        let base = std::env::temp_dir().join(format!("ffwd-push-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        std::fs::create_dir_all(&base).unwrap();
        let here = Git { root: base.clone() };
        here.output(&["init", "-q", "-b", "main", "mine"]).unwrap();
        let g = Git { root: base.join("mine") };
        for a in [
            &["config", "user.name", "ffwd test"][..],
            &["config", "user.email", "test@example.invalid"],
            &["config", "commit.gpgsign", "false"],
            &["config", "push.default", "simple"],
        ] {
            g.output(a).unwrap();
        }
        for r in remotes {
            here.output(&["init", "-q", "--bare", "-b", "main", &format!("{r}.git")]).unwrap();
            g.output(&["remote", "add", r, &format!("../{r}.git")]).unwrap();
        }
        commit(&g, "first");
        (base, g)
    }

    fn commit(g: &Git, subject: &str) {
        g.output(&["commit", "-q", "--allow-empty", "-m", subject]).unwrap();
    }

    fn out(g: &Git, args: &[&str]) -> String {
        String::from_utf8_lossy(&g.output(args).unwrap()).trim().to_string()
    }

    fn upstream(g: &Git, branch: &str) -> String {
        out(g, &["for-each-ref", "--format=%(upstream:short)", &format!("refs/heads/{branch}")])
    }

    #[test]
    fn the_first_push_goes_to_the_only_remote() {
        let (base, g) = repo("only", &["hub"]);
        let r = ops::run(&g, Op::Push, Default::default(), |_| {});
        assert!(r.ok, "{} / {}", r.summary, r.output);
        assert_eq!(upstream(&g, "main"), "hub/main");
        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn the_first_push_of_a_branch_that_shares_its_name_with_a_tag() {
        let (base, g) = repo("tag", &["origin"]);
        g.output(&["switch", "-q", "-c", "v1"]).unwrap();
        g.output(&["tag", "v1"]).unwrap();
        let r = ops::run(&g, Op::Push, Default::default(), |_| {});
        assert!(r.ok, "{} / {}", r.summary, r.output);
        assert_eq!(upstream(&g, "v1"), "origin/v1");
        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn a_push_to_another_remote_leaves_what_a_branch_tracks() {
        let (base, g) = repo("track", &["origin", "backup"]);
        g.output(&["push", "-q", "-u", "origin", "main"]).unwrap();
        branch(&g, "backup", "main").unwrap();
        assert_eq!(upstream(&g, "main"), "origin/main");
        many(&g, "backup", &["main".into()], &[]).unwrap();
        assert_eq!(upstream(&g, "main"), "origin/main");
        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn a_branch_that_tracks_another_name() {
        let (base, g) = repo("other", &["origin"]);
        g.output(&["push", "-q", "-u", "origin", "main"]).unwrap();
        g.output(&["switch", "-q", "-c", "fix", "--track", "origin/main"]).unwrap();
        commit(&g, "a fix");
        let r = ops::run(&g, Op::Push, Default::default(), |_| {});
        assert!(!r.ok && other_name(&r.output), "{}", r.output);
        // To what it tracks, whatever its name is.
        let r = ops::run(&g, Op::PushUpstream, Default::default(), |_| {});
        assert!(r.ok, "{} / {}", r.summary, r.output);
        assert_eq!(out(&g, &["log", "-1", "--format=%s", "origin/main"]), "a fix");
        assert_eq!(upstream(&g, "fix"), "origin/main");
        // Or as a branch of its own, which it tracks from then on.
        commit(&g, "more");
        let r = ops::run(&g, Op::PushOwn, Default::default(), |_| {});
        assert!(r.ok, "{} / {}", r.summary, r.output);
        assert_eq!(out(&g, &["log", "-1", "--format=%s", "origin/fix"]), "more");
        assert_eq!(out(&g, &["log", "-1", "--format=%s", "origin/main"]), "a fix");
        assert_eq!(upstream(&g, "fix"), "origin/fix");
        // After that, a normal push does it.
        commit(&g, "even more");
        let r = ops::run(&g, Op::Push, Default::default(), |_| {});
        assert!(r.ok, "{} / {}", r.summary, r.output);
        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn no_remote_and_no_branch_are_said_plainly() {
        let (base, g) = repo("none", &[]);
        let r = ops::run(&g, Op::Push, Default::default(), |_| {});
        assert_eq!(r.summary, format!("Push failed: {NO_REMOTE}"));
        g.output(&["switch", "-q", "--detach"]).unwrap();
        let r = ops::run(&g, Op::Push, Default::default(), |_| {});
        assert_eq!(r.summary, "Push failed: no branch is checked out: create one first");
        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn the_git_settings_choose_the_remote() {
        let (base, g) = repo("choose", &["fork", "origin"]);
        assert_eq!(remote_for(&g, "main").unwrap(), "origin");
        g.output(&["config", "remote.pushDefault", "fork"]).unwrap();
        assert_eq!(remote_for(&g, "main").unwrap(), "fork");
        g.output(&["config", "branch.main.pushRemote", "origin"]).unwrap();
        assert_eq!(remote_for(&g, "main").unwrap(), "origin");
        // A remote that is not there any more.
        g.output(&["config", "branch.main.pushRemote", "old"]).unwrap();
        assert_eq!(remote_for(&g, "main").unwrap(), "fork");
        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn to_another_name() {
        let (base, g) = repo("name", &["origin"]);
        let m = to_name(&g, "main", "origin", "try/one", false).unwrap();
        assert_eq!(m, "Pushed main to origin/try/one");
        assert_eq!(out(&g, &["log", "-1", "--format=%s", "origin/try/one"]), "first");
        assert_eq!(upstream(&g, "main"), "");
        to_name(&g, "main", "origin", "try/two", true).unwrap();
        assert_eq!(upstream(&g, "main"), "origin/try/two");
        // The other branch has a commit of its own: nothing is overwritten.
        g.output(&["switch", "-q", "-c", "other"]).unwrap();
        commit(&g, "theirs");
        to_name(&g, "other", "origin", "try/one", false).unwrap();
        g.output(&["switch", "-q", "main"]).unwrap();
        commit(&g, "mine");
        let e = to_name(&g, "main", "origin", "try/one", false).unwrap_err().to_string();
        assert_eq!(e, "the remote has commits that main lacks: pull them in first");
        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn targets() {
        let of = |to: &str| target(["backup", "origin", "team/fork"].into_iter(), to);
        assert_eq!(of("origin/a/b"), Ok(("origin".into(), "a/b".into())));
        assert_eq!(of("team/fork/a"), Ok(("team/fork".into(), "a".into())));
        assert_eq!(of("fix").unwrap_err(), "Start with the remote, such as origin/fix.");
        assert_eq!(of("originals/fix").unwrap_err(), "Start with the remote, such as origin/fix.");
        assert_eq!(of("").unwrap_err(), "Start with the remote, such as origin/my-branch.");
        assert!(of("origin/").is_err() && of("origin/a b").is_err());
    }

    #[test]
    fn to_all_remotes() {
        let (base, g) = repo("all", &["backup", "origin"]);
        let all = ["backup".to_string(), "origin".to_string()];
        assert_eq!(everywhere(&g, "main", &all).unwrap(), "Pushed main to origin, backup");
        assert_eq!(upstream(&g, "main"), "origin/main", "the usual remote is the one it tracks");
        // One of them is gone: the other still gets it, and it is said.
        commit(&g, "second");
        g.output(&["remote", "set-url", "backup", "../nowhere.git"]).unwrap();
        let m = everywhere(&g, "main", &all).unwrap();
        assert!(m.starts_with("Pushed main to origin. Not to backup: "), "{m}");
        assert_eq!(out(&g, &["log", "-1", "--format=%s", "origin/main"]), "second");
        assert!(everywhere(&g, "main", &all[..1]).is_err());
        let _ = std::fs::remove_dir_all(&base);
    }
}
