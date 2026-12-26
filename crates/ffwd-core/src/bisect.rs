//! Finding the commit that broke something (FF-37): `git bisect`, one answer
//! at a time. The state is Git's own (`refs/bisect/*`), so a bisect that a
//! terminal started or went on with looks the same here.

use crate::git::Git;
use crate::log::Oid;
use crate::refops::{OpError, run};
use std::collections::HashSet;

type R = Result<String, OpError>;

/// Suspects listed at most; more are counted, not named.
const LISTED: usize = 200_000;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Outcome {
    /// More tests are needed.
    Open,
    /// This commit broke it.
    Found(Oid),
    /// One of these did; the skipped ones cannot be told apart.
    Unclear(Vec<Oid>),
}

#[derive(Clone, Debug)]
pub struct State {
    pub bad: Oid,
    pub good: Vec<Oid>,
    pub skipped: Vec<Oid>,
    /// The version that is checked out to be tested.
    pub at: Option<Oid>,
    /// The commits that can still be the culprit, `bad` among them.
    pub suspects: HashSet<Oid>,
    pub left: usize,
    /// About how many tests it takes, this one included.
    pub tests: usize,
    /// Where it started: a branch, or a commit.
    pub start: String,
    pub outcome: Outcome,
}

/// An answer to "is this version good?".
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Verdict {
    Good,
    Bad,
    Skip,
}

impl State {
    /// The version that is checked out was judged already: the next one could
    /// not be checked out.
    pub fn waits(&self) -> bool {
        let judged = |at: Oid| at == self.bad || self.good.contains(&at) || self.skipped.contains(&at);
        self.outcome == Outcome::Open && self.at.is_none_or(judged)
    }

    pub fn verdict(&self, id: &Oid) -> Option<Verdict> {
        if self.bad == *id {
            Some(Verdict::Bad)
        } else if self.good.contains(id) {
            Some(Verdict::Good)
        } else if self.skipped.contains(id) {
            Some(Verdict::Skip)
        } else {
            None
        }
    }

    /// "5 suspects, about 2 tests".
    pub fn progress(&self) -> String {
        let n = |k: usize, one: &str| if k == 1 { format!("1 {one}") } else { format!("{k} {one}s") };
        format!("{}, about {}", n(self.left, "suspect"), n(self.tests, "test"))
    }
}

/// The words for bad and good: a terminal can choose others.
fn terms(git: &Git) -> (String, String) {
    let file = run(git, &["rev-parse", "--path-format=absolute", "--git-path", "BISECT_TERMS"]).unwrap_or_default();
    let text = std::fs::read_to_string(file).unwrap_or_default();
    let mut l = text.lines().map(str::trim).filter(|l| !l.is_empty());
    match (l.next(), l.next()) {
        (Some(bad), Some(good)) => (bad.into(), good.into()),
        _ => ("bad".into(), "good".into()),
    }
}

/// The running bisect; `None` when there is none, or when it knows no bad and
/// good version yet.
pub fn state(git: &Git) -> Option<State> {
    let out = run(git, &["for-each-ref", "--format=%(objectname) %(refname:lstrip=2)", "refs/bisect"]).ok()?;
    if out.is_empty() {
        return None;
    }
    let (bad_term, good_term) = terms(git);
    let (mut bad, mut good, mut skipped) = (None, Vec::new(), Vec::new());
    for l in out.lines() {
        let Some((id, name)) = l.split_once(' ') else { continue };
        let Some(id) = Oid::from_hex(id.as_bytes()) else { continue };
        let is = |term: &str| name.strip_prefix(term).is_some_and(|r| r.starts_with('-'));
        if name == bad_term {
            bad = Some(id);
        } else if is(&good_term) {
            good.push(id);
        } else if is("skip") {
            skipped.push(id);
        }
    }
    let bad = bad.filter(|_| !good.is_empty())?;
    let bad_id = bad.to_string();
    let goods: Vec<String> = good.iter().map(|g| g.to_string()).collect();
    // Many answers are many ids: on standard input there is room for them.
    let mut revs = format!("{bad_id}\n");
    for g in &goods {
        revs += &format!("^{g}\n");
    }
    let list = |args: &[&str]| -> Option<String> {
        let b = git.run_with(args, Some(revs.as_bytes()), &[], 64 << 20).ok()?;
        Some(String::from_utf8_lossy(&b).trim().to_string())
    };
    let all = list(&["rev-list", "--stdin"])?;
    let left = all.lines().count();
    let suspects: HashSet<Oid> = all.lines().take(LISTED).filter_map(|l| Oid::from_hex(l.as_bytes())).collect();
    let vars = list(&["rev-list", "--bisect-vars", "--stdin"]).unwrap_or_default();
    let steps = vars.lines().find_map(|l| l.strip_prefix("bisect_steps=")).and_then(|n| n.trim().parse().ok());
    let outcome = if left <= 1 {
        Outcome::Found(bad)
    } else if suspects.len() == left && suspects.iter().all(|s| *s == bad || skipped.contains(s)) {
        Outcome::Unclear(all.lines().filter_map(|l| Oid::from_hex(l.as_bytes())).collect())
    } else {
        Outcome::Open
    };
    let start = run(git, &["rev-parse", "--path-format=absolute", "--git-path", "BISECT_START"]).unwrap_or_default();
    Some(State {
        bad,
        good,
        skipped,
        at: run(git, &["rev-parse", "--verify", "--quiet", "HEAD"]).ok().and_then(|h| Oid::from_hex(h.as_bytes())),
        suspects,
        left,
        tests: steps.unwrap_or(0usize) + 1,
        start: std::fs::read_to_string(start).unwrap_or_default().trim().to_string(),
        outcome,
    })
}

fn subject(git: &Git, id: &str) -> String {
    run(git, &["log", "-1", "--format=%h \"%s\"", id]).unwrap_or_else(|_| id.chars().take(8).collect())
}

/// Where it stands after an answer.
fn news(git: &Git) -> String {
    let Some(s) = state(git) else { return String::new() };
    match &s.outcome {
        Outcome::Found(id) => format!("Found it: {} is the first bad commit", subject(git, &id.to_string())),
        Outcome::Unclear(v) => format!("Only skipped versions are left: it is one of {} commits", v.len()),
        Outcome::Open => format!("Test {} now ({})", subject(git, "HEAD"), s.progress()),
    }
}

/// Runs `git bisect` with `args`. Exit code 2 says that only skipped versions
/// are left, which is an outcome.
fn bisect(git: &Git, args: &[&str]) -> Result<(), OpError> {
    let mut a = vec!["bisect"];
    a.extend(args);
    git.run_with(&a, None, &[2], 1 << 20).map(|_| ()).map_err(crate::refops::why)
}

/// `good` works and `bad` does not: checks out a version in between.
pub fn start(git: &Git, bad: &str, good: &str) -> R {
    if let Some(s) = state(git) {
        return Err(OpError::Failed(format!("a bisect is running already ({}): end it first", s.progress())));
    }
    if run(git, &["merge-base", "--is-ancestor", good, bad]).is_err() {
        let (g, b) = (subject(git, good), subject(git, bad));
        return Err(OpError::Failed(format!("{g} is not in the history of {b}, so nothing lies between them")));
    }
    if let Err(e) = bisect(git, &["start", bad, good]) {
        // It wrote its notes before the checkout was refused.
        let _ = bisect(git, &["reset"]);
        return Err(e);
    }
    Ok(news(git))
}

/// Answers for version `of`, and checks out the next one.
pub fn mark(git: &Git, v: Verdict, of: &str) -> R {
    let (bad, good) = terms(git);
    let word = match v {
        Verdict::Good => good.as_str(),
        Verdict::Bad => bad.as_str(),
        Verdict::Skip => "skip",
    };
    bisect(git, &[word, of])?;
    Ok(news(git))
}

/// Checks out the next version, after something was in the way of that.
pub fn next(git: &Git) -> R {
    bisect(git, &["next"])?;
    Ok(news(git))
}

/// Ends it: back to where it started.
pub fn end(git: &Git) -> R {
    let start = state(git).map(|s| s.start).unwrap_or_default();
    bisect(git, &["reset"])?;
    let at = if Oid::from_hex(start.as_bytes()).is_some() { start[..8].to_string() } else { start };
    Ok(if at.is_empty() { "Ended the bisect".into() } else { format!("Ended the bisect: back on {at}") })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    /// Ten commits on `main`, `c0` to `c9`, each with its number in `a`.
    fn repo(name: &str) -> (PathBuf, Git, Vec<String>) {
        let dir = std::env::temp_dir().join(format!("ffwd-bisect-{name}-{}", std::process::id()));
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
        let ids = (0..10).map(|i| {
            std::fs::write(dir.join("a"), format!("{i}\n")).unwrap();
            g.output(&["add", "."]).unwrap();
            g.output(&["commit", "-q", "-m", &format!("c{i}")]).unwrap();
            run(&g, &["rev-parse", "HEAD"]).unwrap()
        });
        let ids = ids.collect();
        (dir, g, ids)
    }

    fn at(g: &Git) -> usize {
        std::fs::read_to_string(g.root.join("a")).unwrap().trim().parse().unwrap()
    }

    fn head(g: &Git) -> String {
        run(g, &["rev-parse", "--abbrev-ref", "HEAD"]).unwrap()
    }

    /// Every culprit is found, in the number of tests that was promised.
    #[test]
    fn finds_the_commit() {
        let (dir, g, ids) = repo("find");
        assert!(state(&g).is_none());
        for culprit in [1, 4, 6, 9] {
            let m = start(&g, "HEAD", &ids[0]).unwrap();
            assert!(m.starts_with("Test ") && m.ends_with("(9 suspects, about 3 tests)"), "{m}");
            let s = state(&g).unwrap();
            assert_eq!((s.left, s.suspects.len(), s.start.as_str(), s.waits()), (9, 9, "main", false));
            assert_eq!(s.at.map(|a| a.to_string()), Some(ids[at(&g)].clone()));
            let mut m = String::new();
            for _ in 0..s.tests + 1 {
                if state(&g).unwrap().outcome != Outcome::Open {
                    break;
                }
                let v = if at(&g) >= culprit { Verdict::Bad } else { Verdict::Good };
                m = mark(&g, v, "HEAD").unwrap();
            }
            let s = state(&g).unwrap();
            assert_eq!(s.outcome, Outcome::Found(s.bad));
            assert_eq!(s.bad.to_string(), ids[culprit]);
            assert!(m.starts_with("Found it: ") && m.contains(&format!("\"c{culprit}\"")), "{m}");
            assert_eq!(end(&g).unwrap(), "Ended the bisect: back on main");
            assert_eq!((head(&g).as_str(), at(&g)), ("main", 9));
            assert!(state(&g).is_none());
        }
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn skipped_versions_can_leave_it_open() {
        let (dir, g, ids) = repo("skip");
        start(&g, &ids[3], &ids[0]).unwrap();
        mark(&g, Verdict::Skip, "HEAD").unwrap();
        assert_eq!(state(&g).unwrap().outcome, Outcome::Open);
        let m = mark(&g, Verdict::Skip, "HEAD").unwrap();
        assert_eq!(m, "Only skipped versions are left: it is one of 3 commits");
        let s = state(&g).unwrap();
        assert!(matches!(&s.outcome, Outcome::Unclear(v) if v.len() == 3));
        // A second thought about one of them settles it.
        let m = mark(&g, Verdict::Good, &ids[2]).unwrap();
        assert!(m.contains("\"c3\" is the first bad commit"), "{m}");
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Uncommitted changes in the way: nothing is half done, and an answer
    /// that was given counts.
    #[test]
    fn changes_in_the_way() {
        let (dir, g, ids) = repo("way");
        let edit = || std::fs::write(dir.join("a"), "edited\n").unwrap();
        let clean = || g.output(&["checkout", "-q", "--", "a"]).unwrap();
        edit();
        assert!(matches!(start(&g, "HEAD", &ids[0]), Err(OpError::InTheWay(_))));
        assert!(state(&g).is_none());
        assert_eq!(head(&g), "main");
        clean();
        start(&g, "HEAD", &ids[0]).unwrap();
        let first = at(&g);
        edit();
        assert!(matches!(mark(&g, Verdict::Good, "HEAD"), Err(OpError::InTheWay(_))));
        let s = state(&g).unwrap();
        assert!(s.waits() && s.good.len() == 2, "it is good, and the next one waits");
        clean();
        next(&g).unwrap();
        assert!(!state(&g).unwrap().waits() && at(&g) > first);
        edit();
        assert!(matches!(end(&g), Err(OpError::InTheWay(_))));
        assert!(state(&g).is_some());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn says_what_cannot_be() {
        let (dir, g, ids) = repo("refuse");
        let e = start(&g, &ids[0], &ids[9]).unwrap_err().to_string();
        assert!(e.contains("is not in the history of"), "{e}");
        start(&g, "HEAD", &ids[0]).unwrap();
        let e = start(&g, "HEAD", &ids[1]).unwrap_err().to_string();
        assert_eq!(e, "a bisect is running already (9 suspects, about 3 tests): end it first");
        end(&g).unwrap();
        // Other words, chosen in a terminal.
        g.output(&["bisect", "start", "--term-old=fast", "--term-new=slow", "HEAD", &ids[0]]).unwrap();
        assert_eq!(state(&g).unwrap().left, 9);
        mark(&g, Verdict::Good, "HEAD").unwrap();
        mark(&g, Verdict::Bad, "HEAD").unwrap();
        let s = state(&g).unwrap();
        assert_eq!((s.good.len(), s.bad.to_string() == ids[9]), (2, false));
        let _ = std::fs::remove_dir_all(&dir);
    }
}
