//! Repository model for ffwd. Everything here runs on worker threads; the UI
//! only receives finished values.
//!
//! The proof of concept reads through the `git` CLI (the same semantics as
//! the user's own Git, hooks and config). The backend decision between the
//! CLI, gitoxide and libgit2 is open (docs/SPEC.md §4) and will be measured.

pub mod autostash;
pub mod bisect;
pub mod branches;
pub mod changes;
pub mod clone;
pub mod conflict;
pub mod diff;
pub mod files;
pub mod force;
pub mod forecast;
pub mod git;
pub mod graph;
pub mod hosting;
pub mod log;
pub mod message;
pub mod ops;
pub mod patches;
pub mod push;
pub mod rebase;
pub mod reflog;
pub mod refops;
pub mod refs;
pub mod remotes;
pub mod search;
pub mod stash;
pub mod submodules;
pub mod tags;
pub mod tools;
pub mod undo;
pub mod web;
pub mod worktrees;

pub use git::{Git, GitError};
pub use graph::{Graph, GraphRow, Seg};
pub use log::{Commit, Oid};
