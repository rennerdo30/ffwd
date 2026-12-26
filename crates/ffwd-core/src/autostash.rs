//! Uncommitted changes in the way of a checkout, a pull or a merge: what
//! Git says about them, and doing it anyway with the changes stashed and put
//! back afterwards (FF-38). Git's own `--autostash` turns staged changes
//! into unstaged ones, leaves new files in the way, and does not exist for
//! cherry-pick and revert.

use crate::git::{Git, GitError};
use crate::refops::{OpError, conflicts, in_progress, run};
use crate::stash::{self, SaveOptions};

/// What Git refused to overwrite.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct InTheWay {
    /// Changed files. None, and no new files: Git wants a clean tree,
    /// whichever files they are.
    pub files: Vec<String>,
    /// New files where the other side has one too.
    pub untracked: Vec<String>,
}

/// File names a sentence lists before it says how many more there are.
const NAMED: usize = 3;

/// `a.txt`, `a.txt and b.txt`, `a.txt, b.txt, c.txt and 4 more`.
pub fn named(v: &[String]) -> String {
    let mut some: Vec<String> = v.iter().take(NAMED).cloned().collect();
    if v.len() > NAMED {
        some.push(format!("{} more", v.len() - NAMED));
    }
    match some.split_last() {
        Some((last, rest)) if !rest.is_empty() => format!("{} and {last}", rest.join(", ")),
        _ => some.concat(),
    }
}

impl std::fmt::Display for InTheWay {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match (&self.files[..], &self.untracked[..]) {
            ([], []) => write!(f, "You have uncommitted changes: commit or stash them first"),
            ([], new) => write!(f, "New files are in the way: {}", named(new)),
            (changed, _) => write!(f, "Your changes are in the way: {}", named(changed)),
        }
    }
}

/// Reads Git's refusal (in English; `Git::command` sets the locale).
pub fn in_the_way(output: &str) -> Option<InTheWay> {
    // Refusals that name no files.
    const WHOLE: [&str; 4] = [
        "cannot pull with rebase: ",
        "cannot rebase: ",
        "your local changes would be overwritten by ",
        "Please commit or stash them.",
    ];
    let mut way = InTheWay::default();
    let mut found = false;
    // The list being read: its names follow, each after a tab.
    let mut list: Option<&mut Vec<String>> = None;
    for l in output.lines() {
        if let Some(name) = l.strip_prefix('\t') {
            if let Some(v) = &mut list {
                v.push(name.trim_end_matches('\r').to_string());
            }
            continue;
        }
        list = if l.contains("local changes to the following files would be overwritten by") {
            Some(&mut way.files)
        } else if l.contains("untracked working tree files would be") {
            Some(&mut way.untracked)
        } else {
            None
        };
        found |= list.is_some() || WHOLE.iter().any(|w| l.contains(w));
    }
    found.then_some(way)
}

/// How to get changes out of the way.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Aside {
    /// New files are in the way too.
    pub untracked: bool,
    /// Put the changes back afterwards; otherwise they stay in the stash.
    pub back: bool,
}

/// Where the changes are after the operation.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Rest {
    /// Where they were before.
    Back,
    /// Back, with conflicts in this many files; the stash is kept.
    Conflicts(usize),
    /// Back, but for these new files that the other side has as well: the
    /// user's own are in the stash.
    Collided(Vec<String>),
    /// In the stash, as asked.
    Stashed,
    /// The operation stopped halfway: they wait in this stash (its commit).
    Waiting(String),
    /// Still in the stash, and why.
    Stuck(String),
}

impl Rest {
    /// The sentence after the operation's own.
    pub fn sentence(&self) -> String {
        match self {
            Rest::Back => "Your changes are back".into(),
            Rest::Conflicts(1) => {
                "Your changes conflict with it in 1 file: resolve it in Local Changes. The stash is kept".into()
            }
            Rest::Conflicts(n) => {
                format!("Your changes conflict with it in {n} files: resolve them in Local Changes. The stash is kept")
            }
            Rest::Collided(v) if v.len() == 1 => format!("Your changes are back; your own {} is in the stash", v[0]),
            Rest::Collided(v) => format!("Your changes are back; your own versions of {} are in the stash", named(v)),
            Rest::Stashed => "Your changes are in the stash".into(),
            Rest::Waiting(_) => "Your changes wait in the stash".into(),
            Rest::Stuck(why) => format!("Your changes are still in the stash: {why}"),
        }
    }
}

/// Runs `f` with all uncommitted changes stashed, then puts them back.
/// `doing` names it for the stash list ("checking out topic"); `f` also
/// says whether it worked. Without a stash nothing runs.
pub fn around<T>(git: &Git, doing: &str, aside: Aside, f: impl FnOnce() -> (T, bool)) -> Result<(T, Rest), OpError> {
    let top = || run(git, &["rev-parse", "--verify", "--quiet", "refs/stash"]).ok();
    let before = top();
    let saved =
        stash::save(git, &format!("Before {doing}"), SaveOptions { untracked: aside.untracked, keep_index: false });
    let id = top().filter(|id| before.as_ref() != Some(id));
    let id = match (saved, id) {
        (Ok(_), Some(id)) => id,
        // Nothing to stash (any more): then nothing is in the way either.
        (Err(_), None) if clean(git) => return Ok((f().0, Rest::Back)),
        (Err(e), None) => return Err(e),
        (Ok(_), None) => return Err(OpError::Failed("The changes could not be stashed".into())),
        // Stashed, but not cleanly taken out of the working tree.
        (Err(e), Some(_)) => return Err(OpError::Failed(format!("{e}. Your changes are in the stash"))),
    };
    let (r, ok) = f();
    let rest = match (ok, aside.back) {
        (true, false) => Rest::Stashed,
        (false, _) if in_progress(git).is_some() => Rest::Waiting(id),
        // It did not happen: everything goes back to where it was.
        _ => put_back(git, &id),
    };
    Ok((r, rest))
}

fn clean(git: &Git) -> bool {
    run(git, &["status", "--porcelain", "--untracked-files=no"]).is_ok_and(|s| s.is_empty())
}

/// The name the stash commit `id` has now.
fn name_of(git: &Git, id: &str) -> Option<String> {
    let list = run(git, &["stash", "list", "--format=%H"]).ok()?;
    list.lines().position(|l| l == id).map(|n| format!("stash@{{{n}}}"))
}

/// Pops the stash with commit `id`, staged changes as staged ones. The
/// stash is only dropped when everything in it is back.
pub fn put_back(git: &Git, id: &str) -> Rest {
    let Some(name) = name_of(git, id) else { return Rest::Stuck("that stash is not there any more".into()) };
    let pop = |args: &[&str]| git.run_with(&[args, &[name.as_str()]].concat(), None, &[], 1 << 20);
    let mut r = pop(&["stash", "pop", "--index"]);
    // What was staged does not fit the new index: then all of it unstaged.
    // Git gives up on that before it touches anything.
    if matches!(&r, Err(GitError::Failed { stderr, .. }) if stderr.contains("without --index")) {
        r = pop(&["stash", "pop"]);
    }
    let e = match r {
        Ok(_) => return Rest::Back,
        Err(e) => e,
    };
    if let Some(OpError::Conflicts { files, .. }) = conflicts(git, "") {
        return Rest::Conflicts(files);
    }
    let taken: Vec<String> = match &e {
        GitError::Failed { stderr, .. } => {
            let name = |l: &str| Some(l.strip_suffix(" already exists, no checkout")?.to_string());
            stderr.lines().filter_map(|l| name(l.trim_start_matches("error: ").trim_end())).collect()
        }
        _ => Vec::new(),
    };
    if !taken.is_empty() {
        return Rest::Collided(taken);
    }
    Rest::Stuck(crate::refops::why(e).to_string())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::refops::{checkout, cherry_pick, merge, rebase};
    use std::path::{Path, PathBuf};

    const ASIDE: Aside = Aside { untracked: false, back: true };

    /// `main` and `topic`, which changes line 1 of f.txt and adds new.txt.
    fn repo(name: &str) -> (PathBuf, Git) {
        let dir = std::env::temp_dir().join(format!("ffwd-autostash-{name}-{}", std::process::id()));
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
        write(&dir, "f.txt", "1\n2\n3\n4\n5\n6\n7\n8\n");
        write(&dir, "g.txt", "g\n");
        commit(&g, "first");
        g.output(&["switch", "-q", "-c", "topic"]).unwrap();
        write(&dir, "f.txt", "TOPIC\n2\n3\n4\n5\n6\n7\n8\n");
        write(&dir, "new.txt", "topic\n");
        commit(&g, "topic");
        g.output(&["switch", "-q", "main"]).unwrap();
        (dir, g)
    }

    fn commit(g: &Git, m: &str) {
        g.output(&["add", "."]).unwrap();
        g.output(&["commit", "-q", "-m", m]).unwrap();
    }

    fn write(dir: &Path, f: &str, s: &str) {
        std::fs::write(dir.join(f), s).unwrap();
    }

    fn read(dir: &Path, f: &str) -> String {
        std::fs::read_to_string(dir.join(f)).unwrap_or_default()
    }

    fn out(g: &Git, args: &[&str]) -> Vec<String> {
        String::from_utf8(g.output(args).unwrap()).unwrap().lines().map(str::to_string).collect()
    }

    fn status(g: &Git) -> Vec<String> {
        out(g, &["status", "--porcelain"])
    }

    fn way(r: Result<String, OpError>) -> InTheWay {
        match r {
            Err(OpError::InTheWay(w)) => w,
            other => panic!("{other:?}"),
        }
    }

    type R = Result<String, OpError>;

    fn go(g: &Git, aside: Aside, f: impl FnOnce() -> R) -> (R, Rest) {
        around(g, "trying", aside, || {
            let r = f();
            let ok = r.is_ok();
            (r, ok)
        })
        .unwrap()
    }

    /// Refused with the names, then done with staged, unstaged and other
    /// changes exactly as they were.
    #[test]
    fn a_checkout_takes_the_changes_along() {
        let (dir, g) = repo("checkout");
        write(&dir, "f.txt", "1\n2\n3\n4\n5\n6\n7\nMINE\n");
        write(&dir, "g.txt", "staged\n");
        g.output(&["add", "g.txt"]).unwrap();
        write(&dir, "g.txt", "staged\nand more\n");
        write(&dir, "untouched.txt", "new\n");
        let before = status(&g);
        let w = way(checkout(&g, "topic"));
        assert_eq!((w.files.as_slice(), w.untracked.len()), (&["f.txt".to_string()][..], 0));
        assert_eq!(w.to_string(), "Your changes are in the way: f.txt");
        let (r, rest) = go(&g, ASIDE, || checkout(&g, "topic"));
        assert_eq!((r.unwrap().as_str(), rest), ("Checked out topic", Rest::Back));
        assert_eq!(read(&dir, "f.txt"), "TOPIC\n2\n3\n4\n5\n6\n7\nMINE\n");
        assert_eq!(status(&g), before, "staged stays staged, new stays new");
        assert_eq!(out(&g, &["show", ":g.txt"]), ["staged"]);
        assert!(out(&g, &["stash", "list"]).is_empty());
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// The changes do not fit any more: conflicts, and the stash stays.
    #[test]
    fn changes_that_do_not_fit_are_kept() {
        let (dir, g) = repo("nofit");
        write(&dir, "f.txt", "MINE\n2\n3\n4\n5\n6\n7\n8\n");
        g.output(&["add", "f.txt"]).unwrap();
        let (r, rest) = go(&g, ASIDE, || checkout(&g, "topic"));
        assert!(r.is_ok());
        assert_eq!(rest, Rest::Conflicts(1));
        assert_eq!(status(&g), ["UU f.txt"]);
        assert_eq!(out(&g, &["stash", "list", "--format=%gs"]), ["On main: Before trying"]);
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// A new file that the other branch has too is never overwritten.
    #[test]
    fn a_new_file_on_both_sides_stays_in_the_stash() {
        let (dir, g) = repo("newfile");
        write(&dir, "new.txt", "mine\n");
        write(&dir, "g.txt", "mine\n");
        write(&dir, "other.txt", "mine\n");
        let w = way(checkout(&g, "topic"));
        assert_eq!((w.files.len(), w.untracked.as_slice()), (0, &["new.txt".to_string()][..]));
        // Only the tracked changes stashed: refused again, all as it was.
        let (r, rest) = go(&g, ASIDE, || checkout(&g, "topic"));
        assert_eq!((way(r), rest), (w, Rest::Back));
        assert_eq!(status(&g), [" M g.txt", "?? new.txt", "?? other.txt"]);
        let (r, rest) = go(&g, Aside { untracked: true, back: true }, || checkout(&g, "topic"));
        assert!(r.is_ok());
        assert_eq!(rest, Rest::Collided(vec!["new.txt".into()]));
        assert_eq!((read(&dir, "new.txt"), read(&dir, "other.txt")), ("topic\n".into(), "mine\n".into()));
        assert_eq!(status(&g), [" M g.txt", "?? other.txt"]);
        assert_eq!(out(&g, &["show", "stash@{0}^3:new.txt"]), ["mine"]);
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Operations that stop with conflicts leave the changes in the stash;
    /// they come back once it is over.
    #[test]
    fn a_stopped_merge_keeps_them_waiting() {
        let (dir, g) = repo("stopped");
        write(&dir, "f.txt", "MAIN\n2\n3\n4\n5\n6\n7\n8\n");
        commit(&g, "main");
        write(&dir, "f.txt", "MAIN\n2\n3\n4\n5\n6\n7\nMINE\n");
        for op in [merge_topic as fn(&Git) -> R, |g| cherry_pick(g, &["topic"], None), |g| rebase(g, "topic")] {
            way(op(&g));
            let (r, rest) = go(&g, ASIDE, || op(&g));
            assert!(matches!(r, Err(OpError::Conflicts { files: 1, .. })), "{r:?}");
            let Rest::Waiting(id) = rest else { panic!("{rest:?}") };
            let kind = in_progress(&g).unwrap();
            crate::conflict::abort_op(&g, kind).unwrap();
            assert_eq!(status(&g), Vec::<String>::new());
            assert_eq!(put_back(&g, &id), Rest::Back);
            assert_eq!(read(&dir, "f.txt"), "MAIN\n2\n3\n4\n5\n6\n7\nMINE\n");
            assert!(matches!(put_back(&g, &id), Rest::Stuck(_)));
        }
        let _ = std::fs::remove_dir_all(&dir);
    }

    fn merge_topic(g: &Git) -> R {
        merge(g, "topic", crate::refops::MergeMode::Default)
    }

    /// Asked to leave them there, they stay; if the operation fails for
    /// another reason, they come back.
    #[test]
    fn stash_only_and_failures() {
        let (dir, g) = repo("only");
        write(&dir, "f.txt", "MINE\n");
        let only = Aside { untracked: false, back: false };
        let (r, rest) = go(&g, only, || checkout(&g, "nowhere"));
        assert!(r.is_err());
        assert_eq!((rest, status(&g)), (Rest::Back, vec![" M f.txt".to_string()]));
        let (r, rest) = go(&g, only, || checkout(&g, "topic"));
        assert!(r.is_ok());
        assert_eq!((rest, status(&g).len()), (Rest::Stashed, 0));
        assert_eq!(out(&g, &["stash", "list"]).len(), 1);
        // Nothing to stash: it just runs, and older stashes are left alone.
        let (r, rest) = go(&g, ASIDE, || checkout(&g, "main"));
        assert!(r.is_ok());
        assert_eq!((rest, out(&g, &["stash", "list"]).len()), (Rest::Back, 1));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn reads_the_refusals() {
        let pull = "Updating bbbf136..e653c72\nerror: Your local changes to the following files would be overwritten by merge:\n\ta b.txt\n\tf\nPlease commit your changes or stash them before you merge.\nerror: The following untracked working tree files would be overwritten by merge:\n\tnew\nPlease move or remove them before you merge.\nAborting\n";
        let w = in_the_way(pull).unwrap();
        assert_eq!((w.files, w.untracked), (vec!["a b.txt".to_string(), "f".into()], vec!["new".to_string()]));
        for whole in [
            "error: cannot pull with rebase: You have unstaged changes.\nerror: Please commit or stash them.",
            "error: cannot rebase: Your index contains uncommitted changes.\nerror: Please commit or stash them.",
            "error: your local changes would be overwritten by cherry-pick.\nhint: commit your changes or stash them to proceed.\nfatal: cherry-pick failed",
        ] {
            assert_eq!(in_the_way(whole), Some(InTheWay::default()));
        }
        assert_eq!(in_the_way("fatal: invalid reference: x\n\tf\n"), None);
        let many: Vec<String> = "abcde".chars().map(String::from).collect();
        assert_eq!((named(&many), named(&many[..2])), ("a, b, c and 2 more".into(), "a and b".into()));
    }
}
