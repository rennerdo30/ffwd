//! A comparison in the history (FF-33): what changed from one commit to
//! another, or to the files on disk. While one is shown, everything in the
//! details pane is about it, not about the selected commit.

use super::menu::{MenuAct, MenuItem, NameAct, PatchSrc, item};
use super::*;
use crate::work::DiffFor;
use ffwd_core::diff::{Details, FileChange};
use ffwd_core::tools::DiffOf;

/// From a commit, to a commit or to the working tree (`None`).
pub type Ends = (Oid, Option<Oid>);

/// The row of buttons under the title, and each row that names an end.
pub(super) const CONTROLS_H: f32 = 32.0;
pub(super) const END_H: f32 = 20.0;

impl Ui {
    /// Shows what changed from `a` to `b` in the details pane, whichever view
    /// is open.
    pub(super) fn start_compare(&mut self, a: Oid, b: Option<Oid>) {
        self.close_agents();
        self.leave_changes();
        self.leave_files();
        self.leave_activity();
        self.leave_reflog();
        self.remember_diff_scroll();
        self.r.compare = Some((a, b));
        // A comparison's files have no commit: see `diff::compare`.
        self.r.diff_scroll.retain(|k, _| k.0 != Oid::default());
        self.r.seq += 1;
        self.r.details = None;
        self.r.diff = None;
        self.r.diff_top = 0;
        self.r.sel_file = 0;
        self.r.file_top = 0;
        self.update_details_head();
        self.load_compare((a, b), false);
        self.damage.rects.extend([self.lay.details, self.lay.status]);
    }

    /// The files on disk may have changed: compares again, and keeps what is
    /// on screen until the answer is there.
    pub(super) fn compare_again(&mut self) {
        if let Some(ends @ (_, None)) = self.r.compare
            && self.r.details.is_some()
        {
            self.load_compare(ends, true);
        }
    }

    fn load_compare(&mut self, ends: Ends, again: bool) {
        let (Some(g), Some(t)) = (self.git_for_tab(), self.tabs.get(self.cur_tab)) else { return };
        let sink = (self.sinks)(t.id);
        crate::work::spawn("compare", &sink, move |sink| {
            let result = ffwd_core::diff::compare(&g, ends.0, ends.1).map(Box::new).map_err(|e| e.to_string());
            sink(Msg::Compared { ends, again, result });
        });
    }

    pub(super) fn on_compared(&mut self, ends: Ends, again: bool, result: Result<Box<Details>, String>) {
        if self.r.compare != Some(ends) {
            return;
        }
        match result {
            Ok(d) => {
                // Not cached: these are the details of no commit.
                let shown = self.r.details.as_ref().and_then(|d| d.files.get(self.r.sel_file)).map(|f| f.path.clone());
                let same = shown.filter(|_| again).and_then(|p| d.files.iter().position(|f| f.path == p));
                self.r.details = Some(d);
                match same {
                    Some(i) => {
                        self.r.sel_file = i;
                        self.update_details_head();
                    }
                    None => {
                        self.r.diff = None;
                        self.r.diff_top = 0;
                        self.show_first_file();
                    }
                }
                self.request_diff();
                self.damage.rects.extend([self.lay.details, self.lay.status]);
            }
            Err(e) if again => self.set_notice(format!("Could not compare again: {e}")),
            Err(e) => {
                self.close_compare();
                self.set_notice(format!("Could not compare: {e}"));
            }
        }
    }

    /// Back to the selected commit.
    pub(super) fn close_compare(&mut self) {
        let row = self.r.sel;
        self.r.compare = None;
        self.select(row);
    }

    /// Which diff the selected file shows.
    pub(super) fn diff_for(&self, d: &Details) -> DiffFor {
        match self.r.compare {
            Some((a, b)) => DiffFor::Compare(a, b),
            None => DiffFor::Commit(d.id, d.parents.clone()),
        }
    }

    /// An end as people know it: the branch or tag at that commit, else its
    /// id.
    fn end_name(&self, end: Option<Oid>) -> String {
        let Some(id) = end else { return "the working tree".into() };
        let refs = &self.r.refs.refs;
        let at = self.r.chips.get(&id).into_iter().flatten().filter_map(|&i| refs.get(i as usize));
        at.into_iter().find(|r| r.kind != RefKind::Stash).map_or_else(|| id.short(8), |r| r.name.to_string())
    }

    pub(super) fn compare_title(&self, (a, b): Ends) -> String {
        format!("Changes from {} to {}", self.end_name(Some(a)), self.end_name(b))
    }

    /// The buttons of a comparison and what it is between, from `y` down.
    pub(super) fn paint_compare_head(&mut self, cv: &mut Canvas, (a, b): Ends, x0: f32, mut y: f32, maxw: f32) {
        let (ui, semi, mono) = (self.f.ui, self.f.semi, self.f.mono);
        let mut bx = x0;
        for (k, (label, g)) in [("Swap", Glyph::Reset), ("Close", Glyph::Close)].into_iter().enumerate() {
            // The files on disk are always the newer side.
            if k == 0 && b.is_none() {
                continue;
            }
            let w = self.te.measure(semi, self.pf(11.5), label) + self.pf(32.0);
            let r = Rect::new(bx as i32, (y - self.pf(12.0)) as i32, w as i32, self.px(24.0));
            let hot = self.is_hot(Hot::Compare(k));
            let (bg, border) = if hot { (CONTROL_HOVER(), BORDER_HOVER()) } else { (BG_BAR(), BORDER()) };
            cv.round_border(r, self.pf(5.0), border, bg);
            let cy = r.y as f32 + r.h as f32 / 2.0;
            self.glyph(cv, g, r.x as f32 + self.pf(13.0), cy, self.pf(5.0), TEXT_2());
            let tx = r.x as f32 + self.pf(22.0);
            self.te.draw(cv, semi, self.pf(11.5), tx, (cy + self.pf(4.0)).round(), label, TEXT(), w);
            self.compare_btns[k] = r;
            bx += w + self.pf(8.0);
        }
        y += self.pf(CONTROLS_H);
        let labels = ["From", "To"];
        let lw = labels.iter().map(|l| self.te.measure(ui, self.pf(11.5), l)).fold(0.0, f32::max) + self.pf(10.0);
        for (label, end) in labels.into_iter().zip([Some(a), b]) {
            self.te.draw(cv, ui, self.pf(11.5), x0, y, label, TEXT_4(), lw);
            let (x, right) = (x0 + lw, x0 + maxw);
            match end {
                Some(id) => {
                    let x = self.te.draw(cv, mono, self.pf(11.0), x, y, &id.short(8), TEXT_3(), right - x);
                    let x = x + self.pf(8.0);
                    let c = self.r.by_id.get(&id).and_then(|&i| self.r.commits.get(i as usize)).cloned();
                    if let Some(c) = c {
                        let when = fmt::relative(c.time, self.now, self.r.tz);
                        let ww = self.te.measure(ui, self.pf(11.5), &when);
                        self.te.draw(cv, ui, self.pf(12.5), x, y, &c.subject, TEXT_2(), right - x - ww - self.pf(12.0));
                        self.te.draw(cv, ui, self.pf(11.5), right - ww, y, &when, TEXT_4(), ww + 2.0);
                    }
                }
                None => {
                    let what = "Your files as they are now, new ones too";
                    self.te.draw(cv, ui, self.pf(12.5), x, y, what, TEXT_2(), right - x);
                }
            }
            y += self.pf(END_H);
        }
    }

    /// A click on the comparison's own buttons.
    pub(super) fn compare_click(&mut self, x: i32, y: i32) -> bool {
        let Some((a, b)) = self.r.compare.filter(|_| self.history_shown()) else { return false };
        match (self.compare_btns.iter().position(|r| r.contains(x, y)), b) {
            (Some(0), Some(b)) => self.start_compare(b, Some(a)),
            (Some(1), _) => self.close_compare(),
            _ => return false,
        }
        true
    }

    /// What a file's menu offers in a comparison, besides opening it.
    pub(super) fn compared_file_items(&self, (a, b): Ends, f: &FileChange) -> Vec<MenuItem> {
        let mut v = Vec::new();
        if let Some(b) = b.filter(|_| f.status != b'D') {
            v.extend(self.file_at_items(b, &f.path));
            v.push(super::menu::sep());
        }
        // Git's diff tool does not know files that Git does not know.
        if f.status != b'?' {
            let of = DiffOf::Between(a.to_string(), b.map(|b| b.to_string()));
            v.push(item("Open in the diff tool", MenuAct::DiffTool(f.path.to_string(), of)));
        }
        let src = PatchSrc::Compared((a, b), Box::new(f.clone()));
        v.push(item("Copy as patch", MenuAct::CopyPatch(src.clone())));
        v.push(item("Save as patch…", MenuAct::Name(NameAct::SavePatch { src })));
        v.push(item("Copy path", MenuAct::Copy(f.path.to_string())));
        v
    }

    /// Demo: compares the second branch in the list with the working tree.
    pub fn demo_compare(&mut self) {
        let Some(c) = self.r.commits.get(DEMO_ROW) else { return };
        self.r.compare = Some((c.id, None));
        self.update_details_head();
        self.damage.full = true;
    }

    /// Demo: back to the selected commit, with its details as they are.
    pub(super) fn end_demo_compare(&mut self) {
        self.r.compare = None;
    }
}

/// The commit that the demo compares with.
const DEMO_ROW: usize = 3;
