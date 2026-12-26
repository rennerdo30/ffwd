//! Uncommitted changes in the way of a checkout, a pull or a merge, end to
//! end in real repositories (FF-38): the question, and the changes back
//! where they were.

use super::rewrite_tests::{Live, commit, configure, git, scratch};
use super::*;
use crate::work::RefOp;
use menu::DialogKind;

const W: usize = 1280;
const H: usize = 800;

fn write(g: &Git, f: &str, s: &str) {
    std::fs::write(g.root.join(f), s).unwrap();
}

fn read(g: &Git, f: &str) -> String {
    std::fs::read_to_string(g.root.join(f)).unwrap_or_default()
}

fn out(g: &Git, args: &[&str]) -> Vec<String> {
    String::from_utf8(g.output(args).unwrap()).unwrap().lines().map(str::to_string).collect()
}

/// `main` and `topic`, which changes the first line of f.txt.
fn repo(name: &str) -> (PathBuf, Git) {
    let base = scratch(name);
    let g = git(base.clone());
    g.output(&["init", "-q", "-b", "main"]).unwrap();
    configure(&g);
    write(&g, "f.txt", "1\n2\n3\n4\n5\n6\n7\n8\n");
    commit(&g, "first");
    g.output(&["switch", "-q", "-c", "topic"]).unwrap();
    write(&g, "f.txt", "TOPIC\n2\n3\n4\n5\n6\n7\n8\n");
    commit(&g, "second");
    g.output(&["switch", "-q", "main"]).unwrap();
    (base, g)
}

/// Waits for the question and returns its text.
fn question(l: &mut Live) -> String {
    l.wait("the question", |u| {
        matches!(u.dialog.as_ref().map(|d| &d.kind), Some(DialogKind::Ask(a)) if a.title == "Your changes are in the way")
    });
    match &l.ui.dialog.as_ref().unwrap().kind {
        DialogKind::Ask(a) => a.text.clone(),
        _ => unreachable!(),
    }
}

fn done(l: &mut Live, notice: &str) {
    l.wait(notice, |u| u.dialog.is_none() && u.notice.as_deref().is_some_and(|n| n.contains(notice)));
}

#[test]
fn a_checkout_asks_and_takes_the_changes_along() {
    let (base, g) = repo("aside-checkout");
    write(&g, "f.txt", "1\n2\n3\n4\n5\n6\n7\nMINE\n");
    g.output(&["add", "f.txt"]).unwrap();
    let Some(mut l) = Live::open(&base) else { return };
    l.ui.run_refop(RefOp::Checkout("topic".into()));
    let q = question(&mut l);
    assert!(q.starts_with("Checking out topic would overwrite your changes to f.txt. Nothing has changed yet."), "{q}");
    // No is no.
    l.ui.key(Key::Esc);
    assert_eq!((out(&g, &["branch", "--show-current"]), out(&g, &["stash", "list"]).len()), (vec!["main".into()], 0));
    l.ui.run_refop(RefOp::Checkout("topic".into()));
    question(&mut l);
    l.ui.key(Key::Enter);
    done(&mut l, "Checked out topic. Your changes are back");
    assert_eq!(read(&g, "f.txt"), "TOPIC\n2\n3\n4\n5\n6\n7\nMINE\n");
    assert_eq!(out(&g, &["status", "--porcelain"]), ["M  f.txt"], "still staged");
    assert!(out(&g, &["stash", "list"]).is_empty());

    // The second answer leaves them in the stash.
    l.ui.run_refop(RefOp::CreateBranch("again".into(), "main".into(), true));
    question(&mut l);
    l.ui.key(Key::Right);
    l.ui.key(Key::Enter);
    done(&mut l, "Created and checked out again. Your changes are in the stash");
    assert_eq!(out(&g, &["status", "--porcelain"]).len(), 0);
    assert_eq!(out(&g, &["stash", "list", "--format=%gs"]), ["On topic: Before checking out again"]);
    let _ = std::fs::remove_dir_all(&base);
}

#[test]
fn a_pull_asks_and_takes_the_changes_along() {
    let base = scratch("aside-pull");
    let here = git(base.clone());
    here.output(&["init", "-q", "--bare", "-b", "main", "hub.git"]).unwrap();
    here.output(&["clone", "-q", "hub.git", "mine"]).unwrap();
    let mine = git(base.join("mine"));
    configure(&mine);
    write(&mine, "f.txt", "1\n2\n3\n4\n5\n6\n7\n8\n");
    commit(&mine, "first");
    mine.output(&["push", "-q", "-u", "origin", "HEAD"]).unwrap();
    here.output(&["clone", "-q", "hub.git", "theirs"]).unwrap();
    let theirs = git(base.join("theirs"));
    configure(&theirs);
    write(&theirs, "f.txt", "THEIRS\n2\n3\n4\n5\n6\n7\n8\n");
    commit(&theirs, "second");
    theirs.output(&["push", "-q"]).unwrap();

    write(&mine, "f.txt", "1\n2\n3\n4\n5\n6\n7\nMINE\n");
    write(&mine, "second", "mine\n");
    let Some(mut l) = Live::open(&mine.root) else { return };
    l.ui.start_op(Op::Pull);
    let q = question(&mut l);
    assert!(
        q.starts_with("Pulling would overwrite your changes to f.txt, and files that are new here: second."),
        "{q}"
    );
    l.ui.key(Key::Enter);
    done(&mut l, "Pulled. Your changes are back; your own second is in the stash");
    assert_eq!(read(&mine, "f.txt"), "THEIRS\n2\n3\n4\n5\n6\n7\nMINE\n");
    assert_eq!(out(&mine, &["show", "stash@{0}^3:second"]), ["mine"]);
    let _ = std::fs::remove_dir_all(&base);
}

/// A merge that stops with conflicts: the sidebar says so in every view, and
/// when it is over the changes from before it are one click away.
#[test]
fn a_stopped_merge_offers_the_changes_afterwards() {
    let (base, g) = repo("aside-merge");
    write(&g, "f.txt", "MAIN\n2\n3\n4\n5\n6\n7\n8\n");
    commit(&g, "third");
    let mine = "MAIN\n2\n3\n4\n5\n6\n7\nMINE\n";
    write(&g, "f.txt", mine);
    let Some(mut l) = Live::open(&base) else { return };
    l.ui.run_refop(RefOp::Merge("topic".into(), ffwd_core::refops::MergeMode::Default));
    // It will conflict, and the changes are in the way of it, too.
    l.wait("the warning", |u| matches!(u.dialog.as_ref().map(|d| &d.ahead), Some(forecast::Ahead::Known(_))));
    l.ui.key(Key::Enter);
    question(&mut l);
    l.ui.key(Key::Enter);
    l.wait("the stopped merge", |u| u.r.changes.in_progress == Some("merge"));
    assert!(!l.ui.r.changes_view, "seen from the history");
    assert_eq!(out(&g, &["stash", "list"]).len(), 1);
    l.ui.run_refop(RefOp::Abort("merge"));
    l.wait("the offer", |u| u.notice_act == Some(NoticeAct::PutBack));
    let mut px = vec![0u32; W * H];
    l.ui.paint(&mut Canvas::new(&mut px, W, H), true);
    let b = l.ui.notice_btn;
    l.ui.click(b.x + b.w / 2, b.y + b.h / 2);
    done(&mut l, "Your changes are back");
    assert_eq!((read(&g, "f.txt").as_str(), out(&g, &["stash", "list"]).len()), (mine, 0));
    let _ = std::fs::remove_dir_all(&base);
}
