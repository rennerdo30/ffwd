//! Several commits picked in the history (FF-37): Ctrl+click, Shift+click,
//! Shift+Up/Down or the commit menu pick them; cherry-pick, revert, squash
//! and drop then act on all of them. As in Local Changes, the cursor is
//! always on one of them, and a pick of one is just the selection.

use super::menu::{Ask, MenuAct, MenuItem, danger, item, sep};
use super::*;
use crate::work::RefOp;
use ffwd_core::rebase::Together;

/// Rows searched for whether commits are on the current branch. Further
/// down nobody is told in advance; the operation itself still checks.
const LOOK_DOWN: usize = 20_000;

/// `3 commits`, `1 commit`.
pub(super) fn commits(n: usize) -> String {
    if n == 1 { "1 commit".into() } else { format!("{n} commits") }
}

impl Ui {
    /// The history list has the keys, with nothing over it.
    pub(super) fn commits_have_keys(&self) -> bool {
        self.history_shown()
            && self.focus == Focus::List
            && self.dialog.is_none()
            && self.menu.is_none()
            && self.palette.is_none()
            && self.settings_view.is_none()
    }

    /// Stashes are rows of the history too, but not commits of a branch.
    fn is_stash_row(&self, id: Oid) -> bool {
        let Some(at) = self.r.chips.get(&id) else { return false };
        at.iter().any(|&i| self.r.refs.refs.get(i as usize).is_some_and(|r| r.kind == RefKind::Stash))
    }

    /// The picked commits, oldest first.
    pub(super) fn picked_commits(&self) -> Vec<&Commit> {
        let mut rows: Vec<u32> = self.r.multi.iter().filter_map(|id| self.r.by_id.get(id)).copied().collect();
        rows.sort_unstable_by(|a, b| b.cmp(a));
        rows.iter().filter_map(|&r| self.r.commits.get(r as usize)).collect()
    }

    /// Ctrl+click: the commit joins the picked ones or leaves them.
    /// Shift+click (`range`): everything from where the picking started.
    pub(super) fn pick_commit(&mut self, row: usize, range: bool) {
        let n = self.r.commits.len();
        if n == 0 {
            return;
        }
        let row = row.min(n - 1);
        let at = self.r.sel.min(n - 1);
        let (here, this) = (self.r.commits[at].id, self.r.commits[row].id);
        if range {
            let start = self.r.pick_from.filter(|id| self.r.by_id.contains_key(id)).unwrap_or(here);
            let from = self.r.by_id.get(&start).map_or(at, |r| *r as usize);
            let ids: Vec<Oid> = self.r.commits[from.min(row)..=from.max(row)].iter().map(|c| c.id).collect();
            self.r.multi = ids.into_iter().filter(|id| !self.is_stash_row(*id)).collect();
            self.r.pick_from = Some(start);
        } else {
            if self.is_stash_row(this) {
                return self.set_notice("A stash can't be picked together with commits.".into());
            }
            if self.r.multi.is_empty() && !self.is_stash_row(here) {
                self.r.multi.insert(here);
            }
            if !self.r.multi.remove(&this) {
                self.r.multi.insert(this);
            }
            self.r.pick_from = Some(this);
        }
        self.show_commit_picks(row);
    }

    /// Picks exactly these commits.
    pub(super) fn pick_commits(&mut self, ids: Vec<Oid>) {
        self.r.multi = ids.into_iter().collect();
        self.show_commit_picks(self.r.sel);
    }

    /// Puts the cursor on the picked commit nearest to `row`, and tells how
    /// many there are. A pick of one is no pick.
    fn show_commit_picks(&mut self, row: usize) {
        let rows = self.r.multi.iter().filter_map(|id| self.r.by_id.get(id)).map(|r| *r as usize);
        let to = rows.min_by_key(|r| r.abs_diff(row)).unwrap_or(row);
        if self.r.multi.len() < 2 {
            self.r.multi.clear();
        }
        self.damage.rects.extend([self.lay.list_body, self.lay.list_head]);
        self.show_commit(to);
        let n = self.r.multi.len();
        if n > 1 {
            self.set_pick_notice(format!("{n} commits"), "for what to do with them");
        } else {
            self.drop_pick_notice();
        }
    }

    pub(super) fn clear_commit_picks(&mut self) {
        self.r.pick_from = None;
        if !self.r.multi.is_empty() {
            self.r.multi.clear();
            self.drop_pick_notice();
            self.damage.rects.extend([self.lay.list_body, self.lay.list_head]);
        }
    }

    /// The history was read again: when a picked commit is gone (squashed,
    /// dropped), so is the selection.
    pub(super) fn prune_commit_picks(&mut self) {
        if self.r.multi.iter().any(|id| !self.r.by_id.contains_key(id)) {
            self.clear_commit_picks();
        }
    }

    /// Whether all of these are part of the checked-out branch, as far as
    /// the loaded history tells.
    pub(super) fn on_branch(&self, ids: &[Oid]) -> bool {
        let row = |id: &Oid| self.r.by_id.get(id).map(|r| *r as usize);
        let Some(head) = self.r.refs.head else { return false };
        let (Some(from), Some(to)) = (row(&head), ids.iter().filter_map(row).max()) else { return false };
        if to.saturating_sub(from) > LOOK_DOWN {
            return true;
        }
        let mut reached = HashSet::from([head]);
        for c in self.r.commits.iter().take(to + 1).skip(from) {
            if reached.contains(&c.id) {
                reached.extend(c.parents.iter().copied());
            }
        }
        ids.iter().all(|id| reached.contains(id))
    }

    /// Cherry-picks or reverts `ids` (oldest first): at once, or after the
    /// question that a merge commit needs.
    pub(super) fn replay_act(&self, ids: &[Oid], revert: bool) -> MenuAct {
        let shas: Vec<String> = ids.iter().map(|id| id.to_string()).collect();
        let op = |side: Option<usize>| match revert {
            true => RefOp::Revert(shas.clone(), side),
            false => RefOp::CherryPick(shas.clone(), side),
        };
        let found = |id: &Oid| self.r.by_id.get(id).and_then(|r| self.r.commits.get(*r as usize));
        let merges: Vec<&Commit> = ids.iter().filter_map(found).filter(|c| c.parents.len() > 1).collect();
        let Some(first) = merges.first() else { return MenuAct::Run(op(None)) };
        let verb = if revert { "Revert" } else { "Cherry-pick" };
        let again = if revert {
            "\n\nMerging the same branch again later does not bring these changes back; revert the revert for that."
        } else {
            ""
        };
        if ids.len() > 1 {
            let n = merges.len();
            let are = if n == 1 { "1 of them is a merge".into() } else { format!("{n} of them are merges") };
            return MenuAct::Ask(Box::new(Ask {
                title: format!("{verb} {}?", commits(ids.len())),
                text: format!("{are}. A merge counts as what it brought into the branch it was merged into.{again}"),
                choices: vec![(verb.into(), op(Some(1)), false)],
            }));
        }
        let side = |i: usize| {
            let id = first.parents[i];
            match found(&id) {
                Some(p) => format!("{} \"{}\"", id.short(8), p.subject),
                None => id.short(8),
            }
        };
        MenuAct::Ask(Box::new(Ask {
            title: format!("{verb} the merge {}?", first.id.short(8)),
            text: format!(
                "It joins two lines of work, so say which one you mean.\n\nWhat it brought in: the work up to {}.\nThe other side: the work up to {}.{again}",
                side(1),
                side(0)
            ),
            choices: vec![
                ("What it brought in".into(), op(Some(1)), false),
                ("The other side".into(), op(Some(2)), false),
            ],
        }))
    }

    /// The menu on one of several picked commits.
    pub(super) fn picked_commits_menu(&self) -> Vec<MenuItem> {
        let ids: Vec<Oid> = self.picked_commits().iter().map(|c| c.id).collect();
        let n = commits(ids.len());
        let mut v = Vec::new();
        if let Some(h) = self.head_name() {
            v.push(item(format!("Cherry-pick {n} into {h}"), self.replay_act(&ids, false)));
            // These need the commits on the branch.
            if self.on_branch(&ids) {
                v.push(item(format!("Revert {n}"), self.replay_act(&ids, true)));
                v.push(sep());
                v.push(item(format!("Squash {n} into one…"), MenuAct::Together(ids.clone(), Together::Squash)));
                v.push(danger(format!("Drop {n}…"), MenuAct::Together(ids.clone(), Together::Drop)));
            }
            v.push(sep());
        }
        if let [older, newer] = ids[..] {
            v.push(item("Compare the two", MenuAct::Compare(older, Some(newer))));
            if self.r.refs.bisect.is_none() {
                let ask = self.bisect_ask(older, newer);
                v.push(item("Find what broke between the two…", MenuAct::Ask(Box::new(ask))));
            }
        }
        let shas: Vec<String> = ids.iter().rev().map(|id| id.to_string()).collect();
        v.push(item(format!("Copy {} SHAs", ids.len()), MenuAct::Copy(shas.join("\n"))));
        v.push(sep());
        if let Some(c) = self.r.commits.get(self.r.sel) {
            let rest = ids.iter().copied().filter(|id| *id != c.id).collect();
            v.push(item("Take this commit out of the selection", MenuAct::PickCommits(rest)));
        }
        v.push(item("Clear the selection (Esc)", MenuAct::PickCommits(Vec::new())));
        v
    }

    /// The end of a single commit's menu: pick it together with `before`,
    /// what was selected when it was clicked.
    pub(super) fn commit_pick_menu(&self, before: Vec<Oid>) -> Vec<MenuItem> {
        let Some(c) = self.r.commits.get(self.r.sel) else { return Vec::new() };
        if before.is_empty() || before.contains(&c.id) || self.is_stash_row(c.id) {
            return Vec::new();
        }
        let before: Vec<Oid> = before.into_iter().filter(|id| !self.is_stash_row(*id)).collect();
        if before.is_empty() {
            return Vec::new();
        }
        let how = if cfg!(target_os = "macos") { "Cmd+click" } else { "Ctrl+click" };
        let all = before.into_iter().chain([c.id]).collect();
        vec![sep(), item(format!("Add to the selection ({how})"), MenuAct::PickCommits(all))]
    }

    /// The menu for the commit in `row`, after a right click on it.
    pub(super) fn commit_menu_at(&mut self, row: usize) -> Vec<MenuItem> {
        if self.r.commits.get(row).is_some_and(|c| self.r.multi.contains(&c.id)) {
            self.show_commit(row);
            return self.picked_commits_menu();
        }
        let before: Vec<Oid> = match self.r.multi.is_empty() {
            true => self.r.commits.get(self.r.sel).map(|c| c.id).into_iter().collect(),
            false => self.r.multi.iter().copied().collect(),
        };
        self.select(row);
        let mut v = self.commit_menu(row);
        v.extend(self.commit_pick_menu(before));
        v
    }

    /// Demo: picks the commits in `rows`.
    pub fn demo_pick_commits(&mut self, rows: &[usize]) {
        let ids = rows.iter().filter_map(|r| self.r.commits.get(*r)).map(|c| c.id).collect();
        self.pick_commits(ids);
        self.damage.full = true;
    }
}
