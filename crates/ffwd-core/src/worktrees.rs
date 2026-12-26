//! Linked worktrees (FF-45): more folders of the same repository, each with
//! a branch of its own checked out.

use crate::git::Git;
use crate::refops::{OpError, check_branch_name, delete_branch, run};
use std::path::{Path, PathBuf};

type R = Result<String, OpError>;

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Worktree {
    pub path: Box<str>,
    /// Its branch, or "detached"; empty for a bare repository.
    pub branch: Box<str>,
    /// Its folder is gone, but Git still counts its branch as checked out.
    pub missing: bool,
}

/// All worktrees, the main one first.
pub fn list(git: &Git) -> Vec<Worktree> {
    let out = git.output_limited(&["worktree", "list", "--porcelain"], 1 << 20).unwrap_or_default();
    parse(&String::from_utf8_lossy(&out))
}

fn parse(out: &str) -> Vec<Worktree> {
    let mut v: Vec<Worktree> = Vec::new();
    for line in out.lines() {
        if let Some(p) = line.strip_prefix("worktree ") {
            v.push(Worktree { path: p.into(), ..Worktree::default() });
        } else if let Some(w) = v.last_mut() {
            if let Some(b) = line.strip_prefix("branch refs/heads/") {
                w.branch = b.into();
            } else if line == "detached" {
                w.branch = line.into();
            } else if line.starts_with("prunable") {
                w.missing = true;
            }
        }
    }
    v
}

/// What a new worktree has checked out.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Source {
    /// A local branch that no other worktree has.
    Branch(String),
    /// A remote branch such as `origin/x`: its local branch, created when
    /// there is none.
    Remote(String),
    /// A new branch at a commit, branch or tag.
    New { branch: String, at: String },
}

/// The local branch for the remote branch `remote/name`.
pub fn local_name(remote_branch: &str) -> &str {
    remote_branch.split_once('/').map_or(remote_branch, |(_, n)| n)
}

/// The folder ffwd suggests for `branch`: next to the main worktree, named
/// after both.
pub fn suggest(main: &str, branch: &str) -> String {
    let main = main.trim_end_matches(['/', '\\']);
    let safe: String =
        branch.trim().chars().map(|c| if c.is_alphanumeric() || "-_.".contains(c) { c } else { '-' }).collect();
    let safe = safe.trim_matches(['-', '.']);
    if safe.is_empty() { format!("{main}-worktree") } else { format!("{main}-{safe}") }
}

/// Creates a worktree in `folder` (relative ones start at this worktree)
/// and returns its path.
pub fn add(git: &Git, folder: &str, source: &Source) -> Result<PathBuf, OpError> {
    let fail = |m: String| Err(OpError::Failed(m));
    let folder = folder.trim();
    if folder.is_empty() || folder.starts_with('-') {
        return fail("type the folder first".into());
    }
    let path = git.root.join(folder);
    // Checked before Git does: it would leave the new branch behind.
    let used = std::fs::read_dir(&path).map_or(path.exists(), |mut d| d.next().is_some());
    if used {
        return fail(format!("{} exists already and is not empty", path.display()));
    }
    let to = path.to_string_lossy().into_owned();
    let has = |r: &str| run(git, &["rev-parse", "--verify", "--quiet", r]).is_ok();
    let (args, new): (Vec<&str>, Option<&str>) = match source {
        Source::Branch(b) => (vec!["worktree", "add", &to, b], None),
        Source::Remote(r) => {
            let local = local_name(r);
            if has(&format!("refs/heads/{local}")) {
                (vec!["worktree", "add", &to, local], None)
            } else {
                (vec!["worktree", "add", "--track", "-b", local, &to, r], Some(local))
            }
        }
        Source::New { branch, at } => {
            let branch = branch.trim();
            check_branch_name(git, branch).map_err(OpError::Failed)?;
            if has(&format!("refs/heads/{branch}")) {
                return fail(format!("a branch named {branch} already exists"));
            }
            // A branch from a remote one would otherwise track it.
            (vec!["worktree", "add", "--no-track", "-b", branch, &to, at], Some(branch))
        }
    };
    if let Err(e) = run(git, &args) {
        // No worktree, no branch: it was only made for it.
        if let Some(b) = new {
            let _ = run(git, &["branch", "-D", b]);
        }
        return Err(e);
    }
    Ok(Git::discover(&path).map_or(path, |g| g.root))
}

fn same(a: &Path, b: &Path) -> bool {
    let real = |p: &Path| std::fs::canonicalize(p).unwrap_or_else(|_| p.to_path_buf());
    real(a) == real(b)
}

/// Removes the linked worktree at `path`; with `branch` also that branch,
/// if its commits are on another one. Git refuses a worktree with changes
/// or untracked files. For a missing one only Git's record goes.
pub fn remove(git: &Git, path: &str, branch: Option<&str>) -> R {
    // From inside, Git deletes the files and then fails on the folder.
    if same(&git.root, Path::new(path)) {
        return Err(OpError::Failed("this is the worktree you are in: open another one to remove it".into()));
    }
    let gone = !Path::new(path).exists();
    run(git, &["worktree", "remove", path])?;
    let done =
        if gone { format!("Forgot the missing worktree {path}") } else { format!("Removed the worktree {path}") };
    let Some(b) = branch else { return Ok(format!("{done}; its branch stays")) };
    match delete_branch(git, b, false) {
        Ok(m) => Ok(format!("{done}. {m}")),
        Err(OpError::NotMerged { .. }) => {
            Ok(format!("{done}. Its branch {b} stays: it has commits that are on no other branch"))
        }
        Err(e) => Ok(format!("{done}. Its branch {b} stays: {e}")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A repository in `<base>/r` with `main` and `topic`.
    fn repo(name: &str) -> (PathBuf, Git) {
        let base = std::env::temp_dir().join(format!("ffwd-wt-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        std::fs::create_dir_all(base.join("r")).unwrap();
        let g = Git { root: base.join("r") };
        for a in [
            &["init", "-q", "-b", "main"][..],
            &["config", "user.name", "ffwd test"],
            &["config", "user.email", "test@example.invalid"],
            &["config", "commit.gpgsign", "false"],
            &["commit", "-q", "--allow-empty", "-m", "first"],
            &["branch", "topic"],
        ] {
            g.output(a).unwrap();
        }
        (base, g)
    }

    fn branches(g: &Git) -> Vec<String> {
        run(g, &["branch", "--format=%(refname:short)"]).unwrap().lines().map(String::from).collect()
    }

    fn text(p: &Path) -> String {
        p.to_string_lossy().replace('\\', "/")
    }

    #[test]
    fn suggests_a_folder_next_to_the_repository() {
        assert_eq!(suggest("E:/dev/app/", "feature/new ui"), "E:/dev/app-feature-new-ui");
        assert_eq!(suggest("/home/me/app", "v1.2"), "/home/me/app-v1.2");
        assert_eq!(suggest("/app", ""), "/app-worktree");
        assert_eq!(suggest("/app", "../../x"), "/app-x");
    }

    #[test]
    fn add_for_a_branch_and_a_new_one() {
        let (base, g) = repo("add");
        let p = add(&g, &text(&base.join("deep/er/topic")), &Source::Branch("topic".into())).unwrap();
        assert!(p.join(".git").exists());
        let new = Source::New { branch: "fix/it".into(), at: "main".into() };
        add(&g, "../fix", &new).unwrap();
        let v = list(&g);
        let names: Vec<&str> = v.iter().map(|w| &*w.branch).collect();
        assert_eq!(names, ["main", "topic", "fix/it"]);
        assert!(v[1].path.ends_with("deep/er/topic") && v[2].path.ends_with("/fix"));
        // Refused without leaving a branch behind.
        std::fs::create_dir_all(base.join("full")).unwrap();
        std::fs::write(base.join("full/x"), "x").unwrap();
        let other = |b: &str| Source::New { branch: b.into(), at: "main".into() };
        assert!(add(&g, "../full", &other("one")).unwrap_err().to_string().contains("not empty"));
        assert!(add(&g, "../two", &Source::New { branch: "two".into(), at: "nowhere".into() }).is_err());
        assert!(add(&g, " ", &other("three")).is_err());
        assert!(add(&g, "../four", &other("topic")).unwrap_err().to_string().contains("already exists"));
        assert!(add(&g, "../five", &Source::Branch("topic".into())).is_err(), "it is checked out already");
        assert_eq!(branches(&g), ["fix/it", "main", "topic"]);
        // An empty folder will do.
        std::fs::create_dir_all(base.join("empty")).unwrap();
        add(&g, "../empty", &other("six")).unwrap();
        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn add_for_a_remote_branch() {
        let (base, hub) = repo("remote");
        run(&hub, &["branch", "only-there"]).unwrap();
        run(&hub, &["clone", "-q", ".", "../mine"]).unwrap();
        let g = Git { root: base.join("mine") };
        let there = Source::Remote("origin/only-there".into());
        add(&g, "../wt", &there).unwrap();
        assert_eq!(run(&g, &["rev-parse", "--abbrev-ref", "only-there@{u}"]).unwrap(), "origin/only-there");
        // Its local branch exists by now, and is used.
        let m = remove(&g, &text(&base.join("wt")), None).unwrap();
        assert!(m.ends_with("its branch stays"), "{m}");
        add(&g, "../wt2", &there).unwrap();
        assert_eq!(&*list(&g)[1].branch, "only-there");
        // A new branch does not track where it started.
        add(&g, "../wt3", &Source::New { branch: "own".into(), at: "origin/topic".into() }).unwrap();
        assert!(run(&g, &["rev-parse", "--abbrev-ref", "own@{u}"]).is_err());
        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn remove_never_loses_changes() {
        let (base, g) = repo("remove");
        let at = |n: &str| text(&base.join(n));
        let new = |b: &str| Source::New { branch: b.into(), at: "main".into() };
        add(&g, "../a", &new("a")).unwrap();
        std::fs::write(base.join("a/new.txt"), "x").unwrap();
        assert!(remove(&g, &at("a"), Some("a")).is_err(), "untracked files: Git refuses");
        std::fs::remove_file(base.join("a/new.txt")).unwrap();
        // Not from inside: Git would delete the files and then fail.
        let inside = Git { root: base.join("a") };
        assert!(remove(&inside, &at("a"), None).unwrap_err().to_string().contains("you are in"));
        assert!(base.join("a/.git").exists());
        // With its branch, which has no commits of its own.
        let m = remove(&g, &at("a"), Some("a")).unwrap();
        assert!(m.contains("Deleted a.") || m.contains("Deleted"), "{m}");
        assert_eq!(branches(&g), ["main", "topic"]);
        // A branch with commits of its own stays, and the message says why.
        add(&g, "../b", &new("b")).unwrap();
        run(&Git { root: base.join("b") }, &["commit", "-q", "--allow-empty", "-m", "only here"]).unwrap();
        let m = remove(&g, &at("b"), Some("b")).unwrap();
        assert!(m.contains("Its branch b stays: it has commits that are on no other branch"), "{m}");
        assert!(!base.join("b").exists() && branches(&g).contains(&"b".to_string()));
        // Deleted by hand: Git still counts the branch as in use until the
        // record goes.
        add(&g, "../c", &Source::Branch("b".into())).unwrap();
        std::fs::remove_dir_all(base.join("c")).unwrap();
        assert!(list(&g)[1].missing);
        assert!(crate::refops::checkout(&g, "b").is_err());
        assert!(remove(&g, &at("c"), None).unwrap().starts_with("Forgot the missing worktree"));
        crate::refops::checkout(&g, "b").unwrap();
        assert_eq!(list(&g).len(), 1);
        let _ = std::fs::remove_dir_all(&base);
    }
}
