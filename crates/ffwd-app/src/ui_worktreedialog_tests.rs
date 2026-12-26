//! Creating, opening and removing worktrees through the window (FF-45), in
//! real repositories.

use super::menu::{DHit, DialogKind, MenuItem};
use super::rewrite_tests::{Live, commit, configure, git, scratch};
use super::*;
use crate::work::RefOp;

const W: usize = 1280;
const H: usize = 800;

/// `<base>/r` with `main` and `topic`.
fn repo(name: &str) -> (PathBuf, Git) {
    let base = scratch(name);
    std::fs::create_dir_all(base.join("r")).unwrap();
    let g = git(base.join("r"));
    g.output(&["init", "-q", "-b", "main"]).unwrap();
    configure(&g);
    commit(&g, "first");
    g.output(&["branch", "topic"]).unwrap();
    (base, g)
}

fn fresh(u: &Ui) -> bool {
    u.r.log_done && u.r.refs.key.is_some() && u.r.git.is_some()
}

fn choose(l: &mut Live, items: Vec<MenuItem>, label: &str) {
    l.ui.open_menu(100, 100, items);
    let m = l.ui.menu.as_ref().unwrap();
    let i = m.items.iter().position(|i| i.label == label);
    let i = i.unwrap_or_else(|| panic!("no {label:?} in {:?}", m.items));
    l.ui.menu_activate(i);
}

fn labels(items: &[MenuItem]) -> Vec<&str> {
    items.iter().map(|i| i.label.as_str()).collect()
}

/// The branch and the folder in the dialog.
fn fields(l: &Live) -> (String, String) {
    match l.ui.dialog.as_ref().map(|d| &d.kind) {
        Some(DialogKind::Worktree(f)) => (f.branch.text().into(), f.folder.text().into()),
        _ => panic!("no worktree dialog"),
    }
}

fn type_in(l: &mut Live, text: &str) {
    for c in text.chars() {
        l.ui.key(Key::Char(c));
    }
}

/// The sidebar key of the worktree in folder `name`.
fn tree(u: &Ui, name: &str) -> Option<String> {
    let ends = format!("/{name}");
    u.r.refs.worktrees.iter().find(|w| w.path.replace('\\', "/").ends_with(&ends)).map(|w| format!("w:{}", w.path))
}

#[test]
fn a_new_branch_in_a_new_worktree() {
    let (base, g) = repo("wt-new");
    let Some(mut l) = Live::open(&g.root) else { return };
    l.wait("the branches", fresh);
    let items = l.ui.commit_menu(0);
    choose(&mut l, items, "New worktree here…");
    l.ui.key(Key::Enter);
    assert!(l.ui.dialog.as_ref().unwrap().error.as_deref().is_some_and(|e| e.contains("new branch")));
    // The folder follows the branch until the user types one.
    type_in(&mut l, "fix it");
    let (branch, folder) = fields(&l);
    assert_eq!(branch, "fix-it");
    assert!(folder.replace('\\', "/").ends_with("/r-fix-it"), "{folder}");
    l.ui.key(Key::Tab);
    l.ui.key(Key::End);
    type_in(&mut l, "2");
    l.ui.key(Key::BackTab);
    type_in(&mut l, "!");
    l.ui.key(Key::Backspace);
    assert!(fields(&l).1.ends_with("r-fix-it2"), "{:?}", fields(&l));
    l.ui.key(Key::Enter);
    // It opens in a tab of its own, on its branch.
    l.wait("its tab", |u| u.tabs.len() == 2 && u.cur_tab == 1 && fresh(u));
    assert_eq!(l.ui.r.refs.head_branch.as_deref(), Some("fix-it"));
    assert!(base.join("r-fix-it2/first").exists() && l.ui.dialog.is_none());
    // Back in the first tab, the dialog is gone and the sidebar knows it.
    l.ui.switch_tab(0);
    l.wait("the first tab", |u| fresh(u) && tree(u, "r-fix-it2").is_some());
    assert!(l.ui.dialog.is_none());
    let _ = std::fs::remove_dir_all(&base);
}

/// A branch is checked out in one place only: its menu, a double click and
/// a checkout lead there. Removing it takes its tab and branch along.
#[test]
fn open_and_remove_the_worktree_of_a_branch() {
    let (base, g) = repo("wt-branch");
    let Some(mut l) = Live::open(&g.root) else { return };
    l.wait("the branches", fresh);
    let items = l.ui.ref_menu("b:topic");
    choose(&mut l, items, "Open topic in a new worktree…");
    let mut px = vec![0u32; W * H];
    l.ui.paint(&mut Canvas::new(&mut px, W, H), true);
    let hits: Vec<DHit> = l.ui.dialog.as_ref().unwrap().hits.iter().map(|h| h.1).collect();
    assert_eq!(hits, [DHit::Message, DHit::Cancel, DHit::Choice(0)], "only a folder to type");
    l.ui.key(Key::Enter);
    l.wait("its tab", |u| u.tabs.len() == 2 && u.cur_tab == 1 && fresh(u));
    assert_eq!(l.ui.r.refs.head_branch.as_deref(), Some("topic"));
    // The one you are in cannot be removed.
    let here = tree(&l.ui, "r-topic").unwrap();
    assert!(!labels(&l.ui.ref_menu(&here)).contains(&"Remove worktree…"));
    l.ui.switch_tab(0);
    l.wait("the first tab", |u| fresh(u) && tree(u, "r-topic").is_some());
    let items = l.ui.ref_menu("b:topic");
    let names = labels(&items);
    assert!(names.contains(&"Open its worktree r-topic") && !names.contains(&"Checkout topic"), "{names:?}");
    l.ui.run_refop(RefOp::Checkout("topic".into()));
    assert_eq!((l.ui.cur_tab, l.ui.notice.as_deref()), (1, Some("topic is checked out in this worktree")));
    l.ui.switch_tab(0);
    l.wait("the first tab again", fresh);
    let items = l.ui.ref_menu(&tree(&l.ui, "r-topic").unwrap());
    choose(&mut l, items, "Remove worktree…");
    // The second answer takes the branch, too.
    l.ui.key(Key::Right);
    l.ui.key(Key::Enter);
    l.wait("the removal", |u| u.dialog.is_none() && fresh(u) && u.tabs.len() == 1 && tree(u, "r-topic").is_none());
    assert!(!base.join("r-topic").exists());
    assert!(!l.ui.r.side.iter().any(|i| i.key == "b:topic"));
    let _ = std::fs::remove_dir_all(&base);
}

/// A folder deleted by hand: the sidebar says so, and forgetting it frees
/// its branch.
#[test]
fn a_missing_worktree() {
    let (base, g) = repo("wt-missing");
    g.output(&["worktree", "add", "-q", "../gone", "topic"]).unwrap();
    std::fs::remove_dir_all(base.join("gone")).unwrap();
    let Some(mut l) = Live::open(&g.root) else { return };
    l.wait("the branches", fresh);
    let key = tree(&l.ui, "gone").unwrap();
    assert!(l.ui.r.side.iter().any(|i| i.key == key && i.badge == "missing"));
    assert!(labels(&l.ui.ref_menu("b:topic")).contains(&"Checkout topic"), "there is no folder to open");
    let items = l.ui.ref_menu(&key);
    choose(&mut l, items, "Forget it (its folder is gone)");
    l.wait("the record", |u| fresh(u) && tree(u, "gone").is_none());
    l.ui.run_refop(RefOp::Checkout("topic".into()));
    l.wait("the checkout", |u| fresh(u) && u.r.refs.head_branch.as_deref() == Some("topic"));
    let _ = std::fs::remove_dir_all(&base);
}
