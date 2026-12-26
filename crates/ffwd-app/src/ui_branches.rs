//! Many branches at once (FF-36) and where a push goes (FF-39): moving
//! branches without a checkout, picking the ones that are done, pushing under
//! another name or to every remote.

use super::menu::{Ask, DialogKind, MenuAct, MenuItem, NameAct, item};
use super::*;
use crate::work::RefOp;
use ffwd_core::branches::Stale;

impl Ui {
    fn local(&self, name: &str) -> Option<&Ref> {
        self.r.refs.refs.iter().find(|r| r.kind == RefKind::Local && &*r.name == name)
    }

    /// Whether `r` can follow its upstream where it is: nothing of its own,
    /// and no worktree has it.
    fn can_follow(&self, r: &Ref) -> bool {
        r.kind == RefKind::Local
            && r.behind > 0
            && r.ahead == 0
            && !r.upstream_gone
            && !r.is_head
            && self.worktree_of(&r.name).is_none()
    }

    /// The branch menu's item that moves it to its upstream.
    pub(super) fn follow_item(&self, name: &str) -> Option<MenuItem> {
        let r = self.local(name).filter(|r| self.can_follow(r))?;
        let up = r.upstream.as_deref()?;
        Some(item(format!("Fast-forward {name} to {up}"), MenuAct::Run(RefOp::FastForward(vec![name.into()]))))
    }

    /// The Branches header's items for all of them.
    pub(super) fn all_branches_items(&self) -> Vec<MenuItem> {
        let behind: Vec<String> =
            self.r.refs.refs.iter().filter(|r| self.can_follow(r)).map(|r| r.name.to_string()).collect();
        let mut v = Vec::new();
        if !behind.is_empty() {
            let n = ffwd_core::refops::count_refs(behind.len(), 0);
            v.push(item(format!("Fast-forward {n} to the upstream"), MenuAct::Run(RefOp::FastForward(behind))));
        }
        v.push(item("Select stale branches", MenuAct::PickStale));
        v
    }

    /// Looks for merged branches and ones deleted on the remote, on a worker.
    pub(super) fn find_stale(&mut self) {
        let (Some(g), Some(t)) = (self.git_for_tab(), self.tabs.get(self.cur_tab)) else { return };
        let sink = (self.sinks)(t.id);
        self.set_notice("Looking for merged branches…".into());
        crate::work::spawn("stale", &sink, move |sink| {
            sink(Msg::Stale(ffwd_core::branches::stale(&g).map_err(|e| e.to_string())));
        });
    }

    /// Picks what was found, and says why each group is in it.
    pub(super) fn on_stale(&mut self, r: Result<Stale, String>) {
        let s = match r {
            Ok(s) => s,
            Err(e) => return self.set_notice(format!("Could not look for merged branches: {e}")),
        };
        let n = s.merged.len() + s.gone.len();
        if n == 0 {
            return self.set_notice(format!("No stale branches: none is merged into {} or gone on the remote", s.into));
        }
        self.r.side_multi = s.merged.iter().chain(&s.gone).map(|b| format!("b:{b}")).collect();
        self.damage.rects.push(self.lay.side);
        let mut why = Vec::new();
        if !s.merged.is_empty() {
            why.push(format!("{} merged into {}", s.merged.len(), s.into));
        }
        if !s.gone.is_empty() {
            why.push(format!("{} deleted on the remote", s.gone.len()));
        }
        let what = ffwd_core::refops::count_refs(n, 0);
        self.set_notice_with(format!("Selected {what}: {}", why.join(", ")), NoticeAct::DeletePicked);
        self.pick_notice = true;
    }

    /// The question before the picked branches and tags are deleted.
    pub(super) fn ask_delete_picked(&mut self) {
        if let Some(a) = self.delete_picked_ask() {
            self.open_dialog(DialogKind::Ask(a));
        }
    }

    /// Where else a branch can go, besides its usual remote.
    pub(super) fn push_elsewhere_items(&self, name: &str) -> Vec<MenuItem> {
        let remotes: Vec<String> = self.r.refs.remotes.iter().map(|r| r.name.to_string()).collect();
        let mut v = Vec::new();
        if remotes.len() > 1 {
            let act = MenuAct::Run(RefOp::PushEverywhere(name.into(), remotes));
            v.push(item(format!("Push {name} to all remotes"), act));
        }
        if let Some(rm) = self.default_remote() {
            let act = NameAct::PushTo { branch: name.into(), current: format!("{rm}/{name}") };
            v.push(item(format!("Push {name} to another name…"), MenuAct::Name(act)));
        }
        v
    }

    /// Whether `name` tracks nothing that is there.
    pub(super) fn tracks_nothing(&self, name: &str) -> bool {
        self.local(name).is_none_or(|r| r.upstream.is_none() || r.upstream_gone)
    }

    /// What a push of the checked-out branch does. The answer to
    /// `ask_where_to_push` holds as long as the window is open.
    pub(super) fn push_op(&self) -> Op {
        let there = self.push_key().is_some_and(|k| self.push_there.contains(&k));
        if there { Op::PushUpstream } else { Op::Push }
    }

    fn push_key(&self) -> Option<(PathBuf, String, String)> {
        let head = self.r.refs.refs.iter().find(|r| r.is_head)?;
        let root = self.r.git.as_ref()?.root.clone();
        Some((root, head.name.to_string(), head.upstream.as_deref()?.to_string()))
    }

    pub(super) fn remember_push_there(&mut self) {
        self.push_there.extend(self.push_key());
    }

    /// Demo: the dialog that pushes the checked-out branch elsewhere.
    pub fn demo_push_dialog(&mut self) {
        let branch = self.head_name().unwrap_or_else(|| "main".into());
        let field = TextField::new(&format!("origin/review/{branch}"));
        let act = NameAct::PushTo { branch, current: String::new() };
        self.open_dialog(DialogKind::Name { act, field, checkout: false });
    }

    /// There is no remote: the way on is to add one.
    pub(super) fn needs_remote(&mut self) -> bool {
        if self.r.refs.key.is_none() || !self.r.refs.remotes.is_empty() {
            return false;
        }
        self.set_notice("There is nowhere to push to yet: add a remote, then push again".into());
        self.open_dialog(DialogKind::Name { act: NameAct::AddRemoteUrl, field: TextField::default(), checkout: false });
        true
    }

    /// Git left it open where to push, since the branch tracks one of another
    /// name: `fix`, created from `origin/main`, is meant to become a branch
    /// of its own most of the time, but not always.
    pub(super) fn ask_where_to_push(&mut self) {
        let Some((_, branch, up)) = self.push_key() else { return };
        self.set_notice(format!("Nothing was pushed yet: {branch} tracks {up}"));
        self.open_dialog(DialogKind::Ask(Ask {
            title: format!("Where should {branch} go?"),
            text: format!(
                "It tracks {up}, which has another name.\n\nPush as {branch}: a branch of its own on the remote, which it tracks from now on.\nPush to {up}: your commits are added to that branch."
            ),
            choices: vec![
                (format!("Push as {branch}"), RefOp::Sync(Op::PushOwn), false),
                (format!("Push to {up}"), RefOp::Sync(Op::PushUpstream), false),
            ],
        }));
    }
}
