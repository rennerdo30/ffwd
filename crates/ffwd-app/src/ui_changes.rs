//! The Local Changes view (FF-35): unstaged and staged files, the selected
//! file's diff with per-hunk staging, and the commit box. Every Git call
//! runs on a worker (work.rs); the view only shows what is known and marks
//! what is loading.

use super::*;
use crate::text_area::TextArea;
use ffwd_core::changes::{CommitOptions, Entry, Part, Side, WorkStatus};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum CFocus {
    Unstaged,
    Staged,
    Subject,
    Desc,
    Diff,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum CHit {
    Row(Side, usize),
    StageAll,
    UnstageAll,
    Hunk(usize),
    /// The bin in a hunk's header: discard the hunk (asks first).
    DiscardHunk(usize),
    /// Discard the picked lines (asks first).
    DiscardLines,
    Subject,
    Desc,
    Amend,
    SkipHooks,
    /// The Unstaged list's options (`…`): show or hide untracked files.
    ListOptions,
    /// The message's options (`…`): recent, template, co-authors, sign-off.
    MessageOptions,
    /// The chips of what is added to the message.
    DropSignOff,
    DropCoAuthor(usize),
    /// Push after the commit (FF-35; remembered as `commit.push`).
    PushAfter,
    StageLines,
    /// Unified or side by side (FF-35; the same choice as the history's).
    Layout,
    /// Whitespace shown or ignored (the same choice as the history's).
    Whitespace,
    Commit,
    /// AI draft: a commit message from the staged changes (FF-50).
    Ai,
    /// A button of the AI pane.
    AiButton(ai_view::AiHit),
    /// The conflict resolver and the stopped-operation banner.
    Conflict(conflict_view::KHit),
}

/// What a confirmed discard throws away.
#[derive(Clone, PartialEq)]
pub(super) enum Armed {
    Files(Vec<String>),
    Parts(Box<Entry>, Vec<Part>),
}

/// Lines the description shows: at least and at most, while the user has
/// not dragged the box to a size of their own.
const DESC_LINES: [usize; 2] = [3, 12];

/// The row of chips in the commit box.
const CHIPS_ROW: f32 = 32.0;

/// Doing the same again within this time confirms a discard.
const CONFIRM_SECS: u64 = 4;

pub struct Changes {
    pub status: Option<WorkStatus>,
    /// Files per side (unstaged, staged), counted once per status.
    counts: [usize; 2],
    /// Conflicted files, counted once per status.
    pub conflicts: usize,
    /// Untracked files left out of the list (`changes.hide_untracked`).
    pub hidden_untracked: usize,
    /// Ignored paths, merged into the list while `changes.show_ignored`.
    ignored: Vec<Entry>,
    pub side: Side,
    pub sel: usize,
    /// Several files picked on `side` (ui_filepick.rs): none, or at least 2.
    pub multi: std::collections::BTreeSet<String>,
    /// The file a Shift+click range starts at.
    pub pick_from: Option<String>,
    tops: [usize; 2],
    pub diff: Option<Box<FileDiff>>,
    /// The diff's overview strip and scrollbar, as last painted.
    pub strip: Rect,
    /// A stopped merge, rebase, cherry-pick or revert.
    pub in_progress: Option<&'static str>,
    /// Where a stopped rebase stands.
    pub stop: Option<ffwd_core::rebase::Stop>,
    /// The message that was being written when a commit came to be edited.
    pub draft: Option<String>,
    /// Changes from before it wait in the stash with this commit (FF-38).
    pub stash_waits: Option<String>,
    /// The same, once the notice offers to put them back.
    pub stash_offer: Option<String>,
    /// The selected conflicted file's conflicts.
    pub conflict: Option<conflict_view::ConflictView>,
    diff_top: usize,
    pub(super) seq: u64,
    pub subject: TextField,
    pub desc: TextArea,
    pub amend: bool,
    /// Who commits, and the template.
    pub setup: ffwd_core::message::Setup,
    /// The template was put into the fields for this commit.
    pub template_shown: bool,
    /// `Name <mail>` of who else made the next commit.
    pub co_authors: Vec<String>,
    pub focus: CFocus,
    /// The AI commit message pane, shown in place of the diff.
    pub ai: Option<ai_view::AiPane>,
    /// An operation is running (its verb, for the commit button).
    pub busy: Option<&'static str>,
    pub hits: Vec<(Rect, CHit)>,
    /// The last error, shown above the commit button.
    pub error: Option<String>,
    pub skip_hooks: bool,
    /// Line cursor in the diff (an index into the diff's lines).
    pub line: usize,
    /// Lines picked for staging (indexes into the diff's lines).
    pub picked: std::collections::BTreeSet<usize>,
    /// Discards that Ctrl+Z can undo, newest last.
    pub undo: Vec<ffwd_core::changes::Backup>,
    /// A discard waiting to be confirmed: the same action again within a
    /// few seconds, or the notice's button.
    armed: Option<(std::time::Instant, Armed)>,
    /// Which recent message Ctrl+R showed last.
    recent_ix: usize,
}

impl Default for Changes {
    fn default() -> Self {
        Changes {
            ai: None,
            status: None,
            counts: [0, 0],
            conflicts: 0,
            hidden_untracked: 0,
            ignored: Vec::new(),
            side: Side::Unstaged,
            sel: 0,
            multi: std::collections::BTreeSet::new(),
            pick_from: None,
            tops: [0, 0],
            diff: None,
            in_progress: None,
            stop: None,
            draft: None,
            stash_waits: None,
            stash_offer: None,
            conflict: None,
            diff_top: 0,
            strip: Rect::default(),
            seq: 0,
            subject: TextField::default(),
            desc: TextArea::default(),
            amend: false,
            setup: Default::default(),
            template_shown: false,
            co_authors: Vec::new(),
            focus: CFocus::Unstaged,
            busy: None,
            hits: Vec::new(),
            error: None,
            skip_hooks: false,
            line: 0,
            picked: std::collections::BTreeSet::new(),
            undo: Vec::new(),
            armed: None,
            recent_ix: 0,
        }
    }
}

/// Where everything of the view sits.
#[derive(Clone, Copy, Debug, Default)]
pub struct CLayout {
    pub area: Rect,
    pub left: Rect,
    pub heads: [Rect; 2],
    pub lists: [Rect; 2],
    pub commit: Rect,
    /// The stopped-operation banner (zero height when none).
    pub banner: Rect,
    pub diff: Rect,
}

fn side_ix(s: Side) -> usize {
    if s == Side::Unstaged { 0 } else { 1 }
}

impl Ui {
    pub(super) fn changes_layout(&self) -> CLayout {
        let side = self.lay.side;
        let area =
            Rect::new(side.right(), self.lay.list.y, self.w as i32 - side.right(), self.lay.status.y - self.lay.list.y);
        let lw = match self.split_get(Split::ChangesLeft) {
            Some(v) => self.px(v).max(self.px(260.0)).min((area.w - self.px(300.0)).max(0)),
            None => ((area.w as f32 * 0.38) as i32).clamp(self.px(320.0), self.px(560.0)).min(area.w / 2),
        };
        let left = Rect::new(area.x, area.y, lw, area.h);
        let ch = match self.split_get(Split::ChangesCommit) {
            Some(v) => self.px(v).max(self.px(120.0)).min((left.h - self.px(200.0)).max(self.px(120.0))),
            None => {
                // The subject and the buttons, whose checkboxes have a row of
                // their own in a narrow column, and the description as it is.
                let lines = self.r.changes.desc.lines().len().clamp(DESC_LINES[0], DESC_LINES[1]);
                let rest = if lw < self.px(530.0) { 152.0 } else { 116.0 };
                self.px(rest + lines as f32 * 18.0).min(left.h / 2)
            }
        };
        // The chips get a row of their own; the description keeps its size.
        let ch = if self.has_message_chips() { ch + self.px(CHIPS_ROW) } else { ch };
        let commit = Rect::new(left.x, left.bottom() - ch, left.w, ch);
        let head = self.px(32.0);
        // The stopped-operation banner: two rows (state, then buttons)
        // when the column is too narrow for both in one (FF-57), three when
        // it is too narrow for the buttons of several conflicts.
        let several = self.r.changes.conflicts > 1;
        let one_row = match several {
            true => 590.0,
            false if self.editing_commit() => 480.0,
            false => 400.0,
        };
        let bh = match self.r.changes.in_progress {
            None => 0,
            Some(_) if lw >= self.px(one_row) => self.px(36.0),
            Some(_) if several && lw < self.px(400.0) => self.px(98.0),
            Some(_) => self.px(66.0),
        };
        let banner = Rect::new(left.x, left.y, left.w, bh);
        let lists_h = (commit.y - left.y - bh - 2 * head).max(0);
        // Each list gets a share by how many files it shows, at least
        // about three rows; an empty list doesn't hold half the column.
        let rh = self.change_row_h();
        let need = |n: usize| (n.max(1) as i32 * rh + self.px(12.0)) as i64;
        let (n0, n1) = (need(self.side_len(Side::Unstaged)), need(self.side_len(Side::Staged)));
        let min = self.px(96.0).min(lists_h / 2);
        let uh = match self.split_get(Split::ChangesLists) {
            Some(f) => ((lists_h as f32 * f) as i32).clamp(min, (lists_h - min).max(min)),
            None => ((lists_h as i64 * n0 / (n0 + n1).max(1)) as i32).clamp(min, (lists_h - min).max(min)),
        };
        let h0 = Rect::new(left.x, left.y + bh, left.w, head);
        let l0 = Rect::new(left.x, h0.bottom(), left.w, uh);
        let h1 = Rect::new(left.x, l0.bottom(), left.w, head);
        let l1 = Rect::new(left.x, h1.bottom(), left.w, commit.y - h1.bottom());
        CLayout {
            area,
            left,
            heads: [h0, h1],
            lists: [l0, l1],
            commit,
            banner,
            diff: Rect::new(left.right(), area.y, area.right() - left.right(), area.h),
        }
    }

    fn change_row_h(&self) -> i32 {
        self.px(26.0)
    }

    pub(super) fn git_for_tab(&self) -> Option<Git> {
        let t = self.tabs.get(self.cur_tab)?;
        Some(self.r.git.clone().unwrap_or(Git { root: t.path.clone() }))
    }

    fn tab_sink(&self) -> Option<Sink> {
        self.tabs.get(self.cur_tab).map(|t| (self.sinks)(t.id))
    }

    /// Opens the view (sidebar "Local Changes") and loads the state.
    pub fn enter_changes(&mut self) {
        if !self.r.changes_view {
            self.r.changes_view = true;
            self.r.files_view = false;
            self.r.activity_view = false;
            self.r.reflog_view = false;
            self.r.changes.focus = CFocus::Unstaged;
            self.focus = Focus::List;
        }
        self.side_select("changes");
        self.reload_changes();
        self.load_message_setup();
        self.damage.full = true;
    }

    pub(super) fn leave_changes(&mut self) {
        if self.r.changes_view {
            self.r.changes_view = false;
            self.damage.full = true;
        }
    }

    /// Whether untracked files are left out of Local Changes.
    pub(super) fn hide_untracked(&self) -> bool {
        self.settings.get("changes.hide_untracked") == Some("true")
    }

    pub(super) fn set_hide_untracked(&mut self, hide: bool) {
        self.settings.set_string("changes.hide_untracked", if hide { "true" } else { "false" });
        self.reload_changes();
        self.changes_dirty_all();
    }

    pub(super) fn reload_changes(&mut self) {
        if let (Some(g), Some(s)) = (self.git_for_tab(), self.tab_sink()) {
            if self.show_ignored() {
                crate::work::ignored_load(g.clone(), &s);
            }
            crate::work::changes_load(g, &s);
        }
    }

    /// Whether ignored files show in Local Changes (`changes.show_ignored`).
    pub(super) fn show_ignored(&self) -> bool {
        self.settings.get("changes.show_ignored") == Some("true")
    }

    pub(super) fn set_show_ignored(&mut self, show: bool) {
        self.settings.set_string("changes.show_ignored", if show { "true" } else { "false" });
        if !show {
            self.r.changes.ignored.clear();
        }
        self.reload_changes();
        self.changes_dirty_all();
    }

    /// Ignored paths arrived: kept, and the list reloads to merge them.
    pub(super) fn on_ignored(&mut self, r: Result<Vec<String>, String>) {
        match r {
            Ok(paths) => {
                self.r.changes.ignored = paths.iter().map(|p| Entry::ignored_entry(p)).collect();
                if let (Some(g), Some(s)) = (self.git_for_tab(), self.tab_sink()) {
                    crate::work::changes_load(g, &s);
                }
            }
            Err(e) => self.set_notice(format!("Could not list ignored files: {e}")),
        }
    }

    /// How many files a side has (cached; no walk over the status).
    pub(super) fn side_len(&self, side: Side) -> usize {
        if self.r.changes.status.is_none() { 0 } else { self.r.changes.counts[side_ix(side)] }
    }

    /// Rows `top..top + n` of a side, cloned (only what is shown).
    pub(super) fn side_rows(&self, side: Side, top: usize, n: usize) -> Vec<Entry> {
        self.r.changes.status.as_ref().map_or_else(Vec::new, |s| {
            s.entries.iter().filter(|e| in_side(e, side)).skip(top).take(n).cloned().collect()
        })
    }

    fn side_list(&self, side: Side) -> Vec<Entry> {
        self.r.changes.status.as_ref().map_or_else(Vec::new, |s| s.side(side).into_iter().cloned().collect())
    }

    pub(super) fn selected_entry(&self) -> Option<Entry> {
        self.side_rows(self.r.changes.side, self.r.changes.sel, 1).pop()
    }

    pub(super) fn request_change_diff(&mut self) {
        let Some(e) = self.selected_entry() else {
            self.r.changes.diff = None;
            return;
        };
        if e.conflicted {
            self.r.changes.diff = None;
            return self.request_conflict(e.path.to_string());
        }
        self.r.changes.conflict = None;
        self.r.changes.seq += 1;
        let (seq, side) = (self.r.changes.seq, self.r.changes.side);
        if let Some(w) = &self.r.worker {
            w.change_diff(seq, e, side, self.diff_opts.ignore_whitespace);
        }
    }

    /// The left pane changed (lists, commit box); a key press repaints
    /// only this, never the diff (rule 2: damage stays small).
    pub(super) fn changes_dirty(&mut self) {
        let a = self.changes_layout().left;
        self.damage.rects.push(a);
    }

    fn changes_dirty_all(&mut self) {
        let a = self.changes_layout().area;
        self.damage.rects.push(a);
    }

    pub(super) fn on_changes(&mut self, r: Result<WorkStatus, String>) {
        let was = self.r.changes.side;
        let keep = self.selected_entry().map(|e| e.path);
        match r {
            Ok(mut st) => {
                // Hidden untracked files (remembered; FF-35) never reach the list.
                let before = st.entries.len();
                if self.hide_untracked() {
                    st.entries.retain(|e| !e.untracked());
                }
                if self.show_ignored() {
                    st.entries.extend(self.r.changes.ignored.iter().cloned());
                }
                let c = &mut self.r.changes;
                c.hidden_untracked = before.saturating_sub(st.entries.iter().filter(|e| !e.ignored()).count());
                c.counts = [Side::Unstaged, Side::Staged].map(|s| st.entries.iter().filter(|e| in_side(e, s)).count());
                c.conflicts = st.entries.iter().filter(|e| e.conflicted).count();
                c.status = Some(st);
                // Keep the selected file when it is still on the same side,
                // else follow it to the other side, else clamp.
                let find = |side: Side, c: &Changes| {
                    keep.as_ref()
                        .and_then(|p| c.status.as_ref().and_then(|s| s.side(side).iter().position(|e| &e.path == p)))
                };
                if let Some(i) = find(c.side, c) {
                    c.sel = i;
                } else {
                    let n = self.side_len(self.r.changes.side);
                    let c = &mut self.r.changes;
                    if n == 0 {
                        let other = if c.side == Side::Unstaged { Side::Staged } else { Side::Unstaged };
                        if c.status.as_ref().is_some_and(|s| !s.side(other).is_empty())
                            && matches!(c.focus, CFocus::Unstaged | CFocus::Staged)
                        {
                            c.side = other;
                            c.focus = if other == Side::Unstaged { CFocus::Unstaged } else { CFocus::Staged };
                        }
                        c.sel = 0;
                    } else {
                        c.sel = c.sel.min(n - 1);
                    }
                }
                self.prune_picks(was);
                self.request_change_diff();
            }
            Err(e) => self.r.changes.error = Some(format!("Could not read the working tree: {e}")),
        }
        self.changes_dirty_all();
        // The sidebar's status line counts the conflicts.
        let here = self.side_here_rect();
        self.damage.rects.push(here);
    }

    pub(super) fn on_changes_diff(&mut self, seq: u64, r: Result<Box<FileDiff>, String>) {
        if seq != self.r.changes.seq {
            return;
        }
        match r {
            Ok(d) => {
                let same = self.r.changes.diff.as_ref().is_some_and(|o| o.path == d.path);
                if !same {
                    self.r.changes.diff_top = 0;
                    self.r.changes.line = 0;
                }
                // Line numbers shift after any staging: picks start over.
                self.r.changes.picked.clear();
                // A new diff starts at the left edge.
                self.code_left = 0.0;
                self.r.changes.diff = Some(d);
            }
            Err(e) => {
                self.r.changes.diff = None;
                self.r.changes.error = Some(format!("Could not load the diff: {e}"));
            }
        }
        let d = self.changes_layout().diff;
        self.damage.rects.push(d);
    }

    /// Whether a commit is followed by a push (`commit.push`).
    pub(super) fn push_after_commit(&self) -> bool {
        self.settings.get("commit.push") == Some("true")
    }

    pub(super) fn on_changes_op(&mut self, commit: bool, push: bool, r: Result<String, String>) {
        self.r.changes.busy = None;
        match r {
            Ok(msg) => {
                self.r.changes.error = None;
                if commit {
                    self.remember_message();
                    let c = &mut self.r.changes;
                    c.skip_hooks = false;
                    c.subject = TextField::default();
                    c.desc = TextArea::default();
                    c.amend = false;
                    c.co_authors.clear();
                    c.template_shown = false;
                    c.focus = CFocus::Unstaged;
                    self.fill_template();
                    self.set_notice(msg);
                    // History, refs and the sidebar changed.
                    self.reload_current();
                    if push && self.push_after_commit() {
                        // Commit and push: the push runs like the toolbar's.
                        self.start_op(ffwd_core::ops::Op::Push);
                    }
                    return;
                }
                if msg.starts_with("Discarded") && !self.r.changes.undo.is_empty() {
                    // The click twin of Ctrl+Z (FF-57).
                    self.set_notice_with(msg, super::NoticeAct::Undo);
                } else {
                    self.set_notice(msg);
                }
            }
            Err(e) => {
                self.set_notice(format!("Failed: {e}"));
                self.r.changes.error = Some(e);
            }
        }
        self.changes_dirty();
    }

    pub(super) fn on_last_message(&mut self, m: String) {
        let c = &mut self.r.changes;
        if c.amend && c.subject.text().is_empty() && c.desc.is_empty() {
            let (subject, rest) = m.split_once('\n').unwrap_or((m.as_str(), ""));
            c.subject = TextField::new(subject.trim());
            c.desc = TextArea::new(rest.trim_start_matches('\n'));
            self.changes_dirty();
        }
    }

    pub(super) fn run_change_op(&mut self, op: crate::work::ChangeOp, verb: &'static str) {
        if self.r.changes.busy.is_some() {
            return self.set_notice("Another change is still running.".into());
        }
        let (Some(g), Some(s)) = (self.git_for_tab(), self.tab_sink()) else { return };
        self.r.changes.busy = Some(verb);
        crate::work::changes_op(g, op, &s);
        self.changes_dirty();
    }

    /// The file menu's Stage / Unstage.
    pub(super) fn toggle_selected_change(&mut self) {
        self.toggle_selected();
    }

    /// Stages or unstages the picked files, or the selected one.
    fn toggle_selected(&mut self) {
        let all = self.acting_files();
        let v: Vec<Entry> = all.iter().filter(|e| !e.ignored() && !e.conflicted).cloned().collect();
        if !v.is_empty() {
            return self.move_files(&v);
        }
        let Some(e) = all.into_iter().next() else { return };
        if e.ignored() {
            return self.set_notice(format!("{} is ignored: it isn't part of the repository.", e.path));
        }
        if e.conflicted {
            // Staging it now would mark the markers as the resolution.
            self.r.changes.focus = CFocus::Diff;
            self.changes_dirty_all();
            self.set_notice(
                "Resolve the conflicts first (o, t, b on each), or take one side for the whole file.".into(),
            );
        }
    }

    /// Stages files of the unstaged side, or unstages staged ones.
    fn move_files(&mut self, v: &[Entry]) {
        let (n, paths) = (v.len(), file_pick::git_paths(v));
        if self.r.changes.side == Side::Unstaged {
            self.run_change_op(crate::work::ChangeOp::Stage(paths, n), "Staging");
        } else {
            self.run_change_op(crate::work::ChangeOp::Unstage(paths, n), "Unstaging");
        }
    }

    /// The button of a list's header: all of its files, or the picked ones.
    pub(super) fn stage_all(&mut self, stage: bool) {
        let side = if stage { Side::Unstaged } else { Side::Staged };
        if self.picked_on(side) > 0 {
            return self.toggle_selected();
        }
        let v: Vec<Entry> = self.side_list(side).into_iter().filter(|e| !e.conflicted && !e.ignored()).collect();
        if v.is_empty() {
            return;
        }
        let (n, paths) = (v.len(), file_pick::git_paths(&v));
        if stage {
            self.run_change_op(crate::work::ChangeOp::Stage(paths, n), "Staging");
        } else {
            self.run_change_op(crate::work::ChangeOp::Unstage(paths, n), "Unstaging");
        }
    }

    /// Hunks and lines stage only from the exact diff: with whitespace
    /// ignored, the shown hunks are not the ones Git would apply.
    pub(super) fn partial_staging_off(&mut self) -> bool {
        if !self.diff_opts.ignore_whitespace {
            return false;
        }
        self.set_notice(
            "Whitespace is ignored: click Whitespace ignored to show it, then stage hunks or lines.".into(),
        );
        true
    }

    pub(super) fn toggle_hunk(&mut self, hunk: usize) {
        if self.partial_staging_off() {
            return;
        }
        let (Some(e), Some(p)) = (self.selected_entry(), self.hunk_part(hunk)) else { return };
        let side = self.r.changes.side;
        self.run_change_op(crate::work::ChangeOp::Parts(Box::new(e), side, vec![p]), "Staging");
    }

    /// Hunk `hunk` of the diff on screen.
    fn hunk_part(&self, hunk: usize) -> Option<Part> {
        Part::of(self.r.changes.diff.as_deref()?, hunk, None)
    }

    /// The hunk that line `i` of the diff belongs to (its header too).
    pub(super) fn hunk_of_line(&self, i: usize) -> Option<usize> {
        let d = self.r.changes.diff.as_deref()?;
        d.lines.iter().take(i + 1).filter(|l| l.kind == LineKind::Hunk).count().checked_sub(1)
    }

    /// Whether hunks and lines can be discarded: the unstaged side of a
    /// file, with the diff that Git would apply.
    pub(super) fn can_discard_parts(&self) -> bool {
        self.r.changes.side == Side::Unstaged
            && !self.diff_opts.ignore_whitespace
            && self.selected_entry().is_some_and(|e| !e.conflicted && !e.ignored())
    }

    /// Asks to discard one hunk of the diff on screen.
    pub(super) fn discard_hunk(&mut self, hunk: usize) {
        if let Some(p) = self.hunk_part(hunk) {
            self.ask_discard_parts(vec![p]);
        }
    }

    /// Demo: picks lines of the diff and asks to discard them.
    pub fn demo_pick_lines(&mut self, lines: &[usize]) {
        self.r.changes.focus = CFocus::Diff;
        self.r.changes.picked = lines.iter().copied().collect();
        self.discard_picked();
        self.damage.full = true;
    }

    /// Asks to discard the picked lines, or the hunk under the line cursor.
    pub(super) fn discard_picked(&mut self) {
        let parts = self.picked_parts();
        if !parts.is_empty() {
            return self.ask_discard_parts(parts);
        }
        if let Some(h) = self.hunk_of_line(self.r.changes.line) {
            self.discard_hunk(h);
        }
    }

    fn ask_discard_parts(&mut self, parts: Vec<Part>) {
        if self.partial_staging_off() {
            return;
        }
        if self.r.changes.side != Side::Unstaged {
            return self.set_notice("Discard works on unstaged changes; unstage first.".into());
        }
        let Some(e) = self.selected_entry() else { return };
        let (back, gone) = parts.iter().map(Part::counts).fold((0, 0), |a, c| (a.0 + c.0, a.1 + c.1));
        let count = |n: usize, one: &str, many: &str| if n == 1 { format!("1 {one}") } else { format!("{n} {many}") };
        let what: Vec<String> = [
            (gone > 0).then(|| count(gone, "new line goes", "new lines go")),
            (back > 0).then(|| count(back, "old line comes back", "old lines come back")),
        ]
        .into_iter()
        .flatten()
        .collect();
        let name = e.path.rsplit('/').next().unwrap_or(&e.path).to_string();
        let part = if parts.iter().all(|p| p.lines.is_none()) { "this hunk" } else { "the picked lines" };
        let question = format!("Discard {part} of {name}? {}.", what.join(", "));
        self.confirm_discard(Armed::Parts(Box::new(e), parts), question);
    }

    /// The first time asks, naming what goes; the same again within a few
    /// seconds, or the notice's button, does it (rule 8).
    pub(super) fn confirm_discard(&mut self, what: Armed, question: String) {
        let armed = self.r.changes.armed.take();
        let again = armed.is_some_and(|(t, a)| t.elapsed().as_secs() < CONFIRM_SECS && a == what);
        self.r.changes.armed = Some((std::time::Instant::now(), what));
        if again {
            return self.discard_now();
        }
        self.set_notice_with(question, super::NoticeAct::Discard);
    }

    pub(super) fn commit_changes(&mut self) {
        let c = &self.r.changes;
        let staged = self.side_len(Side::Staged);
        if c.conflicts > 0 {
            return self.set_notice("Resolve the conflicts first: Git does not commit while there are any.".into());
        }
        if staged == 0 && !c.amend {
            return self.set_notice("Nothing is staged: stage files first (Space), or tick Amend.".into());
        }
        if c.subject.text().trim().is_empty() && !c.amend {
            self.r.changes.focus = CFocus::Subject;
            self.changes_dirty();
            return self.set_notice("Write a commit subject first.".into());
        }
        if self.only_template() && !c.amend {
            self.r.changes.focus = CFocus::Subject;
            self.changes_dirty();
            return self.set_notice("The message is still the template: fill it in first.".into());
        }
        let msg = ffwd_core::changes::message(c.subject.text(), &c.desc.text());
        let msg = ffwd_core::message::with_co_authors(&msg, &c.co_authors);
        let opts = CommitOptions { amend: c.amend, no_verify: c.skip_hooks, signoff: self.signs_off() };
        self.run_change_op(crate::work::ChangeOp::Commit(msg, opts), "Committing");
    }

    /// Keeps the committed message for Ctrl+R (the newest 20).
    fn remember_message(&mut self) {
        let m = self.changes_message();
        if m.is_empty() {
            return;
        }
        let mut recent = self.state.get_list("commit.recent");
        // The state file stores lists with `|` between entries.
        let enc = m.replace('|', "\u{2}").replace('\n', "\u{1}");
        recent.retain(|r| *r != enc);
        recent.insert(0, enc);
        recent.truncate(20);
        self.state.set_list("commit.recent", &recent);
    }

    /// Ctrl+R: the next recent message into the subject and description.
    fn recall_message(&mut self) {
        let recent = self.recent_messages();
        if recent.is_empty() {
            return self.set_notice("No recent commit messages yet.".into());
        }
        let ix = self.r.changes.recent_ix % recent.len();
        self.r.changes.recent_ix += 1;
        self.use_message(&recent[ix]);
        let n = recent.len();
        self.set_notice(format!(
            "Recent message {} of {n} (Ctrl+R for the next)",
            (self.r.changes.recent_ix - 1) % n + 1
        ));
    }

    /// Does the discard that was asked about.
    pub(super) fn discard_now(&mut self) {
        let Some((_, what)) = self.r.changes.armed.take() else { return };
        match what {
            Armed::Files(paths) => {
                let paths: std::collections::HashSet<String> = paths.into_iter().collect();
                let mut v = self.side_list(Side::Unstaged);
                v.retain(|e| paths.contains(&*e.path) && !e.conflicted && !e.ignored());
                if !v.is_empty() {
                    self.run_change_op(crate::work::ChangeOp::Discard(v), "Discarding");
                }
            }
            Armed::Parts(e, parts) => {
                self.r.changes.picked.clear();
                self.run_change_op(crate::work::ChangeOp::DiscardParts(e, parts), "Discarding");
            }
        }
    }

    pub(super) fn undo_discard_now(&mut self) {
        self.undo_discard();
    }

    fn undo_discard(&mut self) {
        match self.r.changes.undo.pop() {
            Some(b) => self.run_change_op(crate::work::ChangeOp::Restore(b), "Restoring"),
            None => self.set_notice("Nothing to undo.".into()),
        }
    }

    pub(super) fn ignore_selected(&mut self) {
        let Some(e) = self.selected_entry() else { return };
        if !e.untracked() {
            return self.set_notice("Only untracked files can be ignored; tracked files stay tracked.".into());
        }
        let p = format!("/{}", e.path);
        self.run_change_op(crate::work::ChangeOp::Ignore(p), "Ignoring");
    }

    /// The picked lines, as one part per hunk.
    fn picked_parts(&self) -> Vec<Part> {
        let Some(d) = self.r.changes.diff.as_deref() else { return Vec::new() };
        self.picked_by_hunk().into_iter().filter_map(|(h, lines)| Part::of(d, h, Some(lines))).collect()
    }

    /// The picked lines, grouped by hunk, as body-line indexes.
    fn picked_by_hunk(&self) -> Vec<(usize, Vec<usize>)> {
        let Some(d) = &self.r.changes.diff else { return Vec::new() };
        let mut out: Vec<(usize, Vec<usize>)> = Vec::new();
        let mut hunk: Option<usize> = None;
        let mut body = 0;
        for (i, l) in d.lines.iter().enumerate() {
            if l.kind == LineKind::Hunk {
                hunk = Some(hunk.map_or(0, |h| h + 1));
                body = 0;
                continue;
            }
            if let Some(h) = hunk
                && self.r.changes.picked.contains(&i)
            {
                match out.last_mut() {
                    Some((lh, v)) if *lh == h => v.push(body),
                    _ => out.push((h, vec![body])),
                }
            }
            body += 1;
        }
        out
    }

    fn stage_picked(&mut self) {
        if self.partial_staging_off() {
            return;
        }
        let picks = self.picked_parts();
        let Some(e) = self.selected_entry() else { return };
        if picks.is_empty() {
            return self.set_notice("Pick lines first: Space on a + or − line (or click it).".into());
        }
        let side = self.r.changes.side;
        self.r.changes.picked.clear();
        self.run_change_op(crate::work::ChangeOp::Parts(Box::new(e), side, picks), "Staging");
    }

    /// The Local Changes diff's top line.
    pub(super) fn changes_diff_top(&self) -> usize {
        self.r.changes.diff_top
    }

    /// The line of the Local Changes diff under (x, y), if that pane
    /// shows a diff there (not the AI pane or the conflict resolver).
    pub(super) fn changes_diff_line_at(&mut self, x: i32, y: i32) -> Option<usize> {
        if !self.r.changes_view || self.r.changes.ai.is_some() || self.selected_entry().is_some_and(|e| e.conflicted) {
            return None;
        }
        let r = self.changes_layout().diff;
        let body_y = r.y + self.px(32.0);
        if !r.contains(x, y) || y < body_y || self.r.changes.strip.contains(x, y) {
            return None;
        }
        let d = self.r.changes.diff.clone()?;
        let body = Rect::new(r.x, body_y, r.w, r.bottom() - body_y);
        if self.changes_split() {
            return self.split_line_at(&d, self.r.changes.diff_top, body, x, y);
        }
        self.diff_line_at_y(&d, self.r.changes.diff_top, body, y)
    }

    /// Local Changes shows its diff side by side (FF-35): the diff
    /// layout choice, for text diffs.
    pub(super) fn changes_split(&self) -> bool {
        self.diff_split && !self.r.changes.diff.as_ref().is_some_and(|d| d.binary)
    }

    /// Switches the layout, keeping the line cursor's place on screen
    /// (the diff's top is a line unified, a row side by side).
    pub(super) fn set_changes_split(&mut self, on: bool) {
        let d = self.r.changes.diff.clone();
        let rows = d.as_ref().map(|d| {
            let (p, _) = self.diff_meta(d);
            Self::split_rows(d, &p)
        });
        let c = &mut self.r.changes;
        if let Some(rows) = rows.filter(|r| !r.is_empty()) {
            c.diff_top = if on {
                Self::split_row_of(&rows, c.diff_top)
            } else {
                rows.get(c.diff_top).and_then(|&(l, r)| l.or(r)).unwrap_or(0)
            };
        }
        self.apply_diff_bar(if on { diff_view::DiffBar::Split } else { diff_view::DiffBar::Unified });
        self.damage.full = true;
    }

    fn toggle_pick(&mut self, i: usize) {
        let Some(d) = &self.r.changes.diff else { return };
        if !matches!(d.lines.get(i).map(|l| l.kind), Some(LineKind::Add | LineKind::Del)) {
            return;
        }
        if self.partial_staging_off() {
            return;
        }
        let p = &mut self.r.changes.picked;
        if !p.remove(&i) {
            p.insert(i);
        }
        let r = self.changes_layout().diff;
        self.damage.rects.push(r);
    }

    /// Moves the diff's line cursor, keeping it on screen.
    fn move_line(&mut self, d: i64) {
        let n = self.r.changes.diff.as_ref().map_or(0, |d| d.lines.len());
        if n == 0 {
            return;
        }
        let c = &mut self.r.changes;
        c.line = (c.line as i64 + d).clamp(0, n as i64 - 1) as usize;
        let body_h = self.changes_layout().diff.h - self.px(32.0);
        let fit = (body_h / self.code_lh().max(1)).max(1) as usize;
        // Side by side, the top is a row: follow the cursor's row.
        let at = match self.r.changes.diff.clone().filter(|_| self.changes_split()) {
            Some(d) => {
                let (p, _) = self.diff_meta(&d);
                Self::split_row_of(&Self::split_rows(&d, &p), self.r.changes.line)
            }
            None => self.r.changes.line,
        };
        let c = &mut self.r.changes;
        if at < c.diff_top {
            c.diff_top = at;
        } else if at >= c.diff_top + fit {
            c.diff_top = at + 1 - fit;
        }
        let r = self.changes_layout().diff;
        self.damage.rects.push(r);
    }

    pub(super) fn set_amend(&mut self, on: bool) {
        self.r.changes.amend = on;
        if on && self.only_template() {
            self.set_message("");
        }
        if on
            && self.r.changes.subject.text().is_empty()
            && let (Some(g), Some(s)) = (self.git_for_tab(), self.tab_sink())
        {
            crate::work::last_message(g, &s);
        }
        self.changes_dirty();
    }

    /// Selects one file; several picked ones no longer are.
    pub(super) fn select_change(&mut self, side: Side, i: usize) {
        self.r.changes.pick_from = None;
        if !self.r.changes.multi.is_empty() {
            self.r.changes.multi.clear();
            self.drop_pick_notice();
        }
        self.show_change(side, i);
    }

    /// Moves the cursor to a file and shows its diff.
    pub(super) fn show_change(&mut self, side: Side, i: usize) {
        let n = self.side_len(side);
        if n == 0 {
            return;
        }
        let c = &mut self.r.changes;
        c.side = side;
        c.sel = i.min(n - 1);
        c.focus = if side == Side::Unstaged { CFocus::Unstaged } else { CFocus::Staged };
        // Keep the selection visible.
        let lists = self.changes_layout().lists;
        let fit = (lists[side_ix(side)].h / self.change_row_h().max(1)).max(1) as usize;
        let c = &mut self.r.changes;
        let t = &mut c.tops[side_ix(side)];
        if c.sel < *t {
            *t = c.sel;
        } else if c.sel >= *t + fit {
            *t = c.sel + 1 - fit;
        }
        self.request_change_diff();
        // The lists, and the diff: its title and buttons name this file.
        self.changes_dirty();
        self.changes_diff_dirty();
    }

    fn changes_diff_dirty(&mut self) {
        let r = self.changes_layout().diff;
        self.damage.rects.push(r);
    }

    /// Keys while the view is shown. Returns false for keys it leaves to
    /// the rest of the UI.
    pub(super) fn changes_key(&mut self, k: Key) -> bool {
        let in_diff = self.r.changes.focus == CFocus::Diff;
        let used = self.changes_key_inner(k);
        if in_diff != (self.r.changes.focus == CFocus::Diff) {
            // The diff's title and line cursor show the focus.
            self.changes_diff_dirty();
        }
        used
    }

    fn changes_key_inner(&mut self, k: Key) -> bool {
        if self.ai_key(k) {
            return true;
        }
        // A conflict being edited by hand takes every key (FF-42).
        if self.r.changes.conflict.as_ref().is_some_and(|c| c.editing.is_some()) {
            return self.conflict_key(k);
        }
        match k {
            Key::CtrlEnter => {
                self.commit_changes();
                return true;
            }
            Key::Ctrl('z') if !matches!(self.r.changes.focus, CFocus::Subject | CFocus::Desc) => {
                self.undo_discard();
                return true;
            }
            Key::Ctrl('r') => {
                self.recall_message();
                self.changes_dirty();
                return true;
            }
            _ => {}
        }
        let focus = self.r.changes.focus;
        match focus {
            CFocus::Subject => {
                let f = &mut self.r.changes.subject;
                match k {
                    Key::Enter | Key::Down | Key::Tab => self.r.changes.focus = CFocus::Desc,
                    Key::BackTab | Key::Up => self.r.changes.focus = CFocus::Staged,
                    Key::Esc => self.r.changes.focus = CFocus::Unstaged,
                    Key::Char(c) => f.insert(c.encode_utf8(&mut [0; 4])),
                    Key::Backspace => f.backspace(),
                    Key::CtrlBackspace => f.delete_word(),
                    Key::Delete => f.delete(),
                    Key::Left => f.left(),
                    Key::Right => f.right(),
                    Key::Home => f.home(),
                    Key::End => f.end(),
                    Key::Ctrl('a') => f.select_all(),
                    Key::Ctrl('c') => crate::platform::set_clipboard(f.copy_text()),
                    Key::Ctrl('x') => {
                        let t = f.cut();
                        crate::platform::set_clipboard(&t);
                    }
                    Key::Ctrl('v') => {
                        if let Some(t) = crate::platform::clipboard() {
                            f.insert(t.lines().next().unwrap_or(""));
                        }
                    }
                    _ => return false,
                }
            }
            CFocus::Desc => {
                let t = &mut self.r.changes.desc;
                match k {
                    Key::Enter => t.newline(),
                    Key::Tab => self.r.changes.focus = CFocus::Unstaged,
                    Key::BackTab => self.r.changes.focus = CFocus::Subject,
                    Key::Esc => self.r.changes.focus = CFocus::Unstaged,
                    Key::Up => {
                        if !t.vertical(false) {
                            self.r.changes.focus = CFocus::Subject;
                        }
                    }
                    Key::Down => {
                        t.vertical(true);
                    }
                    Key::Char(c) => t.insert(c.encode_utf8(&mut [0; 4])),
                    Key::Backspace => t.backspace(),
                    Key::CtrlBackspace => t.delete_word(),
                    Key::Delete => t.delete(),
                    Key::Left => t.left(),
                    Key::Right => t.right(),
                    Key::Home => t.home(),
                    Key::End => t.end(),
                    Key::Ctrl('a') => t.select_all(),
                    Key::Ctrl('c') => crate::platform::set_clipboard(&t.text()),
                    Key::Ctrl('v') => {
                        if let Some(p) = crate::platform::clipboard() {
                            t.insert(&p);
                        }
                    }
                    _ => return false,
                }
            }
            CFocus::Diff if self.r.changes.conflict.is_some() && self.conflict_key(k) => {}
            CFocus::Diff => match k {
                Key::Up | Key::Char('k') => self.move_line(-1),
                Key::Down | Key::Char('j') => self.move_line(1),
                Key::PageUp => self.move_line(-20),
                Key::PageDown => self.move_line(20),
                Key::Char(' ') => {
                    let l = self.r.changes.line;
                    self.toggle_pick(l);
                    self.move_line(1);
                }
                Key::Char('s') | Key::Enter => self.stage_picked(),
                Key::Delete => self.discard_picked(),
                Key::Tab => self.r.changes.focus = CFocus::Subject,
                Key::BackTab | Key::Esc => {
                    let s = self.r.changes.side;
                    self.r.changes.focus = if s == Side::Unstaged { CFocus::Unstaged } else { CFocus::Staged };
                }
                _ => return false,
            },
            CFocus::Unstaged | CFocus::Staged => {
                let side = self.r.changes.side;
                let sel = self.r.changes.sel;
                let n = self.side_len(side);
                match k {
                    Key::Up | Key::Char('k') => {
                        if sel == 0 && side == Side::Staged {
                            let m = self.side_len(Side::Unstaged);
                            if m > 0 {
                                self.select_change(Side::Unstaged, m - 1);
                            }
                        } else {
                            self.select_change(side, sel.saturating_sub(1));
                        }
                    }
                    Key::Down | Key::Char('j') => {
                        if sel + 1 >= n && side == Side::Unstaged && self.side_len(Side::Staged) > 0 {
                            self.select_change(Side::Staged, 0);
                        } else {
                            self.select_change(side, sel + 1);
                        }
                    }
                    Key::ShiftUp => self.pick_change(side, sel.saturating_sub(1), true),
                    Key::ShiftDown => self.pick_change(side, sel + 1, true),
                    Key::Ctrl('a') => self.pick_all_changes(),
                    Key::Esc if !self.r.changes.multi.is_empty() => self.clear_picks(),
                    Key::Home => self.select_change(side, 0),
                    Key::End => self.select_change(side, usize::MAX),
                    Key::PageUp => self.select_change(side, sel.saturating_sub(10)),
                    Key::PageDown => self.select_change(side, sel + 10),
                    Key::Char(' ') | Key::Enter => self.toggle_selected(),
                    Key::Right => self.r.changes.focus = CFocus::Diff,
                    Key::Tab => {
                        let other = if side == Side::Unstaged { Side::Staged } else { Side::Unstaged };
                        if side == Side::Unstaged && self.side_len(other) > 0 {
                            self.select_change(other, 0);
                        } else {
                            self.r.changes.focus = CFocus::Subject;
                        }
                    }
                    Key::BackTab => self.r.changes.focus = CFocus::Desc,
                    Key::Delete => self.discard_selected(),
                    Key::Char('i') if self.selected_entry().is_some_and(|e| e.untracked()) => self.ignore_selected(),
                    // A conflicted file: the resolver's keys work from the list too.
                    Key::Char('o' | 't' | 'b' | 'B' | 'e')
                        if self.r.changes.conflict.is_some() && self.selected_entry().is_some_and(|e| e.conflicted) =>
                    {
                        self.r.changes.focus = CFocus::Diff;
                        self.conflict_key(k);
                    }
                    Key::Char(c) if c.is_alphanumeric() => {
                        // Typing starts the commit subject.
                        self.r.changes.focus = CFocus::Subject;
                        self.r.changes.subject.insert(c.encode_utf8(&mut [0; 4]));
                    }
                    _ => return false,
                }
            }
        }
        self.changes_dirty();
        true
    }

    fn scroll_change_diff(&mut self, d: i64) {
        let n = match self.r.changes.diff.clone() {
            Some(diff) if self.changes_split() => {
                let (p, _) = self.diff_meta(&diff);
                Self::split_rows(&diff, &p).len()
            }
            Some(diff) => diff.lines.len(),
            None => 0,
        };
        let top = (self.r.changes.diff_top as i64 + d).clamp(0, n.saturating_sub(1) as i64) as usize;
        if top != self.r.changes.diff_top {
            self.r.changes.diff_top = top;
            let r = self.changes_layout().diff;
            self.damage.rects.push(r);
        }
    }

    /// The strip shows (a text diff, not the AI pane or the resolver).
    fn changes_strip_live(&self) -> bool {
        self.r.changes.ai.is_none()
            && self.r.changes.conflict.is_none()
            && self.r.changes.diff.as_ref().is_some_and(|d| !d.binary)
    }

    /// A click or drag on the Local Changes diff's strip scrolls there.
    pub(super) fn changes_strip_click(&mut self, y: i32) {
        let Some(d) = self.r.changes.diff.clone() else { return };
        let split = self.changes_split();
        let n = self.rows_of(&d, split);
        let top = self.strip_top(self.r.changes.strip, y, n);
        if n > 0 && top != self.r.changes.diff_top {
            self.r.changes.diff_top = top;
            let r = self.changes_layout().diff;
            self.damage.rects.push(r);
        }
    }

    pub(super) fn changes_wheel(&mut self, x: i32, y: i32, n: i64) {
        let l = self.changes_layout();
        if l.diff.contains(x, y) {
            if self.r.changes.ai.is_some() {
                return self.ai_wheel(n);
            }
            if self.r.changes.conflict.is_some() {
                return self.conflict_wheel(n);
            }
            return self.scroll_change_diff(n);
        }
        for side in [Side::Unstaged, Side::Staged] {
            let i = side_ix(side);
            if l.lists[i].contains(x, y) {
                let len = self.side_len(side);
                let fit = (l.lists[i].h / self.change_row_h().max(1)).max(1) as usize;
                let t = &mut self.r.changes.tops[i];
                *t = (*t as i64 + n).clamp(0, len.saturating_sub(fit) as i64) as usize;
                self.changes_dirty();
            }
        }
    }

    pub(super) fn change_hit_at(&self, x: i32, y: i32) -> Option<usize> {
        if !self.r.changes_view {
            return None;
        }
        self.r.changes.hits.iter().position(|h| h.0.contains(x, y))
    }

    /// The keys go to a file list of Local Changes, with nothing over it.
    pub(super) fn files_have_keys(&self) -> bool {
        self.r.changes_view
            && matches!(self.r.changes.focus, CFocus::Unstaged | CFocus::Staged)
            && !matches!(self.focus, Focus::Side | Focus::SideFilter)
            && self.dialog.is_none()
            && self.menu.is_none()
            && self.palette.is_none()
            && self.settings_view.is_none()
            && self.agent_view.is_none()
    }

    pub(super) fn change_hit_is_text(&self, i: usize) -> bool {
        matches!(self.r.changes.hits.get(i), Some((_, CHit::Subject | CHit::Desc)))
    }

    /// A click in the view; false when it was outside.
    pub(super) fn changes_click(&mut self, x: i32, y: i32) -> bool {
        let l = self.changes_layout();
        if !l.area.contains(x, y) {
            return false;
        }
        if self.r.changes.diff.is_some() && self.r.changes.strip.contains(x, y) && self.changes_strip_live() {
            self.strip_drag = Some(super::StripDrag::Changes);
            self.changes_strip_click(y);
            return true;
        }
        let hit = self.r.changes.hits.iter().find(|h| h.0.contains(x, y)).map(|h| h.1);
        let in_diff = self.r.changes.focus == CFocus::Diff;
        let (ctrl, shift) = std::mem::take(&mut self.click_mods);
        match hit {
            Some(CHit::Row(side, i)) if ctrl || shift => self.pick_change(side, i, shift),
            Some(CHit::Row(side, i)) => {
                if self.r.changes.side == side && self.r.changes.sel == i && self.double_click_on(x, y) {
                    self.toggle_selected();
                } else {
                    self.select_change(side, i);
                }
            }
            Some(CHit::StageAll) => self.stage_all(true),
            Some(CHit::UnstageAll) => self.stage_all(false),
            Some(CHit::Hunk(h)) => self.toggle_hunk(h),
            Some(CHit::DiscardHunk(h)) => self.discard_hunk(h),
            Some(CHit::DiscardLines) => self.discard_picked(),
            Some(CHit::Layout) => self.set_changes_split(!self.diff_split),
            Some(CHit::Whitespace) => self.apply_diff_bar(diff_view::DiffBar::Whitespace),
            Some(CHit::Subject) => self.r.changes.focus = CFocus::Subject,
            Some(CHit::Desc) => self.r.changes.focus = CFocus::Desc,
            Some(CHit::SkipHooks) => self.r.changes.skip_hooks = !self.r.changes.skip_hooks,
            Some(CHit::MessageOptions) => {
                let b =
                    self.r.changes.hits.iter().find(|h| h.1 == CHit::MessageOptions).map_or(Rect::default(), |h| h.0);
                let items = self.message_menu();
                self.open_menu(b.x, b.bottom(), items);
                return true;
            }
            Some(CHit::DropSignOff) => self.message_act(message::MessageAct::SignOff(false)),
            Some(CHit::DropCoAuthor(i)) => {
                if let Some(p) = self.r.changes.co_authors.get(i).cloned() {
                    self.message_act(message::MessageAct::RemoveCoAuthor(p));
                }
            }
            Some(CHit::ListOptions) => {
                let hide = self.hide_untracked();
                let (b, _) = *self
                    .r
                    .changes
                    .hits
                    .iter()
                    .find(|h| h.1 == CHit::ListOptions)
                    .unwrap_or(&(Rect::default(), CHit::ListOptions));
                let shown = self.show_ignored();
                let items = vec![
                    super::menu::MenuItem {
                        label: if hide { "Show untracked files".into() } else { "✓ Show untracked files".into() },
                        act: Some(super::menu::MenuAct::HideUntracked(!hide)),
                        danger: false,
                    },
                    super::menu::MenuItem {
                        label: if shown { "✓ Show ignored files".into() } else { "Show ignored files".into() },
                        act: Some(super::menu::MenuAct::ShowIgnored(!shown)),
                        danger: false,
                    },
                ];
                self.open_menu(b.x, b.bottom(), items);
                return true;
            }
            Some(CHit::PushAfter) => self.set_push_after(!self.push_after_commit()),
            Some(CHit::Ai) => self.ai_draft(),
            Some(CHit::AiButton(h)) => self.ai_button(h),
            Some(CHit::StageLines) => self.stage_picked(),
            Some(CHit::Amend) => {
                let on = !self.r.changes.amend;
                self.set_amend(on);
            }
            Some(CHit::Commit) => self.commit_changes(),
            Some(CHit::Conflict(h)) => self.conflict_click(h),
            None if l.diff.contains(x, y) => {
                self.r.changes.focus = CFocus::Diff;
                if let Some(i) = self.changes_diff_line_at(x, y) {
                    self.r.changes.line = i;
                    self.toggle_pick(i);
                }
            }
            None => {}
        }
        self.changes_dirty();
        if in_diff != (self.r.changes.focus == CFocus::Diff) {
            self.changes_diff_dirty();
        }
        true
    }

    /// The click that just happened was a double click.
    fn double_click_on(&self, _x: i32, _y: i32) -> bool {
        self.double
    }

    fn change_hot(&self, hits_len: usize) -> bool {
        self.is_hot(Hot::Change(hits_len))
    }

    pub(super) fn paint_changes(&mut self, cv: &mut Canvas) {
        let l = self.changes_layout();
        let mut hits: Vec<(Rect, CHit)> = Vec::new();
        let (ui, semi, mono) = (self.f.ui, self.f.semi, self.f.mono);
        cv.fill(l.left, BG());
        if l.banner.h > 0 {
            self.paint_op_banner(cv, l.banner, &mut hits);
        }
        cv.fill(Rect::new(l.left.right() - 1, l.left.y, 1, l.left.h), BORDER());
        let loading = self.r.changes.status.is_none();
        let rh = self.change_row_h();
        for side in [Side::Unstaged, Side::Staged] {
            let i = side_ix(side);
            let (head, list) = (l.heads[i], l.lists[i]);
            let n_side = self.side_len(side);
            cv.fill(head, BG());
            cv.fill(Rect::new(head.x, head.bottom() - 1, head.w, 1), BORDER_SOFT());
            let base = (head.y as f32 + head.h as f32 / 2.0 + self.pf(4.5)).round();
            let title = if side == Side::Unstaged { "Unstaged" } else { "Staged" };
            let e = self.te.draw(
                cv,
                semi,
                self.pf(12.0),
                head.x as f32 + self.pf(14.0),
                base,
                title,
                TEXT_2(),
                self.pf(120.0),
            );
            let picked = self.picked_on(side);
            let count = match (loading, picked) {
                (true, _) => "…".to_string(),
                (false, 0) => n_side.to_string(),
                (false, k) => format!("{k} of {n_side} selected"),
            };
            self.te.draw(cv, ui, self.pf(11.5), e + self.pf(8.0), base, &count, TEXT_4(), self.pf(140.0));
            // Stage all / Unstage all, or only the picked files.
            let (verb, hit) =
                if side == Side::Unstaged { ("Stage", CHit::StageAll) } else { ("Unstage", CHit::UnstageAll) };
            let label = if picked > 0 { format!("{verb} {picked} files") } else { format!("{verb} all") };
            let bw = self.te.measure(semi, self.pf(11.5), &label) + self.pf(20.0);
            let b = Rect::new(
                head.right() - self.px(10.0) - bw as i32,
                head.y + self.px(4.0),
                bw as i32,
                head.h - self.px(8.0),
            );
            if side == Side::Unstaged {
                let ow = self.px(24.0);
                let ob = Rect::new(b.x - self.px(4.0) - ow, b.y, ow, b.h);
                if self.is_hot(Hot::Change(hits.len())) {
                    cv.fill_round(ob, self.pf(5.0), CONTROL_HOVER());
                }
                let (cx, cy) = (ob.x as f32 + ob.w as f32 / 2.0, ob.y as f32 + ob.h as f32 / 2.0);
                for k in [-1.0f32, 0.0, 1.0] {
                    cv.fill_circle(cx + k * self.pf(4.0), cy, self.pf(1.3), TEXT_3());
                }
                hits.push((ob, CHit::ListOptions));
                let hidden = self.r.changes.hidden_untracked;
                if hidden > 0 {
                    let t = format!("{hidden} untracked hidden");
                    let tw = self.te.measure(ui, self.pf(11.0), &t);
                    self.te.draw(cv, ui, self.pf(11.0), ob.x as f32 - tw - self.pf(10.0), base, &t, TEXT_4(), tw + 2.0);
                }
            }
            if n_side > 0 {
                let hot = Hot::Change(hits.len());
                if self.is_hot(hot) {
                    cv.fill_round(b, self.pf(5.0), CONTROL_HOVER());
                }
                let fg = if self.is_hot(hot) { TEXT() } else { TEXT_3() };
                self.te.draw(cv, semi, self.pf(11.5), b.x as f32 + self.pf(10.0), base - self.pf(0.5), &label, fg, bw);
                hits.push((b, hit));
            }
            // Rows.
            cv.fill(list, BG());
            if n_side == 0 && !loading {
                let t = if side == Side::Unstaged {
                    "No changes in the working tree"
                } else {
                    "Nothing staged · Space stages the selected file"
                };
                self.te.draw(
                    cv,
                    ui,
                    self.pf(12.0),
                    list.x as f32 + self.pf(16.0),
                    list.y as f32 + self.pf(22.0),
                    t,
                    TEXT_3(),
                    list.w as f32,
                );
            }
            let fit = (list.h / rh.max(1)).max(0) as usize;
            let top = self.r.changes.tops[i].min(n_side.saturating_sub(fit.max(1)));
            let old = cv.set_clip(cv.clip().intersect(list));
            let shown = self.side_rows(side, top, fit + 1);
            for (k, en) in shown.iter().enumerate().map(|(j, e)| (j + top, e)) {
                let ry = list.y + (k - top) as i32 * rh;
                let row = Rect::new(list.x + self.px(6.0), ry, list.w - self.px(12.0), rh);
                let selected = self.r.changes.side == side && self.r.changes.sel == k;
                let picked = picked > 0 && self.r.changes.multi.contains(&*en.path);
                let focused = matches!(
                    (self.r.changes.focus, side),
                    (CFocus::Unstaged, Side::Unstaged) | (CFocus::Staged, Side::Staged)
                );
                if selected {
                    cv.fill_round(row, self.pf(6.0), if focused { BG_SELECT() } else { BG_SELECT_DIM() });
                } else if picked {
                    cv.fill_round(row, self.pf(6.0), BG_SELECT_DIM());
                } else if self.change_hot(hits.len()) {
                    cv.fill_round(row, self.pf(6.0), BG_HOVER());
                }
                if picked {
                    // An accent bar on the left edge, as in the sidebar.
                    let bar = Rect::new(row.x, row.y + self.px(5.0), self.px(3.0).max(2), row.h - self.px(10.0));
                    cv.fill_round(bar, self.pf(1.5), ACCENT());
                }
                let cy = ry as f32 + rh as f32 / 2.0;
                let b = (cy + self.pf(4.5)).round();
                let letter = en.letter(side);
                let sc = match letter {
                    b'A' => ADD(),
                    b'D' => DEL(),
                    b'R' | b'C' => REN(),
                    b'U' => DEL(),
                    b'I' => TEXT_4(),
                    _ => MOD(),
                };
                let badge = Rect::new(row.x + self.px(8.0), (cy - self.pf(8.0)) as i32, self.px(16.0), self.px(16.0));
                let ls = (letter as char).to_string();
                let lw = self.te.measure(semi, self.pf(11.0), &ls);
                self.te.draw(
                    cv,
                    semi,
                    self.pf(11.0),
                    badge.x as f32 + (badge.w as f32 - lw) / 2.0,
                    b - self.pf(0.5),
                    &ls,
                    sc,
                    self.pf(16.0),
                );
                let (dir, name) = match en.path.rsplit_once('/') {
                    Some((d, n)) => (d.to_string(), n.to_string()),
                    None => (String::new(), en.path.to_string()),
                };
                let nx = badge.right() as f32 + self.pf(8.0);
                let e2 =
                    self.te.draw(cv, ui, self.pf(12.5), nx, b, &name, TEXT(), row.right() as f32 - nx - self.pf(8.0));
                if !dir.is_empty() {
                    self.te.draw(
                        cv,
                        ui,
                        self.pf(11.5),
                        e2 + self.pf(8.0),
                        b,
                        &dir,
                        TEXT_4(),
                        row.right() as f32 - e2 - self.pf(16.0),
                    );
                }
                hits.push((row.intersect(list), CHit::Row(side, k)));
            }
            // A scroll thumb when the list is longer than its pane (in the
            // gap right of the rows).
            if fit > 0 && n_side > fit {
                let th = ((list.h as f32 * fit as f32 / n_side as f32) as i32).max(self.px(20.0));
                let ty = list.y + ((list.h - th) as f32 * top as f32 / (n_side - fit) as f32) as i32;
                cv.fill_round(
                    Rect::new(list.right() - self.px(5.0), ty, self.px(3.0), th),
                    self.pf(1.5),
                    BORDER_HOVER(),
                );
            }
            cv.set_clip(old);
        }
        self.paint_commit_box(cv, l.commit, &mut hits);
        self.paint_changes_diff(cv, l.diff, &mut hits);
        self.r.changes.hits = hits;
        let _ = mono;
    }

    fn paint_commit_box(&mut self, cv: &mut Canvas, r: Rect, hits: &mut Vec<(Rect, CHit)>) {
        let (ui, semi) = (self.f.ui, self.f.semi);
        cv.fill(r, BG());
        cv.fill(Rect::new(r.x, r.y, r.w - 1, 1), BORDER_SOFT());
        let pad = self.px(12.0);
        let focus = self.r.changes.focus;
        // When the checkboxes, AI and Commit don't fit in one line, the
        // checkboxes get a line of their own above the buttons.
        let (two_rows, cramped) = {
            let cb = |ui_: &mut Ui, t: &str| ui_.te.measure(ui, ui_.pf(12.5), t) + ui_.pf(38.0);
            let boxes = cb(self, "Amend") + cb(self, "Skip hooks") + cb(self, "Push") + self.pf(28.0);
            let ai = self.te.measure(semi, self.pf(12.0), "AI") + self.pf(26.0);
            let commit = self.te.measure(semi, self.pf(12.5), "Commit and push")
                + self.te.measure(ui, self.pf(10.5), "Ctrl ↵")
                + self.pf(48.0);
            let room = (r.w - 2 * pad) as f32;
            (boxes + ai + commit > room, boxes > room)
        };
        let row2 = if two_rows { self.px(36.0) } else { 0 };
        let chips = if self.has_message_chips() { self.px(CHIPS_ROW) } else { 0 };
        // Subject.
        let sf = Rect::new(r.x + pad, r.y + pad, r.w - 2 * pad, self.px(32.0));
        let on = focus == CFocus::Subject;
        let border = if on {
            ACCENT()
        } else if self.change_hot(hits.len()) {
            BORDER_HOVER()
        } else {
            BORDER_SOFT()
        };
        cv.round_border(sf, self.pf(6.0), border, BG_INPUT());
        let sb = (sf.y as f32 + sf.h as f32 / 2.0 + self.pf(4.5)).round();
        let tx = sf.x as f32 + self.pf(10.0);
        let maxw = sf.w as f32 - self.pf(60.0);
        let subject = self.r.changes.subject.clone();
        if subject.text().is_empty() {
            let ph = if self.r.changes.amend {
                "Subject (amend keeps the last one)"
            } else {
                "Commit subject · Ctrl+R recent messages"
            };
            self.te.draw(cv, ui, self.pf(12.5), tx, sb, ph, TEXT_4(), maxw);
        } else {
            if subject.all_selected() {
                let w = self.te.measure(ui, self.pf(12.5), subject.text()).min(maxw);
                cv.fill_round(
                    Rect::new(tx as i32 - 2, sf.y + self.px(6.0), w as i32 + 4, sf.h - self.px(12.0)),
                    self.pf(3.0),
                    BG_TEXT_SELECT(),
                );
            }
            self.te.draw(cv, semi, self.pf(12.5), tx, sb, subject.text(), TEXT(), maxw);
        }
        if on {
            let cx = tx + self.te.measure(semi, self.pf(12.5), &subject.text()[..subject.cursor()]);
            cv.fill(Rect::new(cx as i32 + 1, sf.y + self.px(7.0), self.px(1.5).max(1), sf.h - self.px(14.0)), ACCENT());
        }
        // Subject length: Git convention is 50, a hard look at 72.
        let n = subject.text().chars().count();
        if n > 0 {
            let s = n.to_string();
            let c = if n > 72 {
                DEL()
            } else if n > 50 {
                MOD()
            } else {
                TEXT_4()
            };
            let w = self.te.measure(ui, self.pf(11.0), &s);
            self.te.draw(cv, ui, self.pf(11.0), sf.right() as f32 - w - self.pf(10.0), sb, &s, c, w + 2.0);
        }
        hits.push((sf, CHit::Subject));
        // Description.
        let df = Rect::new(
            sf.x,
            sf.bottom() + self.px(8.0),
            sf.w,
            r.bottom() - sf.bottom() - self.px(8.0) - self.px(50.0) - row2 - chips,
        );
        let on = focus == CFocus::Desc;
        let border = if on {
            ACCENT()
        } else if self.change_hot(hits.len()) {
            BORDER_HOVER()
        } else {
            BORDER_SOFT()
        };
        cv.round_border(df, self.pf(6.0), border, BG_INPUT());
        let desc = self.r.changes.desc.clone();
        let lh = self.pf(18.0);
        let old = cv.set_clip(cv.clip().intersect(df.inset(self.px(2.0), self.px(2.0))));
        if desc.is_empty() && !on {
            self.te.draw(
                cv,
                ui,
                self.pf(12.5),
                tx,
                df.y as f32 + self.pf(20.0),
                "Description (optional) · Ctrl+Enter commits",
                TEXT_4(),
                maxw,
            );
        } else {
            let fit = ((df.h as f32 - self.pf(8.0)) / lh).max(1.0) as usize;
            let (row, col) = desc.cursor();
            let first = row.saturating_sub(fit.saturating_sub(1));
            for (k, line) in desc.lines().iter().enumerate().skip(first).take(fit) {
                let y = df.y as f32 + self.pf(20.0) + (k - first) as f32 * lh;
                self.te.draw(
                    cv,
                    ui,
                    self.pf(12.5),
                    tx,
                    y,
                    line,
                    if desc.all_selected() { ACCENT_FG() } else { TEXT_2() },
                    df.w as f32 - self.pf(20.0),
                );
                if on && k == row {
                    let cx = tx + self.te.measure(ui, self.pf(12.5), &line[..col.min(line.len())]);
                    cv.fill(
                        Rect::new(cx as i32 + 1, (y - self.pf(13.0)) as i32, self.px(1.5).max(1), self.px(17.0)),
                        ACCENT(),
                    );
                }
            }
        }
        cv.set_clip(old);
        hits.push((df, CHit::Desc));
        if chips > 0 {
            let row = Rect::new(sf.x, df.bottom() + self.px(8.0), sf.w, self.px(24.0));
            self.paint_message_chips(cv, row, hits);
        }
        // Amend and Commit.
        let by = r.bottom() - self.px(42.0);
        let cby = by - row2;
        let amend = self.r.changes.amend;
        let hot = self.change_hot(hits.len());
        let ab = self.checkbox(cv, sf.x, cby, "Amend", amend, hot);
        hits.push((ab, CHit::Amend));
        // Skipping the hooks, and pushing after the commit. In a narrow column
        // only one of them fits: skipping when it is on, since the button
        // says that it pushes. Both are always in the message's options, too.
        let (skip, push) = (self.r.changes.skip_hooks, self.push_after_commit());
        let boxes = [("Skip hooks", skip, CHit::SkipHooks), ("Push", push, CHit::PushAfter)];
        let mut hb = ab;
        for (label, on, hit) in boxes {
            if cramped && (hit == CHit::SkipHooks) != skip {
                continue;
            }
            let hot = self.change_hot(hits.len());
            hb = self.checkbox(cv, hb.right() + self.px(4.0), cby, label, on, hot);
            hits.push((hb, hit));
        }
        // The message's options.
        let hb = Rect::new(hb.right() + self.px(2.0), cby + self.px(3.0), self.px(24.0), self.px(24.0));
        if self.change_hot(hits.len()) {
            cv.fill_round(hb, self.pf(5.0), CONTROL_HOVER());
        }
        let (cx, cy) = (hb.x as f32 + hb.w as f32 / 2.0, hb.y as f32 + hb.h as f32 / 2.0);
        for k in [-1.0f32, 0.0, 1.0] {
            cv.fill_circle(cx + k * self.pf(4.0), cy, self.pf(1.3), TEXT_3());
        }
        hits.push((hb, CHit::MessageOptions));
        // AI draft: a message from the staged changes.
        let hot = self.change_hot(hits.len());
        // The commit button's width first: "AI draft" shortens to "AI"
        // rather than run into it.
        let staged_n = self.side_len(Side::Staged);
        let commit_label = match self.r.changes.busy {
            Some(v) => format!("{v}…"),
            None if amend && push => "Amend and push".to_string(),
            None if amend => "Amend commit".to_string(),
            None if push => "Commit and push".to_string(),
            None if staged_n == 1 => "Commit 1 file".to_string(),
            None => format!("Commit {staged_n} files"),
        };
        let commit_w = self.te.measure(semi, self.pf(12.5), &commit_label)
            + self.te.measure(ui, self.pf(10.5), "Ctrl ↵")
            + self.pf(40.0);
        let commit_x = r.right() as f32 - pad as f32 - commit_w;
        let full = self.te.measure(semi, self.pf(12.0), "AI draft") + self.pf(20.0);
        // On a line of its own the AI button starts at the left edge.
        let ax = if two_rows { sf.x } else { hb.right() + self.px(6.0) };
        let label = if ax as f32 + full + self.pf(8.0) <= commit_x { "AI draft" } else { "AI" };
        let aw = self.te.measure(semi, self.pf(12.0), label) + self.pf(20.0);
        let air = Rect::new(ax, by, aw as i32, self.px(30.0));
        let (bg, border) = if hot { (CONTROL_HOVER(), BORDER_HOVER()) } else { (BG_PANEL(), BORDER_SOFT()) };
        cv.round_border(air, self.pf(6.0), border, bg);
        self.te.draw(
            cv,
            semi,
            self.pf(12.0),
            air.x as f32 + self.pf(10.0),
            (air.y as f32 + self.pf(20.0)).round(),
            label,
            if hot { TEXT() } else { TEXT_3() },
            aw,
        );
        hits.push((air, CHit::Ai));
        let ab = air;
        let staged = self.side_len(Side::Staged);
        let label = match self.r.changes.busy {
            Some(v) => format!("{v}…"),
            None if amend && push => "Amend and push".to_string(),
            None if amend => "Amend commit".to_string(),
            None if push => "Commit and push".to_string(),
            None if staged == 1 => "Commit 1 file".to_string(),
            None => format!("Commit {staged} files"),
        };
        let can = self.r.changes.busy.is_none() && self.r.changes.conflicts == 0 && (staged > 0 || amend);
        let kc = "Ctrl ↵";
        let kw = self.te.measure(ui, self.pf(10.5), kc);
        let w = self.te.measure(semi, self.pf(12.5), &label) + kw + self.pf(40.0);
        let cb = Rect::new(r.right() - pad - w as i32, by, w as i32, self.px(30.0));
        // One main action: while a commit is being edited that is Continue,
        // which takes the changes and the message along.
        let h = Hot::Change(hits.len());
        let (bg, border, fg) = if can && amend && self.editing_commit() {
            let (bg, border) = self.control_colors(h, BG_PANEL(), BORDER_SOFT());
            (bg, border, TEXT_2())
        } else {
            let (bg, fg) = self.primary_colors(h, can);
            (bg, bg, fg)
        };
        cv.round_border(cb, self.pf(6.0), border, bg);
        self.te.draw(
            cv,
            semi,
            self.pf(12.5),
            cb.x as f32 + self.pf(14.0),
            (cb.y as f32 + self.pf(20.0)).round(),
            &label,
            fg,
            w,
        );
        self.te.draw(
            cv,
            ui,
            self.pf(10.5),
            cb.right() as f32 - kw - self.pf(10.0),
            (cb.y as f32 + self.pf(19.5)).round(),
            kc,
            fg,
            kw + 2.0,
        );
        if can {
            hits.push((cb, CHit::Commit));
        }
        if let Some(e) = self.r.changes.error.clone() {
            let ex = ab.right() as f32 + self.pf(8.0);
            self.te.draw(
                cv,
                ui,
                self.pf(11.5),
                ex,
                (by as f32 + self.pf(20.0)).round(),
                &e,
                DEL(),
                cb.x as f32 - ex - self.pf(8.0),
            );
        }
    }

    /// A checkbox with its label; returns its whole hit area.
    pub(super) fn checkbox(&mut self, cv: &mut Canvas, x: i32, y: i32, label: &str, on: bool, hot: bool) -> Rect {
        let ui = self.f.ui;
        let tw = self.te.measure(ui, self.pf(12.5), label);
        let r = Rect::new(x, y, self.px(34.0) + tw as i32, self.px(30.0));
        if hot {
            cv.fill_round(r, self.pf(6.0), BG_HOVER());
        }
        let bx = Rect::new(r.x + self.px(8.0), r.y + self.px(8.0), self.px(14.0), self.px(14.0));
        let rad = self.pf(crate::theme::metrics().radius_sm);
        if on {
            cv.fill_round(bx, rad, ACCENT());
            let (x0, y0) = (bx.x as f32, bx.y as f32);
            cv.stroke(
                &[
                    (x0 + self.pf(3.0), y0 + self.pf(7.5)),
                    (x0 + self.pf(6.0), y0 + self.pf(10.5)),
                    (x0 + self.pf(11.0), y0 + self.pf(4.0)),
                ],
                self.pf(1.8),
                ACCENT_TEXT(),
            );
        } else {
            cv.round_border(bx, rad, if hot { BORDER_HOVER() } else { BORDER_STRONG() }, BG_INPUT());
        }
        let b = (r.y as f32 + self.pf(20.0)).round();
        let lc = if on || hot { TEXT() } else { TEXT_3() };
        self.te.draw(cv, ui, self.pf(12.5), bx.right() as f32 + self.pf(8.0), b, label, lc, tw + 2.0);
        r
    }

    fn paint_changes_diff(&mut self, cv: &mut Canvas, r: Rect, hits: &mut Vec<(Rect, CHit)>) {
        if self.r.changes.ai.is_some() {
            return self.paint_ai(cv, r, hits);
        }
        if self.selected_entry().is_some_and(|e| e.conflicted) {
            return self.paint_conflict(cv, r, hits);
        }
        let (ui, semi) = (self.f.ui, self.f.semi);
        cv.fill(r, BG());
        let bar = Rect::new(r.x, r.y, r.w, self.px(32.0));
        cv.fill(Rect::new(bar.x, bar.bottom() - 1, bar.w, 1), BORDER_SOFT());
        let base = (bar.y as f32 + bar.h as f32 / 2.0 + self.pf(4.5)).round();
        let pad = self.pf(16.0);
        let side = self.r.changes.side;
        let sel = self.selected_entry();
        let title = sel.as_ref().map_or_else(String::new, |e| e.path.to_string());
        let focus = self.r.changes.focus == CFocus::Diff;
        // With lines picked, the bar is about them: staging and discarding
        // take the place of the view's switches.
        let n = self.r.changes.picked.len();
        let picks = (n > 0).then(|| {
            let verb = if side == Side::Unstaged { "Stage" } else { "Unstage" };
            let label = format!("{verb} {n} line{} (S)", if n == 1 { "" } else { "s" });
            let w = self.te.measure(semi, self.pf(11.5), &label) + self.pf(22.0);
            let b = Rect::new(r.right() - self.px(16.0) - w as i32, r.y + self.px(4.0), w as i32, self.px(24.0));
            let discard = (side == Side::Unstaged).then(|| {
                let w = self.te.measure(semi, self.pf(11.5), "Discard…") + self.pf(20.0);
                Rect::new(b.x - self.px(6.0) - w as i32, b.y, w as i32, b.h)
            });
            (label, b, discard)
        });
        // Unified or split: the history's switch (FF-35). Only the other
        // layout is a target.
        let (y, h) = (bar.y + self.px(4.0), bar.h - self.px(8.0));
        let mut left = picks.as_ref().map_or(r.right(), |p| p.2.unwrap_or(p.1).x) as f32;
        if picks.is_none() {
            let id = Hot::Change(hits.len());
            let none = Hot::Change(usize::MAX);
            let ids = if self.diff_split { (id, none) } else { (none, id) };
            let (r_u, r_s, track_x) = self.paint_split_track(cv, r.right() - self.px(16.0), y, h, ids);
            hits.push((if self.diff_split { r_u } else { r_s }, CHit::Layout));
            left = track_x as f32;
        }
        // Whitespace toggle: quiet ghost at rest, highlighted when active.
        let ws = self.diff_opts.ignore_whitespace;
        let wt = if ws { "Whitespace ignored" } else { "Ignore whitespace" };
        let ww = self.te.measure(semi, self.pf(11.5), wt) + self.pf(14.0);
        let ws_btn = Rect::new(left as i32 - self.px(4.0) - ww as i32, y, ww as i32, h);
        if picks.is_none() && ws_btn.x > r.x + self.px(180.0) {
            let hot = Hot::Change(hits.len());
            if ws {
                cv.fill_round(ws_btn, self.pf(5.0), BG_CHOSEN());
            } else if self.is_hot(hot) {
                cv.fill_round(ws_btn, self.pf(5.0), CONTROL_HOVER());
            }
            let wc = if ws || self.is_hot(hot) { TEXT() } else { TEXT_3() };
            self.te.draw(cv, semi, self.pf(11.5), ws_btn.x as f32 + self.pf(7.0), base, wt, wc, ww);
            hits.push((ws_btn, CHit::Whitespace));
            left = ws_btn.x as f32;
        }
        if ws && picks.is_none() {
            let hint = "show whitespace to stage hunks or lines";
            let hw = self.te.measure(ui, self.pf(11.0), hint);
            let hint_right = left - self.pf(12.0);
            if hint_right - hw > r.x as f32 + self.pf(220.0) {
                self.te.draw(cv, ui, self.pf(11.0), hint_right - hw, base, hint, TEXT_4(), hw + 2.0);
                left = hint_right - hw;
            }
        }
        let title_w = (left - r.x as f32 - pad - self.pf(8.0)).max(0.0);
        self.te.draw(
            cv,
            semi,
            self.pf(12.5),
            r.x as f32 + pad,
            base,
            &title,
            if focus { ACCENT() } else { TEXT() },
            title_w,
        );
        let body = Rect::new(r.x, bar.bottom(), r.w, r.bottom() - bar.bottom());
        let Some(diff) = self.r.changes.diff.clone() else {
            let t = if sel.is_some() { "Loading the diff…" } else { "Select a file to see its changes" };
            self.te.draw(
                cv,
                ui,
                self.pf(12.5),
                r.x as f32 + pad,
                body.y as f32 + self.pf(26.0),
                t,
                TEXT_4(),
                r.w as f32,
            );
            return;
        };
        if sel.as_ref().is_some_and(|e| e.conflicted) {
            self.te.draw(
                cv,
                ui,
                self.pf(12.5),
                r.x as f32 + pad,
                body.y as f32 + self.pf(26.0),
                "Conflicted: resolve it in your merge tool, then stage it (the resolver comes with FF-42)",
                MOD(),
                r.w as f32,
            );
            return;
        }
        // No hunk buttons while whitespace is ignored: the shown hunks are
        // not the ones staging applies.
        let hunks = (!ws).then_some(side);
        let top = self.r.changes.diff_top;
        let split = self.changes_split();
        let buttons = if split {
            self.paint_diff_split(cv, body, &diff, top, hunks, hits.len())
        } else {
            self.paint_diff_body(cv, body, &diff, top, hunks, hits.len())
        };
        self.r.changes.strip =
            if diff.binary { Rect::default() } else { self.paint_strip_of(cv, body, &diff, top, split) };
        // Picked lines and the line cursor, over the painted lines (side
        // by side: at the left edge of their half).
        let lh = self.code_lh();
        let focus = self.r.changes.focus == CFocus::Diff;
        let picked: Vec<usize> = self.r.changes.picked.iter().copied().collect();
        for i in picked.iter().copied().chain(focus.then_some(self.r.changes.line)) {
            let at = if split {
                self.split_line_rect(&diff, top, body, i).map(|r| (r.x, r.y, r.h))
            } else {
                self.diff_line_y(&diff, top, body, i).map(|(y, h)| (body.x, y, h))
            };
            let Some((x, y, h)) = at else { continue };
            let c = if picked.contains(&i) { ACCENT() } else { BORDER_HOVER() };
            cv.fill(Rect::new(x, y, self.px(3.0), h), c);
            if picked.contains(&i) && !split {
                cv.fill_circle(x as f32 + self.pf(12.0), y as f32 + lh as f32 / 2.0, self.pf(3.0), ACCENT());
            }
        }
        if let Some((label, b, discard)) = picks {
            let hot = Hot::Change(hits.len() + buttons.len());
            if let Some(d) = discard {
                let over = self.is_hot(Hot::Change(hits.len() + buttons.len() + 1));
                let (bg, border) = if over { (DEL_BG(), DEL()) } else { (BG(), DANGER_BORDER()) };
                cv.round_border(d, self.pf(6.0), border, bg);
                let (x, y) = (d.x as f32 + self.pf(10.0), (d.y as f32 + self.pf(16.5)).round());
                self.te.draw(cv, semi, self.pf(11.5), x, y, "Discard…", DEL_TEXT(), d.w as f32);
            }
            let (bg, border) =
                if self.is_hot(hot) { (ACCENT(), ACCENT()) } else { (ACCENT_SOFT_HOVER(), ACCENT_BORDER()) };
            cv.round_border(b, self.pf(6.0), border, bg);
            let fg = if self.is_hot(hot) { ACCENT_TEXT() } else { ACCENT_FG() };
            self.te.draw(
                cv,
                semi,
                self.pf(11.5),
                b.x as f32 + self.pf(11.0),
                (b.y as f32 + self.pf(16.5)).round(),
                &label,
                fg,
                b.w as f32,
            );
            hits.extend(buttons);
            hits.push((b, CHit::StageLines));
            hits.extend(discard.map(|d| (d, CHit::DiscardLines)));
            return;
        }
        hits.extend(buttons);
    }
}

/// Whether `e` shows in `side`'s list.
pub(super) fn in_side(e: &Entry, side: Side) -> bool {
    if side == Side::Staged { e.in_staged() } else { e.in_unstaged() }
}
