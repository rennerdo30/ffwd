//! Several files picked in Local Changes (FF-38): Ctrl+click, Shift+click,
//! Shift+Up/Down, Ctrl+A or the file menu pick them; staging, discarding and
//! stashing then act on all of them. Picks are on one side only, the cursor
//! is always on one of them, and a pick of one is just the selection.

use super::changes_view::{Armed, in_side};
use super::menu::{DialogKind, MenuAct, MenuItem, NameAct, danger, item, sep};
use super::*;
use ffwd_core::changes::{Entry, Side};

/// File names a question lists before it says how many more there are.
const NAMED: usize = 3;

/// `3 files`, `1 file`.
fn files(n: usize) -> String {
    if n == 1 { "1 file".into() } else { format!("{n} files") }
}

fn name(e: &Entry) -> &str {
    e.path.rsplit('/').next().unwrap_or(&e.path)
}

/// `a.txt`, `a.txt and b.txt`, `a.txt, b.txt, c.txt and 4 more`.
fn named(v: &[Entry]) -> String {
    let mut some: Vec<String> = v.iter().take(NAMED).map(|e| name(e).to_string()).collect();
    if v.len() > NAMED {
        some.push(format!("{} more", v.len() - NAMED));
    }
    match some.split_last() {
        Some((last, rest)) if !rest.is_empty() => format!("{} and {last}", rest.join(", ")),
        _ => some.concat(),
    }
}

/// The paths Git needs for `v`: a staged rename has two.
pub(super) fn git_paths(v: &[Entry]) -> Vec<String> {
    v.iter()
        .flat_map(|e| [Some(&e.path), e.old_path.as_ref().filter(|_| e.staged == b'R')])
        .flatten()
        .map(|p| p.to_string())
        .collect()
}

impl Ui {
    /// The files an action works on: the picked ones, else the selected one.
    pub(super) fn acting_files(&self) -> Vec<Entry> {
        let c = &self.r.changes;
        if c.multi.is_empty() {
            return self.selected_entry().into_iter().collect();
        }
        let Some(st) = &c.status else { return Vec::new() };
        st.entries.iter().filter(|e| in_side(e, c.side) && c.multi.contains(&*e.path)).cloned().collect()
    }

    /// How many files are picked on `side` (0 or at least 2).
    pub(super) fn picked_on(&self, side: Side) -> usize {
        if self.r.changes.side == side { self.r.changes.multi.len() } else { 0 }
    }

    /// Ctrl+click: file `i` joins the picked ones or leaves them. Shift+click
    /// (`range`): everything from where the picking started to `i`.
    pub(super) fn pick_change(&mut self, side: Side, i: usize, range: bool) {
        let n = self.side_len(side);
        if n == 0 {
            return;
        }
        let i = i.min(n - 1);
        if side != self.r.changes.side {
            return self.select_change(side, i);
        }
        let path = |u: &Ui, k: usize| u.side_rows(side, k, 1).pop().map(|e| e.path.to_string());
        let at = self.r.changes.sel.min(n - 1);
        let (Some(here), Some(this)) = (path(self, at), path(self, i)) else { return };
        if range {
            let start = self.r.changes.pick_from.clone().and_then(|p| Some((self.change_index(side, &p)?, p)));
            let (from, start) = start.unwrap_or((at, here));
            let rows = self.side_rows(side, from.min(i), from.abs_diff(i) + 1);
            self.r.changes.multi = rows.iter().map(|e| e.path.to_string()).collect();
            self.r.changes.pick_from = Some(start);
        } else {
            let c = &mut self.r.changes;
            if c.multi.is_empty() {
                c.multi.insert(here);
            }
            if !c.multi.remove(&this) {
                c.multi.insert(this.clone());
            }
            c.pick_from = Some(this);
        }
        self.r.changes.sel = i;
        self.show_picks(side);
    }

    /// Picks exactly these files of the current side.
    pub(super) fn pick_files(&mut self, paths: Vec<String>) {
        let side = self.r.changes.side;
        self.r.changes.multi = paths.into_iter().collect();
        self.show_picks(side);
    }

    /// Demo: picks files and opens the question before they are stashed.
    pub fn demo_pick_files(&mut self, paths: &[&str]) {
        self.pick_files(paths.iter().map(|p| p.to_string()).collect());
        if let Some(MenuAct::Name(act)) = self.stash_files_act() {
            self.open_dialog(DialogKind::Name { act, field: TextField::default(), checkout: false });
        }
    }

    /// Ctrl+A in a list: every file of that side.
    pub(super) fn pick_all_changes(&mut self) {
        let (side, n) = (self.r.changes.side, self.side_len(self.r.changes.side));
        let all = self.side_rows(side, 0, n).into_iter().map(|e| e.path.into_string()).collect();
        self.pick_files(all);
    }

    pub fn clear_picks(&mut self) {
        self.r.changes.multi.clear();
        self.r.changes.pick_from = None;
        self.drop_pick_notice();
        self.changes_dirty();
    }

    fn show_picks(&mut self, side: Side) {
        let to = self.settle_picks();
        self.show_change(side, to);
        let n = self.r.changes.multi.len();
        if n > 1 {
            let act =
                if side == Side::Unstaged { "to stage, discard or stash them" } else { "to unstage or stash them" };
            self.set_pick_notice(format!("{n} files"), act);
        } else {
            self.drop_pick_notice();
        }
    }

    /// A pick of one is no pick. Returns where the cursor belongs: the
    /// nearest picked file.
    fn settle_picks(&mut self) -> usize {
        let c = &mut self.r.changes;
        let (side, sel) = (c.side, c.sel);
        let rows = c.status.iter().flat_map(|s| s.entries.iter().filter(|e| in_side(e, side)));
        let near = rows
            .enumerate()
            .filter(|(_, e)| c.multi.contains(&*e.path))
            .map(|(i, _)| i)
            .min_by_key(|i| i.abs_diff(sel))
            .unwrap_or(sel);
        if c.multi.len() < 2 {
            c.multi.clear();
        }
        near
    }

    /// The status was read again: picked files that are gone or went to the
    /// other side are no longer picked. `was` is the side before.
    pub(super) fn prune_picks(&mut self, was: Side) {
        let c = &mut self.r.changes;
        if c.multi.is_empty() {
            return;
        }
        if c.side != was {
            c.multi.clear();
            return self.drop_pick_notice();
        }
        let there: std::collections::HashSet<&str> =
            c.status.iter().flat_map(|s| &s.entries).filter(|e| in_side(e, was)).map(|e| &*e.path).collect();
        c.multi.retain(|p| there.contains(p.as_str()));
        if !c.multi.is_empty() {
            self.r.changes.sel = self.settle_picks();
        }
        if self.r.changes.multi.is_empty() {
            self.drop_pick_notice();
        }
    }

    fn change_index(&self, side: Side, path: &str) -> Option<usize> {
        let st = self.r.changes.status.as_ref()?;
        st.entries.iter().filter(|e| in_side(e, side)).position(|e| &*e.path == path)
    }

    /// Delete, or the menu: asks first and names what will be lost; Ctrl+Z
    /// puts it back (rule 8).
    pub(super) fn discard_selected(&mut self) {
        if self.r.changes.side != Side::Unstaged {
            return self.set_notice("Discard works on unstaged changes; unstage first.".into());
        }
        let all = self.acting_files();
        let v: Vec<Entry> = all.iter().filter(|e| !e.ignored() && !e.conflicted).cloned().collect();
        let question = match (&v[..], all.first()) {
            ([], None) => return,
            ([], Some(e)) if e.conflicted => {
                return self.set_notice(
                    "Resolve the conflicts first (o, t, b on each), or take one side for the file.".into(),
                );
            }
            ([], Some(e)) => {
                return self.set_notice(format!("{} is ignored: it isn't part of the repository.", e.path));
            }
            ([e], _) => {
                let what = if e.untracked() { "delete the new file" } else { "throw away the unstaged changes of" };
                format!("Discard? This will {what} {}; Undo (Ctrl+Z) brings it back.", e.path)
            }
            (v, _) => {
                let new = v.iter().filter(|e| e.untracked()).count();
                let what = match (v.len() - new, new) {
                    (n, 0) => format!("Discard the changes to {}", files(n)),
                    (0, n) => format!("Delete {n} new files"),
                    (n, 1) => format!("Discard the changes to {} and delete 1 new file", files(n)),
                    (n, m) => format!("Discard the changes to {} and delete {m} new files", files(n)),
                };
                format!("{what}? {}. Undo (Ctrl+Z) brings them back.", named(v))
            }
        };
        let paths = v.iter().map(|e| e.path.to_string()).collect();
        self.confirm_discard(Armed::Files(paths), question);
    }

    /// Stash only these files; `None` when Git could not.
    pub(super) fn stash_files_act(&self) -> Option<MenuAct> {
        // With conflicts in the index, Git stashes nothing.
        if self.r.changes.conflicts > 0 {
            return None;
        }
        let v: Vec<Entry> = self.acting_files().into_iter().filter(|e| !e.ignored()).collect();
        let title = match &v[..] {
            [] => return None,
            [e] => format!("Stash {}", name(e)),
            v => format!("Stash {}", files(v.len())),
        };
        let text = format!(
            "The staged and unstaged changes of {} are saved as a stash and leave the working tree. \
All other files stay as they are.",
            named(&v)
        );
        let untracked = v.iter().any(Entry::untracked);
        Some(MenuAct::Name(NameAct::StashFiles { title, text, paths: git_paths(&v), untracked }))
    }

    /// The menu on one of several picked files.
    pub(super) fn picked_menu(&self) -> Vec<MenuItem> {
        let side = self.r.changes.side;
        let v = self.acting_files();
        let usable = v.iter().filter(|e| !e.ignored() && !e.conflicted).count();
        let n = files(usable);
        let mut out = Vec::new();
        if usable > 0 {
            let verb = if side == Side::Staged { "Unstage" } else { "Stage" };
            out.push(item(format!("{verb} {n}"), MenuAct::StageToggle(side == Side::Unstaged)));
            if side == Side::Unstaged {
                out.push(danger(format!("Discard changes to {n}…"), MenuAct::Discard));
            }
            if let Some(a) = self.stash_files_act() {
                out.push(item(format!("Stash {n}…"), a));
            }
            out.push(sep());
        }
        if let Some(e) = self.selected_entry() {
            let rest = v.iter().filter(|o| o.path != e.path).map(|o| o.path.to_string()).collect();
            out.push(item("Take this file out of the selection", MenuAct::PickFiles(rest)));
        }
        out.push(item("Clear the selection (Esc)", MenuAct::PickFiles(Vec::new())));
        out
    }

    /// The end of a single file's menu: pick it together with `before`, the
    /// files that were selected when it was clicked, or pick them all.
    pub(super) fn pick_menu(&self, before: Vec<String>) -> Vec<MenuItem> {
        let mut out = Vec::new();
        let Some(e) = self.selected_entry() else { return out };
        if !before.is_empty() && before.iter().all(|p| **p != *e.path) {
            let how = if cfg!(target_os = "macos") { "Cmd+click" } else { "Ctrl+click" };
            let all = before.into_iter().chain([e.path.to_string()]).collect();
            out.push(item(format!("Add to the selection ({how})"), MenuAct::PickFiles(all)));
        }
        let n = self.side_len(self.r.changes.side);
        if n > 1 {
            let side = if self.r.changes.side == Side::Unstaged { "unstaged" } else { "staged" };
            out.push(item(format!("Select all {n} {side} files (Ctrl+A)"), MenuAct::PickAllFiles));
        }
        out
    }
}
