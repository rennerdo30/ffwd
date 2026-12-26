//! The Files view at the working tree and at older commits, in real
//! repositories (FF-43).

use super::files_view::{FHit, FTab};
use super::menu::MenuItem;
use super::rewrite_tests::{Live, commit, configure, git, scratch};
use super::*;

const W: usize = 1280;
const H: usize = 800;

fn repo(name: &str) -> (PathBuf, Git) {
    let base = scratch(name);
    let g = git(base.clone());
    g.output(&["init", "-q", "-b", "main"]).unwrap();
    configure(&g);
    (base, g)
}

fn fresh(u: &Ui) -> bool {
    u.r.log_done && u.r.refs.key.is_some() && u.r.git.is_some()
}

/// The lines of the open file.
fn text(u: &Ui) -> Vec<&str> {
    u.r.files.content.as_ref().map_or(Vec::new(), |c| c.content.lines.iter().map(|l| &**l).collect())
}

fn open(l: &mut Live, path: &str) {
    l.wait("the tree", |u| u.r.files.tree.as_ref().is_some_and(|t| t.find(path).is_some()));
    assert!(l.ui.reveal_file(path));
    l.wait("the file", |u| u.r.files.content.is_some());
}

/// Saved in an editor meanwhile: back in the window, the new text shows,
/// where it was scrolled to.
#[test]
fn an_open_file_follows_the_disk() {
    let (base, g) = repo("files-disk");
    let lines = |s: &str| (0..200).map(|i| format!("{s} {i}\n")).collect::<String>();
    std::fs::write(base.join("f.txt"), lines("old")).unwrap();
    commit(&g, "first");
    let Some(mut l) = Live::open(&base) else { return };
    l.wait("the branches", fresh);
    l.ui.enter_files();
    open(&mut l, "f.txt");
    l.ui.key(Key::Tab);
    l.ui.key(Key::PageDown);
    let mut px = vec![0u32; W * H];
    l.ui.paint(&mut Canvas::new(&mut px, W, H), true);
    std::fs::write(base.join("f.txt"), lines("new")).unwrap();
    l.ui.on_window_focus();
    l.wait("the new text", |u| {
        assert!(!text(u).is_empty(), "the old text stays until the new one is there");
        text(u)[0] == "new 0"
    });
    assert!(l.ui.r.files.ctop > 0, "still where it was scrolled to");
    // Committed elsewhere: an open blame follows, too.
    l.ui.key(Key::Char('b'));
    let author = |u: &Ui| {
        let b = u.r.files.blame.as_ref()?;
        Some(b.commits.get(*b.lines.first()? as usize)?.summary.to_string())
    };
    l.wait("the blame", |u| author(u).is_some());
    assert_ne!(author(&l.ui).as_deref(), Some("second"));
    g.output(&["commit", "-q", "-am", "second"]).unwrap();
    l.ui.reload_current();
    l.wait("the new blame", |u| {
        assert!(author(u).is_some(), "the old blame stays until the new one is there");
        author(u).as_deref() == Some("second")
    });
    let _ = std::fs::remove_dir_all(&base);
}

/// Blame of a file that no commit has says so.
#[test]
fn blame_of_an_untracked_file() {
    let (base, g) = repo("files-untracked");
    commit(&g, "first");
    std::fs::write(base.join("new.txt"), "x\n").unwrap();
    let Some(mut l) = Live::open(&base) else { return };
    l.wait("the branches", fresh);
    l.ui.enter_files();
    open(&mut l, "new.txt");
    l.ui.key(Key::Tab);
    l.ui.key(Key::Char('b'));
    l.wait("the reason", |u| u.r.files.error.is_some() && u.r.files.blame.is_none());
    assert_eq!(l.ui.r.files.tab, FTab::Blame);
    let shown = l.ui.r.files.error.clone().unwrap();
    assert!(shown.contains("not in any commit yet"), "{shown}");
    let _ = std::fs::remove_dir_all(&base);
}

fn choose(l: &mut Live, items: Vec<MenuItem>, label: &str) {
    l.ui.open_menu(100, 100, items);
    let m = l.ui.menu.as_ref().unwrap();
    let i = m.items.iter().position(|i| i.label == label);
    let i = i.unwrap_or_else(|| panic!("no {label:?} in {:?}", m.items));
    l.ui.menu_activate(i);
}

/// The middle of a target in the Files view, as last painted.
fn target(l: &mut Live, hit: FHit) -> Option<(i32, i32)> {
    let mut px = vec![0u32; W * H];
    l.ui.paint(&mut Canvas::new(&mut px, W, H), true);
    let r = l.ui.r.files.hits.iter().find(|h| h.1 == hit)?.0;
    Some((r.x + r.w / 2, r.y + r.h / 2))
}

fn click(l: &mut Live, hit: FHit) {
    let (x, y) = target(l, hit).unwrap_or_else(|| panic!("{hit:?} is not on screen"));
    l.ui.click(x, y);
}

/// The open file's path, and the subject of the commit it is shown at.
fn place(u: &Ui) -> (&str, Option<&str>) {
    let at = u.r.files.at.and_then(|id| u.r.by_id.get(&id)).map(|r| &*u.r.commits[*r as usize].subject);
    (u.r.files.file.as_ref().map_or("", |f| f.1.as_str()), at)
}

/// `one` and `two` change lib/old.txt, `moved` renames it, `three` changes
/// it again.
fn renamed(name: &str) -> (PathBuf, Git) {
    let (base, g) = repo(name);
    std::fs::create_dir_all(base.join("lib")).unwrap();
    let write = |f: &str, first: &str| std::fs::write(base.join(f), format!("{first}\n2\n3\n4\n5\n6\n")).unwrap();
    let save = |m: &str| {
        g.output(&["add", "-A"]).unwrap();
        g.output(&["commit", "-q", "-m", m]).unwrap();
    };
    write("lib/old.txt", "1");
    save("one");
    write("lib/old.txt", "ONE");
    save("two");
    g.output(&["mv", "lib/old.txt", "new.txt"]).unwrap();
    save("moved");
    std::fs::write(base.join("new.txt"), "zero\nONE\n2\n3\n4\n5\n6\n").unwrap();
    save("three");
    (base, g)
}

/// From a blamed line to the file before that change, through a rename, and
/// back again.
#[test]
fn blame_goes_back_through_a_rename() {
    let (base, _) = renamed("files-blame");
    let Some(mut l) = Live::open(&base) else { return };
    l.wait("the branches", fresh);
    l.ui.enter_files();
    open(&mut l, "new.txt");
    l.ui.key(Key::Tab);
    l.ui.key(Key::Char('b'));
    l.wait("the blame", |u| u.r.files.blame.is_some());
    // A click on the commit beside line 2 ("ONE", from `two`).
    click(&mut l, FHit::Blame(1));
    let items = l.ui.menu.take().unwrap().items;
    choose(&mut l, items, "Blame before this change");
    l.wait("the file before", |u| u.r.files.blame.is_some() && u.r.files.content.is_some());
    assert_eq!((place(&l.ui), l.ui.r.files.tab), (("lib/old.txt", Some("one")), FTab::Blame));
    assert_eq!(text(&l.ui)[0], "1");
    // Its tree follows, with the file selected.
    let has = |u: &Ui, p: &str| u.r.files.tree.as_ref().is_some_and(|t| t.find(p).is_some());
    l.wait("its tree", |u| has(u, "lib/old.txt") && !has(u, "new.txt"));
    assert_ne!(l.ui.r.files.file.as_ref().unwrap().0, 0);
    // The file began there: nothing before it.
    let labels: Vec<String> = l.ui.blame_menu(0).iter().map(|i| i.label.clone()).collect();
    assert!(!labels.iter().any(|t| t == "Blame before this change"), "{labels:?}");
    // Back and forward, by button and by key.
    click(&mut l, FHit::Back);
    l.wait("the newest", |u| u.r.files.content.is_some() && has(u, "new.txt"));
    assert_eq!(place(&l.ui), ("new.txt", None));
    l.ui.key(Key::Char(']'));
    assert_eq!(place(&l.ui), ("lib/old.txt", Some("one")));
    assert_eq!(target(&mut l, FHit::Forward), None, "nothing is further on");
    click(&mut l, FHit::Worktree);
    assert_eq!(l.ui.r.files.at, None);
    l.wait("the tree of today", |u| has(u, "new.txt"));
    let _ = std::fs::remove_dir_all(&base);
}

/// A commit's whole tree, a file in it, and the versions of a file under the
/// names they had.
#[test]
fn browse_an_old_commit() {
    let (base, _) = renamed("files-browse");
    let Some(mut l) = Live::open(&base) else { return };
    l.wait("the branches", fresh);
    let row = l.ui.r.commits.iter().position(|c| &*c.subject == "two").unwrap();
    let short = l.ui.r.commits[row].id.short(8);
    let items = l.ui.commit_menu(row);
    choose(&mut l, items, &format!("Browse the files at {short}"));
    l.wait("its tree", |u| u.r.files.tree.is_some());
    assert!(l.ui.r.files_view);
    open(&mut l, "lib/old.txt");
    assert_eq!((place(&l.ui), text(&l.ui)[0]), (("lib/old.txt", Some("two")), "ONE"));
    // Coming back to the window changes nothing about an old commit.
    let seq = l.ui.r.files.seq;
    l.ui.on_window_focus();
    assert_eq!(l.ui.r.files.seq, seq);
    // The sidebar's Files is the working tree again.
    l.ui.enter_files();
    l.wait("today's tree", |u| u.r.files.tree.as_ref().is_some_and(|t| t.find("new.txt").is_some()));
    open(&mut l, "new.txt");
    l.ui.key(Key::Tab);
    l.ui.key(Key::Char('h'));
    l.wait("the history", |u| u.r.files.history.is_some());
    let (x, y) = target(&mut l, FHit::History(2)).unwrap();
    l.ui.right_click(x, y);
    let items = l.ui.menu.take().unwrap().items;
    choose(&mut l, items, "Show the file at this commit");
    l.wait("that version", |u| u.r.files.content.is_some());
    assert_eq!((place(&l.ui), text(&l.ui)[0]), (("lib/old.txt", Some("two")), "ONE"));
    // From the commit's own file list, too.
    l.ui.leave_files();
    l.ui.select(row);
    l.wait("the details", |u| u.r.details.as_ref().is_some_and(|d| !d.files.is_empty()));
    let r = l.ui.files_rect();
    l.ui.pointer(r.x + 40, r.y + 10);
    l.ui.right_click(r.x + 40, r.y + 10);
    let items = l.ui.menu.take().unwrap().items;
    choose(&mut l, items, "Its history up to this commit");
    l.wait("its history", |u| u.r.files.history.as_ref().is_some_and(|h| h.len() == 2));
    let _ = std::fs::remove_dir_all(&base);
}
