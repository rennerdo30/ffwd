//! Reading a repository again after an operation or a change from outside
//! (FF-76). Everything on screen stays until its replacement is there
//! (AGENTS.md performance rule 2): branches and status until the new ones
//! arrive, the history until the new one covers what the list shows.

use super::*;

/// A selected commit this many rows further down than before counts as gone
/// (amended, or its branch deleted): no need to read the whole history first.
const GONE_AFTER: usize = 100;

/// The history as it is read again, not shown yet.
pub(super) struct Reread {
    commits: Vec<Commit>,
    graph: Graph,
    by_id: HashMap<Oid, u32>,
    /// The history on screen was complete.
    whole: bool,
}

impl Reread {
    fn new(whole: bool) -> Reread {
        Reread { commits: Vec::new(), graph: Graph::default(), by_id: HashMap::new(), whole }
    }

    fn push(&mut self, c: Commit) {
        self.graph.push(&c);
        self.by_id.insert(c.id, self.commits.len() as u32);
        self.commits.push(c);
    }
}

impl Ui {
    /// Reloads the active repository (after a fetch, pull or push).
    pub(super) fn reload_current(&mut self) {
        let id = self.take_id();
        let Some(tab) = self.tabs.get_mut(self.cur_tab) else { return };
        // The old loaders' results are dropped from here on.
        tab.id = id;
        tab.started = false;
        let whole = self.history_whole();
        // What was over the window closes, and an error goes: all is painted.
        // Otherwise nothing on it changes yet but the buttons of an operation.
        let same = !self.r.commits.is_empty()
            && self.r.rebase.is_none()
            && self.r.error.is_none()
            && self.palette.is_none()
            && !self.damage.full;
        let r = &mut self.r;
        r.reread = (!r.commits.is_empty()).then(|| Reread::new(whole));
        r.log_done = false;
        r.first_batch_ms = None;
        r.error = None;
        r.rebase = None;
        r.prs_asked = false;
        // An operation's result would come under the old id.
        r.op = None;
        r.op_cancel = None;
        // No comparing with the old state while the new one is read.
        r.refs.key = None;
        // The old worker's answers would, too: a new one, asked again.
        r.worker = None;
        self.activate_current();
        if same {
            self.damage.full = false;
            self.damage.rects.extend([self.lay.top, self.lay.status]);
        }
        self.ask_again();
    }

    /// Requests what the old worker still had to deliver.
    fn ask_again(&mut self) {
        if self.r.commits.is_empty() {
            return;
        }
        if self.r.details.is_none() {
            if self.r.compare.is_some() {
                self.select(self.r.sel);
            } else {
                self.request_details();
            }
        } else if self.r.diff.is_none() {
            self.request_diff();
        } else if self.r.diff_images.is_none()
            && self.r.diff.as_ref().is_some_and(|d| d.binary && crate::image::is_image(&d.path))
        {
            self.load_diff_images(self.r.seq);
        }
    }

    /// The history on screen is complete, also while it is read again.
    pub(super) fn history_whole(&self) -> bool {
        self.r.log_done || self.r.reread.as_ref().is_some_and(|x| x.whole)
    }

    /// Commits read so far, when that is news: not in the moment between an
    /// operation and the first new commits.
    pub(super) fn reading_history(&self) -> Option<usize> {
        match &self.r.reread {
            _ if self.r.log_done => None,
            Some(x) => Some(x.commits.len()).filter(|n| *n > 0),
            None => Some(self.r.commits.len()),
        }
    }

    /// A batch of a history that is read again. Returns false when there is
    /// none: the batch then goes straight into the list.
    pub(super) fn reread_batch(&mut self, batch: &mut Vec<Commit>, done: bool, elapsed_ms: f64) -> bool {
        let Some(mut x) = self.r.reread.take() else { return false };
        for c in batch.drain(..) {
            x.push(c);
        }
        self.r.first_batch_ms.get_or_insert(elapsed_ms);
        self.r.log_done = done;
        self.r.log_ms = elapsed_ms;
        self.damage.rects.extend([self.lay.status, self.lay.list_head]);
        self.damage_commit_count();
        if done || self.covers(&x) {
            self.show_reread(x);
            if done {
                self.prune_commit_picks();
            }
        } else {
            self.r.reread = Some(x);
        }
        true
    }

    /// The new history reaches down to what the list shows, and has the
    /// selected commit or will not have it.
    fn covers(&self, x: &Reread) -> bool {
        let sel = self.r.sel;
        let shown = (self.r.top + self.visible_rows() + 1).min(self.r.commits.len());
        let there = self.r.commits.get(sel).is_some_and(|c| x.by_id.contains_key(&c.id));
        x.commits.len() >= shown && (there || x.commits.len() >= sel + GONE_AFTER)
    }

    /// The new history takes the old one's place: the same commit is
    /// selected, and the list shows the same rows (at its top: the newest).
    fn show_reread(&mut self, x: Reread) {
        let row = |id: Option<Oid>| id.and_then(|id| x.by_id.get(&id)).map(|r| *r as usize);
        let id_at = |i: usize| self.r.commits.get(i).map(|c| c.id);
        let (old, top) = (self.r.sel, self.r.top);
        let sel = row(id_at(old));
        let new_top = if top == 0 { 0 } else { row(id_at(top)).unwrap_or(top) };
        let seen = (top..top + self.visible_rows()).contains(&old);
        self.r.commits = x.commits;
        self.r.graph = x.graph;
        self.r.by_id = x.by_id;
        self.r.top = new_top.min(self.max_top());
        match sel {
            // Its details and diff are the same: they stay as they are.
            Some(i) => {
                self.r.sel = i;
                let vis = self.visible_rows();
                if seen && i >= self.r.top + vis {
                    self.r.top = (i + 1 - vis).min(self.max_top());
                }
            }
            None if self.r.commits.is_empty() => {
                self.r.sel = 0;
                self.r.details = None;
                self.r.diff = None;
                self.damage.rects.push(self.lay.details);
            }
            None => self.select_head_or_first(),
        }
        self.index_chips();
        // Rows moved under the pointer.
        if matches!(self.hot, Some(Hot::Row(_)))
            && let Some((px, py)) = self.pointer_at
        {
            self.clear_hot();
            self.pointer(px, py);
        }
        if self.r.search.as_ref().is_some_and(|s| !s.input.text().trim().is_empty()) {
            self.restart_search();
        }
        self.damage.rects.extend([self.lay.list, self.lay.scrollbar]);
        if self.r.reflog_view {
            // Which entries are "lost" depends on the commits loaded.
            let r = self.reflog_area();
            self.damage.rects.push(r);
        }
    }
}
