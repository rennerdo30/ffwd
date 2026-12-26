//! Conflicts are said before they happen, in real repositories.

use super::forecast::Ahead;
use super::menu::{DialogKind, MenuItem};
use super::rewrite_tests::{Live, configure, git, scratch};
use super::*;
use ffwd_core::Git;
use ffwd_core::forecast::Forecast;

fn save(g: &Git, file: &str, text: &str, subject: &str) {
    std::fs::write(g.root.join(file), text).unwrap();
    g.output(&["add", "."]).unwrap();
    g.output(&["commit", "-q", "-m", subject]).unwrap();
}

/// `main` and `side` edit the same line of `a.txt`; `side` also adds `b.txt`
/// before and `c.txt` after that. `behind` is where both began.
fn parted(name: &str) -> (PathBuf, Git) {
    let base = scratch(name);
    let g = git(base.clone());
    g.output(&["init", "-q", "-b", "main"]).unwrap();
    configure(&g);
    save(&g, "a.txt", "1\n2\n3\n", "first");
    g.output(&["branch", "behind"]).unwrap();
    g.output(&["switch", "-q", "-c", "side"]).unwrap();
    save(&g, "b.txt", "b\n", "add b");
    save(&g, "a.txt", "1\nside\n3\n", "side edits a");
    save(&g, "c.txt", "c\n", "add c");
    g.output(&["switch", "-q", "main"]).unwrap();
    save(&g, "a.txt", "1\nmain\n3\n", "main edits a");
    (base, g)
}

fn open(base: &Path) -> Option<Live> {
    let mut l = Live::open(base)?;
    l.wait("the refs", |u| u.r.log_done && u.r.refs.key.is_some());
    Some(l)
}

fn choose(l: &mut Live, items: Vec<MenuItem>, prefix: &str) {
    let labels: Vec<String> = items.iter().map(|i| i.label.clone()).collect();
    let k = labels.iter().position(|s| s.starts_with(prefix)).unwrap_or_else(|| panic!("no {prefix} in {labels:?}"));
    l.ui.open_menu(200, 200, items);
    l.ui.menu_activate(k);
}

fn known(u: &Ui) -> Option<Forecast> {
    match u.dialog.as_ref().map(|d| &d.ahead) {
        Some(Ahead::Known(f)) => Some(f.clone()),
        _ => None,
    }
}

fn title(u: &Ui) -> String {
    match u.dialog.as_ref().map(|d| &d.kind) {
        Some(DialogKind::Ask(a)) => a.title.clone(),
        _ => String::new(),
    }
}

fn head(g: &Git) -> String {
    String::from_utf8_lossy(&g.output(&["log", "-1", "--format=%s"]).unwrap()).trim().to_string()
}

fn row(l: &Live, subject: &str) -> usize {
    l.ui.r.commits.iter().position(|c| &*c.subject == subject).unwrap()
}

fn paint(l: &mut Live) -> Vec<u32> {
    let mut px = vec![0u32; 1280 * 800];
    l.ui.paint(&mut Canvas::new(&mut px, 1280, 800), true);
    px
}

/// The merge and the rebase dialog say what will happen, and who was told
/// is not asked again.
#[test]
fn a_dialog_says_whether_it_will_conflict() {
    let (base, g) = parted("ahead-merge");
    let Some(mut l) = open(&base) else { return };
    let items = l.ui.ref_menu("b:behind");
    choose(&mut l, items, "Merge behind into main");
    let blank = paint(&mut l);
    let r = l.ui.dialog_rect();
    l.wait("the forecast", |u| known(u).is_some());
    assert_eq!(known(&l.ui), Some(Forecast::Nothing));
    assert_eq!(l.ui.dialog_rect().h, r.h, "the dialog does not jump");
    assert!(paint(&mut l) != blank);
    l.ui.key(Key::Esc);
    let items = l.ui.ref_menu("b:side");
    choose(&mut l, items, "Rebase main onto side");
    l.wait("the forecast", |u| known(u).is_some());
    // One commit only: no "commit 1 of 1".
    assert_eq!(known(&l.ui), Some(Forecast::Conflicts { files: vec!["a.txt".into()], at: None }));
    l.ui.key(Key::Esc);
    let items = l.ui.ref_menu("b:side");
    choose(&mut l, items, "Merge side into main");
    l.wait("the forecast", |u| known(u).is_some());
    assert_eq!(known(&l.ui), Some(Forecast::Conflicts { files: vec!["a.txt".into()], at: None }));
    assert_eq!(head(&g), "main edits a");
    l.ui.key(Key::Enter);
    l.wait("the merge", |u| u.r.changes.in_progress == Some("merge"));
    assert!(!title(&l.ui).contains("will conflict"), "{}", title(&l.ui));
    let _ = std::fs::remove_dir_all(&base);
}

/// Confirmed before the answer was there: then it is a question after all.
#[test]
fn a_quick_yes_is_asked_when_it_conflicts() {
    let (base, g) = parted("ahead-quick");
    let Some(mut l) = open(&base) else { return };
    let items = l.ui.ref_menu("b:side");
    choose(&mut l, items, "Merge side into main");
    l.ui.key(Key::Enter);
    l.wait("the question", |u| title(u) == "Merging side will conflict");
    assert_eq!((head(&g).as_str(), l.ui.r.changes.in_progress), ("main edits a", None));
    let _ = std::fs::remove_dir_all(&base);
}

/// A cherry-pick has no dialog. It asks only when it would stop, says where,
/// and nothing has changed when the answer is no.
#[test]
fn a_cherry_pick_asks_only_when_it_would_stop() {
    let (base, g) = parted("ahead-pick");
    let Some(mut l) = open(&base) else { return };
    let ids: Vec<Oid> = ["add b", "side edits a", "add c"].iter().map(|s| l.ui.r.commits[row(&l, s)].id).collect();
    l.ui.pick_commits(ids.clone());
    let items = l.ui.picked_commits_menu();
    choose(&mut l, items, "Cherry-pick 3 commits into main");
    l.wait("the question", |u| title(u) == "Cherry-picking 3 commits will conflict");
    match known(&l.ui) {
        Some(Forecast::Conflicts { files, at: Some(s) }) => {
            assert_eq!((files, s.nr, s.of, s.subject.as_str()), (vec!["a.txt".to_string()], 2, 3, "side edits a"));
        }
        other => panic!("{other:?}"),
    }
    let shown = paint(&mut l);
    assert!(shown.iter().any(|p| *p == MOD()), "the warning shows");
    l.ui.key(Key::Esc);
    assert_eq!((head(&g).as_str(), l.ui.picked_commits().len()), ("main edits a", 3), "still picked");
    let clean = String::from_utf8(g.output(&["status", "--porcelain"]).unwrap()).unwrap();
    assert_eq!(clean, "");
    // Without the one in the way it just happens.
    l.ui.pick_commits(vec![ids[0], ids[2]]);
    let items = l.ui.picked_commits_menu();
    choose(&mut l, items, "Cherry-pick 2 commits into main");
    l.wait("the cherry-pick", |u| u.r.log_done && u.notice.as_deref() == Some("Cherry-picked 2 commits"));
    assert!(l.ui.dialog.is_none() && l.ui.picked_commits().is_empty());
    assert_eq!(head(&g), "add c");
    // And "anyway" means it.
    l.wait("the refs", |u| u.r.log_done && u.r.refs.key.is_some());
    let at = row(&l, "side edits a");
    let items = l.ui.commit_menu(at);
    choose(&mut l, items, "Cherry-pick ");
    l.wait("the question", |u| title(u).ends_with("will conflict"));
    l.ui.key(Key::Enter);
    l.wait("the conflict", |u| u.r.changes.in_progress == Some("cherry-pick"));
    let _ = std::fs::remove_dir_all(&base);
}
