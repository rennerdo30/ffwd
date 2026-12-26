//! The shared icon set: small vector glyphs drawn with the canvas's
//! strokes and fills, on a unit grid (-1..1) scaled to the requested
//! half-size. Solid colours only, so remote sessions compress them well.
//! Menus, toolbar buttons, bar buttons and ref labels use these.

use super::*;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Glyph {
    Branch,
    Tag,
    Remote,
    Head,
    Commit,
    Merge,
    Rebase,
    /// The interactive rebase plan: a list with a move arrow.
    Plan,
    CherryPick,
    Revert,
    Reset,
    Checkout,
    Copy,
    Patch,
    /// The working tree's changes: plus, slash, minus.
    Changes,
    Save,
    Edit,
    Trash,
    Folder,
    Terminal,
    Editor,
    Search,
    Up,
    Down,
    Undo,
    Fetch,
    Pull,
    Push,
    Stash,
    Plus,
    Gear,
    Link,
    DiffTool,
    Update,
    Ignore,
    Clock,
    PullRequest,
    Submodule,
    Close,
    Check,
    /// A triangle with a mark.
    Warning,
    /// The large view: corners pointing out (in, when `Collapse`).
    Expand,
    Collapse,
    Text,
    /// A filled colour dot (tab colours).
    Swatch(u32),
}

impl Glyph {
    /// Every named icon, for the component reference sheet (`--snapshot-ui`).
    pub const ALL: &'static [(&'static str, Glyph)] = &[
        ("Branch", Glyph::Branch),
        ("Tag", Glyph::Tag),
        ("Remote", Glyph::Remote),
        ("Head", Glyph::Head),
        ("Commit", Glyph::Commit),
        ("Merge", Glyph::Merge),
        ("Rebase", Glyph::Rebase),
        ("Plan", Glyph::Plan),
        ("CherryPick", Glyph::CherryPick),
        ("Revert", Glyph::Revert),
        ("Reset", Glyph::Reset),
        ("Checkout", Glyph::Checkout),
        ("Copy", Glyph::Copy),
        ("Patch", Glyph::Patch),
        ("Changes", Glyph::Changes),
        ("Save", Glyph::Save),
        ("Edit", Glyph::Edit),
        ("Trash", Glyph::Trash),
        ("Folder", Glyph::Folder),
        ("Terminal", Glyph::Terminal),
        ("Editor", Glyph::Editor),
        ("Search", Glyph::Search),
        ("Up", Glyph::Up),
        ("Down", Glyph::Down),
        ("Undo", Glyph::Undo),
        ("Fetch", Glyph::Fetch),
        ("Pull", Glyph::Pull),
        ("Push", Glyph::Push),
        ("Stash", Glyph::Stash),
        ("Plus", Glyph::Plus),
        ("Gear", Glyph::Gear),
        ("Link", Glyph::Link),
        ("DiffTool", Glyph::DiffTool),
        ("Update", Glyph::Update),
        ("Ignore", Glyph::Ignore),
        ("Clock", Glyph::Clock),
        ("PullRequest", Glyph::PullRequest),
        ("Submodule", Glyph::Submodule),
        ("Close", Glyph::Close),
        ("Check", Glyph::Check),
        ("Warning", Glyph::Warning),
        ("Expand", Glyph::Expand),
        ("Collapse", Glyph::Collapse),
        ("Text", Glyph::Text),
    ];
}

impl Ui {
    /// Draws `g` centred at (cx, cy), `s` pixels from the centre to the
    /// edge of its box.
    pub(super) fn glyph(&self, cv: &mut Canvas, g: Glyph, cx: f32, cy: f32, s: f32, color: u32) {
        let p = |u: f32, v: f32| (cx + u * s, cy + v * s);
        let w = self.pf(1.5).max(s * 0.2);
        let line = |cv: &mut Canvas, pts: &[(f32, f32)]| {
            let v: Vec<(f32, f32)> = pts.iter().map(|&(u, v)| p(u, v)).collect();
            cv.stroke(&v, w, color);
        };
        let dot = |cv: &mut Canvas, u: f32, v: f32, r: f32| {
            let (x, y) = p(u, v);
            cv.fill_circle(x, y, r * s, color);
        };
        let ring = |cv: &mut Canvas, u: f32, v: f32, r: f32| {
            let (x, y) = p(u, v);
            cv.ring(x, y, r * s, w, color);
        };
        // An arrow from (u0, v0) to (u1, v1) with a head at the end.
        let arrow = |cv: &mut Canvas, u0: f32, v0: f32, u1: f32, v1: f32| {
            line(cv, &[(u0, v0), (u1, v1)]);
            let (du, dv) = (u1 - u0, v1 - v0);
            let len = (du * du + dv * dv).sqrt().max(0.001);
            let (ux, uy) = (du / len, dv / len);
            let h = 0.45;
            line(
                cv,
                &[(u1 - ux * h - uy * h, v1 - uy * h + ux * h), (u1, v1), (u1 - ux * h + uy * h, v1 - uy * h - ux * h)],
            );
        };
        let rect = |cv: &mut Canvas, u0: f32, v0: f32, u1: f32, v1: f32| {
            line(cv, &[(u0, v0), (u1, v0), (u1, v1), (u0, v1), (u0, v0)]);
        };
        match g {
            Glyph::Branch => {
                line(cv, &[(-0.5, -0.9), (-0.5, 0.9)]);
                let (a, b, c, d) = (p(0.55, -0.45), p(0.55, 0.15), p(-0.5, 0.1), p(-0.5, 0.6));
                cv.bezier(a, b, c, d, w, color);
                dot(cv, 0.55, -0.6, 0.3);
                dot(cv, -0.5, 0.9, 0.22);
            }
            Glyph::Tag => {
                line(cv, &[(-0.95, 0.0), (-0.35, -0.7), (0.9, -0.7), (0.9, 0.7), (-0.35, 0.7), (-0.95, 0.0)]);
                dot(cv, -0.3, 0.0, 0.16);
            }
            Glyph::Remote => {
                ring(cv, 0.0, 0.0, 0.85);
                line(cv, &[(-0.85, 0.0), (0.85, 0.0)]);
                let (a, b, c, d) = (p(0.0, -0.85), p(0.55, -0.4), p(0.55, 0.4), p(0.0, 0.85));
                cv.bezier(a, b, c, d, w, color);
                let (a, b, c, d) = (p(0.0, -0.85), p(-0.55, -0.4), p(-0.55, 0.4), p(0.0, 0.85));
                cv.bezier(a, b, c, d, w, color);
            }
            Glyph::Head => {
                ring(cv, 0.0, 0.0, 0.8);
                dot(cv, 0.0, 0.0, 0.38);
            }
            Glyph::Commit => {
                ring(cv, 0.0, 0.0, 0.45);
                line(cv, &[(-1.0, 0.0), (-0.45, 0.0)]);
                line(cv, &[(0.45, 0.0), (1.0, 0.0)]);
            }
            Glyph::Merge => {
                // Two lines joining into one.
                let (a, b, c, d) = (p(-0.6, -0.75), p(-0.6, -0.1), p(0.0, -0.1), p(0.0, 0.3));
                cv.bezier(a, b, c, d, w, color);
                let (a, b, c, d) = (p(0.6, -0.75), p(0.6, -0.1), p(0.0, -0.1), p(0.0, 0.3));
                cv.bezier(a, b, c, d, w, color);
                line(cv, &[(0.0, 0.3), (0.0, 0.9)]);
                dot(cv, -0.6, -0.8, 0.24);
                dot(cv, 0.6, -0.8, 0.24);
            }
            Glyph::Plan => {
                for v in [-0.6, 0.0, 0.6] {
                    line(cv, &[(-0.1, v), (0.9, v)]);
                }
                arrow(cv, -0.65, 0.75, -0.65, -0.75);
            }
            Glyph::Rebase => {
                line(cv, &[(-0.55, -0.8), (-0.55, 0.8)]);
                dot(cv, -0.55, -0.8, 0.22);
                dot(cv, -0.55, 0.8, 0.22);
                arrow(cv, 0.5, 0.8, 0.5, -0.75);
            }
            Glyph::CherryPick => {
                dot(cv, -0.45, 0.55, 0.32);
                dot(cv, 0.4, 0.65, 0.32);
                let (a, b, c, d) = (p(-0.45, 0.3), p(-0.3, -0.3), p(0.0, -0.7), p(0.2, -0.85));
                cv.bezier(a, b, c, d, w, color);
                line(cv, &[(0.4, 0.4), (0.2, -0.85)]);
            }
            Glyph::Revert | Glyph::Undo => {
                let (a, b, c, d) = (p(0.75, 0.75), p(0.95, -0.2), p(0.2, -0.6), p(-0.65, -0.35));
                cv.bezier(a, b, c, d, w, color);
                line(cv, &[(-0.25, -0.8), (-0.7, -0.35), (-0.2, 0.05)]);
            }
            Glyph::Reset => {
                line(cv, &[(-0.85, -0.8), (-0.85, 0.8)]);
                arrow(cv, 0.9, 0.0, -0.45, 0.0);
            }
            Glyph::Checkout => {
                ring(cv, 0.45, 0.0, 0.42);
                arrow(cv, -1.0, 0.0, -0.1, 0.0);
            }
            Glyph::Copy => {
                rect(cv, -0.85, -0.45, 0.35, 0.9);
                line(cv, &[(-0.35, -0.45), (-0.35, -0.9), (0.85, -0.9), (0.85, 0.4), (0.35, 0.4)]);
            }
            Glyph::Patch | Glyph::Text => {
                line(cv, &[(-0.7, -0.9), (0.3, -0.9), (0.7, -0.5), (0.7, 0.9), (-0.7, 0.9), (-0.7, -0.9)]);
                line(cv, &[(-0.35, -0.2), (0.35, -0.2)]);
                line(cv, &[(-0.35, 0.2), (0.35, 0.2)]);
                if g == Glyph::Patch {
                    line(cv, &[(0.0, -0.55), (0.0, 0.15)]);
                } else {
                    line(cv, &[(-0.35, 0.55), (0.1, 0.55)]);
                }
            }
            Glyph::Changes => {
                // Plus, a slash, minus: what changed.
                line(cv, &[(-0.95, -0.45), (-0.05, -0.45)]);
                line(cv, &[(-0.5, -0.9), (-0.5, 0.0)]);
                line(cv, &[(0.75, -0.95), (-0.75, 0.95)]);
                line(cv, &[(0.05, 0.5), (0.95, 0.5)]);
            }
            Glyph::Save => {
                arrow(cv, 0.0, -0.9, 0.0, 0.35);
                line(cv, &[(-0.85, 0.3), (-0.85, 0.85), (0.85, 0.85), (0.85, 0.3)]);
            }
            Glyph::Edit => {
                line(cv, &[(-0.75, 0.75), (0.55, -0.55)]);
                line(cv, &[(0.35, -0.75), (0.75, -0.35)]);
                line(cv, &[(-0.85, 0.85), (-0.75, 0.45), (-0.45, 0.75), (-0.85, 0.85)]);
            }
            Glyph::Trash => {
                line(cv, &[(-0.85, -0.6), (0.85, -0.6)]);
                line(cv, &[(-0.3, -0.6), (-0.3, -0.9), (0.3, -0.9), (0.3, -0.6)]);
                line(cv, &[(-0.6, -0.6), (-0.5, 0.9), (0.5, 0.9), (0.6, -0.6)]);
            }
            Glyph::Folder => {
                line(
                    cv,
                    &[(-0.9, -0.7), (-0.25, -0.7), (0.0, -0.45), (0.9, -0.45), (0.9, 0.75), (-0.9, 0.75), (-0.9, -0.7)],
                );
            }
            Glyph::Terminal => {
                rect(cv, -0.9, -0.75, 0.9, 0.75);
                line(cv, &[(-0.5, -0.3), (-0.15, 0.0), (-0.5, 0.3)]);
                line(cv, &[(0.05, 0.35), (0.5, 0.35)]);
            }
            Glyph::Editor => {
                line(cv, &[(-0.3, -0.6), (-0.85, 0.0), (-0.3, 0.6)]);
                line(cv, &[(0.3, -0.6), (0.85, 0.0), (0.3, 0.6)]);
                line(cv, &[(0.15, -0.8), (-0.15, 0.8)]);
            }
            Glyph::Search => {
                ring(cv, -0.2, -0.2, 0.55);
                line(cv, &[(0.22, 0.22), (0.85, 0.85)]);
            }
            Glyph::Up => line(cv, &[(-0.7, 0.35), (0.0, -0.35), (0.7, 0.35)]),
            Glyph::Down => line(cv, &[(-0.7, -0.35), (0.0, 0.35), (0.7, -0.35)]),
            Glyph::Fetch => {
                arrow(cv, 0.0, -0.9, 0.0, 0.55);
                line(cv, &[(-0.5, 0.9), (0.5, 0.9)]);
            }
            Glyph::Pull => {
                arrow(cv, 0.0, -0.9, 0.0, 0.35);
                line(cv, &[(-0.85, 0.2), (-0.85, 0.85), (0.85, 0.85), (0.85, 0.2)]);
            }
            Glyph::Push => {
                arrow(cv, 0.0, 0.5, 0.0, -0.9);
                line(cv, &[(-0.85, 0.2), (-0.85, 0.85), (0.85, 0.85), (0.85, 0.2)]);
            }
            Glyph::Stash => {
                rect(cv, -0.85, -0.3, 0.85, 0.85);
                line(cv, &[(-0.95, -0.65), (0.95, -0.65)]);
                line(cv, &[(-0.3, 0.2), (0.3, 0.2)]);
            }
            Glyph::Plus => {
                line(cv, &[(-0.75, 0.0), (0.75, 0.0)]);
                line(cv, &[(0.0, -0.75), (0.0, 0.75)]);
            }
            Glyph::Close => {
                line(cv, &[(-0.6, -0.6), (0.6, 0.6)]);
                line(cv, &[(-0.6, 0.6), (0.6, -0.6)]);
            }
            Glyph::Check => line(cv, &[(-0.75, 0.05), (-0.25, 0.55), (0.75, -0.55)]),
            Glyph::Warning => {
                line(cv, &[(0.0, -0.85), (0.95, 0.8), (-0.95, 0.8), (0.0, -0.85)]);
                line(cv, &[(0.0, -0.25), (0.0, 0.2)]);
                dot(cv, 0.0, 0.5, 0.13);
            }
            Glyph::Expand => {
                line(cv, &[(-0.9, -0.35), (-0.9, -0.9), (-0.35, -0.9)]);
                line(cv, &[(0.35, -0.9), (0.9, -0.9), (0.9, -0.35)]);
                line(cv, &[(-0.9, 0.35), (-0.9, 0.9), (-0.35, 0.9)]);
                line(cv, &[(0.35, 0.9), (0.9, 0.9), (0.9, 0.35)]);
            }
            Glyph::Collapse => {
                line(cv, &[(-0.9, -0.35), (-0.35, -0.35), (-0.35, -0.9)]);
                line(cv, &[(0.35, -0.9), (0.35, -0.35), (0.9, -0.35)]);
                line(cv, &[(-0.9, 0.35), (-0.35, 0.35), (-0.35, 0.9)]);
                line(cv, &[(0.35, 0.9), (0.35, 0.35), (0.9, 0.35)]);
            }
            Glyph::Gear => {
                let (ro, ri) = (0.95 * s, 0.6 * s);
                for k in 0..8 {
                    let a = k as f32 * std::f32::consts::FRAC_PI_4;
                    let (sn, c) = a.sin_cos();
                    cv.stroke(&[(cx + c * ri, cy + sn * ri), (cx + c * ro, cy + sn * ro)], w * 1.4, color);
                }
                ring(cv, 0.0, 0.0, 0.62);
            }
            Glyph::Link => {
                line(cv, &[(0.1, -0.8), (-0.8, -0.8), (-0.8, 0.8), (0.8, 0.8), (0.8, -0.1)]);
                arrow(cv, -0.1, 0.1, 0.85, -0.85);
            }
            Glyph::DiffTool => {
                rect(cv, -0.9, -0.75, -0.1, 0.75);
                rect(cv, 0.1, -0.75, 0.9, 0.75);
                line(cv, &[(-0.65, -0.2), (-0.35, -0.2)]);
                line(cv, &[(0.35, 0.2), (0.65, 0.2)]);
            }
            Glyph::Update => {
                ring(cv, 0.0, 0.0, 0.9);
                arrow(cv, 0.0, -0.5, 0.0, 0.45);
            }
            Glyph::Ignore => {
                ring(cv, 0.0, 0.0, 0.8);
                line(cv, &[(-0.55, 0.55), (0.55, -0.55)]);
            }
            Glyph::Clock => {
                ring(cv, 0.0, 0.0, 0.85);
                line(cv, &[(0.0, -0.5), (0.0, 0.0), (0.4, 0.3)]);
            }
            Glyph::PullRequest => {
                dot(cv, -0.55, -0.7, 0.25);
                dot(cv, -0.55, 0.75, 0.25);
                line(cv, &[(-0.55, -0.7), (-0.55, 0.75)]);
                dot(cv, 0.55, 0.75, 0.25);
                line(cv, &[(0.55, 0.75), (0.55, -0.4), (0.1, -0.75)]);
            }
            Glyph::Submodule => {
                rect(cv, -0.85, -0.85, 0.85, 0.85);
                dot(cv, 0.0, 0.0, 0.25);
            }
            Glyph::Swatch(c) => cv.fill_circle(cx, cy, 0.6 * s, c),
        }
    }
}

/// The icon a menu action shows (FF-57): chosen from the action, so new
/// menu items get one without extra code.
pub(super) fn for_act(act: &super::menu::MenuAct) -> Option<Glyph> {
    use super::menu::{MenuAct as M, NameAct as N};
    use crate::work::RefOp as R;
    let op = |o: &R| -> Option<Glyph> {
        Some(match o {
            R::Checkout(_) | R::PrCheckout(..) => Glyph::Checkout,
            R::CreateBranch(..) => Glyph::Branch,
            R::Rename(..) | R::StashRename(..) | R::RemoteRename(..) => Glyph::Edit,
            R::UnsetUpstream(_) => Glyph::Ignore,
            R::SetUpstream(..) => Glyph::Link,
            R::DeleteBranch(..)
            | R::DeleteTag(_)
            | R::StashDrop(_)
            | R::RemoteRemove(_)
            | R::DeleteRemoteTag(..)
            | R::DeleteRemoteBranch(..)
            | R::DeleteMany(..)
            | R::DeleteRemoteMany(..)
            | R::StashDropMany(_)
            | R::WorktreeRemove(..) => Glyph::Trash,
            R::WorktreeAdd(..) => Glyph::Folder,
            R::CreateTag(..) => Glyph::Tag,
            R::Merge(..) => Glyph::Merge,
            R::Rebase(_) => Glyph::Rebase,
            R::RebaseInteractive(..) | R::RebaseGoOn(..) => Glyph::Plan,
            R::RebaseSplit => Glyph::Changes,
            R::CherryPick(..) => Glyph::CherryPick,
            R::Revert(..) => Glyph::Revert,
            R::Reset(..) => Glyph::Reset,
            R::Abort(_) => Glyph::Close,
            R::StashSave(..) | R::StashFiles(..) | R::Aside(..) | R::PutBack(_) => Glyph::Stash,
            R::StashApply(..) => Glyph::Pull,
            R::RemoteAdd(..) => Glyph::Plus,
            R::RemoteSetUrl(..) => Glyph::Link,
            R::RemoteFetch(_) => Glyph::Fetch,
            R::RemoteTest(_) => Glyph::Check,
            R::Sync(o) => match o.button() {
                ffwd_core::ops::Op::Fetch => Glyph::Fetch,
                ffwd_core::ops::Op::Push => Glyph::Push,
                _ => Glyph::Pull,
            },
            R::TakeSideAll(..) => Glyph::Check,
            R::PushTag(..) | R::PushBranch(..) | R::PushMany(..) | R::PushTo(..) | R::PushEverywhere(..) => Glyph::Push,
            R::FastForward(_) => Glyph::Pull,
            R::Bisect(crate::work::BisectStep::Mark(v, _)) => match v {
                ffwd_core::bisect::Verdict::Good => Glyph::Check,
                ffwd_core::bisect::Verdict::Bad => Glyph::Close,
                ffwd_core::bisect::Verdict::Skip => Glyph::Ignore,
            },
            R::Bisect(crate::work::BisectStep::End) => Glyph::Undo,
            R::Bisect(_) => Glyph::Search,
            R::ApplyPatch(..) => Glyph::Patch,
            R::SubUpdate(_) => Glyph::Fetch,
            R::SubAdd(..) => Glyph::Plus,
            R::SubMove(..) => Glyph::Folder,
            R::SubRelative(_) | R::SubAbsolute(_) => Glyph::Link,
            R::ForcePush(_) => Glyph::Push,
            R::UndoHistory(_) => Glyph::Undo,
        })
    };
    match act {
        M::Run(o) => op(o),
        M::Ask(a) => a.choices.first().and_then(|c| op(&c.1)),
        M::Name(n) => Some(match n {
            N::CreateBranch { .. } => Glyph::Branch,
            N::StashSave | N::StashFiles { .. } => Glyph::Stash,
            N::AddRemoteUrl | N::AddRemoteName { .. } | N::AddSubmoduleUrl | N::AddSubmodulePath { .. } => Glyph::Plus,
            N::RemoteUrl { .. } | N::SetUpstream { .. } => Glyph::Link,
            N::PushTo { .. } => Glyph::Push,
            N::MoveSubmodule { .. } => Glyph::Folder,
            N::CloneUrl | N::CloneDest { .. } => Glyph::Fetch,
            N::InitDir => Glyph::Plus,
            N::SavePatch { .. } => Glyph::Save,
            N::ApplyPatchFile => Glyph::Patch,
            _ => Glyph::Edit,
        }),
        M::Copy(_) => Some(Glyph::Copy),
        M::RebaseFrom(_) | M::Together(_, ffwd_core::rebase::Together::Squash) => Some(Glyph::Plan),
        M::PlanStep(_, c) => Some(match c {
            super::rebase_view::Chosen::Pick => Glyph::Check,
            super::rebase_view::Chosen::Reword => Glyph::Text,
            super::rebase_view::Chosen::Edit => Glyph::Edit,
            super::rebase_view::Chosen::Squash | super::rebase_view::Chosen::Fixup => Glyph::Down,
            super::rebase_view::Chosen::Drop => Glyph::Trash,
        }),
        M::Together(..) => Some(Glyph::Trash),
        M::NewTag(_) | M::ShowTag(_) => Some(Glyph::Tag),
        M::NewWorktree(_) => Some(Glyph::Folder),
        M::Browse(p) if p.at.is_some() && p.tab == super::files_view::FTab::History => Some(Glyph::Clock),
        M::Browse(_) => Some(Glyph::Text),
        M::Message(a) => Some(match a {
            super::message::MessageAct::Recent => Glyph::Clock,
            super::message::MessageAct::Template => Glyph::Text,
            super::message::MessageAct::AddCoAuthor => Glyph::Plus,
            super::message::MessageAct::RemoveCoAuthor(_) => Glyph::Close,
            super::message::MessageAct::SignOff(_) => Glyph::Edit,
            super::message::MessageAct::SkipHooks(_) => Glyph::Ignore,
            super::message::MessageAct::PushAfter(_) => Glyph::Push,
        }),
        M::PickCommits(v) if v.is_empty() => Some(Glyph::Close),
        M::PickCommits(_) => Some(Glyph::Check),
        M::OpenSubmodule(_) => Some(Glyph::Submodule),
        M::CloseTab(_) | M::CloseOtherTabs(_) => Some(Glyph::Close),
        M::OpenFolder(_) | M::ShowFile(_) => Some(Glyph::Folder),
        M::OpenTerminal(_) => Some(Glyph::Terminal),
        M::OpenUrl(_) => Some(Glyph::Link),
        M::CopyPatch(_) => Some(Glyph::Patch),
        M::CreatePr => Some(Glyph::PullRequest),
        M::ForcePush => Some(Glyph::Push),
        M::ShowCommit(_) => Some(Glyph::Commit),
        M::OpenFile(_, true) | M::OpenFileAt(..) => Some(Glyph::Editor),
        M::OpenFile(_, false) => Some(Glyph::Link),
        M::DiffTool(..) | M::MergeTool(_) => Some(Glyph::DiffTool),
        M::TabColor(_, Some(c)) => super::TAB_COLORS.get(*c as usize).map(|t| Glyph::Swatch(t.1)),
        M::TabColor(_, None) => Some(Glyph::Close),
        M::DiffShowWs(_) => Some(Glyph::Text),
        M::PickFiles(v) if v.is_empty() => Some(Glyph::Close),
        M::CompareMark(_) | M::SidePick(_) | M::SidePickAll(_) | M::PickStale | M::PickFiles(_) | M::PickAllFiles => {
            Some(Glyph::Check)
        }
        M::SidePickClear => Some(Glyph::Close),
        M::Scope(false) => Some(Glyph::Commit),
        M::Scope(true) => Some(Glyph::Branch),
        M::ShowStashes(_) => Some(Glyph::Stash),
        M::AgentTerminal { .. } => Some(Glyph::Terminal),
        M::OpenTab(_) => Some(Glyph::Plus),
        M::SettingChoice(..) | M::SettingScope(_) | M::AgentTool(_) => None,
        M::Compare(..) => Some(Glyph::DiffTool),
        M::StageToggle(true) => Some(Glyph::Plus),
        M::StageToggle(false) => Some(Glyph::Undo),
        M::Discard | M::DiscardHunk(_) | M::DiscardLines => Some(Glyph::Trash),
        M::ToggleHunk(_) => Some(Glyph::Changes),
        M::Ignore => Some(Glyph::Ignore),
        _ => None,
    }
}
