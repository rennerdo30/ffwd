//! Editing commits in the middle of a branch, in real repositories, by
//! clicks.

use super::changes_view::CHit;
use super::conflict_view::KHit;
use super::menu::DialogKind;
use super::rebase_view::{Chosen, RHit, RebaseState};
use super::rewrite_tests::{Live, configure, git, scratch};
use super::*;
use ffwd_core::Git;

/// `one` to `four` on `main`, each adding the file of its name, pushed to
/// `origin`; the branch `part` is at `two`.
fn repo(name: &str) -> (PathBuf, Git) {
    let base = scratch(name);
    let here = git(base.clone());
    here.output(&["init", "-q", "--bare", "-b", "main", "hub.git"]).unwrap();
    here.output(&["init", "-q", "-b", "main", "mine"]).unwrap();
    let g = git(base.join("mine"));
    configure(&g);
    for n in ["one", "two", "three", "four"] {
        std::fs::write(g.root.join(n), n).unwrap();
        g.output(&["add", "."]).unwrap();
        g.output(&["commit", "-q", "-m", n, "-m", &format!("about {n}")]).unwrap();
    }
    g.output(&["branch", "part", "HEAD~2"]).unwrap();
    g.output(&["remote", "add", "origin", "../hub.git"]).unwrap();
    g.output(&["push", "-q", "-u", "origin", "main"]).unwrap();
    (base, g)
}

fn out(g: &Git, args: &[&str]) -> String {
    String::from_utf8_lossy(&g.output(args).unwrap()).trim().to_string()
}

fn subjects(g: &Git) -> Vec<String> {
    out(g, &["log", "--format=%s"]).lines().map(String::from).collect()
}

fn fresh(u: &Ui) -> bool {
    u.r.log_done && u.r.refs.key.is_some() && u.dialog.is_none()
}

fn paint(l: &mut Live) {
    let mut px = vec![0u32; 1280 * 800];
    l.ui.paint(&mut Canvas::new(&mut px, 1280, 800), true);
}

/// Opens the plan from `two`, and presses one of its controls.
fn open_plan(base: &Path) -> Option<Live> {
    let mut l = Live::open(&base.join("mine"))?;
    l.wait("the refs", fresh);
    let two = l.ui.r.commits.iter().find(|c| &*c.subject == "two").unwrap().id;
    l.ui.open_rebase(two.to_string());
    l.wait("the plan", |u| matches!(u.r.rebase, Some(RebaseState::Ready(_))));
    Some(l)
}

fn press(l: &mut Live, hit: RHit) {
    paint(l);
    let Some(RebaseState::Ready(p)) = &l.ui.r.rebase else { panic!("no plan") };
    let r = p.hits.iter().find(|h| h.1 == hit).unwrap_or_else(|| panic!("no {hit:?}")).0;
    l.ui.click(r.x + r.w / 2, r.y + r.h / 2);
}

/// Presses a button of the banner in Local Changes.
fn banner(l: &mut Live, hit: KHit) {
    paint(l);
    let hits = &l.ui.r.changes.hits;
    let r = hits.iter().find(|h| h.1 == CHit::Conflict(hit)).unwrap_or_else(|| panic!("no {hit:?}")).0;
    l.ui.click(r.x + r.w / 2, r.y + r.h / 2);
}

fn has(l: &mut Live, hit: KHit) -> bool {
    paint(l);
    l.ui.r.changes.hits.iter().any(|h| h.1 == CHit::Conflict(hit))
}

fn editing(u: &Ui) -> bool {
    fresh(u) && u.changes_message().starts_with("two") && u.editing_commit()
}

/// The commit opens with its message in Local Changes. A changed file and a
/// changed message go into it, and one undo takes everything back.
#[test]
fn change_a_commit_in_the_middle() {
    let (base, g) = repo("edit-middle");
    let before = out(&g, &["for-each-ref", "refs/heads"]);
    let Some(mut l) = open_plan(&base) else { return };
    // Something was being written for the next commit.
    l.ui.set_message("a draft\n\nof mine");
    l.ui.choose_step(2, Chosen::Edit);
    // `part` follows `two`, once that is switched on.
    press(&mut l, RHit::Along);
    press(&mut l, RHit::Start);
    l.wait("the stop", editing);
    assert!(l.ui.r.changes_view && l.ui.r.changes.amend);
    // One main action: only Continue is filled.
    let mut px = vec![0u32; 1280 * 800];
    l.ui.pointer(1, 1);
    l.ui.paint(&mut Canvas::new(&mut px, 1280, 800), true);
    let filled = |l: &Live, h: CHit| {
        let r = l.ui.r.changes.hits.iter().find(|x| x.1 == h).unwrap_or_else(|| panic!("no {h:?}")).0;
        px[(r.y + r.h - 5) as usize * 1280 + (r.x + r.w / 2) as usize] == l.ui.primary_colors(Hot::Notice, true).0
    };
    assert!(filled(&l, CHit::Conflict(KHit::Continue)) && !filled(&l, CHit::Commit));
    assert_eq!(l.ui.changes_message(), "two\n\nabout two");
    assert!(l.ui.notice.as_deref().is_some_and(|n| n.starts_with("Stopped at ")), "{:?}", l.ui.notice);
    std::fs::write(g.root.join("two"), "two, changed").unwrap();
    l.ui.set_message("two, better\n\nabout two");
    l.ui.reload_changes();
    l.wait("the change", |u| u.r.changes.status.as_ref().is_some_and(|s| !s.entries.is_empty()));
    banner(&mut l, KHit::Continue);
    // The change is not staged: that is a question.
    let title = match l.ui.dialog.as_ref().map(|d| &d.kind) {
        Some(DialogKind::Ask(a)) => a.title.clone(),
        _ => String::new(),
    };
    assert_eq!(title, "Take the unstaged changes along?");
    l.ui.key(Key::Enter);
    l.wait("the end", |u| fresh(u) && u.r.changes.in_progress.is_none() && u.r.changes.stop.is_none());
    assert_eq!(subjects(&g), ["four", "three", "two, better", "one"]);
    assert_eq!(out(&g, &["show", "HEAD:two"]), "two, changed");
    assert_eq!(out(&g, &["rev-parse", "part"]), out(&g, &["rev-parse", "HEAD~2"]), "it came along");
    // The draft is back, and nothing amends any more.
    assert_eq!((l.ui.changes_message().as_str(), l.ui.r.changes.amend), ("a draft\n\nof mine", false));
    assert_eq!(l.ui.notice_act, Some(NoticeAct::UndoHistory));
    l.ui.undo_history();
    l.wait("the undo", |u| fresh(u) && u.notice_act == Some(NoticeAct::RedoHistory));
    assert_eq!(out(&g, &["for-each-ref", "refs/heads"]), before, "both branches are back");
    let _ = std::fs::remove_dir_all(&base);
}

/// One commit becomes two. "Push after the commit" waits for the end.
#[test]
fn take_a_commit_apart() {
    let (base, g) = repo("edit-apart");
    let pushed = out(&g, &["rev-parse", "origin/main"]);
    let Some(mut l) = open_plan(&base) else { return };
    l.ui.set_push_after(true);
    l.ui.choose_step(2, Chosen::Edit);
    press(&mut l, RHit::Start);
    l.wait("the stop", editing);
    banner(&mut l, KHit::Split);
    l.wait("the parts", |u| fresh(u) && u.r.changes.stop.as_ref().is_some_and(|s| s.apart));
    assert!(!l.ui.r.changes.amend, "the next commit is a new one");
    assert!(!has(&mut l, KHit::Split));
    // Too early: the commit would be lost.
    banner(&mut l, KHit::Continue);
    l.wait("the reason", |u| u.notice.as_deref().is_some_and(|n| n.contains("not committed again")));
    assert_eq!(subjects(&g), ["one"]);
    g.output(&["add", "two"]).unwrap();
    l.ui.reload_changes();
    l.wait("the staged file", |u| u.side_len(ffwd_core::changes::Side::Staged) == 1);
    l.ui.set_message("two, by itself");
    l.ui.commit_changes();
    l.wait("the commit", |u| {
        fresh(u) && u.r.changes.stop.as_ref().is_some_and(|s| !s.apart) && u.r.changes.busy.is_none()
    });
    assert!(l.ui.r.op.is_none(), "nothing is pushed in the middle");
    banner(&mut l, KHit::Continue);
    l.wait("the end", |u| fresh(u) && u.r.changes.in_progress.is_none() && u.r.changes.stop.is_none());
    assert_eq!(subjects(&g), ["four", "three", "two, by itself", "one"]);
    assert!(l.ui.r.op.is_none());
    assert_eq!(out(&g, &["ls-remote", "origin", "refs/heads/main"]).split_whitespace().next(), Some(pushed.as_str()));
    let _ = std::fs::remove_dir_all(&base);
}

/// Only a part of the commit is committed again. Git would go on and leave
/// the other new file out without a word.
#[test]
fn a_part_left_out_is_a_question() {
    let (base, g) = repo("edit-left-out");
    for n in ["five", "5"] {
        std::fs::write(g.root.join(n), n).unwrap();
    }
    g.output(&["add", "."]).unwrap();
    g.output(&["commit", "-q", "-m", "two files"]).unwrap();
    let Some(mut l) = open_plan(&base) else { return };
    l.ui.choose_step(0, Chosen::Edit);
    press(&mut l, RHit::Start);
    l.wait("the stop", |u| fresh(u) && u.editing_commit());
    banner(&mut l, KHit::Split);
    l.wait("the parts", |u| fresh(u) && u.r.changes.stop.as_ref().is_some_and(|s| s.apart));
    g.output(&["add", "five"]).unwrap();
    l.ui.reload_changes();
    l.wait("the staged file", |u| u.side_len(ffwd_core::changes::Side::Staged) == 1);
    l.ui.set_message("five, by itself");
    l.ui.commit_changes();
    l.wait("the commit", |u| {
        fresh(u)
            && u.r.changes.stop.as_ref().is_some_and(|s| !s.apart)
            && u.r.changes.busy.is_none()
            && u.side_len(ffwd_core::changes::Side::Staged) == 0
    });
    banner(&mut l, KHit::Continue);
    let asked = match l.ui.dialog.as_ref().map(|d| &d.kind) {
        Some(DialogKind::Ask(a)) => (a.title.clone(), a.text.clone()),
        _ => Default::default(),
    };
    assert_eq!(asked.0, "Leave a file out?");
    assert!(asked.1.starts_with("5 was in "), "{}", asked.1);
    l.ui.key(Key::Enter);
    l.wait("the end", |u| fresh(u) && u.r.changes.in_progress.is_none() && u.r.changes.stop.is_none());
    assert_eq!(subjects(&g)[0], "five, by itself");
    assert!(g.root.join("5").exists(), "it stays in the folder");
    let _ = std::fs::remove_dir_all(&base);
}

/// At a conflict the banner names the commit that has it.
#[test]
fn a_conflict_names_its_commit() {
    let (base, g) = repo("edit-conflict");
    for text in ["1", "2", "3"] {
        std::fs::write(g.root.join("same"), text).unwrap();
        g.output(&["add", "."]).unwrap();
        g.output(&["commit", "-q", "-m", &format!("same {text}")]).unwrap();
    }
    let Some(mut l) = open_plan(&base) else { return };
    // "same 2" goes: "same 3" does not fit on "same 1".
    l.ui.choose_step(1, Chosen::Drop);
    press(&mut l, RHit::Start);
    l.wait("the conflict", |u| u.r.changes.in_progress == Some("rebase") && u.r.changes.stop.is_some());
    let s = l.ui.r.changes.stop.clone().unwrap();
    assert_eq!((s.subject.as_str(), s.edit, s.nr, s.of), ("same 3", false, 5, 5));
    l.ui.enter_changes();
    l.wait("the files", |u| u.r.changes.conflicts == 1);
    assert!(!has(&mut l, KHit::Split) && has(&mut l, KHit::Abort));
    let _ = std::fs::remove_dir_all(&base);
}
