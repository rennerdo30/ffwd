//! Rewriting history end to end, in real repositories: push the result
//! (FF-71) and take it back (FF-72), the way a person does it.

use super::*;
use std::sync::mpsc;
use std::time::{Duration, Instant};

const W: usize = 1280;
const H: usize = 800;
const PATIENCE: Duration = Duration::from_secs(30);

/// A window on a real repository, fed by its workers.
pub(super) struct Live {
    pub(super) ui: Ui,
    rx: mpsc::Receiver<(u64, Msg)>,
}

impl Live {
    pub(super) fn open(dir: &Path) -> Option<Live> {
        let mut te = TextEngine::new();
        let f = load_fonts(&mut te)?;
        let (tx, rx) = mpsc::channel::<(u64, Msg)>();
        let tx = Arc::new(std::sync::Mutex::new(tx));
        let sinks: SinkFactory = Arc::new(move |id| {
            let tx = tx.clone();
            Arc::new(move |m| {
                if let Ok(t) = tx.lock() {
                    let _ = t.send((id, m));
                }
            })
        });
        crate::work::start(dir.to_path_buf(), &sinks(1));
        let empty = crate::settings::Settings::parse("");
        let ui = Ui::new(te, f, empty.clone(), empty, Some((1, dir.to_path_buf())), sinks, W, H, 1.0);
        let mut live = Live { ui, rx };
        live.wait("the history", |u| u.r.log_done && u.r.git.is_some() && !u.r.refs.refs.is_empty());
        Some(live)
    }

    pub(super) fn wait(&mut self, what: &str, done: impl Fn(&Ui) -> bool) {
        let until = Instant::now() + PATIENCE;
        while !done(&self.ui) {
            let left = until.saturating_duration_since(Instant::now());
            assert!(!left.is_zero(), "timed out waiting for {what}; notice: {:?}", self.ui.notice);
            if let Ok((id, m)) = self.rx.recv_timeout(left) {
                self.ui.on_tab_msg(id, m);
            }
        }
    }

    /// The open question's title and text.
    fn question(&self) -> Option<(String, String)> {
        match &self.ui.dialog.as_ref()?.kind {
            DialogKind::Ask(a) => Some((a.title.clone(), a.text.clone())),
            _ => None,
        }
    }
}

pub(super) fn git(root: PathBuf) -> Git {
    Git { root }
}

fn rev(g: &Git, r: &str) -> String {
    String::from_utf8(g.output(&["rev-parse", r]).unwrap()).unwrap().trim().to_string()
}

pub(super) fn commit(g: &Git, file: &str) {
    std::fs::write(g.root.join(file), file).unwrap();
    g.output(&["add", "."]).unwrap();
    g.output(&["commit", "-q", "-m", &format!("add {file}")]).unwrap();
}

pub(super) fn configure(g: &Git) {
    for a in [
        ["config", "user.name", "ffwd test"],
        ["config", "user.email", "test@example.invalid"],
        ["config", "commit.gpgsign", "false"],
        ["config", "core.autocrlf", "false"],
    ] {
        g.output(&a).unwrap();
    }
}

pub(super) fn scratch(name: &str) -> PathBuf {
    let base = std::env::temp_dir().join(format!("ffwd-ui-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&base);
    std::fs::create_dir_all(&base).unwrap();
    base
}

/// Push a rewritten branch: the refused push turns into a question that
/// names what goes, and the answer replaces it. Somebody else's commit is
/// never offered, and saying no changes nothing.
#[test]
fn a_rewritten_branch_can_be_pushed_and_foreign_work_cannot_be_lost() {
    let base = scratch("force");
    let here = git(base.clone());
    here.output(&["init", "-q", "--bare", "-b", "topic", "hub.git"]).unwrap();
    here.output(&["clone", "-q", "hub.git", "mine"]).unwrap();
    let (hub, mine) = (git(base.join("hub.git")), git(base.join("mine")));
    configure(&mine);
    mine.output(&["switch", "-q", "-C", "topic"]).unwrap();
    commit(&mine, "one");
    commit(&mine, "two");
    mine.output(&["push", "-q", "-u", "origin", "topic"]).unwrap();
    here.output(&["clone", "-q", "hub.git", "theirs"]).unwrap();
    let theirs = git(base.join("theirs"));
    configure(&theirs);
    mine.output(&["commit", "-q", "--amend", "-m", "add two, reworded"]).unwrap();
    let old = rev(&hub, "topic");

    let Some(mut l) = Live::open(&mine.root) else { return };
    l.ui.start_op(Op::Push);
    l.wait("the question", |u| u.dialog.is_some());
    let (title, text) = l.question().unwrap();
    assert_eq!(title, "Replace origin/topic?");
    assert!(text.contains("takes 1 commit off origin/topic"), "{text}");
    // Same change, new message: it lives on.
    assert!(text.contains("the same changes in new commits"), "{text}");
    // No: nothing happens.
    l.ui.key(Key::Esc);
    assert!(l.ui.dialog.is_none() && rev(&hub, "topic") == old);
    // Yes, this time from the Push button's menu.
    let mut px = vec![0u32; W * H];
    l.ui.paint(&mut Canvas::new(&mut px, W, H), true);
    let b = l.ui.top_buttons.iter().find(|b| b.1 == TopAction::Push).unwrap().0;
    l.ui.right_click(b.x + b.w / 2, b.y + b.h / 2);
    let i = l.ui.menu.as_ref().unwrap().items.iter().position(|i| i.label == "Replace the remote branch…").unwrap();
    l.ui.menu_activate(i);
    l.wait("the question again", |u| u.dialog.is_some());
    l.ui.key(Key::Enter);
    l.wait("the push", |u| u.notice.as_deref().is_some_and(|n| n.starts_with("Replaced origin/topic")));
    assert_eq!(rev(&hub, "topic"), rev(&mine, "HEAD"));

    // Now somebody else pushes on top, and the branch is rewritten again.
    theirs.output(&["fetch", "-q"]).unwrap();
    theirs.output(&["reset", "-q", "--hard", "origin/topic"]).unwrap();
    commit(&theirs, "theirs");
    theirs.output(&["push", "-q"]).unwrap();
    mine.output(&["commit", "-q", "--amend", "-m", "add two, once more"]).unwrap();
    let with_theirs = rev(&hub, "topic");
    l.wait("the reload", |u| u.r.log_done && u.r.git.is_some());
    l.ui.start_op(Op::Push);
    l.wait("the other question", |u| u.dialog.is_some());
    let (title, _) = l.question().unwrap();
    assert_eq!(title, "origin/topic has work you do not have");
    let DialogKind::Ask(a) = &l.ui.dialog.as_ref().unwrap().kind else { panic!() };
    assert!(a.choices.iter().all(|c| matches!(c.1, crate::work::RefOp::Sync(_))), "replacing is not among the answers");
    assert_eq!(rev(&hub, "topic"), with_theirs);
    let _ = std::fs::remove_dir_all(&base);
}

/// Undo after a hard reset: the button's action and Ctrl+Z bring the commits
/// back, once more redoes the reset, and another operation ends the offer.
#[test]
fn undo_and_redo_a_reset() {
    let base = scratch("undo");
    let g = git(base.clone());
    g.output(&["init", "-q", "-b", "main"]).unwrap();
    configure(&g);
    for f in ["one", "two", "three"] {
        commit(&g, f);
    }
    let (tip, first) = (rev(&g, "HEAD"), rev(&g, "HEAD~2"));
    let Some(mut l) = Live::open(&base) else { return };
    l.ui.key(Key::Ctrl('z'));
    assert!(l.ui.notice.as_deref().is_some_and(|n| n.starts_with("Nothing to undo")));
    let reset = crate::work::RefOp::Reset(first.clone(), ffwd_core::refops::ResetMode::Hard);
    l.ui.run_refop(reset);
    l.wait("the reset", |u| u.notice_act == Some(NoticeAct::UndoHistory));
    assert_eq!(rev(&g, "HEAD"), first);
    assert!(!l.ui.notice.as_deref().unwrap_or("").contains("refs/"), "no ref names to type: {:?}", l.ui.notice);
    // The offer survives the reload that follows; its button is there.
    l.wait("the reload", |u| u.r.log_done && u.r.commits.len() == 1);
    let mut px = vec![0u32; W * H];
    l.ui.paint(&mut Canvas::new(&mut px, W, H), true);
    let b = l.ui.notice_btn;
    assert!(!b.is_empty());
    l.ui.click(b.x + b.w / 2, b.y + b.h / 2);
    l.wait("the undo", |u| u.notice_act == Some(NoticeAct::RedoHistory));
    assert_eq!(rev(&g, "HEAD"), tip);
    assert!(base.join("three").exists(), "the files are back too");
    l.wait("the reload", |u| u.r.log_done && u.r.commits.len() == 3);
    l.ui.key(Key::Ctrl('z'));
    l.wait("the redo", |u| u.notice_act == Some(NoticeAct::UndoHistory));
    assert_eq!(rev(&g, "HEAD"), first);
    // Another operation: Undo no longer reaches past it.
    l.ui.run_refop(crate::work::RefOp::CreateBranch("side".into(), "HEAD".into(), false));
    l.wait("the branch", |u| u.r.undo_point.is_none() && u.notice_act.is_none());
    let _ = std::fs::remove_dir_all(&base);
}

/// The palette lists nothing that is not built.
#[test]
fn the_palette_offers_only_what_works() {
    let labels: Vec<&str> = COMMANDS.iter().map(|c| c.0).collect();
    for gone in ["Blame file", "AI: Explain this commit"] {
        assert!(!labels.contains(&gone), "{gone}");
    }
    let unique: HashSet<&str> = labels.iter().copied().collect();
    assert_eq!(unique.len(), labels.len(), "each command once");
}
