//! Pushing a rewritten branch (FF-71). After an amend, a rebase or a reset
//! of a branch that was already pushed, git refuses a normal push. This
//! module says what a forced push would replace, and does it with a lease on
//! exactly those commits: if the remote moved in the meantime, git refuses
//! and nothing is lost. There is no way here to push with a plain `--force`.

use crate::git::{Git, GitError};
use crate::refops::{OpError, run};

/// Commits listed at most; the count covers all of them.
const LISTED: usize = 20;
/// Places a branch has been (its reflog) that are considered at most.
const REFLOG_ENTRIES: &str = "1000";
const FIELD: char = '\u{1f}';

/// A commit that leaves the remote branch.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Gone {
    pub short: String,
    pub author: String,
    pub subject: String,
    /// The branch holds the same change in a rewritten commit.
    pub rewritten: bool,
}

/// What a forced push would do.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Plan {
    pub remote: String,
    /// The local branch.
    pub branch: String,
    /// The branch on the remote, as a full ref name.
    pub to: String,
    /// The commit the remote must still have.
    pub expect: String,
    /// The remote branch as people read it: `origin/topic`.
    pub shown: String,
    /// Newest first, at most `LISTED`.
    pub gone: Vec<Gone>,
    pub count: usize,
    /// It is the remote's default branch, which others build on.
    pub is_default: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Verdict {
    Replace(Box<Plan>),
    /// The remote has commits that were never part of the local branch:
    /// somebody else's work, most likely. Not offered for replacing.
    Unseen {
        shown: String,
        count: usize,
    },
    /// The branch already contains everything on the remote.
    NotNeeded {
        shown: String,
    },
}

/// Git refused a push because the remote branch has commits the local one
/// lacks. (A server's own refusal reads `[remote rejected]`: forcing would
/// not help there.)
pub fn rejected(output: &str) -> bool {
    output.contains("! [rejected]") && ["non-fast-forward", "fetch first"].iter().any(|w| output.contains(w))
}

/// Fetches the remote branch, then compares it with the current branch.
pub fn plan(git: &Git) -> Result<Verdict, OpError> {
    let branch = crate::push::current(git)?;
    let head_ref = format!("refs/heads/{branch}");
    let format = "--format=%(push)%1f%(push:remotename)%1f%(upstream)%1f%(upstream:remotename)%1f%(upstream:remoteref)";
    let out = run(git, &["for-each-ref", format, &head_ref])?;
    let f: Vec<&str> = out.split(FIELD).collect();
    let field = |i: usize| f.get(i).copied().unwrap_or("");
    // Where a push goes (`push.default`, a push remote), else the upstream.
    let (tracking, remote) = if field(0).is_empty() { (field(2), field(3)) } else { (field(0), field(1)) };
    let prefix = format!("refs/remotes/{remote}/");
    let Some(name) = tracking.strip_prefix(&prefix).filter(|_| !remote.is_empty()) else {
        return Err(OpError::Failed(format!("{branch} is on no remote yet: a normal push puts it there")));
    };
    let to =
        if tracking == field(2) && !field(4).is_empty() { field(4).to_string() } else { format!("refs/heads/{name}") };
    let shown = format!("{remote}/{name}");
    // The newest state of the remote, so that nothing is compared with a
    // memory of it.
    run(git, &["fetch", "--quiet", remote, &format!("+{to}:{tracking}")])?;
    let expect = run(git, &["rev-parse", "--verify", tracking])?;
    let count_of = |args: &[&str], input: Option<&[u8]>| -> Result<usize, OpError> {
        let b = git.run_with(args, input, &[], 1 << 16).map_err(|e| OpError::Failed(e.to_string()))?;
        String::from_utf8_lossy(&b).trim().parse().map_err(|_| OpError::Failed("git counted no commits".into()))
    };
    let count = count_of(&["rev-list", "--count", &format!("HEAD..{expect}")], None)?;
    if count == 0 {
        return Ok(Verdict::NotNeeded { shown });
    }
    // Everything the remote has must once have been part of this branch: its
    // reflog knows every place it has been.
    let been = run(git, &["reflog", "show", "--format=%H", "-n", REFLOG_ENTRIES, &head_ref]).unwrap_or_default();
    let mut revs = format!("{expect}\n^HEAD\n");
    for id in been.lines() {
        revs.push('^');
        revs.push_str(id);
        revs.push('\n');
    }
    let unseen = count_of(&["rev-list", "--count", "--stdin"], Some(revs.as_bytes()))?;
    if unseen > 0 {
        return Ok(Verdict::Unseen { shown, count: unseen });
    }
    // `git cherry` marks with "-" what HEAD holds as another commit.
    let cherry = run(git, &["cherry", "HEAD", &expect]).unwrap_or_default();
    let rewritten: std::collections::HashSet<&str> = cherry.lines().filter_map(|l| l.strip_prefix("- ")).collect();
    let listed = LISTED.to_string();
    let log = run(git, &["log", "--format=%H%x1f%h%x1f%an%x1f%s", "-n", &listed, &format!("HEAD..{expect}")])?;
    let gone = log
        .lines()
        .filter_map(|l| {
            let mut p = l.splitn(4, FIELD);
            let (id, short, author, subject) = (p.next()?, p.next()?, p.next()?, p.next()?);
            Some(Gone {
                short: short.into(),
                author: author.into(),
                subject: subject.into(),
                rewritten: rewritten.contains(id),
            })
        })
        .collect();
    let default = run(git, &["symbolic-ref", "--quiet", &format!("refs/remotes/{remote}/HEAD")]).unwrap_or_default();
    let is_default = default == tracking;
    Ok(Verdict::Replace(Box::new(Plan { remote: remote.into(), branch, to, expect, shown, gone, count, is_default })))
}

/// Replaces the remote branch, if it still is where the plan saw it.
pub fn push(git: &Git, p: &Plan) -> Result<String, OpError> {
    let lease = format!("--force-with-lease={}:{}", p.to, p.expect);
    let spec = format!("refs/heads/{}:{}", p.branch, p.to);
    match git.run_with(&["push", "--progress", &lease, &p.remote, &spec], None, &[], 1 << 20) {
        Ok(_) => Ok(format!("Replaced {} with your {}", p.shown, p.branch)),
        Err(GitError::Failed { stderr, .. }) if stderr.contains("stale info") => Err(OpError::Failed(format!(
            "{} changed in the meantime, so nothing was pushed. Push again to see what is there now",
            p.shown
        ))),
        Err(GitError::Failed { stderr, .. }) => {
            // The server's reason ("protected branch") is worth more than
            // git's closing "failed to push some refs".
            let line = |w: &str| stderr.lines().map(str::trim).find(|l| l.contains(w)).map(str::to_string);
            let why = line("[remote rejected]").or_else(|| line("fatal:")).or_else(|| line("error:"));
            Err(OpError::Failed(why.unwrap_or_else(|| "git could not push".into())))
        }
        Err(e) => Err(OpError::Failed(e.to_string())),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::{Path, PathBuf};

    fn setup(g: &Git) {
        for a in [
            &["config", "user.name", "ffwd test"][..],
            &["config", "user.email", "test@example.invalid"],
            &["config", "commit.gpgsign", "false"],
            &["config", "core.autocrlf", "false"],
        ] {
            g.output(a).unwrap();
        }
    }

    fn commit(g: &Git, file: &str, text: &str) {
        std::fs::write(g.root.join(file), text).unwrap();
        g.output(&["add", "."]).unwrap();
        g.output(&["commit", "-q", "-m", &format!("add {file}")]).unwrap();
    }

    fn rev(g: &Git, r: &str) -> String {
        run(g, &["rev-parse", r]).unwrap()
    }

    /// A bare hub, and two clones on the branch `topic` with one commit.
    fn hub(name: &str) -> (PathBuf, Git, Git, Git) {
        let base = std::env::temp_dir().join(format!("ffwd-force-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        std::fs::create_dir_all(&base).unwrap();
        let at = |d: &str| Git { root: base.join(d) };
        let here = Git { root: base.clone() };
        here.output(&["init", "-q", "--bare", "-b", "main", "hub.git"]).unwrap();
        here.output(&["clone", "-q", "hub.git", "a"]).unwrap();
        let a = at("a");
        setup(&a);
        a.output(&["switch", "-q", "-C", "main"]).unwrap();
        commit(&a, "base", "base");
        a.output(&["push", "-q", "-u", "origin", "main"]).unwrap();
        a.output(&["switch", "-q", "-c", "topic"]).unwrap();
        commit(&a, "one", "one");
        commit(&a, "two", "two");
        a.output(&["push", "-q", "-u", "origin", "topic"]).unwrap();
        here.output(&["clone", "-q", "-b", "topic", "hub.git", "b"]).unwrap();
        let b = at("b");
        setup(&b);
        (base.clone(), at("hub.git"), a, b)
    }

    fn clean(p: &Path) {
        let _ = std::fs::remove_dir_all(p);
    }

    fn replace(v: Verdict) -> Box<Plan> {
        match v {
            Verdict::Replace(p) => p,
            other => panic!("expected a plan, got {other:?}"),
        }
    }

    /// A tag with the branch's name does not get in the way.
    #[test]
    fn a_branch_with_the_name_of_a_tag() {
        let (base, _, a, _b) = hub("tag");
        a.output(&["tag", "topic"]).unwrap();
        a.output(&["commit", "-q", "--amend", "-m", "add two, better"]).unwrap();
        let p = replace(plan(&a).unwrap());
        assert_eq!((p.branch.as_str(), p.count), ("topic", 1));
        push(&a, &p).unwrap();
        clean(&base);
    }

    /// An amended and rebased branch: the plan names what goes, says which
    /// commits live on, and the push replaces exactly that.
    #[test]
    fn replaces_a_rewritten_branch() {
        let (base, hub, a, _b) = hub("rewritten");
        assert_eq!(plan(&a).unwrap(), Verdict::NotNeeded { shown: "origin/topic".into() });
        a.output(&["switch", "-q", "main"]).unwrap();
        commit(&a, "news", "news");
        a.output(&["switch", "-q", "topic"]).unwrap();
        a.output(&["rebase", "-q", "main"]).unwrap();
        std::fs::write(a.root.join("two"), "two, better").unwrap();
        a.output(&["commit", "-q", "-a", "--amend", "-m", "add two, better"]).unwrap();
        let out = crate::ops::run(&a, crate::ops::Op::Push, Default::default(), |_| {});
        assert!(!out.ok && rejected(&out.output), "{}", out.output);
        let old = rev(&hub, "topic");
        let p = replace(plan(&a).unwrap());
        assert_eq!((p.shown.as_str(), p.to.as_str(), &p.expect), ("origin/topic", "refs/heads/topic", &old));
        assert_eq!((p.count, p.is_default), (2, false));
        let gone: Vec<(&str, bool)> = p.gone.iter().map(|g| (g.subject.as_str(), g.rewritten)).collect();
        assert_eq!(gone, [("add two", false), ("add one", true)], "the amended one has no equal, the rebased one has");
        assert!(push(&a, &p).unwrap().contains("origin/topic"));
        assert_eq!(rev(&hub, "topic"), rev(&a, "HEAD"));
        // Pushed: a normal push is enough again.
        assert!(matches!(plan(&a).unwrap(), Verdict::NotNeeded { .. }));
        clean(&base);
    }

    /// Somebody else pushed: their commit was never on this branch, so it is
    /// not offered for replacing, whether it was fetched before or not.
    #[test]
    fn never_offers_to_replace_unseen_commits() {
        let (base, hub, a, b) = hub("unseen");
        commit(&b, "theirs", "theirs");
        b.output(&["push", "-q"]).unwrap();
        let theirs = rev(&hub, "topic");
        a.output(&["commit", "-q", "--amend", "-m", "add two again"]).unwrap();
        let want = Verdict::Unseen { shown: "origin/topic".into(), count: 1 };
        assert_eq!(plan(&a).unwrap(), want, "not fetched yet");
        a.output(&["fetch", "-q"]).unwrap();
        assert_eq!(plan(&a).unwrap(), want, "fetched, but never merged");
        assert_eq!(rev(&hub, "topic"), theirs);
        clean(&base);
    }

    /// The remote moves between the question and the answer: nothing is
    /// pushed, although a fetch in the background already saw the new commit.
    #[test]
    fn refuses_when_the_remote_moved_meanwhile() {
        let (base, hub, a, b) = hub("moved");
        a.output(&["commit", "-q", "--amend", "-m", "add two again"]).unwrap();
        let p = replace(plan(&a).unwrap());
        commit(&b, "late", "late");
        b.output(&["push", "-q"]).unwrap();
        a.output(&["fetch", "-q"]).unwrap();
        let theirs = rev(&hub, "topic");
        let e = push(&a, &p).unwrap_err().to_string();
        assert!(e.contains("origin/topic changed in the meantime"), "{e}");
        assert_eq!(rev(&hub, "topic"), theirs, "their commit is still there");
        clean(&base);
    }

    #[test]
    fn names_the_default_branch_and_the_missing_remote() {
        let (base, _hub, a, _b) = hub("default");
        a.output(&["switch", "-q", "main"]).unwrap();
        a.output(&["remote", "set-head", "origin", "main"]).unwrap();
        a.output(&["commit", "-q", "--amend", "-m", "base again"]).unwrap();
        assert!(replace(plan(&a).unwrap()).is_default);
        a.output(&["switch", "-q", "-c", "local-only"]).unwrap();
        assert!(plan(&a).unwrap_err().to_string().contains("on no remote yet"));
        a.output(&["switch", "-q", "--detach"]).unwrap();
        assert!(plan(&a).unwrap_err().to_string().contains("no branch"));
        clean(&base);
    }

    #[test]
    fn tells_a_rewritten_branch_from_a_server_refusal() {
        assert!(rejected(" ! [rejected]        topic -> topic (non-fast-forward)\nerror: failed to push some refs"));
        assert!(rejected(" ! [rejected]        topic -> topic (fetch first)\n"));
        assert!(!rejected(" ! [remote rejected] main -> main (protected branch hook declined)\n"));
        assert!(!rejected("fatal: unable to access 'https://example.invalid/'"));
    }
}
