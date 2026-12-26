//! What is on screen while a repository is read again (FF-76): everything
//! known stays until its replacement is there. Checked after every single
//! message of the workers, in real repositories.

use super::rewrite_tests::{Live, commit, configure, git, scratch};
use super::*;
use crate::work::RefOp;

/// `main` with `n` commits, and `topic` one commit before its end.
fn repo(name: &str, n: usize) -> (PathBuf, Git) {
    let base = scratch(name);
    let g = git(base.clone());
    g.output(&["init", "-q", "-b", "main"]).unwrap();
    configure(&g);
    commit(&g, "first");
    for i in 1..n {
        g.output(&["commit", "-q", "--allow-empty", "-m", &format!("commit {i}")]).unwrap();
    }
    g.output(&["branch", "topic", "HEAD~1"]).unwrap();
    (base, g)
}

/// What is missing on screen, if anything.
fn missing(u: &Ui) -> Option<&'static str> {
    let has = |key: &str| u.r.side.iter().any(|i| i.key == key);
    [
        (u.r.commits.is_empty(), "the history"),
        (u.r.refs.head_branch.is_none(), "the branch"),
        (!has("b:main") || !has("b:topic"), "the branches in the sidebar"),
        (u.r.status.is_none(), "the status"),
        (u.r.details.is_none(), "the commit's details"),
        (u.r.details.as_ref().is_some_and(|d| !d.files.is_empty()) && u.r.diff.is_none(), "the diff"),
    ]
    .into_iter()
    .find(|m| m.0)
    .map(|m| m.1)
}

/// The repository is read, all of it.
fn fresh(u: &Ui) -> bool {
    u.r.log_done && u.r.refs.key.is_some()
}

fn open(base: &Path) -> Option<Live> {
    let mut l = Live::open(base)?;
    l.wait("all of it", |u| fresh(u) && missing(u).is_none());
    Some(l)
}

/// Waits for `done` and checks that nothing goes missing on the way.
fn wait_whole(l: &mut Live, what: &str, done: impl Fn(&Ui) -> bool) {
    l.wait(what, |u| {
        if let Some(m) = missing(u) {
            panic!("{m} went missing while waiting for {what}");
        }
        done(u)
    });
}

fn subject(u: &Ui, row: usize) -> &str {
    u.r.commits.get(row).map_or("", |c| &c.subject)
}

#[test]
fn a_checkout_never_empties_the_window() {
    let (base, _) = repo("keep-checkout", 5);
    let Some(mut l) = open(&base) else { return };
    l.ui.select(4);
    l.wait("the first commit", |u| missing(u).is_none());
    l.ui.run_refop(RefOp::Checkout("topic".into()));
    wait_whole(&mut l, "the checkout", |u| {
        fresh(u) && u.r.refs.head_branch.as_deref() == Some("topic") && u.r.commits.len() == 5
    });
    assert_eq!((subject(&l.ui, l.ui.r.sel), l.ui.r.commits.len()), ("add first", 5));
    let _ = std::fs::remove_dir_all(&base);
}

/// New commits above do not move what is being read.
#[test]
fn the_list_stays_where_it_was() {
    let (base, g) = repo("keep-scroll", 120);
    let Some(mut l) = open(&base) else { return };
    l.ui.set_top(40);
    l.ui.select(45);
    l.ui.set_top(40);
    l.wait("the details", |u| missing(u).is_none());
    let (at, chosen) = (subject(&l.ui, 40).to_string(), subject(&l.ui, 45).to_string());
    for i in 0..3 {
        g.output(&["commit", "-q", "--allow-empty", "-m", &format!("new {i}")]).unwrap();
    }
    l.ui.reload_current();
    // The selection can move while the old list still shows.
    l.ui.key(Key::Down);
    l.ui.key(Key::Up);
    l.wait("the new commits", |u| fresh(u) && u.r.commits.len() == 123 && missing(u).is_none());
    assert_eq!((l.ui.r.top, subject(&l.ui, 43)), (43, at.as_str()));
    assert_eq!((l.ui.r.sel, subject(&l.ui, 48)), (48, chosen.as_str()));
    // At the top, new commits show.
    l.ui.set_top(0);
    g.output(&["commit", "-q", "--allow-empty", "-m", "newest"]).unwrap();
    l.ui.reload_current();
    l.wait("the newest", |u| fresh(u) && u.r.commits.len() == 124);
    assert_eq!((l.ui.r.top, subject(&l.ui, 0)), (0, "newest"));
    let _ = std::fs::remove_dir_all(&base);
}

/// The selected commit is gone (amended): the new one takes its place.
#[test]
fn an_amended_commit_gives_way_to_the_new_one() {
    let (base, g) = repo("keep-amend", 3);
    let Some(mut l) = open(&base) else { return };
    assert_eq!(subject(&l.ui, l.ui.r.sel), "commit 2");
    g.output(&["commit", "-q", "--amend", "--allow-empty", "-m", "amended"]).unwrap();
    l.ui.reload_current();
    wait_whole_but_details(&mut l);
    assert_eq!(subject(&l.ui, l.ui.r.sel), "amended");
    l.wait("its details", |u| u.r.details.as_ref().is_some_and(|d| d.message.starts_with("amended")));
    let _ = std::fs::remove_dir_all(&base);
}

fn wait_whole_but_details(l: &mut Live) {
    l.wait("the amended commit", |u| {
        assert!(!u.r.commits.is_empty() && u.r.refs.head_branch.is_some() && u.r.status.is_some());
        fresh(u) && u.r.commits.iter().any(|c| &*c.subject == "amended")
    });
}

/// With newer commits of another branch on top, the selected one is still
/// the one that is checked out, whichever loader answers first.
#[test]
fn the_checked_out_commit_is_selected() {
    let (base, g) = repo("keep-head", 3);
    g.output(&["switch", "-q", "topic"]).unwrap();
    for refs_first in [true, false] {
        let mut l = match Live::open(&base) {
            Some(l) => l,
            None => return,
        };
        let refs = ffwd_core::refs::load(&g).unwrap();
        let batch = l.ui.r.commits.clone();
        assert_eq!(subject(&l.ui, 0), "commit 2", "main is on top");
        // Open it again, with the answers in this order.
        l.ui.r = RepoState { git: l.ui.r.git.take(), ..Default::default() };
        let log = Msg::Log { batch, done: true, elapsed_ms: 1.0 };
        let refs = Msg::Refs(Ok(refs));
        for m in if refs_first { [refs, log] } else { [log, refs] } {
            l.ui.on_msg(m);
        }
        assert_eq!(subject(&l.ui, l.ui.r.sel), "commit 1", "refs first: {refs_first}");
    }
    let _ = std::fs::remove_dir_all(&base);
}

/// The find bar and the reflog are still there after an operation.
#[test]
fn a_search_and_the_reflog_survive() {
    let (base, _) = repo("keep-views", 5);
    let Some(mut l) = open(&base) else { return };
    l.ui.open_search();
    for c in "commit 1".chars() {
        l.ui.key(Key::Char(c));
    }
    let found = |u: &Ui| u.r.search.as_ref().is_some_and(|s| s.done && s.rows.len() == 1);
    l.wait("the match", |u| found(u));
    l.ui.run_refop(RefOp::CreateTag("v1".into(), "HEAD".into(), String::new(), false));
    l.wait("the tag", |u| fresh(u) && u.r.side.iter().any(|i| i.key == "t:v1"));
    l.wait("the match again", |u| found(u));

    l.ui.enter_reflog();
    let entries = |u: &Ui| u.r.reflog.entries.as_ref().and_then(|r| r.as_ref().ok()).map_or(0, Vec::len);
    l.wait("the reflog", |u| entries(u) == 5);
    l.ui.run_refop(RefOp::Checkout("topic".into()));
    l.wait("the checkout in the reflog", |u| {
        assert!(entries(u) >= 5, "the reflog went missing");
        entries(u) == 6
    });
    let _ = std::fs::remove_dir_all(&base);
}
