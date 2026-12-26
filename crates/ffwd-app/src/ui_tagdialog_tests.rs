//! Creating tags with a message through the window, and reading it again
//! (FF-36), in a real repository.

use super::menu::{DHit, DialogKind};
use super::rewrite_tests::{Live, commit, configure, git, scratch};
use super::tag_dialog::TagField;
use super::*;

const W: usize = 1280;
const H: usize = 800;

fn repo(name: &str) -> (PathBuf, Git) {
    let base = scratch(name);
    let g = git(base.clone());
    g.output(&["init", "-q", "-b", "main"]).unwrap();
    configure(&g);
    g.output(&["config", "tag.gpgSign", "false"]).unwrap();
    commit(&g, "first");
    (base, g)
}

fn fresh(u: &Ui) -> bool {
    u.r.log_done && u.r.refs.key.is_some()
}

fn type_in(l: &mut Live, text: &str) {
    for c in text.chars() {
        l.ui.key(if c == '\n' { Key::Enter } else { Key::Char(c) });
    }
}

fn choose(l: &mut Live, items: Vec<menu::MenuItem>, label: &str) {
    l.ui.open_menu(100, 100, items);
    let m = l.ui.menu.as_ref().unwrap();
    let i = m.items.iter().position(|i| i.label == label);
    let i = i.unwrap_or_else(|| panic!("no {label:?} in {:?}", m.items));
    l.ui.menu_activate(i);
}

fn form(u: &Ui) -> Option<(TagField, bool)> {
    match u.dialog.as_ref().map(|d| &d.kind) {
        Some(DialogKind::Tag(f)) => Some((f.focus, f.sign)),
        _ => None,
    }
}

fn error(l: &Live) -> &str {
    l.ui.dialog.as_ref().and_then(|d| d.error.as_deref()).unwrap_or("")
}

/// Clicks a part of the dialog, as last painted.
fn click(l: &mut Live, hit: DHit) {
    let mut px = vec![0u32; W * H];
    l.ui.paint(&mut Canvas::new(&mut px, W, H), true);
    let r = l.ui.dialog.as_ref().unwrap().hits.iter().find(|h| h.1 == hit).unwrap().0;
    l.ui.click(r.x + r.w / 2, r.y + r.h / 2);
}

#[test]
fn a_tag_with_a_message() {
    let (base, g) = repo("tag-message");
    let Some(mut l) = Live::open(&base) else { return };
    l.wait("the branches", fresh);
    let items = l.ui.commit_menu(0);
    choose(&mut l, items, "Create tag here…");
    assert_eq!(form(&l.ui), Some((TagField::Name, false)));
    // Enter without a name says so; a bad one says why while typing.
    l.ui.key(Key::Enter);
    assert_eq!(error(&l), "Type a name first.");
    type_in(&mut l, "v1..");
    assert!(!error(&l).is_empty());
    l.ui.key(Key::Backspace);
    l.ui.key(Key::Backspace);
    type_in(&mut l, " rc");
    assert_eq!(error(&l), "");
    // Tab goes to the message, where Enter is a new line.
    l.ui.key(Key::Tab);
    type_in(&mut l, "First candidate\n\n#1 and #2 are done");
    assert_eq!(form(&l.ui), Some((TagField::Message, false)));
    l.ui.key(Key::CtrlEnter);
    l.wait("the tag", |u| fresh(u) && u.dialog.is_none() && u.r.side.iter().any(|i| i.key == "t:v1-rc"));
    let text = String::from_utf8(g.output(&["tag", "-l", "--format=%(contents)", "v1-rc"]).unwrap()).unwrap();
    assert_eq!(text.trim_end(), "First candidate\n\n#1 and #2 are done");
    // Its menu shows it again.
    let items = l.ui.ref_menu("t:v1-rc");
    choose(&mut l, items, "Show the message of v1-rc");
    l.wait("the message", |u| u.dialog.is_some());
    match &l.ui.dialog.as_ref().unwrap().kind {
        DialogKind::Ask(a) => {
            assert_eq!((a.title.as_str(), a.choices.len()), ("Tag v1-rc", 0));
            assert!(a.text.starts_with("First candidate\n\n#1 and #2 are done\n\nTagged by ffwd test <"), "{}", a.text);
        }
        _ => panic!("another dialog"),
    }
    // It only tells something: every way out closes it.
    l.ui.key(Key::Tab);
    l.ui.key(Key::Left);
    l.ui.key(Key::Enter);
    assert!(l.ui.dialog.is_none());
    let _ = std::fs::remove_dir_all(&base);
}

/// Git's own setting decides whether signing is on at first; a signed tag
/// needs a message, and without signing a name is enough.
#[test]
fn signing_follows_the_git_setting() {
    let (base, g) = repo("tag-sign");
    g.output(&["config", "tag.gpgSign", "true"]).unwrap();
    let Some(mut l) = Live::open(&base) else { return };
    l.wait("the branches", fresh);
    l.ui.key(Key::CtrlShift('g'));
    l.wait("the setting", |u| form(u) == Some((TagField::Name, true)));
    type_in(&mut l, "v2");
    l.ui.key(Key::Enter);
    assert_eq!((error(&l), form(&l.ui)), ("A signed tag needs a message.", Some((TagField::Message, true))));
    click(&mut l, DHit::Toggle);
    assert_eq!(form(&l.ui), Some((TagField::Sign, false)));
    click(&mut l, DHit::Choice(0));
    l.wait("the tag", |u| fresh(u) && u.dialog.is_none() && u.r.side.iter().any(|i| i.key == "t:v2"));
    assert_eq!(g.output(&["cat-file", "-t", "refs/tags/v2"]).unwrap(), b"commit\n", "a lightweight tag");
    let labels: Vec<String> = l.ui.ref_menu("t:v2").iter().map(|i| i.label.clone()).collect();
    assert!(!labels.iter().any(|t| t.starts_with("Show the message")), "{labels:?}");
    let _ = std::fs::remove_dir_all(&base);
}
