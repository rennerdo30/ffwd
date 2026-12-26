//! A bisect from the history, in real repositories, by clicks.

use super::bisect_view::BHit;
use super::menu::{DialogKind, MenuItem};
use super::rewrite_tests::{Live, configure, git, scratch};
use super::*;
use ffwd_core::Git;
use ffwd_core::bisect::{Outcome, Verdict};

const COMMITS: usize = 10;

/// Ten commits `c0` to `c9` on `main`, each with its number in `a`.
fn repo(name: &str) -> (PathBuf, Git) {
    let base = scratch(name);
    let g = git(base.clone());
    g.output(&["init", "-q", "-b", "main"]).unwrap();
    configure(&g);
    for i in 0..COMMITS {
        std::fs::write(base.join("a"), format!("{i}\n")).unwrap();
        g.output(&["add", "."]).unwrap();
        g.output(&["commit", "-q", "-m", &format!("c{i}")]).unwrap();
    }
    (base, g)
}

fn fresh(u: &Ui) -> bool {
    u.r.log_done && u.r.refs.key.is_some() && u.dialog.is_none()
}

fn open(base: &Path) -> Option<Live> {
    let mut l = Live::open(base)?;
    l.wait("the refs", fresh);
    Some(l)
}

fn choose(l: &mut Live, items: Vec<MenuItem>, prefix: &str) {
    let labels: Vec<String> = items.iter().map(|i| i.label.clone()).collect();
    let k = labels.iter().position(|s| s.starts_with(prefix)).unwrap_or_else(|| panic!("no {prefix} in {labels:?}"));
    l.ui.open_menu(200, 200, items);
    l.ui.menu_activate(k);
}

/// The number in the version that is checked out.
fn version(base: &Path) -> usize {
    std::fs::read_to_string(base.join("a")).unwrap().trim().parse().unwrap()
}

fn row(l: &Live, subject: &str) -> usize {
    l.ui.r.commits.iter().position(|c| &*c.subject == subject).unwrap()
}

fn selected(u: &Ui) -> String {
    u.r.commits[u.r.sel].subject.to_string()
}

fn paint(l: &mut Live) {
    let mut px = vec![0u32; 1280 * 800];
    l.ui.paint(&mut Canvas::new(&mut px, 1280, 800), true);
}

/// Clicks a button of the strip.
fn press(l: &mut Live, hit: BHit) {
    paint(l);
    let r = l.ui.bisect_hits.iter().find(|h| h.1 == hit).map(|h| h.0);
    let r = r.unwrap_or_else(|| panic!("no {hit:?} in {:?}", l.ui.bisect_hits));
    l.ui.click(r.x + r.w / 2, r.y + r.h / 2);
}

fn title(u: &Ui) -> String {
    match u.dialog.as_ref().map(|d| &d.kind) {
        Some(DialogKind::Ask(a)) => a.title.clone(),
        _ => String::new(),
    }
}

/// From the last good version's menu to the culprit, with three clicks.
#[test]
fn a_bisect_by_clicks() {
    let (base, _) = repo("bisect");
    let Some(mut l) = open(&base) else { return };
    let was = l.ui.lay.list_body;
    let r = row(&l, "c0");
    let items = l.ui.commit_menu(r);
    choose(&mut l, items, "Find what broke since this version…");
    assert!(title(&l.ui).starts_with("Find what broke between ") && title(&l.ui).ends_with(" and main?"));
    l.ui.key(Key::Enter);
    l.wait("the first version", |u| fresh(u) && u.r.refs.bisect.is_some());
    assert!(l.ui.lay.bisect.h > 0 && l.ui.lay.list_body.y > was.y);
    for _ in 0..4 {
        let s = l.ui.r.refs.bisect.clone().unwrap();
        if s.outcome != Outcome::Open {
            break;
        }
        // The version to test is selected, and marked.
        let v = version(&base);
        assert_eq!(selected(&l.ui), format!("c{v}"));
        assert_eq!(l.ui.bisect_mark(&s.at.unwrap()).unwrap().0, "testing");
        press(&mut l, BHit::Answer(if v >= 6 { Verdict::Bad } else { Verdict::Good }));
        l.wait("the next version", |u| fresh(u) && u.r.refs.bisect.as_ref().is_some_and(|n| n.left < s.left));
    }
    assert_eq!(selected(&l.ui), "c6", "the culprit is selected");
    let s = l.ui.r.refs.bisect.clone().unwrap();
    assert_eq!(l.ui.bisect_mark(&s.bad).unwrap().0, "first bad");
    assert!(l.ui.notice.as_deref().is_some_and(|n| n.starts_with("Found it: ")), "{:?}", l.ui.notice);
    // Everything else steps back.
    let dim: Vec<bool> = (0..COMMITS).map(|r| l.ui.row_dimmed(r)).collect();
    let at = version(&base);
    let want: Vec<bool> = (0..COMMITS).map(|r| ![6, at].contains(&(COMMITS - 1 - r))).collect();
    assert_eq!(dim, want);
    press(&mut l, BHit::End);
    l.wait("the end", |u| fresh(u) && u.r.refs.bisect.is_none());
    assert_eq!(l.ui.r.refs.head_branch.as_deref(), Some("main"));
    assert_eq!((selected(&l.ui).as_str(), version(&base)), ("c9", 9));
    assert_eq!(l.ui.lay.list_body, was, "the strip is gone");
    let _ = std::fs::remove_dir_all(&base);
}

/// Uncommitted changes in the way of the next version are a question, and the
/// answer that was given counts.
#[test]
fn changes_in_the_way_of_the_next_version() {
    let (base, g) = repo("bisect-way");
    let Some(mut l) = open(&base) else { return };
    let r = row(&l, "c0");
    let items = l.ui.commit_menu(r);
    choose(&mut l, items, "Find what broke since");
    l.ui.key(Key::Enter);
    l.wait("the first version", |u| fresh(u) && u.r.refs.bisect.is_some());
    std::fs::write(base.join("a"), "edited\n").unwrap();
    press(&mut l, BHit::Answer(Verdict::Good));
    l.wait("the question", |u| title(u) == "Your changes are in the way");
    l.ui.key(Key::Esc);
    // Seen when the window looks again: the next version waits.
    l.ui.reload_current();
    l.wait("the state", |u| fresh(u) && u.r.refs.bisect.as_ref().is_some_and(|s| s.waits()));
    g.output(&["checkout", "-q", "--", "a"]).unwrap();
    press(&mut l, BHit::Next);
    l.wait("the next version", |u| fresh(u) && u.r.refs.bisect.as_ref().is_some_and(|s| !s.waits()));
    // Ending it early asks.
    press(&mut l, BHit::End);
    assert_eq!(title(&l.ui), "End the bisect?");
    l.ui.key(Key::Enter);
    l.wait("the end", |u| fresh(u) && u.r.refs.bisect.is_none());
    assert_eq!(version(&base), 9);
    let _ = std::fs::remove_dir_all(&base);
}

/// One that a terminal started, with the history of the current branch only:
/// the bad version is still in the list.
#[test]
fn a_bisect_from_a_terminal() {
    let (base, g) = repo("bisect-terminal");
    let Some(mut l) = open(&base) else { return };
    l.ui.toggle_scope();
    l.wait("the scope", fresh);
    g.output(&["bisect", "start", "HEAD", "HEAD~9"]).unwrap();
    l.ui.reload_current();
    l.wait("the bisect", |u| fresh(u) && u.r.refs.bisect.is_some());
    assert_eq!(l.ui.r.commits.len(), COMMITS);
    assert_eq!(selected(&l.ui), format!("c{}", version(&base)));
    let r = row(&l, "c8");
    let items = l.ui.commit_menu(r);
    choose(&mut l, items, "Mark ");
    l.wait("the answer", |u| fresh(u) && u.r.refs.bisect.as_ref().is_some_and(|s| s.left == 1));
    assert_eq!(selected(&l.ui), "c9");
    let _ = std::fs::remove_dir_all(&base);
}
