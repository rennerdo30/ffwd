//! A new worktree (FF-45): a second folder of the repository with a branch
//! of its own, opened in a new tab. The rest of the dialog (frame, buttons,
//! error) is in ui_menu.rs.

use super::menu::{Ask, DHit, DialogKind, MenuAct, MenuItem, danger, item, sep};
use super::*;
use crate::work::RefOp;
use ffwd_core::worktrees::{Source, Worktree, local_name, suggest};

pub struct WorktreeForm {
    /// What it checks out; a new branch takes its name from `branch`.
    pub source: Source,
    pub branch: TextField,
    pub folder: TextField,
    /// The folder is the user's own: it no longer follows the branch.
    typed: bool,
    pub in_folder: bool,
}

impl WorktreeForm {
    pub(super) fn is_new(&self) -> bool {
        matches!(self.source, Source::New { .. })
    }

    pub(super) fn title(&self) -> String {
        match &self.source {
            Source::Branch(b) => format!("New worktree for {b}"),
            Source::Remote(r) => format!("New worktree for {r}"),
            Source::New { at, .. } => format!("New worktree from {}", super::menu::short_ref(at)),
        }
    }

    fn problem(&self) -> Option<String> {
        if self.is_new() {
            let b = self.branch.text().trim();
            if b.is_empty() {
                return Some("Type a name for the new branch first.".into());
            }
            if let Err(e) = ffwd_core::refs::check_ref_name(b) {
                return Some(e);
            }
        }
        self.folder.text().trim().is_empty().then(|| "Type the folder first.".into())
    }
}

/// The question's frame needs more room for the fields: with a new branch,
/// and without.
pub(super) const HEIGHTS: [f32; 2] = [324.0, 260.0];

impl Ui {
    /// The other worktree that has `branch` checked out.
    pub(super) fn worktree_of(&self, branch: &str) -> Option<&Worktree> {
        let here = self.r.git.as_ref().map(|g| g.root.clone());
        let other = |w: &&Worktree| !here.as_ref().is_some_and(|h| same_path(h, Path::new(&*w.path)));
        self.r.refs.worktrees.iter().filter(other).find(|w| &*w.branch == branch)
    }

    pub(super) fn open_worktree_dialog(&mut self, source: Source) {
        let branch = match &source {
            Source::Branch(b) => b.clone(),
            Source::Remote(r) => local_name(r).to_string(),
            Source::New { branch, .. } => branch.clone(),
        };
        let folder = TextField::new(&self.suggest_worktree(&branch));
        let form = WorktreeForm {
            in_folder: !matches!(source, Source::New { .. }),
            source,
            branch: TextField::new(&branch),
            folder,
            typed: false,
        };
        self.open_dialog(DialogKind::Worktree(Box::new(form)));
    }

    /// A folder next to the main worktree.
    fn suggest_worktree(&self, branch: &str) -> String {
        let main = self.r.refs.worktrees.first().map(|w| w.path.to_string());
        let main = main.or_else(|| self.r.git.as_ref().map(|g| g.root.to_string_lossy().into_owned()));
        suggest(&main.unwrap_or_default(), branch)
    }

    fn worktree_form(&mut self) -> Option<&mut WorktreeForm> {
        match self.dialog.as_mut().map(|d| &mut d.kind) {
            Some(DialogKind::Worktree(f)) => Some(f),
            _ => None,
        }
    }

    pub(super) fn worktree_confirm(&mut self) {
        let Some(f) = self.worktree_form() else { return };
        let problem = f.problem();
        let source = match &f.source {
            Source::New { at, .. } => Source::New { branch: f.branch.text().trim().to_string(), at: at.clone() },
            s => s.clone(),
        };
        let folder = f.folder.text().trim().to_string();
        if let Some(d) = &mut self.dialog {
            d.busy = problem.is_none();
            d.error.clone_from(&problem);
        }
        let r = self.dialog_rect();
        self.damage.rects.push(r);
        if problem.is_none() {
            self.run_refop(RefOp::WorktreeAdd(folder, source));
        }
    }

    pub(super) fn worktree_key(&mut self, k: Key) {
        let Some(f) = self.worktree_form() else { return };
        match k {
            Key::Esc => return self.close_dialog(),
            Key::Enter | Key::CtrlEnter => return self.worktree_confirm(),
            Key::Tab | Key::BackTab | Key::Up | Key::Down => f.in_folder = !f.is_new() || !f.in_folder,
            k if f.in_folder => {
                let before = f.folder.text().to_string();
                super::menu::field_key(&mut f.folder, k, false);
                f.typed |= f.folder.text() != before;
            }
            k => super::menu::field_key(&mut f.branch, k, true),
        }
        let branch = f.branch.text().trim().to_string();
        let error = if branch.is_empty() { None } else { ffwd_core::refs::check_ref_name(&branch).err() };
        // Until the user types a folder, it is named after the branch.
        if !f.typed {
            let folder = self.suggest_worktree(&branch);
            if let Some(f) = self.worktree_form() {
                f.folder = TextField::new(&folder);
            }
        }
        if let Some(d) = &mut self.dialog {
            d.error = error;
        }
        let r = self.dialog_rect();
        self.damage.rects.push(r);
    }

    pub(super) fn worktree_click(&mut self, hit: DHit) {
        let Some(f) = self.worktree_form() else { return };
        match hit {
            DHit::Field => f.in_folder = false,
            DHit::Message => f.in_folder = true,
            DHit::Toggle | DHit::Choice(_) | DHit::Cancel => {}
        }
        let r = self.dialog_rect();
        self.damage.rects.push(r);
    }

    /// The fields, from `y` down.
    pub(super) fn paint_worktree_form(
        &mut self,
        cv: &mut Canvas,
        f: &WorktreeForm,
        x0: f32,
        y: f32,
        inner: f32,
        hits: &mut Vec<(Rect, DHit)>,
    ) {
        let ui = self.f.ui;
        let mut top = y as i32 + self.px(4.0);
        let mut field = |s: &mut Ui, cv: &mut Canvas, label: &str, f: &TextField, hint: &str, on: bool, hit: DHit| {
            s.te.draw(cv, ui, s.pf(11.5), x0, top as f32 + s.pf(10.0), label, TEXT_3(), inner);
            let r = Rect::new(x0 as i32, top + s.px(18.0), inner as i32, s.px(36.0));
            s.paint_field(cv, r, f, hint, on);
            hits.push((r, hit));
            top = r.bottom() + s.px(12.0);
        };
        if f.is_new() {
            field(self, cv, "New branch", &f.branch, "feature/my-change", !f.in_folder, DHit::Field);
        }
        field(self, cv, "Folder", &f.folder, "Folder", f.in_folder, DHit::Message);
    }

    /// The menu of the worktree at `path`.
    pub(super) fn worktree_menu(&self, path: &str) -> Vec<MenuItem> {
        let p = PathBuf::from(path);
        let trees = &self.r.refs.worktrees;
        let main = trees.first().is_some_and(|w| &*w.path == path);
        let here = self.r.git.as_ref().is_some_and(|g| same_path(&g.root, &p));
        let w = trees.iter().find(|w| &*w.path == path);
        let mut v = Vec::new();
        if w.is_some_and(|w| w.missing) {
            // Only Git's record is left, and it blocks the branch.
            v.push(item("Forget it (its folder is gone)", MenuAct::Run(RefOp::WorktreeRemove(path.into(), None))));
            v.push(item("Copy path", MenuAct::Copy(path.to_string())));
            return v;
        }
        if !here {
            v.push(item("Open in a new tab", MenuAct::OpenTab(p.clone())));
        }
        v.push(item("Open terminal here", MenuAct::OpenTerminal(p.clone())));
        v.push(item(super::menu::open_folder_label(), MenuAct::OpenFolder(p.clone())));
        v.push(sep());
        v.extend(self.agent_terminal_menu(Some(p), false));
        v.push(sep());
        v.push(item("New worktree…", MenuAct::NewWorktree(self.head_source())));
        v.push(item("Copy path", MenuAct::Copy(path.to_string())));
        // The one you are in stays: Git cannot remove it from inside.
        if !main && !here {
            let branch = w.map(|w| w.branch.to_string()).filter(|b| !b.is_empty() && b != "detached");
            let op = |b: Option<String>| RefOp::WorktreeRemove(path.to_string(), b);
            let mut choices = vec![("Remove worktree".into(), op(None), true)];
            if let Some(b) = branch {
                choices.push(("Remove it and its branch".into(), op(Some(b)), true));
            }
            v.push(danger(
                "Remove worktree…",
                MenuAct::Ask(Box::new(Ask {
                    title: format!("Remove the worktree {path}?"),
                    text: "Its folder is deleted. Git refuses when it has changes or untracked files.\n\nFiles that Git ignores, such as build output or a local .env, are deleted with it. Commits stay, and so does its branch, unless you remove that too; a branch with commits of its own is always kept.".into(),
                    choices,
                })),
            ));
        }
        v
    }

    /// A new branch from where HEAD is.
    pub(super) fn head_source(&self) -> Source {
        let at = self.head_name().unwrap_or_else(|| "HEAD".into());
        Source::New { branch: String::new(), at }
    }

    /// Demo: a worktree about to be created.
    pub fn demo_worktree_dialog(&mut self) {
        self.open_worktree_dialog(Source::New { branch: "fix/toolbar".into(), at: "main".into() });
    }
}
