//! Templates, co-authors, the sign-off and recent messages through the
//! window (FF-35), in real repositories.

use super::changes_view::{CFocus, CHit};
use super::rewrite_tests::{Live, commit, configure, git, scratch};
use super::*;

const W: usize = 1280;
const H: usize = 800;

fn repo(name: &str) -> (PathBuf, Git) {
    let base = scratch(name);
    let g = git(base.clone());
    g.output(&["init", "-q", "-b", "main"]).unwrap();
    configure(&g);
    commit(&g, "first");
    (base, g)
}

/// Opens Local Changes with one new file, `name`, staged.
fn open(base: &Path, g: &Git, name: &str) -> Option<Live> {
    let mut l = Live::open(base)?;
    l.ui.enter_changes();
    stage(&mut l, base, g, name);
    l.wait("who commits", |u| u.r.changes.setup.me.is_some());
    Some(l)
}

fn stage(l: &mut Live, base: &Path, g: &Git, name: &str) {
    std::fs::write(base.join(name), name).unwrap();
    g.output(&["add", name]).unwrap();
    l.ui.reload_changes();
    let staged = |u: &Ui| u.side_rows(ffwd_core::changes::Side::Staged, 0, 9).iter().any(|e| &*e.path == name);
    l.wait("the staged file", |u| u.r.log_done && staged(u));
}

fn target(l: &mut Live, hit: CHit) -> Option<(i32, i32)> {
    let mut px = vec![0u32; W * H];
    l.ui.paint(&mut Canvas::new(&mut px, W, H), true);
    let r = l.ui.r.changes.hits.iter().find(|h| h.1 == hit)?.0;
    Some((r.x + r.w / 2, r.y + r.h / 2))
}

fn click(l: &mut Live, hit: CHit) {
    let (x, y) = target(l, hit).unwrap_or_else(|| panic!("{hit:?} is not on screen"));
    l.ui.click(x, y);
}

/// The description grows with its text, up to a point, and shrinks again.
#[test]
fn the_description_grows() {
    let (base, g) = repo("message-grows");
    let Some(mut l) = open(&base, &g, "a") else { return };
    let height = |l: &mut Live| {
        target(l, CHit::Desc).unwrap();
        l.ui.r.changes.hits.iter().find(|h| h.1 == CHit::Desc).unwrap().0.h
    };
    let small = height(&mut l);
    assert!(small >= 3 * 18, "three lines at least, not {small} px");
    l.ui.r.changes.focus = CFocus::Desc;
    let mut px = vec![0u32; W * H];
    l.ui.paint(&mut Canvas::new(&mut px, W, H), true);
    for i in 0..30 {
        type_in(&mut l, "x");
        l.ui.key(Key::Enter);
        // Only the damage is painted; the lists above have moved, too.
        l.ui.paint(&mut Canvas::new(&mut px, W, H), false);
        let mut full = vec![0u32; W * H];
        l.ui.paint(&mut Canvas::new(&mut full, W, H), true);
        assert!(px.iter().zip(&full).all(|(a, b)| super::tests::same_colour(*a, *b)), "line {i} leaves old pixels");
    }
    let large = height(&mut l);
    assert!(large > small + 100 && large < H as i32 / 2, "{small} to {large} px");
    l.ui.set_message("");
    assert_eq!(height(&mut l), small);
    let _ = std::fs::remove_dir_all(&base);
}

/// Opens the message's options and chooses one.
fn choose(l: &mut Live, label: &str) {
    click(l, CHit::MessageOptions);
    let m = l.ui.menu.as_ref().unwrap();
    let i = m.items.iter().position(|i| i.label == label);
    let i = i.unwrap_or_else(|| panic!("no {label:?} in {:?}", m.items));
    l.ui.menu_activate(i);
}

fn type_in(l: &mut Live, text: &str) {
    for c in text.chars() {
        l.ui.key(Key::Char(c));
    }
}

fn commit_and_wait(l: &mut Live, g: &Git) -> String {
    let n = l.ui.r.commits.len();
    l.ui.key(Key::CtrlEnter);
    l.wait("the commit", |u| u.r.changes.busy.is_none() && u.r.log_done && u.r.commits.len() == n + 1);
    ffwd_core::changes::last_message(g).unwrap()
}

fn picker(l: &Live) -> Vec<&str> {
    l.ui.palette.as_ref().map_or(Vec::new(), |p| p.items.iter().map(|i| i.label.as_str()).collect())
}

#[test]
fn co_authors_and_the_sign_off() {
    let (base, g) = repo("message-people");
    g.output(&["commit", "-q", "--allow-empty", "-m", "x", "--author", "Ada Lovelace <ada@example.org>"]).unwrap();
    let Some(mut l) = open(&base, &g, "a") else { return };
    assert!(target(&mut l, CHit::DropCoAuthor(0)).is_none() && !l.ui.has_message_chips());
    choose(&mut l, "Add a co-author…");
    // The user is no co-author of their own commits.
    assert_eq!(picker(&l), ["Ada Lovelace"]);
    type_in(&mut l, "ada");
    l.ui.key(Key::Enter);
    choose(&mut l, "Add a co-author…");
    assert!(picker(&l).is_empty(), "who is in is not offered again");
    type_in(&mut l, "Bob <bob@example.org>");
    assert_eq!(picker(&l), ["Add Bob <bob@example.org>"]);
    l.ui.key(Key::Enter);
    choose(&mut l, "Sign off commits here");
    assert!(target(&mut l, CHit::DropSignOff).is_some());
    l.ui.r.changes.focus = CFocus::Subject;
    type_in(&mut l, "#7: add a");
    assert_eq!(
        commit_and_wait(&mut l, &g),
        "#7: add a\n\nCo-authored-by: Ada Lovelace <ada@example.org>\nCo-authored-by: Bob <bob@example.org>\n\
Signed-off-by: ffwd test <test@example.invalid>"
    );
    // The next commit starts without them; the sign-off stays on here, and
    // Bob is suggested first although nothing of theirs is in the history.
    assert!(l.ui.r.changes.co_authors.is_empty() && l.ui.signs_off());
    choose(&mut l, "Add a co-author…");
    assert_eq!(picker(&l), ["Bob", "Ada Lovelace"]);
    l.ui.key(Key::Enter);
    // Both chips go away on a click.
    click(&mut l, CHit::DropCoAuthor(0));
    click(&mut l, CHit::DropSignOff);
    assert!(!l.ui.has_message_chips());
    // Nothing of this went into the user's own settings.
    assert!(l.ui.current_repo_settings().is_some_and(|s| s.in_memory()));
    let _ = std::fs::remove_dir_all(&base);
}

#[test]
fn the_template_and_recent_messages() {
    let (base, g) = repo("message-template");
    std::fs::write(base.join("template"), "# Say why\n[TICKET] \n\nWhy:\n").unwrap();
    g.output(&["add", "template"]).unwrap();
    g.output(&["commit", "-q", "-m", "the template"]).unwrap();
    g.output(&["config", "commit.template", "template"]).unwrap();
    let Some(mut l) = open(&base, &g, "a") else { return };
    let fields = |l: &Live| (l.ui.r.changes.subject.text().to_string(), l.ui.r.changes.desc.text());
    let template = ("[TICKET]".to_string(), "Why:".to_string());
    l.wait("the template", |u| !u.r.changes.subject.text().is_empty());
    assert_eq!(fields(&l), template);
    // Not filled in: not a message.
    l.ui.key(Key::CtrlEnter);
    assert_eq!(l.ui.notice.as_deref(), Some("The message is still the template: fill it in first."));
    assert!(l.ui.r.changes.busy.is_none());
    type_in(&mut l, " add a");
    assert_eq!(commit_and_wait(&mut l, &g), "[TICKET] add a\n\nWhy:");
    // It is there again for the next one. Amend brings the last message.
    assert_eq!(fields(&l), template);
    click(&mut l, CHit::Amend);
    l.wait("the last message", |u| u.r.changes.subject.text() == "[TICKET] add a");
    click(&mut l, CHit::Amend);
    // Emptied by the user, it stays empty until asked for.
    l.ui.set_message("");
    l.ui.load_message_setup();
    l.wait("the setup", |u| u.r.changes.setup.template.is_some());
    assert_eq!(fields(&l).0, "");
    choose(&mut l, "Use the commit template");
    assert_eq!(fields(&l), template);
    // The recent message, picked with the mouse's own way in.
    choose(&mut l, "Recent messages… (Ctrl+R: the last one)");
    assert_eq!(picker(&l), ["[TICKET] add a"]);
    l.ui.key(Key::Enter);
    assert_eq!(fields(&l), ("[TICKET] add a".to_string(), "Why:".to_string()));
    let _ = std::fs::remove_dir_all(&base);
}
