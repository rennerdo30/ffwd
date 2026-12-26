//! Files at an older commit (FF-43): the tree, a file's content, blame and
//! history as they were then; from a blamed line to the file before that
//! change; and back and forward through the places looked at.

use super::files_view::{FFocus, FHit, FTab};
use super::menu::{MenuAct, MenuItem, item, sep};
use super::*;

/// Places kept for going back.
const MAX_PLACES: usize = 100;

/// A file looked at: when, which, how, and how far down.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Place {
    /// The commit; `None`: the working tree.
    pub at: Option<Oid>,
    /// Empty: only the tree.
    pub path: String,
    pub tab: FTab,
    pub top: usize,
}

impl Ui {
    /// The place on screen.
    fn files_here(&self) -> Place {
        let f = &self.r.files;
        Place { at: f.at, path: f.file.as_ref().map(|x| x.1.clone()).unwrap_or_default(), tab: f.tab, top: f.ctop }
    }

    /// Opens the Files view at `to`; Back returns to where it was.
    pub(super) fn browse(&mut self, to: Place) {
        let here = self.files_here();
        let open = self.r.files_view;
        self.show_files_view();
        let looked = self.r.files.tree.is_some() && (open || !here.path.is_empty());
        if looked && (here.at, &here.path) != (to.at, &to.path) {
            let f = &mut self.r.files;
            f.back.push(here);
            if f.back.len() > MAX_PLACES {
                f.back.remove(0);
            }
            f.forward.clear();
        }
        self.show_place(to);
    }

    pub(super) fn files_step(&mut self, back: bool) {
        let here = self.files_here();
        let f = &mut self.r.files;
        let (from, to) = if back { (&mut f.back, &mut f.forward) } else { (&mut f.forward, &mut f.back) };
        let Some(p) = from.pop() else { return };
        to.push(here);
        self.show_place(p);
    }

    fn show_place(&mut self, p: Place) {
        let f = &mut self.r.files;
        let moved = f.at != p.at;
        f.at = p.at;
        f.tab = p.tab;
        f.focus = if p.path.is_empty() { FFocus::Tree } else { FFocus::Pane };
        if moved || f.tree.is_none() {
            // The old tree stays until the new one is there.
            f.reveal = true;
            self.load_files_tree();
        }
        if p.path.is_empty() {
            self.close_file();
        } else {
            self.open_path(&p.path, p.top);
            if !moved {
                self.reveal_open_file();
            }
        }
        self.damage.full = true;
    }

    /// Back to the working tree, with the same file when it is there.
    pub(super) fn files_to_worktree(&mut self) {
        if self.r.files.at.is_some() {
            let here = self.files_here();
            self.browse(Place { at: None, top: 0, ..here });
        }
    }

    /// The strip that says which commit the files are from, and the button
    /// that leads back.
    pub(super) fn paint_files_banner(&mut self, cv: &mut Canvas, r: Rect, hits: &mut Vec<(Rect, FHit)>) {
        let Some(at) = self.r.files.at.filter(|_| r.h > 0) else { return };
        let (ui, semi, mono) = (self.f.ui, self.f.semi, self.f.mono);
        cv.fill(r, ACCENT_SOFT());
        cv.fill(Rect::new(r.x, r.bottom() - 1, r.w, 1), ACCENT_BORDER());
        let b = (r.y as f32 + r.h as f32 / 2.0 + self.pf(4.5)).round();
        let label = "Back to the working tree";
        let w = (self.te.measure(semi, self.pf(11.5), label) + self.pf(24.0)) as i32;
        let button = Rect::new(r.right() - w - self.px(10.0), r.y + self.px(4.0), w, r.h - self.px(8.0));
        let (bg, border) = self.control_colors(Hot::Files(hits.len()), BG_PANEL(), BORDER());
        cv.round_border(button, self.pf(6.0), border, bg);
        self.te.draw(cv, semi, self.pf(11.5), button.x as f32 + self.pf(12.0), b, label, TEXT(), w as f32);
        hits.push((button, FHit::Worktree));
        let mut x = r.x as f32 + self.pf(16.0);
        let end = button.x as f32 - self.pf(12.0);
        x = self.te.draw(cv, semi, self.pf(12.5), x, b, "Files at", ACCENT_FG(), end - x) + self.pf(6.0);
        x = self.te.draw(cv, mono, self.pf(12.0), x, b, &at.short(8), ACCENT_FG(), end - x) + self.pf(12.0);
        let c = self.r.by_id.get(&at).and_then(|&i| self.r.commits.get(i as usize)).cloned();
        if let Some(c) = c {
            let when = format!("{} · {}", c.author, fmt::relative(c.time, self.now, self.r.tz));
            let ww = self.te.measure(ui, self.pf(11.5), &when);
            x = self.te.draw(cv, ui, self.pf(12.5), x, b, &c.subject, TEXT(), end - x - ww - self.pf(12.0));
            self.te.draw(cv, ui, self.pf(11.5), x + self.pf(12.0), b, &when, TEXT_3(), ww + 2.0);
        }
    }

    /// What back and forward take at the right end of the tabs.
    pub(super) fn files_steps_w(&self, tabs: Rect) -> f32 {
        let f = &self.r.files;
        match (f.back.is_empty(), f.forward.is_empty()) {
            (true, true) => self.pf(4.0),
            _ => (self.px(12.0) + 2 * (tabs.h - self.px(10.0) + self.px(4.0))) as f32,
        }
    }

    /// Back and forward, at the right end of the tabs; each only when there
    /// is somewhere to go.
    pub(super) fn paint_files_steps(&mut self, cv: &mut Canvas, tabs: Rect, hits: &mut Vec<(Rect, FHit)>) {
        let s = tabs.h - self.px(10.0);
        let any = [!self.r.files.back.is_empty(), !self.r.files.forward.is_empty()];
        for (k, hit) in [FHit::Back, FHit::Forward].into_iter().enumerate() {
            if !any[k] {
                continue;
            }
            let x = tabs.right() - self.px(12.0) - (2 - k as i32) * (s + self.px(4.0));
            let r = Rect::new(x, tabs.y + self.px(5.0), s, s);
            let hot = self.is_hot(Hot::Files(hits.len()));
            if hot {
                cv.fill_round(r, self.pf(6.0), CONTROL_HOVER());
            }
            let (cx, cy) = (r.x as f32 + r.w as f32 / 2.0, r.y as f32 + r.h as f32 / 2.0);
            let d = self.pf(4.0) * if k == 0 { 1.0 } else { -1.0 };
            let pts = [(cx + d / 2.0, cy - self.pf(4.0)), (cx - d / 2.0, cy), (cx + d / 2.0, cy + self.pf(4.0))];
            cv.stroke(&pts, self.pf(1.6), if hot { TEXT() } else { TEXT_2() });
            hits.push((r, hit));
        }
    }

    /// The menu of a file as commit `at` has it.
    pub(super) fn file_at_items(&self, at: Oid, path: &str) -> Vec<MenuItem> {
        let to = |tab| MenuAct::Browse(Place { at: Some(at), path: path.into(), tab, top: 0 });
        vec![
            item("Show the file at this commit", to(FTab::Content)),
            item("Blame it at this commit", to(FTab::Blame)),
            item("Its history up to this commit", to(FTab::History)),
        ]
    }

    /// The menu of a line in the blame: its commit, and the file before it.
    pub(super) fn blame_menu(&self, line: usize) -> Vec<MenuItem> {
        let Some(b) = &self.r.files.blame else { return Vec::new() };
        let Some(c) = b.lines.get(line).and_then(|&i| b.commits.get(i as usize)) else { return Vec::new() };
        // Changes that are not committed have no commit to go to.
        if c.id.to_string().bytes().all(|x| x == b'0') {
            let mut v = Vec::new();
            if let Some((id, path)) = &c.before {
                v.push(self.before_item(*id, path, b.origin.get(line).copied(), line));
            }
            return v;
        }
        let mut v = Vec::new();
        if let Some((id, path)) = &c.before {
            v.push(self.before_item(*id, path, b.origin.get(line).copied(), line));
        }
        let top = self.top_for(b.origin.get(line).copied(), line);
        let there = Place { at: Some(c.id), path: c.path.to_string(), tab: FTab::Content, top };
        v.push(item("Show the file at this commit", MenuAct::Browse(there)));
        v.push(sep());
        v.push(item(format!("Show {} in the history", c.id.short(8)), MenuAct::ShowCommit(c.id.to_string())));
        v.push(item("Copy SHA", MenuAct::Copy(c.id.to_string())));
        v.push(item("Copy subject", MenuAct::Copy(c.summary.to_string())));
        v
    }

    fn before_item(&self, id: Oid, path: &str, origin: Option<u32>, line: usize) -> MenuItem {
        let to = Place { at: Some(id), path: path.into(), tab: FTab::Blame, top: self.top_for(origin, line) };
        item("Blame before this change", MenuAct::Browse(to))
    }

    /// The top line that keeps line `origin` (1-based, in the other version)
    /// about where `line` is on screen now.
    fn top_for(&self, origin: Option<u32>, line: usize) -> usize {
        let down = line.saturating_sub(self.r.files.ctop);
        (origin.unwrap_or(1).saturating_sub(1) as usize).saturating_sub(down)
    }

    /// The menu of a row in a file's history.
    pub(super) fn file_history_menu(&self, row: usize) -> Vec<MenuItem> {
        let Some(v) = self.r.files.history.as_ref().and_then(|h| h.get(row)) else { return Vec::new() };
        let mut m = self.file_at_items(v.id, &v.path);
        m.truncate(2);
        m.push(sep());
        m.push(item(format!("Show {} in the history", v.id.short(8)), MenuAct::ShowCommit(v.id.to_string())));
        m.push(item("Copy SHA", MenuAct::Copy(v.id.to_string())));
        m
    }

    /// The right-click menu inside the Files view's pane.
    pub(super) fn files_pane_menu(&mut self, x: i32, y: i32) -> Option<Vec<MenuItem>> {
        let i = self.files_hit_at(x, y)?;
        let m = match self.r.files.hits.get(i)?.1 {
            FHit::Blame(line) => self.blame_menu(line),
            FHit::History(row) => {
                self.r.files.hist_sel = row;
                self.files_dirty();
                self.file_history_menu(row)
            }
            _ => return None,
        };
        (!m.is_empty()).then_some(m)
    }

    /// Demo: `path` open and shown in the tree; its content comes after.
    pub fn demo_open_file(&mut self, path: &str) {
        self.r.files.file = Some((0, path.into()));
        self.reveal_open_file();
        let f = &mut self.r.files;
        let node = f.tree.as_ref().and_then(|t| t.find(path)).unwrap_or(0);
        f.file = Some((node, path.into()));
    }

    /// Demo: the open file blamed at commit `at`, after another place.
    pub fn demo_files_at(&mut self, at: Oid) {
        let here = self.files_here();
        let f = &mut self.r.files;
        f.back.push(here);
        f.at = Some(at);
        f.tab = FTab::Blame;
        f.focus = FFocus::Pane;
        self.damage.full = true;
    }
}
