//! Conflicts, said before they happen (FF-37): a line in the dialog of a merge
//! or a rebase, and a question before a cherry-pick or a revert that would
//! stop.

use super::menu::{Ask, DialogKind};
use super::*;
use crate::work::RefOp;
use ffwd_core::forecast::Forecast;

/// What an open question knows about the conflicts of its operation.
#[derive(Default)]
pub enum Ahead {
    /// It is not about something that can conflict.
    #[default]
    No,
    /// A worker looks (its number); `true`: long enough to say so.
    Asked(u64, bool),
    Known(Forecast),
}

/// Room for what it says: which files, and at which commit.
pub(super) const AHEAD_H: f32 = 48.0;
const LINE_H: f32 = 18.0;

impl Ui {
    /// Starts looking when the question is about one operation that can
    /// conflict. (A merge has two sides to pick: they differ.)
    pub(super) fn look_ahead(&mut self, a: &Ask) -> Ahead {
        let Some((_, op, _)) = a.choices.first().filter(|c| c.1.can_conflict()) else { return Ahead::No };
        if a.choices.len() > 1 && !matches!(op, RefOp::Merge(..)) {
            return Ahead::No;
        }
        let (Some(g), Some(t)) = (self.git_for_tab(), self.tabs.get(self.cur_tab)) else { return Ahead::No };
        self.ahead_seq += 1;
        crate::work::look_ahead(g, op.clone(), self.ahead_seq, &(self.sinks)(t.id));
        Ahead::Asked(self.ahead_seq, false)
    }

    /// `None`: still looking.
    pub(super) fn on_forecast(&mut self, id: u64, f: Option<Forecast>) {
        let Some(d) = self.dialog.as_mut().filter(|d| matches!(d.ahead, Ahead::Asked(x, _) if x == id)) else {
            return;
        };
        d.ahead = f.map_or(Ahead::Asked(id, true), Ahead::Known);
        let r = self.dialog_rect();
        self.damage.rects.push(r);
    }

    /// `op` was not started, since it would stop with conflicts: ask first.
    pub(super) fn on_will_conflict(&mut self, op: RefOp, f: Forecast) {
        self.replaying = false;
        let Some(doing) = op.doing() else { return };
        self.set_notice(format!("Nothing has changed yet: {} would stop with conflicts", lower_first(&doing)));
        let verb = match &op {
            RefOp::Merge(..) => "Merge anyway",
            RefOp::Rebase(_) => "Rebase anyway",
            RefOp::Revert(..) => "Revert anyway",
            _ => "Cherry-pick anyway",
        };
        self.open_dialog(DialogKind::Ask(Ask {
            title: format!("{doing} will conflict"),
            text: "Nothing has changed yet. If you go ahead, Local Changes helps to resolve it, and Abort there brings everything back.".into(),
            choices: vec![(verb.into(), op, false)],
        }));
        if let Some(d) = &mut self.dialog {
            d.ahead = Ahead::Known(f);
        }
    }

    /// The outcome in one glance: a mark and one line, for conflicts a second
    /// one with the commit. `y` is the first line's baseline.
    pub(super) fn paint_ahead(&mut self, cv: &mut Canvas, ahead: &Ahead, x0: f32, y: f32, maxw: f32) {
        let (ui, semi, fs) = (self.f.ui, self.f.semi, self.pf(12.5));
        let head = self.head_name().unwrap_or_else(|| "HEAD".into());
        let room = maxw - self.pf(20.0);
        let (g, color, line) = match ahead {
            Ahead::No | Ahead::Asked(_, false) => return,
            Ahead::Asked(_, true) => (None, TEXT_4(), "Checking for conflicts…".to_string()),
            Ahead::Known(Forecast::Unknown) => (None, TEXT_4(), "Could not check for conflicts".to_string()),
            Ahead::Known(Forecast::Clean) => (Some(Glyph::Check), ADD(), "No conflicts".to_string()),
            Ahead::Known(Forecast::Nothing) => {
                (Some(Glyph::Check), TEXT_3(), format!("Nothing to do: {head} has all of it"))
            }
            Ahead::Known(Forecast::FastForward(n)) => {
                let n = super::commit_pick::commits(*n);
                (Some(Glyph::Check), ADD(), format!("No conflicts: {head} only moves ahead by {n}"))
            }
            Ahead::Known(Forecast::Conflicts { files, .. }) => {
                (Some(Glyph::Warning), MOD(), self.files_line(files, room))
            }
        };
        let mut x = x0;
        if let Some(g) = g {
            self.glyph(cv, g, x0 + self.pf(6.0), y - self.pf(4.0), self.pf(6.0), color);
            x += self.pf(20.0);
        }
        self.te.draw(cv, semi, fs, x, y, &line, color, room);
        if let Ahead::Known(Forecast::Conflicts { at: Some(s), .. }) = ahead {
            let at = format!("At commit {} of {}: {}", s.nr, s.of, s.short);
            let y = y + self.pf(LINE_H);
            let end = self.te.draw(cv, ui, fs, x, y, &at, TEXT_2(), room) + self.pf(8.0);
            self.te.draw(cv, ui, fs, end, y, &s.subject, TEXT_3(), x0 + maxw - end);
        }
    }

    /// "Conflicts in 3 files: a.rs, b.rs and 1 more", with as many names as
    /// fit whole.
    fn files_line(&mut self, files: &[String], room: f32) -> String {
        let (semi, fs) = (self.f.semi, self.pf(12.5));
        let n = files.len();
        let start = format!("Conflicts in {}", if n == 1 { "1 file".to_string() } else { format!("{n} files") });
        let line = |k: usize| {
            let more = if k < n { format!(" and {} more", n - k) } else { String::new() };
            format!("{start}: {}{more}", files[..k].join(", "))
        };
        let fits = (1..=n.min(MOST_NAMED)).rev().map(line).find(|l| self.te.measure(semi, fs, l) <= room);
        // A single long path: its end says most.
        fits.unwrap_or_else(|| {
            let name = files.first().map_or("", |f| f.rsplit('/').next().unwrap_or(f));
            let more = if n > 1 { format!(" and {} more", n - 1) } else { String::new() };
            format!("{start}: {name}{more}")
        })
    }

    /// Demo: the question before a merge that would conflict.
    pub fn demo_merge_dialog(&mut self) {
        let mut ask = self.merge_ask("feature/ui-kit", "feature/ui-kit", "main");
        // Nothing to look into, and nothing to run.
        for c in &mut ask.choices {
            c.1 = RefOp::Abort("merge");
        }
        self.open_dialog(DialogKind::Ask(ask));
        if let Some(d) = &mut self.dialog {
            let files = ["crates/ffwd-app/src/ui.rs", "docs/UI-DESIGN.md", "CHANGELOG.md"].map(String::from).to_vec();
            d.ahead = Ahead::Known(Forecast::Conflicts { files, at: None });
        }
    }
}

/// Files named at most, however short their names are.
const MOST_NAMED: usize = 8;

fn lower_first(s: &str) -> String {
    let mut c = s.chars();
    c.next().map_or_else(String::new, |f| f.to_lowercase().collect::<String>() + c.as_str())
}
