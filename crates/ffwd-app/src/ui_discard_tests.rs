//! Discarding parts of a file end to end, in a real repository (FF-35), and
//! taking it back without ever writing over newer work (FF-74).

use super::rewrite_tests::{Live, commit, configure, git, scratch};
use super::*;
use changes_view::CHit;

const W: usize = 1280;
const H: usize = 800;

fn click(l: &mut Live, hit: CHit) {
    let mut px = vec![0u32; W * H];
    l.ui.paint(&mut Canvas::new(&mut px, W, H), true);
    let r = l.ui.r.changes.hits.iter().find(|h| h.1 == hit).map(|h| h.0);
    let r = r.unwrap_or_else(|| panic!("{hit:?} is not on screen"));
    l.ui.click(r.x + r.w / 2, r.y + r.h / 2);
}

fn click_notice(l: &mut Live) {
    let mut px = vec![0u32; W * H];
    l.ui.paint(&mut Canvas::new(&mut px, W, H), true);
    let b = l.ui.notice_btn;
    assert!(!b.is_empty(), "the notice has a button: {:?}", l.ui.notice);
    l.ui.click(b.x + b.w / 2, b.y + b.h / 2);
}

fn notice(l: &Live) -> &str {
    l.ui.notice.as_deref().unwrap_or("")
}

/// Waits until the shown diff has `n` hunks and nothing runs.
fn hunks(l: &mut Live, n: usize) {
    l.wait("the diff", |u| {
        let c = &u.r.changes;
        let count = |d: &FileDiff| d.lines.iter().filter(|l| l.kind == LineKind::Hunk).count();
        c.busy.is_none() && c.diff.as_deref().is_some_and(|d| count(d) == n)
    });
}

#[test]
fn discard_a_hunk_then_a_line_and_undo() {
    let base = scratch("discard-parts");
    let g = git(base.clone());
    g.output(&["init", "-q", "-b", "main"]).unwrap();
    configure(&g);
    let old: Vec<String> = (1..=30).map(|i| format!("line {i}")).collect();
    std::fs::write(base.join("f.txt"), old.join("\n") + "\n").unwrap();
    commit(&g, "other");
    let mut now = old.clone();
    now[1] = "LINE 2".into();
    now[27] = "LINE 28".into();
    let all = now.join("\n") + "\n";
    std::fs::write(base.join("f.txt"), &all).unwrap();
    let file = || std::fs::read_to_string(base.join("f.txt")).unwrap();

    let Some(mut l) = Live::open(&base) else { return };
    l.ui.enter_changes();
    hunks(&mut l, 2);
    // The bin of the second hunk only asks, and names what goes.
    click(&mut l, CHit::DiscardHunk(1));
    assert_eq!(notice(&l), "Discard this hunk of f.txt? 1 new line goes, 1 old line comes back.");
    assert_eq!(file(), all);
    click_notice(&mut l);
    hunks(&mut l, 1);
    let one = all.replace("LINE 28", "line 28");
    assert_eq!(file(), one, "only the second hunk");
    assert_eq!(l.ui.notice_act, Some(NoticeAct::Undo));

    // Somebody edits the file meanwhile: undo refuses, and still works once
    // the file is as the discard left it.
    let newer = one.clone() + "newer\n";
    std::fs::write(base.join("f.txt"), &newer).unwrap();
    click_notice(&mut l);
    l.wait("the refusal", |u| u.notice.as_deref().is_some_and(|n| n.contains("f.txt has changed since")));
    assert_eq!(file(), newer);
    std::fs::write(base.join("f.txt"), &one).unwrap();
    l.wait("the end of it", |u| u.r.changes.busy.is_none());
    l.ui.key(Key::Ctrl('z'));
    l.wait("the undo", |u| u.notice.as_deref().is_some_and(|n| n.starts_with("Restored")));
    assert_eq!(file(), all);
    hunks(&mut l, 2);

    // Pick only the new line of the first hunk; Delete twice discards it.
    let at = l.ui.r.changes.diff.as_ref().unwrap().lines.iter().position(|x| &*x.text == "LINE 2").unwrap();
    l.ui.r.changes.focus = changes_view::CFocus::Diff;
    l.ui.r.changes.line = at;
    l.ui.key(Key::Char(' '));
    l.ui.key(Key::Delete);
    assert_eq!(notice(&l), "Discard the picked lines of f.txt? 1 new line goes.");
    assert_eq!(file(), all);
    l.ui.key(Key::Delete);
    l.wait("the discard", |u| u.notice.as_deref().is_some_and(|n| n.starts_with("Discarded 1 line of f.txt")));
    assert_eq!(file(), all.replace("LINE 2\n", ""));
    let _ = std::fs::remove_dir_all(&base);
}

/// The menu on a hunk's header offers both, and nothing is discarded from
/// the staged side or while whitespace is hidden.
#[test]
fn the_hunk_menu_follows_the_side() {
    let base = scratch("discard-menu");
    let g = git(base.clone());
    g.output(&["init", "-q", "-b", "main"]).unwrap();
    configure(&g);
    std::fs::write(base.join("f.txt"), "a\n").unwrap();
    commit(&g, "other");
    std::fs::write(base.join("f.txt"), "b\n").unwrap();
    let Some(mut l) = Live::open(&base) else { return };
    l.ui.enter_changes();
    hunks(&mut l, 1);
    let labels = |l: &mut Live| -> Vec<String> {
        let r = l.ui.changes_layout().diff;
        l.ui.right_click(r.x + 200, r.y + l.ui.px(40.0));
        let v = l.ui.menu.take().map(|m| m.items.into_iter().map(|i| i.label).collect());
        v.unwrap_or_default()
    };
    assert_eq!(labels(&mut l), ["Stage this hunk", "Discard this hunk…"]);
    click(&mut l, CHit::Hunk(0));
    l.wait("the staging", |u| {
        u.r.changes.busy.is_none() && u.side_len(ffwd_core::changes::Side::Staged) == 1 && u.r.changes.diff.is_some()
    });
    assert_eq!(l.ui.r.changes.side, ffwd_core::changes::Side::Staged);
    hunks(&mut l, 1);
    assert_eq!(labels(&mut l), ["Unstage this hunk"]);
    let _ = std::fs::remove_dir_all(&base);
}
