//! Finding the commit that broke something (FF-37), in the history: a strip
//! asks whether the version that is checked out is good, the answers are
//! marked on their commits, and what is ruled out steps back.

use super::menu::{Ask, DialogKind, MenuAct, MenuItem, item};
use super::*;
use crate::work::{BisectStep, RefOp};
use ffwd_core::bisect::{Outcome, State, Verdict};

pub(super) const STRIP_H: f32 = 38.0;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BHit {
    Answer(Verdict),
    /// Go on after something was in the way.
    Next,
    /// Select the commit it is about.
    Show,
    End,
}

/// The commit a bisect is about right now: the culprit, or the version to
/// test.
fn about(s: &State) -> Option<Oid> {
    match s.outcome {
        Outcome::Found(id) => Some(id),
        _ => s.at,
    }
}

impl Ui {
    /// The refs were read again: the strip comes, goes or asks about another
    /// version, and that one is selected.
    pub(super) fn on_bisect(&mut self, was: Option<Box<State>>) {
        let (old, new) = (was.as_deref().map(about), self.r.refs.bisect.as_deref().map(about));
        if old.is_some() != new.is_some() {
            self.resize(self.w, self.h, self.dpi_scale);
        } else if new.is_some() {
            self.damage.rects.extend([self.lay.list, self.lay.scrollbar]);
        }
        if old == new {
            return;
        }
        let id = new.unwrap_or(self.r.refs.head);
        if let Some(&row) = id.and_then(|id| self.r.by_id.get(&id)) {
            self.r.want_head = None;
            self.select(row as usize);
        }
    }

    /// Whether the history steps back at `id`: it can not be the culprit.
    pub(super) fn ruled_out(&self, id: &Oid) -> bool {
        self.r.refs.bisect.as_ref().is_some_and(|s| !s.suspects.contains(id) && s.at != Some(*id))
    }

    /// What an answer looks like on its commit.
    pub(super) fn bisect_mark(&self, id: &Oid) -> Option<(&'static str, Glyph, u32)> {
        let s = self.r.refs.bisect.as_ref()?;
        if s.outcome == Outcome::Found(*id) {
            return Some(("first bad", Glyph::Close, DEL()));
        }
        match s.verdict(id) {
            Some(Verdict::Bad) => Some(("bad", Glyph::Close, DEL())),
            Some(Verdict::Good) => Some(("good", Glyph::Check, ADD())),
            Some(Verdict::Skip) => Some(("skipped", Glyph::Ignore, TEXT_3())),
            None if s.at == Some(*id) => Some(("testing", Glyph::Search, ACCENT_FG())),
            None => None,
        }
    }

    pub(super) fn paint_bisect(&mut self, cv: &mut Canvas) {
        self.bisect_hits.clear();
        let r = self.lay.bisect;
        let Some(s) = self.r.refs.bisect.clone().filter(|_| r.h > 0) else { return };
        cv.fill(r, ACCENT_SOFT());
        cv.fill(Rect::new(r.x, r.bottom() - 1, r.w, 1), ACCENT_BORDER());
        let good = ("Good", BHit::Answer(Verdict::Good));
        let bad = ("Bad", BHit::Answer(Verdict::Bad));
        let skip = ("Skip", BHit::Answer(Verdict::Skip));
        let (title, buttons, more): (&str, Vec<(&str, BHit)>, String) = match &s.outcome {
            Outcome::Found(_) => ("Found it", vec![("Show", BHit::Show), ("End", BHit::End)], String::new()),
            Outcome::Unclear(v) => {
                let more = format!("one of these {}, the skipped ones cannot be told apart", v.len());
                ("Not certain", vec![good, bad, ("End", BHit::End)], more)
            }
            Outcome::Open if s.waits() => {
                ("The next version waits", vec![("Check it out", BHit::Next), ("End…", BHit::End)], s.progress())
            }
            Outcome::Open => ("Is this version good?", vec![good, bad, skip, ("End…", BHit::End)], s.progress()),
        };
        // Right to left, so that the text gets what the buttons leave.
        let mut x = r.right() - self.px(10.0);
        for (label, hit) in buttons.into_iter().rev() {
            let w = (self.te.measure(self.f.semi, self.pf(12.0), label) + self.pf(26.0)) as i32;
            let b = Rect::new(x - w, r.y + self.px(6.0), w, r.h - self.px(13.0));
            self.paint_answer(cv, b, label, hit);
            x = b.x - self.px(6.0);
        }
        let (ui, semi, mono) = (self.f.ui, self.f.semi, self.f.mono);
        let base = (r.y as f32 + r.h as f32 / 2.0 + self.pf(4.0)).round();
        let end = x as f32 - self.pf(8.0);
        let mut x = r.x as f32 + self.pf(14.0);
        self.glyph(cv, Glyph::Search, x + self.pf(5.0), r.y as f32 + r.h as f32 / 2.0, self.pf(6.0), ACCENT_FG());
        x += self.pf(20.0);
        x = self.te.draw(cv, semi, self.pf(13.0), x, base, title, TEXT(), end - x) + self.pf(12.0);
        let more_w = self.te.measure(ui, self.pf(12.0), &more);
        let commit = about(&s).filter(|_| !matches!(s.outcome, Outcome::Unclear(_)));
        let subject = commit.and_then(|id| self.r.by_id.get(&id)).and_then(|&i| self.r.commits.get(i as usize));
        let subject = subject.map(|c| c.subject.to_string());
        if let Some(id) = commit {
            // The progress comes first when there is not room for all.
            let room = end - x - more_w - self.pf(16.0);
            let id = id.short(8);
            if self.te.measure(mono, self.pf(12.0), &id) <= room {
                let after = self.te.draw(cv, mono, self.pf(12.0), x, base, &id, ACCENT_FG(), room) + self.pf(8.0);
                let left = room - (after - x);
                x = after;
                if let Some(t) = subject.filter(|_| left > self.pf(60.0)) {
                    x = self.te.draw(cv, ui, self.pf(12.5), x, base, &t, TEXT_2(), left);
                }
                x += self.pf(16.0);
            }
        }
        if more_w <= end - x {
            self.te.draw(cv, ui, self.pf(12.0), x, base, &more, TEXT_3(), more_w + 2.0);
        }
    }

    fn paint_answer(&mut self, cv: &mut Canvas, b: Rect, label: &str, hit: BHit) {
        let hot = self.is_hot(Hot::Bisect(self.bisect_hits.len()));
        let (bg, border, fg) = match (hit, hot) {
            (BHit::Answer(Verdict::Good), false) => (ADD_BG(), ADD(), ADD_TEXT()),
            (BHit::Answer(Verdict::Good), true) => (ADD_WORD(), ADD(), TEXT()),
            (BHit::Answer(Verdict::Bad), false) => (DEL_BG(), DEL(), DEL_TEXT()),
            (BHit::Answer(Verdict::Bad), true) => (DEL_WORD(), DEL(), TEXT()),
            (_, true) => (CONTROL_HOVER(), BORDER_HOVER(), TEXT()),
            _ => (BG_BAR(), BORDER(), TEXT_2()),
        };
        cv.round_border(b, self.pf(6.0), border, bg);
        let base = (b.y as f32 + b.h as f32 / 2.0 + self.pf(4.0)).round();
        self.te.draw(cv, self.f.semi, self.pf(12.0), b.x as f32 + self.pf(13.0), base, label, fg, b.w as f32);
        self.bisect_hits.push((b, hit));
    }

    pub(super) fn bisect_click(&mut self, x: i32, y: i32) -> bool {
        if !self.history_shown() || !self.lay.bisect.contains(x, y) {
            return false;
        }
        let hit = self.bisect_hits.iter().find(|h| h.0.contains(x, y)).map(|h| h.1);
        let Some(s) = self.r.refs.bisect.clone() else { return false };
        match (hit, s.at) {
            (Some(BHit::Answer(v)), Some(at)) => self.answer(v, at),
            (Some(BHit::Next), _) => self.run_refop(RefOp::Bisect(BisectStep::Next)),
            (Some(BHit::Show), _) => {
                if let Some(&row) = about(&s).and_then(|id| self.r.by_id.get(&id)) {
                    self.select(row as usize);
                }
            }
            (Some(BHit::End), _) => self.end_bisect(&s),
            _ => {}
        }
        true
    }

    fn answer(&mut self, v: Verdict, of: Oid) {
        self.run_refop(RefOp::Bisect(BisectStep::Mark(v, of.to_string())));
    }

    /// Ends it at once when it found something; otherwise the answers so far
    /// are worth a question.
    fn end_bisect(&mut self, s: &State) {
        let op = RefOp::Bisect(BisectStep::End);
        if matches!(s.outcome, Outcome::Found(_)) {
            return self.run_refop(op);
        }
        let to = if Oid::from_hex(s.start.as_bytes()).is_some() { s.start[..8].to_string() } else { s.start.clone() };
        self.open_dialog(DialogKind::Ask(Ask {
            title: "End the bisect?".into(),
            text: format!(
                "Nothing is found yet ({}). Your answers are forgotten, and {to} is checked out again.",
                s.progress()
            ),
            choices: vec![("End it".into(), op, false)],
        }));
    }

    /// The question before a bisect between a version that works and one that
    /// does not.
    pub(super) fn bisect_ask(&self, good: Oid, bad: Oid) -> Ask {
        let head = self.r.refs.head == Some(bad);
        let bad_name = match self.head_name() {
            Some(h) if head => h,
            _ => bad.short(8),
        };
        let step = BisectStep::Start { bad: bad.to_string(), good: good.to_string() };
        Ask {
            title: format!("Find what broke between {} and {bad_name}?", good.short(8)),
            text: format!(
                "{} works and {bad_name} does not. ffwd checks out a version in between, you try it and say whether it is good or bad. Each answer halves what is left, until one commit remains. At the end you are back where you are now.",
                good.short(8)
            ),
            choices: vec![("Start".into(), RefOp::Bisect(step), false)],
        }
    }

    /// The bisect items in the menu of commit `id`.
    pub(super) fn bisect_items(&self, id: Oid) -> Vec<MenuItem> {
        if self.r.refs.bisect.is_some() {
            let mark = |label: String, v| item(label, MenuAct::Run(RefOp::Bisect(BisectStep::Mark(v, id.to_string()))));
            let short = id.short(8);
            return vec![
                mark(format!("Mark {short} as good"), Verdict::Good),
                mark(format!("Mark {short} as bad"), Verdict::Bad),
                mark(format!("Skip {short}"), Verdict::Skip),
            ];
        }
        let Some(head) = self.r.refs.head.filter(|h| *h != id && self.on_branch(&[id])) else { return Vec::new() };
        let ask = self.bisect_ask(id, head);
        vec![item("Find what broke since this version…", MenuAct::Ask(Box::new(ask)))]
    }

    /// The palette's way in: from the selected commit.
    pub(super) fn bisect_from_selection(&mut self) {
        if self.r.refs.bisect.is_some() {
            return self.set_notice("A bisect is running already: answer above the history".into());
        }
        let found = self.r.commits.get(self.r.sel).map(|c| c.id).and_then(|id| self.bisect_items(id).pop());
        match found.and_then(|i| i.act) {
            Some(MenuAct::Ask(a)) => self.open_dialog(DialogKind::Ask(*a)),
            _ => self.set_notice("Select the last version that worked in the history, then try again".into()),
        }
    }

    /// Demo: a bisect after two answers, or `None`.
    pub fn demo_bisect(&mut self, on: bool) {
        let id = |row: usize| self.r.commits.get(row).map(|c| c.id);
        let demo = || {
            Some(State {
                bad: id(1)?,
                good: vec![id(15)?, id(8)?],
                skipped: vec![id(5)?],
                at: id(3),
                suspects: (1..7).filter_map(id).collect(),
                left: 6,
                tests: 3,
                start: "main".into(),
                outcome: Outcome::Open,
            })
        };
        let state = if on { demo() } else { None };
        if state.is_some() || self.r.refs.bisect.is_some() {
            self.r.refs.bisect = state.map(Box::new);
            self.resize(self.w, self.h, self.dpi_scale);
        }
    }
}
