//! What a merge, rebase, cherry-pick or revert would run into (FF-37), asked
//! before it starts. `git merge-tree` does the merge in memory: neither the
//! working tree nor the index is touched, and the objects it makes go to a
//! folder of their own that is deleted afterwards.

use crate::git::{Git, GitError};
use crate::refops::run;
use std::ffi::OsStr;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU32, Ordering};
use std::time::{Duration, Instant};

/// How long several commits may take to check; then ffwd does not say.
const PATIENCE: Duration = Duration::from_secs(8);
const FIELD: char = '\u{1f}';

/// The commit of several at which it stops.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Step {
    /// Counted from 1.
    pub nr: usize,
    pub of: usize,
    pub short: String,
    pub subject: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Forecast {
    /// The branch has all of it already.
    Nothing,
    /// The branch only moves ahead, by this many commits.
    FastForward(usize),
    Clean,
    Conflicts {
        files: Vec<String>,
        /// When several commits are replayed.
        at: Option<Step>,
    },
    /// Git cannot say (it is too old, or there are too many commits).
    Unknown,
}

/// Where the objects of a trial merge go. Deleted when dropped.
struct Trial<'a> {
    git: &'a Git,
    objects: PathBuf,
    real: String,
}

enum Merged {
    Tree(String),
    Conflicts(Vec<String>),
}

impl<'a> Trial<'a> {
    fn new(git: &'a Git) -> Option<Trial<'a>> {
        static COUNT: AtomicU32 = AtomicU32::new(0);
        let real = run(git, &["rev-parse", "--path-format=absolute", "--git-path", "objects"]).ok()?;
        let n = COUNT.fetch_add(1, Ordering::Relaxed);
        let objects = std::env::temp_dir().join(format!("ffwd-forecast-{}-{n}", std::process::id()));
        std::fs::create_dir_all(&objects).ok()?;
        Some(Trial { git, objects, real })
    }

    /// Merges `theirs` into `ours`, both seen from `base` (else from where
    /// they parted).
    fn merge(&self, base: Option<&str>, ours: &str, theirs: &str) -> Option<Merged> {
        let base = base.map(|b| format!("--merge-base={b}"));
        let mut args = vec!["merge-tree", "--write-tree", "--name-only", "-z", "--no-messages"];
        args.extend(base.as_deref());
        args.extend([ours, theirs]);
        let env = [
            ("GIT_OBJECT_DIRECTORY", self.objects.as_os_str()),
            ("GIT_ALTERNATE_OBJECT_DIRECTORIES", OsStr::new(&self.real)),
        ];
        // Exit code 1 means conflicts, or an error: then it names no tree.
        let out = self.git.run_env(&args, &env, None, &[1], 16 << 20).ok()?;
        let text = String::from_utf8_lossy(&out);
        let mut parts = text.split('\0').filter(|p| !p.is_empty());
        let tree = parts.next()?.to_string();
        let files: Vec<String> = parts.map(str::to_string).collect();
        Some(if files.is_empty() { Merged::Tree(tree) } else { Merged::Conflicts(files) })
    }

    /// Replays commits one after the other, starting on `onto`. Each is what
    /// changed `from` one commit `to` another, and the commit it is about.
    fn replay(&self, onto: &str, steps: &[Replayed]) -> Option<Forecast> {
        let start = Instant::now();
        let mut on = onto.to_string();
        for (i, s) in steps.iter().enumerate() {
            if start.elapsed() > PATIENCE {
                return None;
            }
            match self.merge(Some(&s.from), &on, &s.to)? {
                Merged::Tree(t) => on = t,
                Merged::Conflicts(files) => {
                    let at = (steps.len() > 1).then(|| self.step(i, steps)).flatten();
                    return Some(Forecast::Conflicts { files, at });
                }
            }
        }
        Some(Forecast::Clean)
    }

    fn step(&self, i: usize, steps: &[Replayed]) -> Option<Step> {
        let out = run(self.git, &["log", "-1", "--format=%h%x1f%s", &steps[i].about]).ok()?;
        let (short, subject) = out.split_once(FIELD)?;
        Some(Step { nr: i + 1, of: steps.len(), short: short.into(), subject: subject.into() })
    }
}

impl Drop for Trial<'_> {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.objects);
    }
}

struct Replayed {
    from: String,
    to: String,
    about: String,
}

fn is_ancestor(git: &Git, a: &str, b: &str) -> Result<bool, GitError> {
    match git.run_with(&["merge-base", "--is-ancestor", a, b], None, &[], 1 << 10) {
        Ok(_) => Ok(true),
        Err(GitError::Failed { code: Some(1), .. }) => Ok(false),
        Err(e) => Err(e),
    }
}

/// How `HEAD` and `other` stand to each other, when one contains the other.
fn one_way(git: &Git, other: &str) -> Option<Forecast> {
    if is_ancestor(git, other, "HEAD").ok()? {
        return Some(Forecast::Nothing);
    }
    if !is_ancestor(git, "HEAD", other).ok()? {
        return None;
    }
    let n = run(git, &["rev-list", "--count", &format!("HEAD..{other}")]).ok()?;
    Some(Forecast::FastForward(n.parse().ok()?))
}

/// Merging `what` into the checked-out branch.
pub fn merge(git: &Git, what: &str) -> Forecast {
    if let Some(f) = one_way(git, what) {
        return f;
    }
    match Trial::new(git).and_then(|t| t.merge(None, "HEAD", what)) {
        Some(Merged::Tree(_)) => Forecast::Clean,
        Some(Merged::Conflicts(files)) => Forecast::Conflicts { files, at: None },
        None => Forecast::Unknown,
    }
}

/// Rebasing the checked-out branch onto `onto`.
pub fn rebase(git: &Git, onto: &str) -> Forecast {
    let range = format!("{onto}...HEAD");
    // As `git rebase` chooses them: no merges, and nothing `onto` has.
    let args = ["rev-list", "--reverse", "--topo-order", "--no-merges", "--cherry-pick", "--right-only", &range];
    let Ok(out) = run(git, &args) else { return Forecast::Unknown };
    match one_way(git, onto) {
        // Merges in between are flattened, which is a rebase after all.
        Some(Forecast::Nothing) if has_merges(git, onto) => {}
        Some(f) => return f,
        None => {}
    }
    let steps: Vec<Replayed> =
        out.lines().map(|c| Replayed { from: format!("{c}^"), to: c.into(), about: c.into() }).collect();
    Trial::new(git).and_then(|t| t.replay(onto, &steps)).unwrap_or(Forecast::Unknown)
}

fn has_merges(git: &Git, onto: &str) -> bool {
    run(git, &["rev-list", "--merges", "--max-count=1", &format!("{onto}..HEAD")]).is_ok_and(|o| !o.is_empty())
}

/// Cherry-picking `commits`, oldest first. `mainline`: the parent that merges
/// among them are compared with.
pub fn cherry_pick(git: &Git, commits: &[&str], mainline: Option<usize>) -> Forecast {
    let parent = mainline.unwrap_or(1);
    let steps: Vec<Replayed> = commits
        .iter()
        .map(|c| Replayed { from: format!("{c}^{parent}"), to: c.to_string(), about: c.to_string() })
        .collect();
    Trial::new(git).and_then(|t| t.replay("HEAD", &steps)).unwrap_or(Forecast::Unknown)
}

/// Reverting `commits` (oldest first), the newest one first.
pub fn revert(git: &Git, commits: &[&str], mainline: Option<usize>) -> Forecast {
    let parent = mainline.unwrap_or(1);
    let steps: Vec<Replayed> = commits
        .iter()
        .rev()
        .map(|c| Replayed { from: c.to_string(), to: format!("{c}^{parent}"), about: c.to_string() })
        .collect();
    Trial::new(git).and_then(|t| t.replay("HEAD", &steps)).unwrap_or(Forecast::Unknown)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::refops;

    fn repo(name: &str) -> (PathBuf, Git) {
        let dir = std::env::temp_dir().join(format!("ffwd-ahead-{name}-{}", std::process::id()));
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
        save(&g, "a.txt", "1\n2\n3\n4\n5\n");
        (dir, g)
    }

    /// Commits `text` in `file` and returns the commit.
    fn save(g: &Git, file: &str, text: &str) -> String {
        std::fs::write(g.root.join(file), text).unwrap();
        g.output(&["add", "."]).unwrap();
        g.output(&["commit", "-q", "-m", &format!("edit {file}")]).unwrap();
        run(g, &["rev-parse", "HEAD"]).unwrap()
    }

    fn conflicts(files: &[&str]) -> Forecast {
        Forecast::Conflicts { files: files.iter().map(|f| f.to_string()).collect(), at: None }
    }

    /// Everything in the repository that a trial could have touched.
    fn traces(g: &Git) -> (String, String, String) {
        let r = |a: &[&str]| run(g, a).unwrap();
        (r(&["count-objects"]), r(&["status", "--porcelain"]), r(&["rev-parse", "HEAD"]))
    }

    /// Two branches that edit the same line, and one other file each.
    fn parted(g: &Git) -> (Vec<String>, Vec<String>) {
        g.output(&["switch", "-q", "-c", "side"]).unwrap();
        let side = vec![save(g, "b.txt", "b\n"), save(g, "a.txt", "1\n2\nside\n4\n5\n"), save(g, "c d.txt", "c\n")];
        g.output(&["switch", "-q", "main"]).unwrap();
        let main = vec![save(g, "a.txt", "1\n2\nmain\n4\n5\n")];
        (side, main)
    }

    #[test]
    fn merges() {
        let (dir, g) = repo("merge");
        g.output(&["branch", "old"]).unwrap();
        let (side, _) = parted(&g);
        std::fs::write(dir.join("a.txt"), "not committed\n").unwrap();
        let was = traces(&g);
        assert_eq!(merge(&g, "old"), Forecast::Nothing);
        assert_eq!(merge(&g, "side"), conflicts(&["a.txt"]));
        assert_eq!(merge(&g, &side[0]), Forecast::Clean);
        assert_eq!(merge(&g, "no-such-branch"), Forecast::Unknown);
        assert_eq!(traces(&g), was, "a trial leaves nothing behind");
        g.output(&["checkout", "-q", "--", "a.txt"]).unwrap();
        // And it is right.
        assert!(matches!(
            refops::merge(&g, "side", refops::MergeMode::Default),
            Err(refops::OpError::Conflicts { .. })
        ));
        g.output(&["merge", "--abort"]).unwrap();
        g.output(&["switch", "-q", "old"]).unwrap();
        assert_eq!(merge(&g, "side"), Forecast::FastForward(3));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn several_commits_stop_at_one_of_them() {
        let (dir, g) = repo("several");
        let (side, main) = parted(&g);
        let side: Vec<&str> = side.iter().map(String::as_str).collect();
        let at = |nr, of, c: &str| Some(Step { nr, of, short: c[..7].into(), subject: "edit a.txt".into() });
        let stops = |nr, of, c: &str| Forecast::Conflicts { files: vec!["a.txt".into()], at: at(nr, of, c) };
        let was = traces(&g);
        assert_eq!(cherry_pick(&g, &side, None), stops(2, 3, side[1]));
        assert_eq!(cherry_pick(&g, &side[..1], None), Forecast::Clean);
        assert_eq!(cherry_pick(&g, &[side[0], side[2]], None), Forecast::Clean);
        assert_eq!(cherry_pick(&g, &side[1..2], None), conflicts(&["a.txt"]));
        // The second builds on the first: only the chain is without conflict.
        g.output(&["switch", "-q", "side"]).unwrap();
        let next = save(&g, "b.txt", "b\nmore\n");
        g.output(&["switch", "-q", "main"]).unwrap();
        assert_eq!(cherry_pick(&g, &[side[0], &next], None), Forecast::Clean);
        assert!(matches!(cherry_pick(&g, &[&next], None), Forecast::Conflicts { .. }));
        assert_eq!(revert(&g, &[&main[0]], None), Forecast::Clean);
        assert_eq!(traces(&g).2, was.2);
        // Main edited the line again: taking the first edit out conflicts.
        save(&g, "a.txt", "1\n2\nmain, again\n4\n5\n");
        assert_eq!(revert(&g, &[&main[0]], None), conflicts(&["a.txt"]));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn rebases() {
        let (dir, g) = repo("rebase");
        let (side, _) = parted(&g);
        assert_eq!(rebase(&g, "main"), Forecast::Nothing);
        g.output(&["switch", "-q", "side"]).unwrap();
        match rebase(&g, "main") {
            Forecast::Conflicts { files, at: Some(s) } => {
                assert_eq!((files[0].as_str(), s.nr, s.of), ("a.txt", 2, 3));
                assert!(side[1].starts_with(&s.short));
            }
            other => panic!("{other:?}"),
        }
        assert!(matches!(refops::rebase(&g, "main"), Err(refops::OpError::Conflicts { .. })));
        g.output(&["rebase", "--abort"]).unwrap();
        // Without the commit that is in the way.
        g.output(&["reset", "-q", "--hard", "HEAD~2"]).unwrap();
        assert_eq!(rebase(&g, "main"), Forecast::Clean);
        // What main took over already is not replayed.
        g.output(&["switch", "-q", "main"]).unwrap();
        g.output(&["cherry-pick", "side"]).unwrap();
        g.output(&["switch", "-q", "side"]).unwrap();
        assert_eq!(rebase(&g, "main"), Forecast::Clean);
        g.output(&["switch", "-q", "--detach", "main~1"]).unwrap();
        assert_eq!(rebase(&g, "main"), Forecast::FastForward(1));
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// A merge among the commits counts as what it brought in.
    #[test]
    fn merge_commits() {
        let (dir, g) = repo("sides");
        g.output(&["switch", "-q", "-c", "side"]).unwrap();
        save(&g, "b.txt", "b\n");
        g.output(&["switch", "-q", "main"]).unwrap();
        save(&g, "a.txt", "1\n2\nmain\n4\n5\n");
        g.output(&["merge", "-q", "--no-ff", "-m", "merge side", "side"]).unwrap();
        let m = run(&g, &["rev-parse", "HEAD"]).unwrap();
        assert_eq!(revert(&g, &[&m], Some(1)), Forecast::Clean);
        g.output(&["switch", "-q", "-c", "other", "HEAD~1"]).unwrap();
        save(&g, "a.txt", "1\n2\nother\n4\n5\n");
        assert_eq!(cherry_pick(&g, &[&m], Some(1)), Forecast::Clean);
        assert_eq!(cherry_pick(&g, &[&m], Some(2)), conflicts(&["a.txt"]));
        let _ = std::fs::remove_dir_all(&dir);
    }
}
