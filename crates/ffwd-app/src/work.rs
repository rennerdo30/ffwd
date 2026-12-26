//! Worker threads. Every Git call happens here, never on the UI thread
//! (AGENTS.md performance rule 1). Results come back as `Msg` through a
//! `Sink`: the winit event-loop proxy in a window, a channel in snapshots.

use ffwd_core::autostash::{Aside, InTheWay, Rest};
use ffwd_core::diff::{self, Details, FileDiff};
use ffwd_core::forecast::Forecast;
use ffwd_core::refops::OpError;
use ffwd_core::refs::{self, Refs, StatusSummary};
use ffwd_core::undo::{self, Back, Point};
use ffwd_core::{Commit, Git, Oid, log};
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::path::PathBuf;
use std::sync::{Arc, Condvar, Mutex};
use std::time::{Duration, Instant};

pub enum Msg {
    Repo(Result<(Git, i64), String>),
    Refs(Result<Refs, String>),
    Status(StatusSummary),
    Log {
        batch: Vec<Commit>,
        done: bool,
        elapsed_ms: f64,
    },
    Details {
        seq: u64,
        result: Result<Box<Details>, String>,
    },
    /// Ignored paths for Local Changes (FF-35).
    Ignored(Result<Vec<String>, String>),
    /// Two ends compared (FF-33); `again`: only the files on disk changed.
    Compared {
        ends: (Oid, Option<Oid>),
        again: bool,
        result: Result<Box<Details>, String>,
    },
    /// Local branches that are probably done with (FF-36).
    Stale(Result<ffwd_core::branches::Stale, String>),
    Diff {
        seq: u64,
        file: usize,
        result: Result<Box<FileDiff>, String>,
    },
    WorkerPanic(String),
    /// Repositories found for the "Open repository" picker.
    Repos(Vec<PathBuf>),
    /// The installed WSL distributions (Windows; for the agents' sandbox).
    WslDistros(Vec<String>),
    /// Git's settings for the Settings page, and a save's result (FF-57).
    GitConf(Vec<(String, String)>),
    GitConfSaved(Result<(), String>),
    /// A path from the system's picker for a settings key.
    Picked(&'static str, Option<String>),
    /// The merge and diff tools Git can start here (FF-42).
    Tools(Vec<String>, Vec<String>),
    /// A terminal session opened, or why not (FF-23).
    AgentNotice(Result<String, String>),
    /// The automatic fetch is due (FF-39).
    AutoFetchTick,
    /// Something wrote in this `.git` folder (the watcher; app-wide).
    GitDirTouched(PathBuf),
    /// The refs or HEAD moved since the history loaded: reload it.
    RepoMoved,
    /// A line for the status bar from a worker (Settings → About).
    Notice(String),
    OpProgress(String),
    /// A branch or history operation's progress, ready to show (FF-48).
    RefProgress(String),
    OpDone(ffwd_core::ops::Outcome),
    /// An agent run's progress (experimental agents).
    Agent(ffwd_agent::Event),
    /// The working tree's changes (Local Changes view).
    Changes(Result<ffwd_core::changes::WorkStatus, String>),
    /// The diff of one changed file (`seq` drops stale answers).
    ChangesDiff {
        seq: u64,
        result: Result<Box<FileDiff>, String>,
    },
    /// A stage, unstage or commit finished. `push`: that is where pushing
    /// after the commit comes in.
    ChangesOp {
        commit: bool,
        push: bool,
        result: Result<String, String>,
    },
    /// Search results (`seq` drops stale searches).
    SearchBatch {
        seq: u64,
        ids: Vec<ffwd_core::search::Match>,
        done: bool,
    },
    /// A merge, rebase, cherry-pick or revert is stopped (or none is), and
    /// where a rebase stands.
    InProgress(Option<&'static str>, Option<Box<ffwd_core::rebase::Stop>>),
    /// A conflicted file's conflicts (Local Changes).
    ConflictFile {
        seq: u64,
        path: String,
        result: Result<(Vec<ffwd_core::conflict::Seg>, &'static str), String>,
    },
    /// The Files view's tree with each file's lowercase path for the filter.
    /// Of a commit, or of the working tree (`None`).
    FilesTree(Option<Oid>, crate::ui::FilesTreeResult),
    FileContent {
        seq: u64,
        result: Result<Box<crate::ui::FileLoaded>, String>,
    },
    FileBlame {
        seq: u64,
        result: Result<Box<ffwd_core::files::Blame>, String>,
    },
    FileHistory {
        seq: u64,
        result: Result<Vec<ffwd_core::files::Version>, String>,
    },
    /// An operation for the activity log (FF-48).
    Activity(Box<crate::ui::ActivityEntry>),
    /// The commits an interactive rebase would rewrite (FF-37).
    RebasePlan(Result<ffwd_core::rebase::Planned, String>),
    /// AI commit message: the request is ready to show (FF-50).
    AiPrepared {
        seq: u64,
        result: crate::ui::AiPrepared,
    },
    /// A piece of the AI's reply.
    AiToken {
        seq: u64,
        text: String,
    },
    AiDone {
        seq: u64,
        result: Result<String, String>,
    },
    /// A clone's latest progress line (app-wide, FF-44).
    CloneProgress(String),
    /// A clone or a new repository is ready (its folder), or why not.
    RepoReady(Result<PathBuf, String>),
    /// A new worktree, to open in a tab.
    WorktreeReady(PathBuf),
    /// Commits to push (ahead) and to pull (behind) the upstream.
    SyncMarks(Vec<ffwd_core::Oid>, Vec<ffwd_core::Oid>),
    /// A patch was made: copied (text) or saved (where), or why not.
    PatchMade(Result<(String, Option<PathBuf>), String>),
    /// A patch to apply was checked: the files it changes, or why it
    /// does not apply cleanly.
    PatchChecked {
        patch: String,
        result: Result<Vec<String>, String>,
    },
    /// An external diff or merge tool closed (or could not start).
    ToolDone {
        merge: bool,
        result: Result<String, String>,
    },
    /// CI runs by commit (GitHub Actions through gh, FF-24).
    CiRuns(Vec<(String, ffwd_core::hosting::Ci, String)>),
    /// The open pull requests from the GitHub CLI, or why there are none.
    PullRequests(Result<Vec<ffwd_core::hosting::PullRequest>, String>),
    /// `gh pr create --web` finished (it opens the browser).
    PrCreate(Result<String, String>),
    /// The reflog of HEAD (FF-43).
    Reflog(Result<Vec<ffwd_core::reflog::Entry>, String>),
    /// A changed image's old and new version (FF-41), for diff `seq`.
    DiffImages {
        seq: u64,
        old: Option<Result<crate::image::Img, String>>,
        new: Option<Result<crate::image::Img, String>>,
    },
    /// A branch, tag or history operation ended.
    /// (with the way back, when it moved the branch).
    RefOp(Result<String, ffwd_core::refops::OpError>, Option<Box<Point>>),
    /// Whether the operation of open question `id` would conflict (FF-37);
    /// `None`: it takes a moment.
    Forecast(u64, Option<Forecast>),
    /// The operation was not started, since it would stop with conflicts.
    WillConflict(Box<RefOp>, Forecast),
    /// Git refused `op`, since uncommitted changes are in the way (FF-38).
    InTheWay(Box<RefOp>, InTheWay),
    /// The operation stopped halfway; the changes from before it wait in
    /// this stash (its commit).
    StashWaits(String),
    /// Whether the user's Git signs tags by default.
    TagsSigned(bool),
    /// What a tag says about itself; `None`: a lightweight one.
    TagInfo(String, Result<Option<ffwd_core::tags::Info>, String>),
    /// What a forced push would replace (FF-71). `asked`: the user chose it;
    /// otherwise a normal push was refused.
    ForcePlan {
        asked: bool,
        result: Result<ffwd_core::force::Verdict, String>,
    },
    /// What a discard removed (for Ctrl+Z).
    Discarded(ffwd_core::changes::Backup),
    /// Who commits, and the commit template.
    MessageSetup(ffwd_core::message::Setup),
    /// The last commit's message, for amend.
    LastMessage(String),
    /// A repository's own settings file, read on a worker.
    RepoSettings(PathBuf, crate::settings::Settings),
}

/// Runs a fetch, pull or push on a worker, reporting progress and the outcome.
/// `aside`: with the uncommitted changes stashed meanwhile.
pub fn run_op(
    git: Git,
    op: ffwd_core::ops::Op,
    aside: Option<Aside>,
    cancel: std::sync::Arc<std::sync::atomic::AtomicBool>,
    sink: &Sink,
) {
    spawn("op", sink, move |sink| {
        let progress = |line| sink(Msg::OpProgress(line));
        let out = match aside {
            Some(a) => {
                let (out, rest) = ffwd_core::ops::run_aside(&git, op, a, cancel, progress);
                if let Rest::Waiting(id) = rest {
                    sink(Msg::StashWaits(id));
                }
                out
            }
            None => ffwd_core::ops::run(&git, op, cancel, progress),
        };
        sink(Msg::OpDone(out));
    });
}

/// A branch, tag or history operation (ffwd-core refops.rs).
#[derive(Clone, Debug)]
pub enum RefOp {
    Checkout(String),
    /// name, start point, check it out
    CreateBranch(String, String, bool),
    Rename(String, String),
    /// Stop a branch tracking its (gone) upstream.
    UnsetUpstream(String),
    /// Make a branch track a remote branch: (branch, upstream).
    SetUpstream(String, String),
    /// name, force
    DeleteBranch(String, bool),
    /// name, commit, message (empty: lightweight), sign it
    CreateTag(String, String, String, bool),
    DeleteTag(String),
    Merge(String, ffwd_core::refops::MergeMode),
    Rebase(String),
    /// Commits, oldest first, and the side merges among them are compared
    /// with (`refops::cherry_pick`).
    CherryPick(Vec<String>, Option<usize>),
    Revert(Vec<String>, Option<usize>),
    Reset(String, ffwd_core::refops::ResetMode),
    /// Abort the stopped merge, rebase, cherry-pick or revert.
    Abort(&'static str),
    /// message, options
    StashSave(String, ffwd_core::stash::SaveOptions),
    /// Stash only these paths (message, paths, new files among them).
    StashFiles(String, Vec<String>, bool),
    /// name, pop (drop after a clean apply)
    StashApply(String, bool),
    StashDrop(String),
    /// name, new message
    StashRename(String, String),
    /// name, URL
    RemoteAdd(String, String),
    RemoteSetUrl(String, String),
    /// old, new
    RemoteRename(String, String),
    RemoteRemove(String),
    RemoteFetch(String),
    RemoteTest(String),
    /// A fetch, pull or push chosen in a dialog (the UI starts it itself).
    Sync(ffwd_core::ops::Op),
    /// Resolve these conflicted files with one side (true: ours).
    TakeSideAll(Vec<String>, bool),
    /// remote, tag
    PushTag(String, String),
    DeleteRemoteTag(String, String),
    /// remote, branch
    PushBranch(String, String),
    DeleteRemoteBranch(String, String),
    /// Several at once (FF-36): remote, branches, tags.
    PushMany(String, Vec<String>, Vec<String>),
    /// branches, tags, force (unmerged branches too)
    DeleteMany(Vec<String>, Vec<String>, bool),
    /// remote, branches, tags
    DeleteRemoteMany(String, Vec<String>, Vec<String>),
    /// Move these branches to their upstreams, without a checkout.
    FastForward(Vec<String>),
    /// branch, remote, name there, track it from now on (FF-39)
    PushTo(String, String, String, bool),
    /// branch, remotes
    PushEverywhere(String, Vec<String>),
    /// Stash names (FF-38).
    StashDropMany(Vec<String>),
    /// folder, what it checks out (FF-45)
    WorktreeAdd(String, ffwd_core::worktrees::Source),
    /// A linked worktree's path, and its branch when that goes too.
    WorktreeRemove(String, Option<String>),
    /// Apply a patch to the working tree; 3-way leaves conflict markers.
    ApplyPatch(String, bool),
    /// Check out a GitHub pull request (remote, number) as `pr/<n>`.
    PrCheckout(String, u32),
    /// Interactive rebase onto a base (`None`: the root), steps oldest first,
    /// and the branches in between that move along.
    RebaseInteractive(Option<String>, Vec<ffwd_core::rebase::Step>, Vec<ffwd_core::rebase::Along>),
    /// Go on after a commit was edited: with the unstaged changes, with this
    /// message for it.
    RebaseGoOn(bool, Option<String>),
    /// Take the commit apart that is being edited.
    RebaseSplit,
    /// Init and update one submodule path, or all.
    SubUpdate(Option<String>),
    /// URL (maybe relative), folder.
    SubAdd(String, String),
    /// path, new path
    SubMove(String, String),
    /// Make the URLs relative: one submodule (by name) or all.
    SubRelative(Option<String>),
    SubAbsolute(String),
    /// Replace the remote branch, exactly as the plan showed it (FF-71).
    ForcePush(Box<ffwd_core::force::Plan>),
    /// Take a history operation back, or redo it (FF-72).
    UndoHistory(Box<Point>),
    /// A step of a bisect (FF-37).
    Bisect(BisectStep),
    /// One of these with the uncommitted changes stashed meanwhile (FF-38).
    Aside(Box<RefOp>, Aside),
    /// Put the changes back that wait in the stash with this commit.
    PutBack(String),
}

/// What a step of a bisect does.
#[derive(Clone, Debug)]
pub enum BisectStep {
    Start {
        bad: String,
        good: String,
    },
    /// The answer for this commit.
    Mark(ffwd_core::bisect::Verdict, String),
    Next,
    End,
}

impl RefOp {
    /// What it does, for the operations that uncommitted changes can be in
    /// the way of and that make sense with them stashed.
    pub fn doing(&self) -> Option<String> {
        use ffwd_core::ops::Op;
        use ffwd_core::refops::MergeMode;
        Some(match self {
            RefOp::Checkout(t) | RefOp::CreateBranch(t, _, true) => format!("Checking out {t}"),
            RefOp::PrCheckout(_, n) => format!("Checking out pull request #{n}"),
            // A squash leaves staged changes of its own.
            RefOp::Merge(_, MergeMode::Squash) => return None,
            RefOp::Merge(w, _) => format!("Merging {w}"),
            RefOp::Rebase(o) => format!("Rebasing onto {o}"),
            RefOp::CherryPick(c, _) => format!("Cherry-picking {}", commits(c)),
            RefOp::Revert(c, _) => format!("Reverting {}", commits(c)),
            RefOp::Sync(Op::Pull | Op::PullMerge | Op::PullRebase) => "Pulling".into(),
            RefOp::Bisect(BisectStep::Start { .. }) => "Starting the bisect".into(),
            RefOp::Bisect(BisectStep::Mark(..) | BisectStep::Next) => "Checking out the next version".into(),
            RefOp::Bisect(BisectStep::End) => "Ending the bisect".into(),
            _ => return None,
        })
    }

    /// Whether it can stop with conflicts that a trial finds beforehand.
    pub fn can_conflict(&self) -> bool {
        use ffwd_core::refops::MergeMode;
        match self {
            RefOp::Merge(_, mode) => *mode != MergeMode::FastForwardOnly,
            RefOp::Rebase(_) | RefOp::CherryPick(..) | RefOp::Revert(..) => true,
            _ => false,
        }
    }

    /// Tries it without touching anything.
    fn forecast(&self, git: &Git) -> Forecast {
        use ffwd_core::forecast as f;
        match self {
            RefOp::Merge(w, _) => f::merge(git, w),
            RefOp::Rebase(o) => f::rebase(git, o),
            RefOp::CherryPick(c, side) => f::cherry_pick(git, &refs(c), *side),
            RefOp::Revert(c, side) => f::revert(git, &refs(c), *side),
            _ => Forecast::Unknown,
        }
    }

    /// What Undo calls this operation and how it goes back, for those that
    /// move the current branch.
    fn undoable(&self) -> Option<(String, Back)> {
        use ffwd_core::refops::{MergeMode, ResetMode};
        Some(match self {
            // A squash leaves changes to commit; the branch stays.
            RefOp::Merge(_, MergeMode::Squash) => return None,
            RefOp::Merge(w, _) => (format!("the merge of {w}"), Back::Files),
            RefOp::Rebase(o) => (format!("the rebase onto {o}"), Back::Files),
            RefOp::RebaseInteractive(..) | RefOp::RebaseGoOn(..) => ("the interactive rebase".into(), Back::Files),
            RefOp::CherryPick(..) => ("the cherry-pick".into(), Back::Files),
            RefOp::Revert(..) => ("the revert".into(), Back::Files),
            RefOp::Reset(_, ResetMode::Soft) => ("the reset".into(), Back::Branch),
            RefOp::Reset(_, ResetMode::Mixed) => ("the reset".into(), Back::Index),
            RefOp::Reset(_, ResetMode::Hard) => ("the reset".into(), Back::Files),
            RefOp::Aside(op, _) => return op.undoable(),
            _ => return None,
        })
    }

    /// What the activity log calls it.
    pub fn title(&self) -> String {
        match self {
            RefOp::Aside(op, a) if a.back => format!("{}, with the changes stashed meanwhile", op.title()),
            RefOp::Aside(op, _) => format!("Stash, then {}", op.title()),
            RefOp::PutBack(_) => "Put the stashed changes back".into(),
            RefOp::Checkout(t) => format!("Checkout {t}"),
            RefOp::CreateBranch(n, ..) => format!("Create branch {n}"),
            RefOp::Rename(o, n) => format!("Rename {o} to {n}"),
            RefOp::UnsetUpstream(b) => format!("Stop {b} tracking its upstream"),
            RefOp::SetUpstream(b, u) => format!("Make {b} track {u}"),
            RefOp::DeleteBranch(n, _) => format!("Delete branch {n}"),
            RefOp::CreateTag(n, ..) => format!("Create tag {n}"),
            RefOp::DeleteTag(n) => format!("Delete tag {n}"),
            RefOp::Merge(w, _) => format!("Merge {w}"),
            RefOp::Rebase(o) => format!("Rebase onto {o}"),
            RefOp::CherryPick(c, _) => format!("Cherry-pick {}", commits(c)),
            RefOp::Revert(c, _) => format!("Revert {}", commits(c)),
            RefOp::Reset(to, _) => format!("Reset to {}", &to[..to.len().min(10)]),
            RefOp::Abort(k) => format!("Abort the {k}"),
            RefOp::StashSave(..) => "Stash".into(),
            RefOp::StashFiles(..) => "Stash some files".into(),
            RefOp::StashApply(n, true) => format!("Pop {n}"),
            RefOp::StashApply(n, false) => format!("Apply {n}"),
            RefOp::StashDrop(n) => format!("Drop {n}"),
            RefOp::StashRename(n, _) => format!("Rename {n}"),
            RefOp::RemoteAdd(n, _) => format!("Add remote {n}"),
            RefOp::RemoteSetUrl(n, _) => format!("Change the URL of {n}"),
            RefOp::RemoteRename(o, n) => format!("Rename remote {o} to {n}"),
            RefOp::RemoteRemove(n) => format!("Remove remote {n}"),
            RefOp::RemoteFetch(n) => format!("Fetch {n}"),
            RefOp::RemoteTest(n) => format!("Test {n}"),
            RefOp::Sync(op) => op.name().to_string(),
            RefOp::TakeSideAll(p, true) => format!("Take ours for {} files", p.len()),
            RefOp::TakeSideAll(p, false) => format!("Take theirs for {} files", p.len()),
            RefOp::PushTag(r, t) => format!("Push tag {t} to {r}"),
            RefOp::PushMany(r, b, t) => format!("Push {} to {r}", ffwd_core::refops::count_refs(b.len(), t.len())),
            RefOp::DeleteMany(b, t, _) => format!("Delete {}", ffwd_core::refops::count_refs(b.len(), t.len())),
            RefOp::DeleteRemoteMany(r, b, t) => {
                format!("Delete {} on {r}", ffwd_core::refops::count_refs(b.len(), t.len()))
            }
            RefOp::StashDropMany(v) => format!("Drop {} stashes", v.len()),
            RefOp::WorktreeAdd(p, _) => format!("Create the worktree {p}"),
            RefOp::WorktreeRemove(p, _) => format!("Remove the worktree {p}"),
            RefOp::DeleteRemoteTag(r, t) => format!("Delete tag {t} on {r}"),
            RefOp::PushBranch(r, b) => format!("Push {b} to {r}"),
            RefOp::PushTo(b, r, to, _) => format!("Push {b} to {r}/{to}"),
            RefOp::Bisect(BisectStep::Start { .. }) => "Start a bisect".into(),
            RefOp::Bisect(BisectStep::Mark(v, of)) => {
                let v = format!("{v:?}").to_lowercase();
                format!("Bisect: {} is {v}", &of[..of.len().min(8)]).replace("is skip", "is skipped")
            }
            RefOp::Bisect(BisectStep::Next) => "Bisect: the next version".into(),
            RefOp::Bisect(BisectStep::End) => "End the bisect".into(),
            RefOp::PushEverywhere(b, r) => format!("Push {b} to {}", r.join(", ")),
            RefOp::FastForward(b) => format!("Fast-forward {}", b.join(", ")),
            RefOp::DeleteRemoteBranch(r, b) => format!("Delete {b} on {r}"),
            RefOp::ApplyPatch(_, false) => "Apply a patch".into(),
            RefOp::ApplyPatch(_, true) => "Apply a patch (3-way)".into(),
            RefOp::PrCheckout(_, n) => format!("Check out pull request #{n}"),
            RefOp::RebaseInteractive(_, steps, _) => format!("Interactive rebase of {} commits", steps.len()),
            RefOp::RebaseGoOn(..) => "Continue the rebase".into(),
            RefOp::RebaseSplit => "Take a commit apart".into(),
            RefOp::SubUpdate(Some(p)) => format!("Update submodule {p}"),
            RefOp::SubUpdate(None) => "Update all submodules".into(),
            RefOp::SubAdd(_, p) => format!("Add submodule {p}"),
            RefOp::SubMove(p, n) => format!("Move submodule {p} to {n}"),
            RefOp::SubRelative(Some(n)) => format!("Make the URL of {n} relative"),
            RefOp::SubRelative(None) => "Make submodule URLs relative".into(),
            RefOp::SubAbsolute(n) => format!("Make the URL of {n} absolute"),
            RefOp::ForcePush(p) => format!("Replace {}", p.shown),
            RefOp::UndoHistory(p) if p.redo => format!("Redo {}", p.what),
            RefOp::UndoHistory(p) => format!("Undo {}", p.what),
        }
    }

    pub fn verb(&self) -> &'static str {
        match self {
            RefOp::Checkout(_) => "Checking out",
            RefOp::CreateBranch(..) => "Creating the branch",
            RefOp::Rename(..) => "Renaming",
            RefOp::UnsetUpstream(_) => "Unsetting the upstream",
            RefOp::SetUpstream(..) => "Setting the upstream",
            RefOp::DeleteBranch(..) | RefOp::DeleteTag(_) => "Deleting",
            RefOp::CreateTag(..) => "Tagging",
            RefOp::Aside(op, _) => op.verb(),
            RefOp::PutBack(_) => "Putting the changes back",
            RefOp::Merge(..) => "Merging",
            RefOp::Rebase(_) => "Rebasing",
            RefOp::CherryPick(..) => "Cherry-picking",
            RefOp::Revert(..) => "Reverting",
            RefOp::Reset(..) => "Resetting",
            RefOp::Abort(_) => "Aborting",
            RefOp::StashSave(..) | RefOp::StashFiles(..) => "Stashing",
            RefOp::StashApply(..) => "Applying the stash",
            RefOp::StashDrop(_) => "Dropping the stash",
            RefOp::StashRename(..) => "Renaming the stash",
            RefOp::RemoteAdd(..) => "Adding the remote",
            RefOp::RemoteSetUrl(..) => "Changing the URL",
            RefOp::RemoteRename(..) => "Renaming the remote",
            RefOp::RemoteRemove(_) => "Removing the remote",
            RefOp::RemoteFetch(_) => "Fetching",
            RefOp::RemoteTest(_) => "Testing the connection",
            RefOp::Sync(op) => op.verb(),
            RefOp::TakeSideAll(..) => "Resolving",
            RefOp::PushTag(..)
            | RefOp::PushBranch(..)
            | RefOp::PushMany(..)
            | RefOp::PushTo(..)
            | RefOp::PushEverywhere(..) => "Pushing",
            RefOp::FastForward(_) => "Moving",
            RefOp::Bisect(BisectStep::End) => "Ending the bisect",
            RefOp::Bisect(_) => "Checking out the next version",
            RefOp::DeleteMany(..) => "Deleting",
            RefOp::DeleteRemoteMany(..) => "Deleting on the remote",
            RefOp::StashDropMany(_) => "Dropping the stashes",
            RefOp::WorktreeAdd(..) => "Creating the worktree",
            RefOp::WorktreeRemove(..) => "Removing the worktree",
            RefOp::DeleteRemoteTag(..) | RefOp::DeleteRemoteBranch(..) => "Deleting on the remote",
            RefOp::ApplyPatch(..) => "Applying the patch",
            RefOp::PrCheckout(..) => "Checking out the pull request",
            RefOp::RebaseInteractive(..) | RefOp::RebaseGoOn(..) => "Rebasing",
            RefOp::RebaseSplit => "Taking the commit apart",
            RefOp::SubUpdate(_) => "Updating submodules",
            RefOp::SubAdd(..) => "Adding the submodule",
            RefOp::SubMove(..) => "Moving the submodule",
            RefOp::SubRelative(_) | RefOp::SubAbsolute(_) => "Rewriting submodule URLs",
            RefOp::ForcePush(_) => "Pushing",
            RefOp::UndoHistory(p) if p.redo => "Redoing",
            RefOp::UndoHistory(_) => "Undoing",
        }
    }
}

/// Says whether an operation is stopped, and where.
pub fn tell_progress(git: &Git, sink: &Sink) {
    let kind = ffwd_core::refops::in_progress(git);
    let stop = if kind == Some("rebase") { ffwd_core::rebase::stop(git) } else { None };
    sink(Msg::InProgress(kind, stop.map(Box::new)));
}

/// How long a check may take before the window says that it runs.
const QUIET: Duration = Duration::from_millis(150);

/// Finds out whether `op` would conflict, for the open question `id`.
pub fn look_ahead(git: Git, op: RefOp, id: u64, sink: &Sink) {
    spawn("forecast", sink, move |sink| {
        let (tx, rx) = std::sync::mpsc::channel();
        let trial = std::thread::spawn(move || {
            let _ = tx.send(op.forecast(&git));
        });
        let found = rx.recv_timeout(QUIET).or_else(|_| {
            sink(Msg::Forecast(id, None));
            rx.recv()
        });
        let _ = trial.join();
        sink(Msg::Forecast(id, Some(found.unwrap_or(Forecast::Unknown))));
    });
}

/// `check`: stop and ask when it would conflict (the user was not told).
pub fn refop(git: Git, op: RefOp, check: bool, sink: &Sink) {
    spawn("refop", sink, move |sink| {
        if check
            && op.can_conflict()
            && let f @ Forecast::Conflicts { .. } = op.forecast(&git)
        {
            return sink(Msg::WillConflict(Box::new(op), f));
        }
        let t = std::time::Instant::now();
        // Long checkouts show git's progress in the status bar (FF-48).
        let verb = op.verb();
        let s2 = sink.clone();
        let hook: ffwd_core::git::ProgressHook = Arc::new(move |line| s2(Msg::RefProgress(format!("{verb}… {line}"))));
        // Where the branch is now, for the way back (outside the recording:
        // the activity log shows the operation's own commands).
        let undoable = op.undoable();
        // A rebase that stopped began before this step.
        let (start, others) = match (&op, &undoable) {
            (_, None) => (None, Vec::new()),
            (RefOp::RebaseGoOn(..), _) => (ffwd_core::rebase::origin(&git), ffwd_core::rebase::moving(&git)),
            (RefOp::Rebase(_) | RefOp::RebaseInteractive(..), _) => (undo::position(&git), undo::branches(&git)),
            _ => (undo::position(&git), Vec::new()),
        };
        let (res, ran) = ffwd_core::git::with_progress(hook, || {
            ffwd_core::git::recording(|| match &op {
                RefOp::Aside(inner, aside) => run_aside(&git, inner, *aside, sink),
                op => run_refop(&git, op),
            })
        });
        let (ok, summary) = match &res {
            Ok(m) => (true, m.clone()),
            Err(e) => (false, e.to_string()),
        };
        let ms = t.elapsed().as_millis() as u32;
        sink(Msg::Activity(Box::new(crate::ui::ActivityEntry::new(&git, op.title(), ok, summary, ms, ran))));
        let back = match (&res, &op, undoable) {
            (Err(_), ..) => None,
            (_, RefOp::UndoHistory(p), _) => Some(undo::reversed(p)),
            (_, _, Some((what, how))) => undo::point(&git, start, &what, how).map(|p| p.with_others(&git, &others)),
            _ => None,
        };
        // Changes in the way are a question, not a failure.
        let ready = match (&res, &op) {
            (Ok(_), RefOp::WorktreeAdd(p, _)) => Some(git.root.join(p.trim())),
            _ => None,
        };
        let inner = match op {
            RefOp::Aside(inner, _) => *inner,
            op => op,
        };
        match res {
            Err(OpError::InTheWay(w)) if inner.doing().is_some() => sink(Msg::InTheWay(Box::new(inner), w)),
            res => sink(Msg::RefOp(res, back.map(Box::new))),
        }
        // After the result: that closes the dialog in this tab.
        if let Some(p) = ready {
            sink(Msg::WorktreeReady(Git::discover(&p).map_or(p, |g| g.root)));
        }
        tell_progress(&git, sink);
    });
}

/// Runs `op` with the uncommitted changes stashed, and says where they are.
fn run_aside(git: &Git, op: &RefOp, aside: Aside, sink: &Sink) -> Result<String, OpError> {
    let doing = op.doing().unwrap_or_else(|| op.title());
    // "Before checking out topic" in the stash list.
    let doing = doing[..1].to_lowercase() + &doing[1..];
    let (r, rest) = ffwd_core::autostash::around(git, &doing, aside, || {
        let r = run_refop(git, op);
        let ok = r.is_ok();
        (r, ok)
    })?;
    if let Rest::Waiting(id) = &rest {
        sink(Msg::StashWaits(id.clone()));
    }
    match r {
        Ok(m) => Ok(format!("{m}. {}", rest.sentence())),
        // Not done and nothing lost, or stopped halfway: the reason says it.
        Err(e) if matches!(rest, Rest::Back | Rest::Waiting(_)) => Err(e),
        Err(e) => Err(OpError::Failed(format!("{e}. {}", rest.sentence()))),
    }
}

fn run_refop(git: &Git, op: &RefOp) -> Result<String, OpError> {
    use ffwd_core::refops as r;
    match op {
        RefOp::Checkout(t) => r::checkout(git, t),
        RefOp::CreateBranch(n, at, sw) => r::create_branch(git, n, at, *sw),
        RefOp::Rename(o, n) => r::rename_branch(git, o, n),
        RefOp::UnsetUpstream(b) => r::unset_upstream(git, b),
        RefOp::SetUpstream(b, u) => r::set_upstream(git, b, u),
        RefOp::DeleteBranch(n, f) => r::delete_branch(git, n, *f),
        RefOp::CreateTag(n, at, m, sign) => ffwd_core::tags::create(git, n, at, m, *sign),
        RefOp::DeleteTag(n) => r::delete_tag(git, n),
        RefOp::Merge(w, m) => r::merge(git, w, *m),
        RefOp::Rebase(o) => r::rebase(git, o),
        RefOp::CherryPick(c, side) => r::cherry_pick(git, &refs(c), *side),
        RefOp::Revert(c, side) => r::revert(git, &refs(c), *side),
        RefOp::Reset(to, m) => r::reset(git, to, *m),
        RefOp::Abort(kind) => ffwd_core::conflict::abort_op(git, kind).map_err(r::OpError::Failed),
        RefOp::StashSave(m, o) => ffwd_core::stash::save(git, m, *o),
        RefOp::StashFiles(m, p, new) => ffwd_core::stash::save_files(git, m, p, *new),
        RefOp::StashApply(n, pop) => ffwd_core::stash::apply(git, n, *pop),
        RefOp::StashDrop(n) => ffwd_core::stash::drop(git, n),
        RefOp::StashRename(n, m) => ffwd_core::stash::rename(git, n, m),
        RefOp::RemoteAdd(n, u) => ffwd_core::remotes::add(git, n, u),
        RefOp::RemoteSetUrl(n, u) => ffwd_core::remotes::set_url(git, n, u),
        RefOp::RemoteRename(o, n) => ffwd_core::remotes::rename(git, o, n),
        RefOp::RemoteRemove(n) => ffwd_core::remotes::remove(git, n),
        RefOp::RemoteFetch(n) => ffwd_core::remotes::fetch(git, n),
        RefOp::RemoteTest(n) => {
            ffwd_core::remotes::test(git, n, std::time::Duration::from_secs(30), Default::default())
        }
        RefOp::Sync(_) => Err(r::OpError::Failed("internal: a sync runs through start_op".into())),
        RefOp::TakeSideAll(paths, ours) => {
            ffwd_core::conflict::take_side_all(git, paths, *ours).map_err(r::OpError::Failed)
        }
        RefOp::PushTag(rm, t) => r::push_tag(git, rm, t),
        RefOp::PushMany(rm, b, t) => ffwd_core::push::many(git, rm, b, t),
        RefOp::DeleteMany(b, t, f) => r::delete_many(git, b, t, *f),
        RefOp::DeleteRemoteMany(rm, b, t) => r::delete_remote_many(git, rm, b, t),
        RefOp::StashDropMany(v) => ffwd_core::stash::drop_many(git, v),
        RefOp::WorktreeAdd(folder, source) => {
            let p = ffwd_core::worktrees::add(git, folder, source)?;
            Ok(format!("Created the worktree {}", p.display()))
        }
        RefOp::WorktreeRemove(p, b) => ffwd_core::worktrees::remove(git, p, b.as_deref()),
        RefOp::DeleteRemoteTag(rm, t) => r::delete_remote_tag(git, rm, t),
        RefOp::PushBranch(rm, b) => ffwd_core::push::branch(git, rm, b),
        RefOp::PushTo(b, rm, to, track) => ffwd_core::push::to_name(git, b, rm, to, *track),
        RefOp::PushEverywhere(b, remotes) => ffwd_core::push::everywhere(git, b, remotes),
        RefOp::FastForward(b) => ffwd_core::branches::fast_forward(git, b),
        RefOp::Bisect(BisectStep::Start { bad, good }) => ffwd_core::bisect::start(git, bad, good),
        RefOp::Bisect(BisectStep::Mark(v, of)) => ffwd_core::bisect::mark(git, *v, of),
        RefOp::Bisect(BisectStep::Next) => ffwd_core::bisect::next(git),
        RefOp::Bisect(BisectStep::End) => ffwd_core::bisect::end(git),
        RefOp::DeleteRemoteBranch(rm, b) => r::delete_remote_branch(git, rm, b),
        RefOp::ApplyPatch(p, three) => ffwd_core::patches::apply(git, p, *three),
        RefOp::PrCheckout(remote, n) => ffwd_core::hosting::checkout(git, remote, *n),
        RefOp::RebaseInteractive(base, steps, along) => ffwd_core::rebase::run_plan(git, base.as_deref(), steps, along),
        RefOp::RebaseGoOn(stage, message) => ffwd_core::rebase::go_on(git, *stage, message.as_deref()),
        RefOp::RebaseSplit => ffwd_core::rebase::split(git),
        RefOp::SubUpdate(p) => ffwd_core::submodules::update(git, p.as_deref()),
        RefOp::SubAdd(u, p) => ffwd_core::submodules::add(git, u, p),
        RefOp::SubMove(p, n) => ffwd_core::submodules::move_to(git, p, n),
        RefOp::SubRelative(n) => ffwd_core::submodules::make_relative(git, n.as_deref()),
        RefOp::SubAbsolute(n) => ffwd_core::submodules::make_absolute(git, n),
        RefOp::ForcePush(p) => ffwd_core::force::push(git, p),
        RefOp::UndoHistory(p) => undo::undo(git, p),
        RefOp::Aside(..) => Err(OpError::Failed("internal: a stash inside a stash".into())),
        RefOp::PutBack(id) => match ffwd_core::autostash::put_back(git, id) {
            rest @ Rest::Stuck(_) => Err(OpError::Failed(rest.sentence())),
            rest => Ok(rest.sentence()),
        },
    }
}

/// What a Local Changes operation does.
pub enum ChangeOp {
    /// Paths, and how many files they are (a rename has two paths).
    Stage(Vec<String>, usize),
    Unstage(Vec<String>, usize),
    /// Stage (from the unstaged side) or unstage hunks or lines.
    Parts(Box<ffwd_core::changes::Entry>, ffwd_core::changes::Side, Vec<ffwd_core::changes::Part>),
    Discard(Vec<ffwd_core::changes::Entry>),
    DiscardParts(Box<ffwd_core::changes::Entry>, Vec<ffwd_core::changes::Part>),
    Restore(ffwd_core::changes::Backup),
    Ignore(String),
    Commit(String, ffwd_core::changes::CommitOptions),
    /// Resolve a conflicted file: one side whole, or the chosen text.
    TakeSide(String, bool),
    SaveResolved(String, String),
    /// Continue the stopped operation.
    Continue(&'static str),
}

/// Looks up what a forced push of the current branch would replace. It
/// fetches that branch first, so the answer is not about an old state.
pub fn force_plan(git: Git, asked: bool, sink: &Sink) {
    spawn("force-plan", sink, move |sink| {
        let result = ffwd_core::force::plan(&git).map_err(|e| e.to_string());
        sink(Msg::ForcePlan { asked, result });
    });
}

/// Lists ignored files and folders (Local Changes, on request).
pub fn ignored_load(git: Git, sink: &Sink) {
    spawn("ignored", sink, move |sink| {
        sink(Msg::Ignored(ffwd_core::changes::ignored(&git).map_err(|e| e.to_string())));
    });
}

pub fn changes_load(git: Git, sink: &Sink) {
    spawn("changes", sink, move |sink| {
        sink(Msg::Changes(ffwd_core::changes::load(&git).map_err(|e| e.to_string())));
        tell_progress(&git, sink);
        // The sidebar's counts follow.
        if let Ok(s) = refs::status(&git) {
            sink(Msg::Status(s));
        }
    });
}

/// "the hunk", "2 hunks", "3 lines": what a partial operation covers.
fn what_of(parts: &[ffwd_core::changes::Part]) -> String {
    let lines: usize = parts.iter().filter_map(|p| p.lines.as_ref()).map(Vec::len).sum();
    match (lines, parts.len()) {
        (0, 1) => "the hunk".into(),
        (0, n) => format!("{n} hunks"),
        (1, _) => "1 line".into(),
        (n, _) => format!("{n} lines"),
    }
}

impl ChangeOp {
    /// What the activity log calls it.
    pub fn title(&self) -> String {
        let files = |n: usize| if n == 1 { "1 file".to_string() } else { format!("{n} files") };
        match self {
            ChangeOp::Stage(_, n) => format!("Stage {}", files(*n)),
            ChangeOp::Unstage(_, n) => format!("Unstage {}", files(*n)),
            ChangeOp::Parts(e, side, p) => {
                let verb = if *side == ffwd_core::changes::Side::Unstaged { "Stage" } else { "Unstage" };
                format!("{verb} {} of {}", what_of(p), e.path)
            }
            ChangeOp::DiscardParts(e, p) => format!("Discard {} of {}", what_of(p), e.path),
            ChangeOp::Discard(v) => format!("Discard {}", files(v.len())),
            ChangeOp::Restore(_) => "Undo the discard".into(),
            ChangeOp::Ignore(p) => format!("Ignore {p}"),
            ChangeOp::Commit(..) => "Commit".into(),
            ChangeOp::TakeSide(p, _) => format!("Resolve {p}"),
            ChangeOp::SaveResolved(p, _) => format!("Resolve {p}"),
            ChangeOp::Continue(k) => format!("Continue the {k}"),
        }
    }
}

pub fn changes_op(git: Git, op: ChangeOp, sink: &Sink) {
    spawn("change-op", sink, move |sink| {
        use ffwd_core::changes as c;
        let t = std::time::Instant::now();
        let ((commit, result), ran) = ffwd_core::git::recording(|| match &op {
            ChangeOp::Stage(p, n) => (false, c::stage(&git, &refs(p)).map(|_| format!("Staged {}", count(*n)))),
            ChangeOp::Unstage(p, n) => (false, c::unstage(&git, &refs(p)).map(|_| format!("Unstaged {}", count(*n)))),
            ChangeOp::Parts(e, side, parts) => {
                let verb = if *side == c::Side::Unstaged { "Staged" } else { "Unstaged" };
                (false, c::toggle_parts(&git, e, *side, parts).map(|_| format!("{verb} {}", what_of(parts))))
            }
            ChangeOp::DiscardParts(e, parts) => (
                false,
                c::discard_parts(&git, e, parts).map(|b| {
                    sink(Msg::Discarded(b));
                    format!("Discarded {} of {} (Ctrl+Z undoes it)", what_of(parts), e.path)
                }),
            ),
            ChangeOp::Discard(entries) => (
                false,
                c::discard(&git, entries).map(|b| {
                    let n = entries.len();
                    sink(Msg::Discarded(b));
                    format!("Discarded the changes to {} (Ctrl+Z undoes it)", count(n))
                }),
            ),
            ChangeOp::Restore(b) => {
                let r = c::restore_backup(&git, b).map(|_| "Restored the discarded changes".into());
                if r.is_err() {
                    // Refused: it can still be undone once the way is clear.
                    sink(Msg::Discarded(b.clone()));
                }
                (false, r)
            }
            ChangeOp::Ignore(p) => (false, c::ignore(&git, p).map(|_| format!("Added {p} to .gitignore"))),
            ChangeOp::Commit(m, o) => (true, c::commit(&git, m, o).map(|s| format!("Committed {s}"))),
            ChangeOp::TakeSide(p, ours) => (false, ffwd_core::conflict::take_side(&git, p, *ours)),
            ChangeOp::SaveResolved(p, t) => (false, ffwd_core::conflict::save_resolved(&git, p, t)),
            ChangeOp::Continue(kind) => (true, ffwd_core::conflict::continue_op(&git, kind)),
        });
        let (ok, summary) = match &result {
            Ok(m) => (true, m.clone()),
            Err(e) => (false, e.clone()),
        };
        let ms = t.elapsed().as_millis() as u32;
        sink(Msg::Activity(Box::new(crate::ui::ActivityEntry::new(&git, op.title(), ok, summary, ms, ran))));
        // Not in the middle of a rebase, and not because one goes on.
        let push = match &op {
            ChangeOp::Commit(..) => ffwd_core::refops::in_progress(&git).is_none(),
            ChangeOp::Continue(kind) => *kind == "merge",
            _ => false,
        };
        sink(Msg::ChangesOp { commit, push, result });
        sink(Msg::Changes(c::load(&git).map_err(|e| e.to_string())));
        tell_progress(&git, sink);
        if let Ok(s) = refs::status(&git) {
            sink(Msg::Status(s));
        }
    });
}

fn refs(v: &[String]) -> Vec<&str> {
    v.iter().map(String::as_str).collect()
}

/// `1a2b3c4d5e` or `3 commits`.
fn commits(v: &[String]) -> String {
    match v {
        [one] => one[..one.len().min(10)].to_string(),
        v => format!("{} commits", v.len()),
    }
}

fn count(n: usize) -> String {
    if n == 1 { "1 file".into() } else { format!("{n} files") }
}

pub fn last_message(git: Git, sink: &Sink) {
    spawn("last-message", sink, move |sink| {
        if let Ok(m) = ffwd_core::changes::last_message(&git) {
            sink(Msg::LastMessage(m));
        }
    });
}

/// Finds Git repositories in `roots` and one level below them (a folder
/// with a `.git` folder), for the repository picker. Bounded: at most 2,000
/// folders are looked at.
pub fn scan_repos(roots: Vec<PathBuf>, sink: &Sink) {
    spawn("scan", sink, move |sink| {
        let mut found = Vec::new();
        let looked = std::cell::Cell::new(0usize);
        let visit = |dir: &std::path::Path, found: &mut Vec<PathBuf>| {
            looked.set(looked.get() + 1);
            // A main repository has a .git folder; linked worktrees (a .git
            // file) belong to their repository and are not listed here.
            if dir.join(".git").is_dir() {
                found.push(dir.to_path_buf());
                return false;
            }
            true
        };
        for root in roots {
            if !visit(&root, &mut found) {
                continue;
            }
            let Ok(rd) = std::fs::read_dir(&root) else { continue };
            for e in rd.flatten().take(2000) {
                if looked.get() > 2000 {
                    break;
                }
                let p = e.path();
                let hidden = p.file_name().is_some_and(|n| n.to_string_lossy().starts_with(['.', '_']));
                if !hidden && p.is_dir() && visit(&p, &mut found) {
                    // One level deeper for folders that group repositories.
                    if let Ok(inner) = std::fs::read_dir(&p) {
                        for e in inner.flatten().take(200) {
                            if e.path().is_dir() {
                                visit(&e.path(), &mut found);
                            }
                        }
                    }
                }
            }
        }
        found.sort();
        found.dedup();
        sink(Msg::Repos(found));
    });
}

pub type Sink = Arc<dyn Fn(Msg) + Send + Sync>;

/// Runs `f` on a named thread; a panic is reported as a message instead
/// of taking the process down.
pub fn spawn(name: &str, sink: &Sink, f: impl FnOnce(&Sink) + Send + 'static) {
    let sink = sink.clone();
    let label = name.to_string();
    let _ = std::thread::Builder::new().name(format!("ffwd-{name}")).spawn(move || {
        if let Err(p) = catch_unwind(AssertUnwindSafe(|| f(&sink))) {
            let what = p
                .downcast_ref::<&str>()
                .map(|s| s.to_string())
                .or_else(|| p.downcast_ref::<String>().cloned())
                .unwrap_or_else(|| "unknown panic".into());
            sink(Msg::WorkerPanic(format!("{label}: {what}")));
        }
    });
}

/// Opens the repository and starts the loaders. Returns immediately.
pub fn start(path: PathBuf, sink: &Sink) {
    start_scoped(path, false, true, sink)
}

/// [`start`]; `head_only` loads only the current branch's history.
/// With `stashes` the stashes are rows of the history (FF-33).
pub fn start_scoped(path: PathBuf, head_only: bool, stashes: bool, sink: &Sink) {
    // All loaders start at once: git finds the repository from any folder
    // inside it, so nothing waits for discovery.
    let git = Git { root: path.clone() };
    spawn("repo", sink, move |sink| {
        let git = match Git::discover(&path) {
            Ok(g) => g,
            Err(e) => {
                sink(Msg::Repo(Err(e.to_string())));
                return;
            }
        };
        // The local UTC offset, as git sees it (no time-zone crate needed).
        let tz = git
            .output_limited(&["log", "-1", "--format=%cd", "--date=format-local:%z"], 64)
            .ok()
            .and_then(|b| parse_tz(String::from_utf8_lossy(&b).trim()))
            .unwrap_or(0);
        sink(Msg::Repo(Ok((git, tz))));
    });
    let g = git.clone();
    spawn("refs", sink, move |sink| {
        // The key first: a change during the load then shows as a
        // difference at the next check, never as a missed one.
        let key = refs::state_key(&g).ok();
        let r = refs::load(&g).map(|mut r| {
            r.key = key;
            r.common_dir = refs::common_dir(&g);
            r
        });
        sink(Msg::Refs(r.map_err(|e| e.to_string())))
    });
    let g = git.clone();
    spawn("status", sink, move |sink| {
        if let Ok(s) = refs::status(&g) {
            sink(Msg::Status(s));
        }
        tell_progress(&g, sink);
    });
    // Commits to push and to pull, for the marks in the list (FF-33).
    let g = git.clone();
    spawn("sync-marks", sink, move |sink| {
        let ids = |range: &str| -> Vec<ffwd_core::Oid> {
            g.output_limited(&["rev-list", "--max-count=2000", range], 1 << 20)
                .map(|b| b.split(|&c| c == b'\n').filter_map(|l| ffwd_core::Oid::from_hex(l.trim_ascii())).collect())
                .unwrap_or_default()
        };
        sink(Msg::SyncMarks(ids("@{u}..HEAD"), ids("HEAD..@{u}")));
    });
    spawn("history", sink, move |sink| {
        let t = Instant::now();
        let r = log::stream_with(&git, head_only, stashes, 200, Duration::from_millis(100), |batch, done| {
            sink(Msg::Log { batch, done, elapsed_ms: t.elapsed().as_secs_f64() * 1000.0 });
        });
        if let Err(e) = r {
            sink(Msg::WorkerPanic(format!("history: {e}")));
        }
    });
}

fn parse_tz(s: &str) -> Option<i64> {
    let (sign, rest) = match s.as_bytes().first()? {
        b'+' => (1, &s[1..]),
        b'-' => (-1, &s[1..]),
        _ => return None,
    };
    if rest.len() != 4 {
        return None;
    }
    let h: i64 = rest[..2].parse().ok()?;
    let m: i64 = rest[2..].parse().ok()?;
    Some(sign * (h * 3600 + m * 60))
}

/// What a changed file's diff is between.
#[derive(Clone, Debug)]
pub enum DiffFor {
    /// A commit and its parents (the first one counts).
    Commit(Oid, Vec<Oid>),
    /// A comparison.
    Compare(Oid, Option<Oid>),
}

enum Req {
    /// The tab closed or reloaded: the worker thread ends.
    Stop,
    Details {
        seq: u64,
        id: Oid,
    },
    Diff {
        seq: u64,
        between: DiffFor,
        file: usize,
        change: Box<diff::FileChange>,
        opts: diff::DiffOpts,
    },
    /// A changed file of the working tree or the index.
    ChangeDiff {
        seq: u64,
        entry: Box<ffwd_core::changes::Entry>,
        side: ffwd_core::changes::Side,
        /// Changes in whitespace only left out (for reading, not staging).
        ignore_ws: bool,
    },
}

/// One long-lived worker for commit details and diffs. It only keeps the
/// newest request of each kind: holding an arrow key through history never
/// queues up hundreds of git processes.
/// Waiting requests: (details, commit diff, Local Changes diff). The
/// Local Changes diff has its own place, so a history selection (which
/// replaces details and the commit diff) never drops it (FF-56).
type Slot = Arc<(Mutex<(Option<Req>, Option<Req>, Option<Req>)>, Condvar)>;

pub struct DetailWorker {
    slot: Slot,
}

impl DetailWorker {
    pub fn new(git: Git, sink: &Sink) -> DetailWorker {
        let slot: Slot = Arc::new((Mutex::new((None, None, None)), Condvar::new()));
        let s = slot.clone();
        spawn("details", sink, move |sink| {
            loop {
                let req = {
                    let (m, cv) = &*s;
                    let Ok(mut g) = m.lock() else { return };
                    loop {
                        if let Some(r) = g.0.take().or_else(|| g.1.take()).or_else(|| g.2.take()) {
                            break r;
                        }
                        g = match cv.wait(g) {
                            Ok(g) => g,
                            Err(_) => return,
                        };
                    }
                };
                match req {
                    Req::Stop => return,
                    Req::Details { seq, id } => {
                        let result = diff::details(&git, id).map(Box::new).map_err(|e| e.to_string());
                        sink(Msg::Details { seq, result });
                    }
                    Req::Diff { seq, between, file, change, opts } => {
                        let result = match between {
                            DiffFor::Commit(id, parents) => diff::file_diff_with(&git, id, &parents, &change, opts),
                            DiffFor::Compare(a, b) => diff::compare_file(&git, a, b, &change, opts),
                        };
                        let result = result.map(Box::new).map_err(|e| e.to_string());
                        sink(Msg::Diff { seq, file, result });
                    }
                    Req::ChangeDiff { seq, entry, side, ignore_ws } => {
                        let result = ffwd_core::changes::diff_with(&git, &entry, side, ignore_ws)
                            .map(Box::new)
                            .map_err(|e| e.to_string());
                        sink(Msg::ChangesDiff { seq, result });
                    }
                }
            }
        });
        DetailWorker { slot }
    }

    pub fn details(&self, seq: u64, id: Oid) {
        let (m, cv) = &*self.slot;
        if let Ok(mut g) = m.lock() {
            g.0 = Some(Req::Details { seq, id });
            g.1 = None;
            cv.notify_one();
        }
    }

    pub fn diff(&self, seq: u64, between: DiffFor, file: usize, change: diff::FileChange, opts: diff::DiffOpts) {
        let (m, cv) = &*self.slot;
        if let Ok(mut g) = m.lock() {
            g.1 = Some(Req::Diff { seq, between, file, change: Box::new(change), opts });
            cv.notify_one();
        }
    }
}

impl DetailWorker {
    /// The diff of a changed file; replaces any waiting diff request.
    pub fn change_diff(
        &self,
        seq: u64,
        entry: ffwd_core::changes::Entry,
        side: ffwd_core::changes::Side,
        ignore_ws: bool,
    ) {
        let (m, cv) = &*self.slot;
        if let Ok(mut g) = m.lock() {
            g.2 = Some(Req::ChangeDiff { seq, entry: Box::new(entry), side, ignore_ws });
            cv.notify_one();
        }
    }
}

impl Drop for DetailWorker {
    fn drop(&mut self) {
        let (m, cv) = &*self.slot;
        if let Ok(mut g) = m.lock() {
            g.0 = Some(Req::Stop);
            g.1 = None;
            g.2 = None;
            cv.notify_one();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A history selection (details) right after a Local Changes diff
    /// request must not drop the diff: both answers arrive (FF-56).
    #[test]
    fn a_history_selection_never_drops_a_local_changes_diff() {
        let dir = std::env::temp_dir().join(format!("ffwd-work-slots-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let g = Git { root: dir.clone() };
        for a in [
            &["init", "-q", "-b", "main"][..],
            &["config", "user.name", "ffwd test"],
            &["config", "user.email", "test@example.invalid"],
            &["config", "commit.gpgsign", "false"],
        ] {
            g.output(a).unwrap();
        }
        std::fs::write(dir.join("a.txt"), "a\n").unwrap();
        g.output(&["add", "."]).unwrap();
        g.output(&["commit", "-q", "-m", "first"]).unwrap();
        std::fs::write(dir.join("a.txt"), "b\n").unwrap();
        let head = Oid::from_hex(g.output(&["rev-parse", "HEAD"]).unwrap().trim_ascii()).unwrap();
        let st = ffwd_core::changes::load(&g).unwrap();
        let entry = st.side(ffwd_core::changes::Side::Unstaged)[0].clone();
        let (tx, rx) = std::sync::mpsc::channel::<Msg>();
        let tx = Mutex::new(tx);
        let sink: Sink = Arc::new(move |m| {
            if let Ok(t) = tx.lock() {
                let _ = t.send(m);
            }
        });
        let w = DetailWorker::new(g.clone(), &sink);
        for round in 0..20u64 {
            w.change_diff(round * 2, entry.clone(), ffwd_core::changes::Side::Unstaged, false);
            w.details(round * 2 + 1, head);
            let (mut diff, mut details) = (false, false);
            let until = std::time::Instant::now() + Duration::from_secs(20);
            while !(diff && details) {
                let left = until.saturating_duration_since(std::time::Instant::now());
                assert!(!left.is_zero(), "round {round}: diff {diff}, details {details}");
                match rx.recv_timeout(left) {
                    Ok(Msg::ChangesDiff { seq, .. }) if seq == round * 2 => diff = true,
                    Ok(Msg::Details { seq, .. }) if seq == round * 2 + 1 => details = true,
                    _ => {}
                }
            }
        }
        drop(w);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
