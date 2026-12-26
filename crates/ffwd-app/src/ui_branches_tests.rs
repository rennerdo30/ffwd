//! Many branches and where a push goes, in real repositories, the way a
//! person does it.

use super::menu::{DialogKind, MenuAct, MenuItem};
use super::rewrite_tests::{Live, configure, git, scratch};
use super::*;
use ffwd_core::Git;

fn commit(g: &Git, subject: &str) {
    g.output(&["commit", "-q", "--allow-empty", "-m", subject]).unwrap();
}

fn out(g: &Git, args: &[&str]) -> String {
    String::from_utf8_lossy(&g.output(args).unwrap()).trim().to_string()
}

fn subject(g: &Git, r: &str) -> String {
    out(g, &["log", "-1", "--format=%s", r])
}

/// `mine`, with the remotes `remotes` and `main` pushed to the first one.
fn repo(name: &str, remotes: &[&str]) -> (PathBuf, Git) {
    let base = scratch(name);
    let here = git(base.clone());
    here.output(&["init", "-q", "-b", "main", "mine"]).unwrap();
    let g = git(base.join("mine"));
    configure(&g);
    g.output(&["config", "push.default", "simple"]).unwrap();
    commit(&g, "first");
    for (i, r) in remotes.iter().enumerate() {
        here.output(&["init", "-q", "--bare", "-b", "main", &format!("{r}.git")]).unwrap();
        g.output(&["remote", "add", r, &format!("../{r}.git")]).unwrap();
        if i == 0 {
            g.output(&["push", "-q", "-u", r, "main"]).unwrap();
        }
    }
    (base, g)
}

fn open(g: &Git) -> Option<Live> {
    let mut l = Live::open(&g.root)?;
    fresh(&mut l);
    Some(l)
}

/// Waits until refs and history are read again.
fn fresh(l: &mut Live) {
    l.wait("the refs", |u| u.r.log_done && u.r.refs.key.is_some());
}

/// Chooses the item that starts with `prefix`.
fn choose(l: &mut Live, items: Vec<MenuItem>, prefix: &str) {
    let labels: Vec<String> = items.iter().map(|i| i.label.clone()).collect();
    let k = labels.iter().position(|s| s.starts_with(prefix)).unwrap_or_else(|| panic!("no {prefix} in {labels:?}"));
    l.ui.open_menu(200, 200, items);
    l.ui.menu_activate(k);
}

fn has(items: &[MenuItem], prefix: &str) -> bool {
    items.iter().any(|i| i.label.starts_with(prefix))
}

fn title(u: &Ui) -> String {
    match u.dialog.as_ref().map(|d| &d.kind) {
        Some(DialogKind::Ask(a)) => a.title.clone(),
        _ => String::new(),
    }
}

/// `fix` was created from `origin/main` and tracks it. Push asks where it
/// should go; the answer "to origin/main" holds for the next push.
#[test]
fn a_push_to_another_name_is_a_question_once() {
    let (base, g) = repo("push-where", &["origin"]);
    g.output(&["switch", "-q", "-c", "fix", "--track", "origin/main"]).unwrap();
    commit(&g, "a fix");
    let Some(mut l) = open(&g) else { return };
    l.ui.start_op(Op::Push);
    l.wait("the question", |u| title(u) == "Where should fix go?");
    assert_eq!(subject(&g, "origin/main"), "first", "nothing is pushed yet");
    l.ui.key(Key::Right);
    l.ui.key(Key::Enter);
    l.wait("the push", |u| u.r.op.is_none() && u.notice.as_deref().is_some_and(|n| n.starts_with("Pushed")));
    assert_eq!(subject(&g, "origin/main"), "a fix");
    fresh(&mut l);
    // Not asked again.
    commit(&g, "one more");
    l.ui.start_op(Op::Push);
    l.wait("the second push", |u| u.r.op.is_none());
    assert!(l.ui.dialog.is_none(), "{}", title(&l.ui));
    assert_eq!(subject(&g, "origin/main"), "one more");
    let _ = std::fs::remove_dir_all(&base);
}

/// The other answer: a branch of its own, and tracked from then on.
#[test]
fn a_push_as_a_branch_of_its_own() {
    let (base, g) = repo("push-own", &["origin"]);
    g.output(&["switch", "-q", "-c", "fix", "--track", "origin/main"]).unwrap();
    commit(&g, "a fix");
    let Some(mut l) = open(&g) else { return };
    l.ui.start_op(Op::Push);
    l.wait("the question", |u| title(u) == "Where should fix go?");
    l.ui.key(Key::Enter);
    l.wait("the push", |u| u.r.op.is_none() && u.notice.as_deref().is_some_and(|n| n.starts_with("Pushed")));
    assert_eq!((subject(&g, "origin/fix").as_str(), subject(&g, "origin/main").as_str()), ("a fix", "first"));
    fresh(&mut l);
    let head = l.ui.r.refs.refs.iter().find(|r| r.is_head).unwrap();
    assert_eq!(head.upstream.as_deref(), Some("origin/fix"));
    let _ = std::fs::remove_dir_all(&base);
}

/// Without a remote, Push leads to the dialog that adds one.
#[test]
fn a_push_without_a_remote_offers_to_add_one() {
    let (base, g) = repo("push-nowhere", &[]);
    let Some(mut l) = open(&g) else { return };
    l.ui.start_op(Op::Push);
    assert!(l.ui.r.op.is_none());
    let adds = |u: &Ui| {
        matches!(u.dialog.as_ref().map(|d| &d.kind), Some(DialogKind::Name { act: menu::NameAct::AddRemoteUrl, .. }))
    };
    assert!(adds(&l.ui), "{:?}", l.ui.notice);
    let _ = std::fs::remove_dir_all(&base);
}

/// Another name and all remotes, from the branch's menu.
#[test]
fn a_branch_goes_to_another_name_and_to_every_remote() {
    let (base, g) = repo("push-else", &["origin", "backup"]);
    let Some(mut l) = open(&g) else { return };
    let items = l.ui.ref_menu("b:main");
    choose(&mut l, items, "Push main to another name");
    match l.ui.dialog.as_mut().map(|d| &mut d.kind) {
        Some(DialogKind::Name { field, checkout, .. }) => {
            assert_eq!((field.text(), *checkout), ("origin/main", false), "it tracks something already");
            *field = TextField::new("nowhere/main");
        }
        _ => panic!("no dialog"),
    }
    l.ui.key(Key::Enter);
    let error = l.ui.dialog.as_ref().and_then(|d| d.error.clone());
    assert_eq!(error.as_deref(), Some("Start with the remote, such as origin/main."));
    if let Some(DialogKind::Name { field, .. }) = l.ui.dialog.as_mut().map(|d| &mut d.kind) {
        *field = TextField::new("backup/review/main");
    }
    l.ui.key(Key::Enter);
    l.wait("the push", |u| u.dialog.is_none());
    assert_eq!(l.ui.notice.as_deref(), Some("Pushed main to backup/review/main"));
    assert_eq!(subject(&g, "backup/review/main"), "first");
    fresh(&mut l);
    commit(&g, "second");
    let items = l.ui.ref_menu("b:main");
    choose(&mut l, items, "Push main to all remotes");
    l.wait("both pushes", |u| u.notice.as_deref() == Some("Pushed main to origin, backup"));
    assert_eq!((subject(&g, "origin/main"), subject(&g, "backup/main")), ("second".into(), "second".into()));
    assert_eq!(out(&g, &["rev-parse", "--abbrev-ref", "main@{u}"]), "origin/main", "it tracks what it did");
    let _ = std::fs::remove_dir_all(&base);
}

/// Branches behind their upstream follow it from the menu, without being
/// checked out. One that is checked out is not offered.
#[test]
fn branches_follow_their_upstream_from_the_menu() {
    let (base, g) = repo("follow", &["origin"]);
    for b in ["one", "two", "three"] {
        g.output(&["switch", "-q", "-c", b, "main"]).unwrap();
        commit(&g, &format!("news of {b}"));
        g.output(&["push", "-q", "-u", "origin", b]).unwrap();
        g.output(&["reset", "-q", "--soft", "HEAD~1"]).unwrap();
    }
    let Some(mut l) = open(&g) else { return };
    assert!(!has(&l.ui.ref_menu("b:three"), "Fast-forward"), "checked out");
    assert!(!has(&l.ui.ref_menu("b:main"), "Fast-forward"), "up to date");
    let items = l.ui.ref_menu("b:one");
    choose(&mut l, items, "Fast-forward one to origin/one");
    l.wait("one", |u| u.notice.as_deref().is_some_and(|n| n.starts_with("Moved one by 1 commit to origin/one")));
    fresh(&mut l);
    let items = l.ui.ref_menu("h:branches");
    choose(&mut l, items, "Fast-forward 1 branch to the upstream");
    l.wait("two", |u| u.notice.as_deref().is_some_and(|n| n.starts_with("Moved two")));
    assert_eq!((subject(&g, "one"), subject(&g, "two")), ("news of one".into(), "news of two".into()));
    assert_eq!(subject(&g, "three"), "first");
    fresh(&mut l);
    assert!(!has(&l.ui.ref_menu("h:branches"), "Fast-forward"));
    let _ = std::fs::remove_dir_all(&base);
}

/// Stale branches are picked, the notice says why, and its button asks
/// before they go.
#[test]
fn stale_branches_are_picked_and_deleted() {
    let (base, g) = repo("stale", &["origin"]);
    for b in ["done", "gone", "open"] {
        g.output(&["switch", "-q", "-c", b, "main"]).unwrap();
        commit(&g, &format!("work on {b}"));
    }
    g.output(&["push", "-q", "-u", "origin", "gone"]).unwrap();
    g.output(&["push", "-q", "origin", "--delete", "gone"]).unwrap();
    g.output(&["switch", "-q", "main"]).unwrap();
    g.output(&["merge", "-q", "--no-ff", "-m", "merge done", "done"]).unwrap();
    g.output(&["switch", "-q", "open"]).unwrap();
    let Some(mut l) = open(&g) else { return };
    let items = l.ui.ref_menu("h:branches");
    choose(&mut l, items, "Select stale branches");
    l.wait("the pick", |u| u.notice_act == Some(NoticeAct::DeletePicked));
    assert_eq!(l.ui.notice.as_deref(), Some("Selected 2 branches: 1 merged into main, 1 deleted on the remote"));
    let picked: Vec<&str> = l.ui.r.side_multi.iter().map(String::as_str).collect();
    assert_eq!(picked, ["b:done", "b:gone"]);
    let mut px = vec![0u32; 1280 * 800];
    l.ui.paint(&mut Canvas::new(&mut px, 1280, 800), true);
    let b = l.ui.notice_btn;
    l.ui.click(b.x + b.w / 2, b.y + b.h / 2);
    assert_eq!(title(&l.ui), "Delete 2 branches?");
    l.ui.key(Key::Enter);
    // The squashed one has commits nowhere else: it takes the other button.
    l.wait("the deletion", |u| u.dialog.is_none());
    let n = l.ui.notice.clone().unwrap_or_default();
    assert!(n.starts_with("Deleted 1 branch. Kept gone: commits on no other branch."), "{n}");
    fresh(&mut l);
    let left = out(&g, &["for-each-ref", "--format=%(refname:short)", "refs/heads"]);
    assert_eq!(left, "gone\nmain\nopen");
    // Nothing merged and nothing gone any more.
    g.output(&["branch", "-D", "gone"]).unwrap();
    let act = l.ui.ref_menu("h:branches").into_iter().find_map(|i| match i.act {
        Some(a @ MenuAct::PickStale) => Some(a),
        _ => None,
    });
    assert!(act.is_some());
    l.ui.find_stale();
    l.wait("no stale ones", |u| u.notice.as_deref().is_some_and(|n| n.starts_with("No stale branches")));
    let _ = std::fs::remove_dir_all(&base);
}
