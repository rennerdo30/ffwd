//! Picking several files in Local Changes and acting on all of them, in a
//! real repository (FF-38).

use super::rewrite_tests::{Live, commit, configure, git, scratch};
use super::*;
use changes_view::CHit;
use ffwd_core::changes::Side;
use menu::{DialogKind, NameAct};

const W: usize = 1280;
const H: usize = 800;

/// A repository in which each of `changed` has changes and each of `new`
/// is new.
fn repo(name: &str, changed: &[&str], new: &[&str]) -> (PathBuf, Git) {
    let base = scratch(name);
    let g = git(base.clone());
    g.output(&["init", "-q", "-b", "main"]).unwrap();
    configure(&g);
    for f in changed {
        std::fs::write(base.join(f), "old\n").unwrap();
    }
    commit(&g, "other");
    for f in changed.iter().chain(new) {
        std::fs::write(base.join(f), "mine\n").unwrap();
    }
    (base, g)
}

fn lines(g: &Git, args: &[&str]) -> Vec<String> {
    String::from_utf8(g.output(args).unwrap()).unwrap().lines().map(str::to_string).collect()
}

fn row(l: &mut Live, side: Side, i: usize) -> (i32, i32) {
    let mut px = vec![0u32; W * H];
    l.ui.paint(&mut Canvas::new(&mut px, W, H), true);
    let r = l.ui.r.changes.hits.iter().find(|h| h.1 == CHit::Row(side, i)).map(|h| h.0);
    let r = r.unwrap_or_else(|| panic!("row {i} is not on screen"));
    (r.x + r.w / 2, r.y + r.h / 2)
}

fn click(l: &mut Live, side: Side, i: usize, ctrl: bool, shift: bool) {
    let (x, y) = row(l, side, i);
    l.ui.click_mods = (ctrl, shift);
    l.ui.click(x, y);
}

/// Opens the menu of a row and returns its labels.
fn menu(l: &mut Live, side: Side, i: usize) -> Vec<String> {
    let (x, y) = row(l, side, i);
    l.ui.right_click(x, y);
    l.ui.menu.as_ref().map(|m| m.items.iter().map(|i| i.label.clone()).collect()).unwrap_or_default()
}

fn choose(l: &mut Live, label: &str) {
    let m = l.ui.menu.as_ref().unwrap();
    let i = m.items.iter().position(|i| i.label == label);
    let i = i.unwrap_or_else(|| panic!("no {label:?} in {:?}", m.items));
    l.ui.menu_activate(i);
}

fn picked(l: &Live) -> Vec<&str> {
    l.ui.r.changes.multi.iter().map(String::as_str).collect()
}

fn idle(l: &mut Live, what: &str, unstaged: usize, staged: usize) {
    l.wait(what, |u| {
        u.r.changes.busy.is_none()
            && u.dialog.is_none()
            && (u.side_len(Side::Unstaged), u.side_len(Side::Staged)) == (unstaged, staged)
    });
}

fn notice(l: &Live) -> &str {
    l.ui.notice.as_deref().unwrap_or("")
}

#[test]
fn pick_stage_unstage_discard_and_undo() {
    let (base, g) = repo("pick", &["a.txt", "b.txt", "c.txt", "d.txt"], &["new.txt"]);
    let Some(mut l) = Live::open(&base) else { return };
    l.ui.enter_changes();
    idle(&mut l, "the files", 5, 0);

    // Ctrl+click adds and takes out; the cursor stays on a picked file.
    click(&mut l, Side::Unstaged, 0, false, false);
    click(&mut l, Side::Unstaged, 2, true, false);
    click(&mut l, Side::Unstaged, 3, true, false);
    assert_eq!(picked(&l), ["a.txt", "c.txt", "d.txt"]);
    click(&mut l, Side::Unstaged, 3, true, false);
    assert_eq!((picked(&l), l.ui.r.changes.sel), (vec!["a.txt", "c.txt"], 2));
    assert_eq!(notice(&l), "2 files selected: right-click one of them to stage, discard or stash them");
    // The list's own button now means the picked files.
    let mut px = vec![0u32; W * H];
    l.ui.paint(&mut Canvas::new(&mut px, W, H), true);
    let b = l.ui.r.changes.hits.iter().find(|h| h.1 == CHit::StageAll).unwrap().0;
    l.ui.click(b.x + b.w / 2, b.y + b.h / 2);
    idle(&mut l, "the staging", 3, 2);
    assert_eq!(notice(&l), "Staged 2 files");
    assert_eq!(lines(&g, &["diff", "--cached", "--name-only"]), ["a.txt", "c.txt"]);
    assert!(picked(&l).is_empty(), "what was picked went to the other side");

    // Ctrl+A picks one side only; Space unstages all of it.
    l.ui.select_change(Side::Staged, 0);
    l.ui.key(Key::Ctrl('a'));
    assert_eq!(picked(&l), ["a.txt", "c.txt"]);
    l.ui.key(Key::Char(' '));
    idle(&mut l, "the unstaging", 5, 0);

    // Shift+Down and Shift+Up grow and shrink from where they started, and
    // Shift+click does it in one go.
    l.ui.select_change(Side::Unstaged, 1);
    l.ui.key(Key::ShiftDown);
    l.ui.key(Key::ShiftDown);
    assert_eq!(picked(&l), ["b.txt", "c.txt", "d.txt"]);
    l.ui.key(Key::ShiftUp);
    assert_eq!(picked(&l), ["b.txt", "c.txt"]);
    click(&mut l, Side::Unstaged, 0, false, true);
    assert_eq!(picked(&l), ["a.txt", "b.txt"]);
    click(&mut l, Side::Unstaged, 4, false, true);
    assert_eq!(picked(&l), ["b.txt", "c.txt", "d.txt", "new.txt"]);

    // Discard names them, does it on the second press, and is undone whole.
    l.ui.key(Key::Delete);
    assert_eq!(
        notice(&l),
        "Discard the changes to 3 files and delete 1 new file? b.txt, c.txt, d.txt and 1 more. \
Undo (Ctrl+Z) brings them back."
    );
    assert_eq!(l.ui.side_len(Side::Unstaged), 5);
    l.ui.key(Key::Delete);
    idle(&mut l, "the discard", 1, 0);
    assert_eq!(lines(&g, &["status", "--porcelain"]), [" M a.txt"]);
    l.ui.key(Key::Ctrl('z'));
    idle(&mut l, "the undo", 5, 0);
    assert_eq!(std::fs::read_to_string(base.join("new.txt")).unwrap(), "mine\n");

    // Esc and a plain click both end it.
    l.ui.key(Key::Ctrl('a'));
    l.ui.key(Key::Esc);
    assert!(picked(&l).is_empty() && l.ui.r.changes_view && l.ui.notice.is_none());
    l.ui.key(Key::Ctrl('a'));
    click(&mut l, Side::Unstaged, 1, false, false);
    assert!(picked(&l).is_empty());
    let _ = std::fs::remove_dir_all(&base);
}

/// By mouse alone: pick from the menu, stash only that, keep the rest.
#[test]
fn stash_only_the_picked_files() {
    let (base, g) = repo("pick-stash", &["a.txt", "b.txt", "c.txt"], &["new.txt", "other.txt"]);
    g.output(&["add", "c.txt"]).unwrap();
    let Some(mut l) = Live::open(&base) else { return };
    l.ui.enter_changes();
    idle(&mut l, "the files", 4, 1);
    click(&mut l, Side::Unstaged, 0, false, false);
    let add = format!("Add to the selection ({}+click)", if cfg!(target_os = "macos") { "Cmd" } else { "Ctrl" });
    let m = menu(&mut l, Side::Unstaged, 2);
    assert!(m.contains(&"Stash this file…".to_string()), "{m:?}");
    choose(&mut l, &add);
    assert_eq!(picked(&l), ["a.txt", "new.txt"]);
    let m = menu(&mut l, Side::Unstaged, 2);
    assert_eq!(
        m.iter().filter(|s| !s.is_empty()).collect::<Vec<_>>(),
        [
            "Stage 2 files",
            "Discard changes to 2 files…",
            "Stash 2 files…",
            "Take this file out of the selection",
            "Clear the selection (Esc)"
        ]
    );
    choose(&mut l, "Stash 2 files…");
    let text = match l.ui.dialog.as_ref().map(|d| &d.kind) {
        Some(DialogKind::Name { act: NameAct::StashFiles { title, text, .. }, .. }) => format!("{title}: {text}"),
        _ => String::new(),
    };
    assert!(
        text.starts_with("Stash 2 files: The staged and unstaged changes of a.txt and new.txt are saved"),
        "{text}"
    );
    for c in "try".chars() {
        l.ui.key(Key::Char(c));
    }
    l.ui.key(Key::Enter);
    idle(&mut l, "the stash", 2, 1);
    let mut names = lines(&g, &["stash", "show", "--include-untracked", "--name-only", "stash@{0}"]);
    names.sort();
    assert_eq!(names, ["a.txt", "new.txt"]);
    assert_eq!(lines(&g, &["status", "--porcelain"]), [" M b.txt", "M  c.txt", "?? other.txt"]);
    assert!(lines(&g, &["stash", "list"])[0].ends_with(": try"));
    let _ = std::fs::remove_dir_all(&base);
}

/// A staged rename is one row and two paths: unstaging it takes back both.
#[test]
fn unstage_a_rename_whole() {
    let (base, g) = repo("pick-rename", &[], &[]);
    g.output(&["mv", "other", "renamed"]).unwrap();
    let Some(mut l) = Live::open(&base) else { return };
    l.ui.enter_changes();
    idle(&mut l, "the rename", 0, 1);
    l.ui.key(Key::Char(' '));
    idle(&mut l, "the unstaging", 2, 0);
    assert_eq!(notice(&l), "Unstaged 1 file");
    assert_eq!(lines(&g, &["status", "--porcelain"]), [" D other", "?? renamed"]);
    let _ = std::fs::remove_dir_all(&base);
}

/// A picked file that is gone leaves the selection when the status is read
/// again; Shift+Up is Up wherever there is nothing to pick.
#[test]
fn picks_follow_the_status() {
    let (base, _) = repo("pick-status", &["a.txt", "b.txt", "c.txt"], &[]);
    let Some(mut l) = Live::open(&base) else { return };
    let top = l.ui.r.sel;
    l.ui.key(Key::ShiftDown);
    l.ui.key(Key::ShiftUp);
    assert_eq!(l.ui.r.sel, top);
    l.ui.enter_changes();
    idle(&mut l, "the files", 3, 0);
    l.ui.key(Key::Ctrl('a'));
    std::fs::write(base.join("a.txt"), "old\n").unwrap();
    l.ui.reload_changes();
    idle(&mut l, "one less", 2, 0);
    assert_eq!((picked(&l), l.ui.r.changes.sel), (vec!["b.txt", "c.txt"], 0));
    std::fs::write(base.join("c.txt"), "old\n").unwrap();
    l.ui.reload_changes();
    idle(&mut l, "one left", 1, 0);
    assert!(picked(&l).is_empty(), "one file is just the selection");
    let _ = std::fs::remove_dir_all(&base);
}
