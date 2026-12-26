//! Damage-only painting (AGENTS.md performance rule 5) for worker messages:
//! whatever a message changes on screen, it must also mark for repaint.
//! Each case paints a demo screen, applies one message, paints only the
//! damage, and compares the result with a fresh full paint.

use super::*;
use crate::demo;
use ffwd_core::changes::{Entry, WorkStatus};
use ffwd_core::hosting::{Ci, PullRequest};

const W: usize = 1280;
const H: usize = 800;

type Apply = fn(&mut Ui);

fn oid(n: u8) -> Oid {
    Oid::from_hex(format!("{n:02x}").repeat(20).as_bytes()).unwrap_or_default()
}

fn commit(n: u8, parent: u8) -> Commit {
    Commit {
        id: oid(n),
        parents: vec![oid(parent)],
        author: "Robin Example".into(),
        email: "robin@example.invalid".into(),
        time: 1_795_000_000,
        subject: "feat: arrives while the window is open".into(),
        has_body: false,
    }
}

fn entry(path: &str, staged: u8, unstaged: u8) -> Entry {
    Entry { path: path.into(), old_path: None, staged, unstaged, conflicted: false }
}

fn activity(ok: bool) -> Box<ActivityEntry> {
    Box::new(ActivityEntry {
        at: 1_795_000_000,
        repo: "ffwd".into(),
        title: "Push".into(),
        ok,
        summary: "a result".into(),
        ms: 12,
        ran: Vec::new(),
    })
}

/// A running bisect that has `at` checked out.
fn bisect(at: Oid, skipped: &[Oid]) -> ffwd_core::bisect::State {
    ffwd_core::bisect::State {
        bad: oid(2),
        good: vec![oid(9)],
        skipped: skipped.to_vec(),
        at: Some(at),
        suspects: (2..8).map(oid).collect(),
        left: 6,
        tests: 3,
        start: "main".into(),
        outcome: ffwd_core::bisect::Outcome::Open,
    }
}

/// One of everything a worker can report about the open repository.
fn messages() -> Vec<(&'static str, Apply)> {
    vec![
        ("a history batch, more to come", |u| {
            u.on_tab_msg(1, Msg::Log { batch: vec![commit(0xa1, 0xa2)], done: false, elapsed_ms: 9.0 })
        }),
        ("the last history batch", |u| {
            u.on_tab_msg(1, Msg::Log { batch: vec![commit(0xb1, 0xb2)], done: true, elapsed_ms: 12.0 })
        }),
        ("status: clean", |u| u.on_tab_msg(1, Msg::Status(StatusSummary::default()))),
        ("status: conflicts", |u| {
            u.on_tab_msg(1, Msg::Status(StatusSummary { staged: 1, unstaged: 44, untracked: 0, conflicted: 3 }))
        }),
        ("refs: detached, no branches", |u| {
            u.on_tab_msg(1, Msg::Refs(Ok(Refs { head: Some(oid(1)), ..Refs::default() })))
        }),
        ("a bisect starts", |u| {
            let refs = Refs { head: Some(oid(1)), bisect: Some(Box::new(bisect(oid(1), &[]))), ..Refs::default() };
            u.on_tab_msg(1, Msg::Refs(Ok(refs)))
        }),
        ("the bisect goes on", |u| {
            let refs =
                Refs { head: Some(oid(3)), bisect: Some(Box::new(bisect(oid(3), &[oid(1)]))), ..Refs::default() };
            u.on_tab_msg(1, Msg::Refs(Ok(refs)))
        }),
        ("the bisect ends", |u| u.on_tab_msg(1, Msg::Refs(Ok(Refs { head: Some(oid(1)), ..Refs::default() })))),
        ("a merge stopped", |u| u.on_tab_msg(1, Msg::InProgress(Some("merge"), None))),
        ("the merge is over", |u| u.on_tab_msg(1, Msg::InProgress(None, None))),
        ("changes in the way", |u| {
            let way = ffwd_core::autostash::InTheWay { files: vec!["a.txt".into()], untracked: vec!["b.txt".into()] };
            u.on_tab_msg(1, Msg::InTheWay(Box::new(crate::work::RefOp::Checkout("topic".into())), way));
        }),
        ("closing the question", |u| u.key(Key::Esc)),
        ("a stopped merge with changes waiting", |u| {
            u.on_tab_msg(1, Msg::StashWaits("0".into()));
            u.on_tab_msg(1, Msg::InProgress(Some("merge"), None));
        }),
        ("the end of it", |u| u.on_tab_msg(1, Msg::InProgress(None, None))),
        ("commits to push and pull", |u| u.on_tab_msg(1, Msg::SyncMarks(vec![oid(1)], vec![oid(2)]))),
        ("no CI runs", |u| u.on_tab_msg(1, Msg::CiRuns(vec![(oid(1).to_string(), Ci::Failed, String::new())]))),
        ("other pull requests", |u| {
            u.on_tab_msg(
                1,
                Msg::PullRequests(Ok(vec![PullRequest {
                    number: 7,
                    title: "One".into(),
                    head: "one".into(),
                    author: "robin".into(),
                    draft: false,
                    url: "https://example.invalid/7".into(),
                }])),
            )
        }),
        ("an operation failed", |u| u.on_tab_msg(1, Msg::Activity(activity(false)))),
        ("an operation worked", |u| u.on_tab_msg(1, Msg::Activity(activity(true)))),
        ("the working tree changed", |u| {
            u.on_tab_msg(
                1,
                Msg::Changes(Ok(WorkStatus {
                    entries: vec![entry("a.txt", b'.', b'M'), entry("b.txt", b'A', b'.')],
                    truncated: false,
                })),
            )
        }),
        ("the working tree is unreadable", |u| u.on_tab_msg(1, Msg::Changes(Err("no".into())))),
        ("a reflog", |u| u.on_tab_msg(1, Msg::Reflog(Ok(Vec::new())))),
        ("a notice", |u| u.on_tab_msg(1, Msg::Notice("Something happened".into()))),
        ("a worker panicked", |u| u.on_tab_msg(1, Msg::WorkerPanic("test".into()))),
        ("details of a commit failed", |u| {
            let seq = u.r.seq;
            u.on_tab_msg(1, Msg::Details { seq, result: Err("no".into()) })
        }),
    ]
}

pub(super) fn demo_ui(style: &str) -> Option<Ui> {
    let mut te = TextEngine::new();
    let f = load_fonts(&mut te)?;
    let sinks: SinkFactory = Arc::new(|_| Arc::new(|_| {}));
    let empty = crate::settings::Settings::parse("");
    let mut ui = Ui::new(te, f, empty.clone(), empty, Some((1, PathBuf::from("/demo/ffwd"))), sinks, W, H, 1.0);
    demo::populate(&mut ui);
    ui.set_side_style(style);
    Some(ui)
}

/// Everything the pointer can hit, as text.
fn targets(ui: &Ui) -> String {
    let c = &ui.r.changes;
    let rebase = match &ui.r.rebase {
        Some(rebase_view::RebaseState::Ready(p)) => format!("{:?}", p.hits),
        _ => String::new(),
    };
    [
        format!("top {:?}", ui.top_buttons),
        format!("changes {:?} {:?}", c.hits, c.strip),
        format!("files {:?}", ui.r.files.hits),
        format!("activity {:?}", ui.activity.hits),
        format!("reflog {:?}", ui.r.reflog.hits),
        format!("rebase {rebase}"),
        format!("agents {:?}", ui.agent_view.as_ref().map(|v| &v.hits)),
        format!("settings {:?}", ui.settings_view.as_ref().map(|v| &v.hits)),
        format!("diff bar {:?} {:?}", ui.diff_bar_hits, ui.diff_strip),
        format!("list head {:?} {:?} {:?}", ui.scope_rect, ui.head_find_rect, ui.compare_btns),
        format!("bisect {:?}", ui.bisect_hits),
        format!("status bar {:?}", ui.notice_btn),
    ]
    .join("\n")
}

/// Paints the damage, then everything: what the damage missed, as the box
/// of differing pixels or the click targets that moved.
fn stale(ui: &mut Ui, screen: &mut [u32]) -> Option<String> {
    ui.paint(&mut Canvas::new(screen, W, H), false);
    let hits = targets(ui);
    let mut fresh = vec![0u32; W * H];
    ui.paint(&mut Canvas::new(&mut fresh, W, H), true);
    let (mut x0, mut y0, mut x1, mut y1) = (W, H, 0, 0);
    for (i, (a, b)) in screen.iter().zip(&fresh).enumerate() {
        if !super::tests::same_colour(*a, *b) {
            let (x, y) = (i % W, i / W);
            (x0, y0, x1, y1) = (x0.min(x), y0.min(y), x1.max(x), y1.max(y));
        }
    }
    if x1 >= x0 && y1 >= y0 {
        return Some(format!("stale pixels in x {x0}..={x1}, y {y0}..={y1}"));
    }
    let want = targets(ui);
    let moved = hits.lines().zip(want.lines()).find(|(a, b)| a != b);
    moved.map(|(a, b)| format!("wrong click targets:\n    {a}\n  instead of\n    {b}"))
}

/// One window per screen; the messages arrive one after the other, as they
/// do while it is open.
fn check(style: &str, screens: &[&str], bad: &mut Vec<String>) {
    for screen in screens {
        let Some(mut ui) = demo_ui(style) else { return };
        if demo::apply_screen(&mut ui, screen) != Ok(false) {
            continue;
        }
        let mut px = vec![0u32; W * H];
        for (what, apply) in messages() {
            ui.paint(&mut Canvas::new(&mut px, W, H), true);
            apply(&mut ui);
            if let Some(r) = stale(&mut ui, &mut px) {
                bad.push(format!("{style} sidebar, {screen}: '{what}' leaves {r}"));
            }
        }
    }
}

fn assert_none(bad: Vec<String>) {
    assert!(bad.is_empty(), "{} stale repaints:\n{}", bad.len(), bad.join("\n"));
}

/// The screens in thirds, so the tests run side by side.
fn third(k: usize) -> Vec<&'static str> {
    demo::SCREENS.iter().copied().skip(k).step_by(3).collect()
}

fn check_messages(k: usize) {
    let mut bad = Vec::new();
    check("list", &third(k), &mut bad);
    assert_none(bad);
}

#[test]
fn messages_repaint_what_they_change_1() {
    check_messages(0);
}

#[test]
fn messages_repaint_what_they_change_2() {
    check_messages(1);
}

#[test]
fn messages_repaint_what_they_change_3() {
    check_messages(2);
}

#[test]
fn messages_repaint_what_they_change_in_every_sidebar_style() {
    let mut bad = Vec::new();
    for style in ["rail", "tabs", "bar"] {
        check(style, &["history", "changes"], &mut bad);
    }
    assert_none(bad);
}

/// Input that only moves around (no clicks: those may start programs).
/// The screen is never repainted in full between steps, so a stale pixel
/// left by any step shows up.
fn check_inputs(k: usize) {
    const STEP_X: usize = 83;
    const STEP_Y: usize = 37;
    let mut bad = Vec::new();
    for screen in third(k) {
        let Some(mut ui) = demo_ui("list") else { return };
        if demo::apply_screen(&mut ui, screen) != Ok(false) {
            continue;
        }
        let mut px = vec![0u32; W * H];
        ui.paint(&mut Canvas::new(&mut px, W, H), true);
        let mut step = |ui: &mut Ui, what: String| {
            if let Some(r) = stale(ui, &mut px) {
                bad.push(format!("{screen}: {what} leaves {r}"));
                // Start the next step from a clean screen.
                ui.paint(&mut Canvas::new(&mut px, W, H), true);
            }
        };
        let keys = [
            Key::Down,
            Key::Down,
            Key::Up,
            Key::Tab,
            Key::Down,
            Key::Right,
            Key::Left,
            Key::Tab,
            Key::PageDown,
            Key::End,
            Key::Home,
            Key::Tab,
            Key::Down,
            Key::PageUp,
            Key::BackTab,
            Key::Up,
            Key::BackTab,
        ];
        for (i, key) in keys.into_iter().enumerate() {
            ui.key(key);
            step(&mut ui, format!("key {i} {key:?}"));
        }
        for y in (5..H).step_by(STEP_Y) {
            for x in (3..W).step_by(STEP_X) {
                ui.pointer(x as i32, y as i32);
                // Many points in one row share a check: hovering leaves a
                // trail only when it is not repainted.
                if x + STEP_X >= W || (x / STEP_X) % 4 == 3 {
                    step(&mut ui, format!("hover near {x},{y}"));
                }
            }
        }
        for (x, y) in [(100, 300), (600, 200), (600, 600), (1100, 600), (300, 600)] {
            for lines in [3.0, -3.0, 40.0, -40.0] {
                ui.wheel(x, y, lines);
                step(&mut ui, format!("wheel {lines} at {x},{y}"));
            }
            ui.right_click(x, y);
            step(&mut ui, format!("right click at {x},{y}"));
            if ui.menu.is_some() {
                ui.key(Key::Down);
                step(&mut ui, format!("Down in the menu at {x},{y}"));
                ui.key(Key::Esc);
                step(&mut ui, format!("closing the menu at {x},{y}"));
            }
        }
        ui.pointer_left();
        step(&mut ui, "the pointer leaving".into());
    }
    assert_none(bad);
}

#[test]
fn inputs_repaint_what_they_change_1() {
    check_inputs(0);
}

#[test]
fn inputs_repaint_what_they_change_2() {
    check_inputs(1);
}

#[test]
fn inputs_repaint_what_they_change_3() {
    check_inputs(2);
}

/// Reading the repository again: nothing changes at first, then the new
/// history takes the old one's place, wherever the list was (FF-76).
#[test]
fn a_reload_repaints_what_it_changes() {
    let mut bad = Vec::new();
    for (screen, top) in [("history", 0), ("history", 3), ("changes", 0), ("reflog", 0), ("palette", 0), ("rebase", 0)]
    {
        let Some(mut ui) = demo_ui("list") else { return };
        assert_eq!(demo::apply_screen(&mut ui, screen), Ok(false));
        ui.r.top = top;
        let mut px = vec![0u32; W * H];
        ui.paint(&mut Canvas::new(&mut px, W, H), true);
        let row = ui.row_rect(5).unwrap_or_default();
        ui.pointer(row.x + 200, row.y + 5);
        ui.paint(&mut Canvas::new(&mut px, W, H), false);
        let mut step = |ui: &mut Ui, what: &str| {
            if let Some(r) = stale(ui, &mut px) {
                bad.push(format!("{screen} from row {top}: {what} leaves {r}"));
            }
        };
        let old = ui.r.commits.clone();
        let newest = Commit { parents: vec![old[0].id], ..commit(0xc1, 0xc2) };
        ui.reload_current();
        assert_eq!(ui.r.commits.len(), old.len(), "the old history stays");
        step(&mut ui, "the reload");
        let id = ui.tabs[ui.cur_tab].id;
        let batch = std::iter::once(newest).chain(old[..2].iter().cloned()).collect();
        ui.on_tab_msg(id, Msg::Log { batch, done: false, elapsed_ms: 1.0 });
        step(&mut ui, "a part of the new history");
        ui.on_tab_msg(id, Msg::Log { batch: old[2..].to_vec(), done: true, elapsed_ms: 2.0 });
        assert_eq!(ui.r.commits.len(), old.len() + 1);
        step(&mut ui, "all of the new history");
    }
    assert_none(bad);
}

/// Picking several commits repaints the rows, the list's header and the
/// details, also when the list scrolls with them.
#[test]
fn picking_commits_repaints_what_it_changes() {
    let mut bad = Vec::new();
    let Some(mut ui) = demo_ui("list") else { return };
    let mut px = vec![0u32; W * H];
    ui.paint(&mut Canvas::new(&mut px, W, H), true);
    let mut step = |ui: &mut Ui, what: String| {
        if let Some(r) = stale(ui, &mut px) {
            bad.push(format!("{what} leaves {r}"));
        }
    };
    let clicks = [(1, false, false), (3, true, false), (5, true, false), (3, true, false), (8, false, true)];
    for (row, ctrl, shift) in clicks.into_iter().chain([(2, false, true), (4, false, false)]) {
        let r = ui.row_rect(row).unwrap();
        ui.click_mods = (ctrl, shift);
        ui.click(r.x + r.w / 2, r.y + r.h / 2);
        step(&mut ui, format!("click on {row}, ctrl {ctrl}, shift {shift}"));
    }
    let down = std::iter::repeat_n(Key::ShiftDown, 12);
    for key in down.chain([Key::ShiftUp, Key::Esc, Key::ShiftUp, Key::Up]) {
        ui.key(key);
        step(&mut ui, format!("{key:?}"));
    }
    ui.wheel(600, 200, 2.0);
    ui.key(Key::ShiftDown);
    ui.wheel(600, 200, -1.0);
    step(&mut ui, "scrolling with commits picked".into());
    assert!(!ui.r.multi.is_empty());
    let r = ui.row_rect(ui.r.sel).unwrap_or_default();
    ui.right_click(r.x + 200, r.y + 5);
    step(&mut ui, "the menu".into());
    ui.key(Key::Esc);
    step(&mut ui, "closing the menu".into());
    assert_none(bad);
}

/// The menu of a commit in the rebase plan selects that commit, too.
#[test]
fn the_menu_of_the_rebase_plan_repaints() {
    use super::rebase_view::{RHit, RebaseState};
    let Some(mut ui) = demo_ui("list") else { return };
    assert_eq!(demo::apply_screen(&mut ui, "rebase"), Ok(false));
    let mut px = vec![0u32; W * H];
    ui.paint(&mut Canvas::new(&mut px, W, H), true);
    let mut bad = Vec::new();
    for (row, right) in [(2, false), (0, true), (3, false), (1, true)] {
        let Some(RebaseState::Ready(p)) = &ui.r.rebase else { panic!("no plan") };
        let r = p.hits.iter().find(|h| h.1 == RHit::Action(row)).unwrap().0;
        let (x, y) = (r.x + r.w / 2, r.y + r.h / 2);
        if right {
            ui.right_click(x, y)
        } else {
            ui.click(x, y)
        }
        assert!(ui.menu.is_some(), "row {row}");
        if let Some(s) = stale(&mut ui, &mut px) {
            bad.push(format!("the menu of row {row} (right: {right}) leaves {s}"));
        }
        ui.key(Key::Esc);
        if let Some(s) = stale(&mut ui, &mut px) {
            bad.push(format!("closing the menu of row {row} leaves {s}"));
        }
    }
    assert_none(bad);
}

/// Picking several files repaints the lists, their headers and the diff.
#[test]
fn picking_files_repaints_what_it_changes() {
    use changes_view::CHit;
    use ffwd_core::changes::Side;
    let mut bad = Vec::new();
    let Some(mut ui) = demo_ui("list") else { return };
    assert_eq!(demo::apply_screen(&mut ui, "changes"), Ok(false));
    let mut px = vec![0u32; W * H];
    ui.paint(&mut Canvas::new(&mut px, W, H), true);
    let mut step = |ui: &mut Ui, what: String| {
        if let Some(r) = stale(ui, &mut px) {
            bad.push(format!("{what} leaves {r}"));
        }
    };
    let row = |ui: &Ui, side: Side, i: usize| {
        let r = ui.r.changes.hits.iter().find(|h| h.1 == CHit::Row(side, i)).unwrap().0;
        (r.x + r.w / 2, r.y + r.h / 2)
    };
    let clicks = [(0, false, false), (1, true, false), (2, true, false), (1, true, false), (0, false, true)];
    for (i, ctrl, shift) in clicks.into_iter().chain([(2, false, true), (1, false, false)]) {
        let (x, y) = row(&ui, Side::Unstaged, i);
        ui.click_mods = (ctrl, shift);
        ui.click(x, y);
        step(&mut ui, format!("click on {i}, ctrl {ctrl}, shift {shift}"));
    }
    let keys = [Key::ShiftDown, Key::ShiftUp, Key::Ctrl('a'), Key::Esc, Key::Ctrl('a'), Key::Down, Key::Ctrl('a')];
    for key in keys {
        ui.key(key);
        step(&mut ui, format!("{key:?}"));
    }
    ui.r.git = Some(Git { root: PathBuf::from("/demo/ffwd") });
    let (x, y) = row(&ui, ui.r.changes.side, 0);
    ui.right_click(x, y);
    step(&mut ui, "the menu".into());
    assert!(ui.menu.is_some());
    ui.key(Key::Esc);
    step(&mut ui, "closing the menu".into());
    assert!(!ui.r.changes.multi.is_empty(), "Esc in the menu keeps the selection");
    assert_none(bad);
}

/// Hovering a hunk's button repaints only that button. The click that
/// follows must still act on the hunk it points at, unified and side by side.
#[test]
fn a_hunk_button_keeps_its_hunk_after_hovering() {
    use changes_view::CHit;
    for split in [false, true] {
        let Some(mut ui) = demo_ui("list") else { return };
        assert_eq!(demo::apply_screen(&mut ui, "changes"), Ok(false));
        ui.diff_split = split;
        let mut px = vec![0u32; W * H];
        ui.paint(&mut Canvas::new(&mut px, W, H), true);
        let hunks = |ui: &Ui| -> Vec<(Rect, usize)> {
            let hit = |h: &(Rect, CHit)| if let CHit::Hunk(n) = h.1 { Some((h.0, n)) } else { None };
            ui.r.changes.hits.iter().filter_map(hit).collect()
        };
        let before = hunks(&ui);
        assert_eq!(before.iter().map(|h| h.1).collect::<Vec<_>>(), [0, 1], "both hunks have a button");
        for &(r, n) in before.iter().rev() {
            ui.pointer(r.x + r.w / 2, r.y + r.h / 2);
            ui.paint(&mut Canvas::new(&mut px, W, H), false);
            let i = ui.change_hit_at(r.x + r.w / 2, r.y + r.h / 2).map(|i| ui.r.changes.hits[i].1);
            assert_eq!(i, Some(CHit::Hunk(n)), "split {split}: the button of hunk {n}");
            assert_eq!(hunks(&ui), before, "split {split}: hovering hunk {n} moved the click targets");
        }
    }
}

/// A right click or a key in a view must not act on the history it covers:
/// no commit menu, no moved selection, no hidden search bar.
#[test]
fn a_covered_history_gets_no_input() {
    for screen in ["files", "activity", "reflog", "rebase"] {
        let Some(mut ui) = demo_ui("list") else { return };
        assert_eq!(demo::apply_screen(&mut ui, screen), Ok(false));
        let mut px = vec![0u32; W * H];
        ui.paint(&mut Canvas::new(&mut px, W, H), true);
        // An empty part of the view, over the hidden commit list.
        let b = ui.lay.list_body;
        ui.right_click(b.right() - 30, b.bottom() - 6);
        let menu = ui.menu.as_ref().map(|m| m.items.iter().map(|i| i.label.clone()).collect::<Vec<_>>());
        let commit_menu = menu.unwrap_or_default().iter().any(|l| l.contains("Copy SHA") && screen != "reflog");
        assert!(!commit_menu, "{screen}: a right click opened the menu of a hidden commit");
        if ui.menu.is_some() {
            ui.key(Key::Esc);
        }
        let sel = ui.r.sel;
        for k in [Key::End, Key::PageDown, Key::Char(' ')] {
            ui.key(k);
        }
        assert_eq!(ui.r.sel, sel, "{screen}: a key moved the hidden history's selection");
        assert!(!ui.diff_max, "{screen}: Space enlarged the hidden commit");
        ui.key(Key::Ctrl('f'));
        assert!(ui.r.search.is_none(), "{screen}: Ctrl+F opened a hidden search bar");
    }
}

/// A question's text ends above its buttons, however long it is and however
/// narrow the window, and what is painted is what takes the clicks.
#[test]
fn a_question_is_as_tall_as_its_text() {
    for (w, h, scale) in [(1280, 800, 1.0), (640, 700, 1.0), (1920, 1200, 1.5)] {
        let Some(mut ui) = demo_ui("list") else { return };
        ui.resize(w, h, scale);
        assert_eq!(demo::apply_screen(&mut ui, "dialog"), Ok(false));
        let mut px = vec![0u32; w * h];
        ui.paint(&mut Canvas::new(&mut px, w, h), true);
        let r = ui.dialog_rect();
        let d = ui.dialog.as_ref().unwrap();
        assert!(d.rows >= 7, "the demo question is a long one: {}", d.rows);
        let text_end = r.y + ui.px(62.0 + (d.rows - 1) as f32 * 18.0);
        let button = d.hits.iter().map(|b| b.0.y).min().unwrap();
        assert!(button - text_end >= ui.px(18.0), "{w}x{h}: text to {text_end}, buttons from {button}");
        assert!(d.hits.iter().all(|b| b.0.bottom() < r.bottom() && b.0.right() < r.right()));
    }
}
