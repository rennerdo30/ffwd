//! Picking several commits in the history and acting on all of them, in
//! real repositories (FF-37).

use super::rewrite_tests::{Live, commit, configure, git, scratch};
use super::*;
use menu::DialogKind;

const W: usize = 1280;
const H: usize = 800;

fn subjects(g: &Git, n: usize) -> Vec<String> {
    let out = g.output(&["log", "--format=%s", "-n", &n.to_string()]).unwrap();
    String::from_utf8(out).unwrap().lines().map(str::to_string).collect()
}

/// `main`: first, m1, m2, m3; `topic` from first: t1, t2, t3.
fn repo(name: &str) -> (PathBuf, Git) {
    let base = scratch(name);
    let g = git(base.clone());
    g.output(&["init", "-q", "-b", "main"]).unwrap();
    configure(&g);
    commit(&g, "first");
    g.output(&["switch", "-q", "-c", "topic"]).unwrap();
    for f in ["t1", "t2", "t3"] {
        commit(&g, f);
    }
    g.output(&["switch", "-q", "main"]).unwrap();
    for f in ["m1", "m2", "m3"] {
        commit(&g, f);
    }
    (base, g)
}

fn row(l: &Live, subject: &str) -> usize {
    let at = l.ui.r.commits.iter().position(|c| &*c.subject == subject);
    at.unwrap_or_else(|| panic!("no commit {subject:?}"))
}

/// The middle of the row of a commit.
fn at(l: &Live, subject: &str) -> (i32, i32) {
    let r = l.ui.row_rect(row(l, subject)).unwrap();
    (r.x + r.w / 2, r.y + r.h / 2)
}

fn click(l: &mut Live, subject: &str, ctrl: bool, shift: bool) {
    let (x, y) = at(l, subject);
    l.ui.click_mods = (ctrl, shift);
    l.ui.click(x, y);
}

/// Opens the menu of a commit and returns its labels.
fn menu(l: &mut Live, subject: &str) -> Vec<String> {
    let (x, y) = at(l, subject);
    l.ui.right_click(x, y);
    let m = l.ui.menu.as_ref().unwrap();
    m.items.iter().filter(|i| i.act.is_some()).map(|i| i.label.clone()).collect()
}

fn choose(l: &mut Live, label: &str) {
    let m = l.ui.menu.as_ref().unwrap();
    let i = m.items.iter().position(|i| i.label == label);
    let i = i.unwrap_or_else(|| panic!("no {label:?} in {:?}", m.items));
    l.ui.menu_activate(i);
}

fn picked(l: &Live) -> Vec<&str> {
    l.ui.picked_commits().iter().map(|c| &*c.subject).collect()
}

fn fresh(u: &Ui) -> bool {
    u.r.log_done && u.r.refs.key.is_some() && u.dialog.is_none()
}

#[test]
fn pick_and_cherry_pick_several() {
    let (base, g) = repo("commits-pick");
    let Some(mut l) = Live::open(&base) else { return };
    l.wait("the branches", fresh);
    click(&mut l, "add t1", false, false);
    click(&mut l, "add t3", true, false);
    assert_eq!(picked(&l), ["add t1", "add t3"], "oldest first");
    assert_eq!(&*l.ui.r.commits[l.ui.r.sel].subject, "add t3", "the cursor follows");
    // Taking one out again leaves the other as the plain selection.
    click(&mut l, "add t3", true, false);
    assert!(picked(&l).is_empty());
    assert_eq!(&*l.ui.r.commits[l.ui.r.sel].subject, "add t1");
    // By mouse alone: the menu adds, too.
    let add = format!("Add to the selection ({}+click)", if cfg!(target_os = "macos") { "Cmd" } else { "Ctrl" });
    assert!(menu(&mut l, "add t2").contains(&add));
    choose(&mut l, &add);
    assert_eq!(picked(&l), ["add t1", "add t2"]);
    let labels = menu(&mut l, "add t1");
    assert_eq!(
        labels,
        [
            "Cherry-pick 2 commits into main",
            "Compare the two",
            "Find what broke between the two…",
            "Copy 2 SHAs",
            "Take this commit out of the selection",
            "Clear the selection (Esc)"
        ],
        "they are not on main: nothing to revert, squash or drop"
    );
    choose(&mut l, "Cherry-pick 2 commits into main");
    l.wait("the cherry-pick", |u| fresh(u) && u.r.commits.len() == 9);
    assert_eq!(l.ui.notice.as_deref(), Some("Cherry-picked 2 commits"));
    assert_eq!(subjects(&g, 3), ["add t2", "add t1", "add m3"]);
    assert!(picked(&l).is_empty());
    // One undo takes both back.
    assert_eq!(l.ui.notice_act, Some(NoticeAct::UndoHistory));
    l.ui.key(Key::Ctrl('z'));
    l.wait("the undo", |u| fresh(u) && u.r.commits.len() == 7);
    assert_eq!(subjects(&g, 1), ["add m3"]);
    let _ = std::fs::remove_dir_all(&base);
}

/// The plan opens with the squash prepared; nothing happens before it is
/// started, and the picked commits are gone afterwards.
#[test]
fn squash_and_drop_through_the_plan() {
    let (base, g) = repo("commits-squash");
    let Some(mut l) = Live::open(&base) else { return };
    l.wait("the branches", fresh);
    l.ui.select(row(&l, "add m3"));
    l.ui.key(Key::ShiftDown);
    let below = l.ui.r.commits[l.ui.r.sel].subject.to_string();
    assert_eq!((l.ui.r.multi.len(), below.as_str()), (2, "add m2"));
    let labels = menu(&mut l, "add m2");
    assert_eq!(
        labels[..4],
        ["Cherry-pick 2 commits into main", "Revert 2 commits", "Squash 2 commits into one…", "Drop 2 commits…"]
    );
    choose(&mut l, "Squash 2 commits into one…");
    let ready = |u: &Ui| matches!(u.r.rebase, Some(rebase_view::RebaseState::Ready(_)));
    l.wait("the plan", ready);
    assert_eq!(subjects(&g, 1), ["add m3"], "nothing has happened yet");
    if let Some(rebase_view::RebaseState::Ready(p)) = &l.ui.r.rebase {
        let v: Vec<String> = p.steps.iter().map(|s| format!("{} {}", s.action.name(), s.subject)).collect();
        assert_eq!((v, p.sel), (vec!["pick add m2".to_string(), "squash add m3".into()], 1));
    }
    l.ui.key(Key::CtrlEnter);
    l.wait("the squash", |u| fresh(u) && u.r.commits.len() == 6);
    assert_eq!(subjects(&g, 2), ["add m2", "add m1"]);
    let body = String::from_utf8(g.output(&["log", "-1", "--format=%B"]).unwrap()).unwrap();
    assert!(body.contains("add m2") && body.contains("add m3"), "both messages: {body}");
    assert!(base.join("m3").exists() && picked(&l).is_empty());

    click(&mut l, "add m1", false, false);
    click(&mut l, "add m2", false, true);
    menu(&mut l, "add m1");
    choose(&mut l, "Drop 2 commits…");
    l.wait("the plan", ready);
    // Everything after first goes: the plan says that it can't.
    l.ui.key(Key::CtrlEnter);
    assert_eq!(l.ui.notice.as_deref(), Some("Every commit would be dropped; use a reset instead"));
    l.ui.key(Key::Esc);
    assert_eq!(subjects(&g, 2), ["add m2", "add m1"]);
    let _ = std::fs::remove_dir_all(&base);
}

/// A merge has two sides: ffwd asks which one, and names them.
#[test]
fn a_merge_is_a_question() {
    let (base, g) = repo("commits-merge");
    g.output(&["merge", "-q", "--no-edit", "topic"]).unwrap();
    let Some(mut l) = Live::open(&base) else { return };
    l.wait("the branches", fresh);
    let sha = l.ui.r.commits[row(&l, "Merge branch 'topic'")].id.short(8);
    menu(&mut l, "Merge branch 'topic'");
    choose(&mut l, &format!("Revert {sha}…"));
    let (title, text) = match l.ui.dialog.as_ref().map(|d| &d.kind) {
        Some(DialogKind::Ask(a)) => (a.title.clone(), a.text.clone()),
        _ => Default::default(),
    };
    assert_eq!(title, format!("Revert the merge {sha}?"));
    assert!(text.contains("\"add m3\"") && text.contains("\"add t3\""), "{text}");
    l.ui.key(Key::Enter);
    l.wait("the revert", |u| fresh(u) && u.r.commits.len() == 9);
    assert!(base.join("m3").exists() && !base.join("t3").exists(), "what topic brought in is gone");
    // Several with a merge among them: said once, then done.
    let v: Vec<Oid> = [row(&l, "Merge branch 'topic'"), 0].iter().map(|r| l.ui.r.commits[*r].id).collect();
    match l.ui.replay_act(&v, false) {
        menu::MenuAct::Ask(a) => assert!(a.text.starts_with("1 of them is a merge."), "{}", a.text),
        other => panic!("{other:?}"),
    }
    let _ = std::fs::remove_dir_all(&base);
}

/// The header counts them, Esc and a plain click end it, and a reload keeps
/// the pick as long as its commits exist.
#[test]
fn picks_survive_a_reload() {
    let (base, g) = repo("commits-reload");
    let Some(mut l) = Live::open(&base) else { return };
    l.wait("the branches", fresh);
    click(&mut l, "add m1", false, false);
    click(&mut l, "add m2", true, false);
    commit(&g, "m4");
    l.ui.reload_current();
    l.wait("the new commit", |u| fresh(u) && u.r.commits.len() == 8);
    assert_eq!(picked(&l), ["add m1", "add m2"]);
    g.output(&["reset", "-q", "--hard", "HEAD~3"]).unwrap();
    l.ui.reload_current();
    l.wait("the reset", |u| fresh(u) && u.r.commits.len() == 5);
    assert!(picked(&l).is_empty(), "add m2 is gone");
    l.ui.select(0);
    l.ui.key(Key::ShiftDown);
    assert_eq!(l.ui.r.multi.len(), 2);
    let mut px = vec![0u32; W * H];
    l.ui.paint(&mut Canvas::new(&mut px, W, H), true);
    assert_eq!(l.ui.notice.as_deref(), Some("2 commits selected: right-click one of them for what to do with them"));
    l.ui.key(Key::Esc);
    assert!(picked(&l).is_empty() && l.ui.notice.is_none(), "nor does the notice say so");
    let _ = std::fs::remove_dir_all(&base);
}
