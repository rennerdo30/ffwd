//! The conflict resolver (FF-42), inside Local Changes: a conflicted file
//! shows its conflicts with both sides and buttons to choose ours, theirs
//! or both; the file can also take one side whole. A banner names a
//! stopped merge, rebase, cherry-pick or revert, with Continue and Abort.
//! Every Git call runs on a worker.

use super::*;
use ffwd_core::conflict::{Block, Choice, Seg};

/// What saves the resolved file, from the longest words to the shortest.
const SAVE_LABELS: [&str; 3] = ["Save and mark resolved (Enter)", "Save (Enter)", "Save"];
/// Space inside the buttons for the whole file.
const FILE_PAD: f32 = 20.0;
/// Room that a file's name needs beside the buttons.
const NAME_MIN: f32 = 150.0;
/// Where a row's text starts: after the OURS and THEIRS tags.
const GUTTER: f32 = 66.0;
/// Between two buttons of a conflict.
const PICK_GAP: f32 = 6.0;

/// How much the buttons of a conflict say.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Say {
    /// The sides with their branches, and the keys.
    Branches,
    /// The sides and the keys.
    Keys,
    /// The sides, after "1 of 2".
    Least,
    /// Only the sides.
    Bare,
}

impl Say {
    fn short(self) -> bool {
        matches!(self, Say::Least | Say::Bare)
    }

    /// Where a conflict's header starts, and the space after its title.
    fn edges(self) -> (f32, f32) {
        match self {
            Say::Bare => (10.0, 0.0),
            Say::Least => (12.0, 8.0),
            _ => (GUTTER, 14.0),
        }
    }

    fn title(self, k: usize, n: usize) -> String {
        match self {
            Say::Bare => String::new(),
            Say::Least => format!("{k} of {n}"),
            _ => format!("Conflict {k} of {n}"),
        }
    }
}

fn picks(b: &Block, say: Say) -> [(String, Choice); 4] {
    let (ours, theirs) = match say {
        Say::Branches => (
            format!("Ours · {} (o)", short_label(&b.ours_label)),
            format!("Theirs · {} (t)", short_label(&b.theirs_label)),
        ),
        Say::Keys => ("Ours (o)".to_string(), "Theirs (t)".to_string()),
        Say::Least | Say::Bare => ("Ours".to_string(), "Theirs".to_string()),
    };
    let (both, turned) = match say {
        Say::Least | Say::Bare => ("Both", "Theirs first"),
        _ => ("Both (b)", "Both, theirs first"),
    };
    [
        (ours, Choice::Ours),
        (theirs, Choice::Theirs),
        (both.into(), Choice::OursThenTheirs),
        (turned.into(), Choice::TheirsThenOurs),
    ]
}

/// Space inside a button of a conflict.
fn pick_pad(say: Say) -> f32 {
    if say.short() { 10.0 } else { 16.0 }
}

pub struct ConflictView {
    pub path: String,
    pub segs: Vec<Seg>,
    pub eol: &'static str,
    pub choices: Vec<Option<Choice>>,
    /// Hand-edited results, per conflict; they win over a choice.
    pub manual: Vec<Option<Vec<String>>>,
    /// The conflict being edited, with its text.
    pub editing: Option<(usize, crate::text_area::TextArea)>,
    /// The conflict the keys act on.
    pub cur: usize,
    pub top: usize,
}

/// One painted row of the conflict view.
#[derive(Clone, Debug)]
enum Row {
    Text(String),
    /// `n` unchanged lines not shown.
    Gap(usize),
    /// Conflict header with its buttons.
    Head(usize),
    Ours(String),
    Theirs(String),
    Result(String),
    /// A line of the conflict being edited (its index in the editor).
    Edit(usize),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum KHit {
    Pick(usize, Choice),
    TakeOurs,
    TakeTheirs,
    Save,
    Continue,
    Abort,
    /// Take the commit apart that is being edited.
    Split,
    /// Every conflicted file at once.
    AllOurs,
    AllTheirs,
}

const CONTEXT: usize = 3;

fn choose(b: &Block, c: Choice) -> Vec<String> {
    match c {
        Choice::Ours => b.ours.clone(),
        Choice::Theirs => b.theirs.clone(),
        Choice::OursThenTheirs => b.ours.iter().chain(&b.theirs).cloned().collect(),
        Choice::TheirsThenOurs => b.theirs.iter().chain(&b.ours).cloned().collect(),
    }
}

impl ConflictView {
    fn rows(&self) -> Vec<Row> {
        let mut rows = Vec::new();
        let mut k = 0;
        let n = self.segs.len();
        for (si, s) in self.segs.iter().enumerate() {
            match s {
                Seg::Text(t) => {
                    // Context around conflicts; the rest folds into a gap.
                    let head = if si > 0 { CONTEXT } else { 0 };
                    let tail = if si + 1 < n { CONTEXT } else { 0 };
                    if t.len() <= head + tail + 1 {
                        rows.extend(t.iter().map(|l| Row::Text(l.clone())));
                    } else {
                        rows.extend(t[..head].iter().map(|l| Row::Text(l.clone())));
                        rows.push(Row::Gap(t.len() - head - tail));
                        rows.extend(t[t.len() - tail..].iter().map(|l| Row::Text(l.clone())));
                    }
                }
                Seg::Conflict(b) => {
                    rows.push(Row::Head(k));
                    if let Some((e, area)) = &self.editing
                        && *e == k
                    {
                        rows.extend((0..area.lines().len()).map(Row::Edit));
                        k += 1;
                        continue;
                    }
                    if let Some(Some(lines)) = self.manual.get(k) {
                        rows.extend(lines.iter().cloned().map(Row::Result));
                        k += 1;
                        continue;
                    }
                    match self.choices.get(k).copied().flatten() {
                        Some(c) => rows.extend(choose(b, c).into_iter().map(Row::Result)),
                        None => {
                            rows.extend(b.ours.iter().cloned().map(Row::Ours));
                            rows.extend(b.theirs.iter().cloned().map(Row::Theirs));
                        }
                    }
                    k += 1;
                }
            }
        }
        rows
    }

    fn blocks(&self) -> Vec<&Block> {
        self.segs
            .iter()
            .filter_map(|s| match s {
                Seg::Conflict(b) => Some(b),
                _ => None,
            })
            .collect()
    }

    pub fn resolved(&self) -> usize {
        (0..self.choices.len()).filter(|&k| self.is_resolved(k)).count()
    }

    pub fn is_resolved(&self, k: usize) -> bool {
        self.choices.get(k).copied().flatten().is_some() || self.manual.get(k).is_some_and(|m| m.is_some())
    }

    /// The text to start editing conflict `k` with: its current result,
    /// else ours followed by theirs.
    fn edit_start(&self, k: usize) -> Vec<String> {
        if let Some(Some(m)) = self.manual.get(k) {
            return m.clone();
        }
        let b = self.blocks()[k];
        match self.choices.get(k).copied().flatten() {
            Some(c) => choose(b, c),
            None => b.ours.iter().chain(&b.theirs).cloned().collect(),
        }
    }

    /// The file's text with every conflict resolved (hand edits become
    /// plain text, choices are rendered by the core).
    pub fn render(&self) -> String {
        let mut segs = Vec::with_capacity(self.segs.len());
        let mut choices = Vec::new();
        let mut k = 0;
        for s in &self.segs {
            match s {
                Seg::Conflict(_) if self.manual.get(k).is_some_and(|m| m.is_some()) => {
                    segs.push(Seg::Text(self.manual[k].clone().unwrap_or_default()));
                    k += 1;
                }
                Seg::Conflict(_) => {
                    segs.push(s.clone());
                    choices.push(self.choices[k]);
                    k += 1;
                }
                Seg::Text(_) => segs.push(s.clone()),
            }
        }
        ffwd_core::conflict::render(&segs, &choices, self.eol)
    }
}

impl Ui {
    /// The selected file is conflicted: load its conflicts on a worker.
    pub(super) fn request_conflict(&mut self, path: String) {
        self.r.changes.seq += 1;
        let seq = self.r.changes.seq;
        if let (Some(g), Some(t)) = (self.git_for_tab(), self.tabs.get(self.cur_tab)) {
            let sink = (self.sinks)(t.id);
            crate::work::spawn("conflict", &sink, move |sink| {
                let result = ffwd_core::conflict::read(&g, &path).map(|text| {
                    let (segs, eol) = ffwd_core::conflict::parse(&text);
                    (segs, eol)
                });
                sink(Msg::ConflictFile { seq, path, result });
            });
        }
    }

    pub(super) fn on_conflict_file(&mut self, seq: u64, path: String, r: Result<(Vec<Seg>, &'static str), String>) {
        if seq != self.r.changes.seq {
            return;
        }
        match r {
            Ok((segs, eol)) => {
                let n = ffwd_core::conflict::conflict_count(&segs);
                // Keep earlier choices when the same file reloads unchanged.
                let keep = self.r.changes.conflict.take().filter(|c| c.path == path && c.choices.len() == n);
                self.r.changes.conflict = Some(match keep {
                    Some(mut c) => {
                        c.segs = segs;
                        c
                    }
                    None => ConflictView {
                        path,
                        segs,
                        eol,
                        choices: vec![None; n],
                        manual: vec![None; n],
                        editing: None,
                        cur: 0,
                        top: 0,
                    },
                });
            }
            Err(e) => {
                self.r.changes.conflict = None;
                self.r.changes.error = Some(e);
            }
        }
        let d = self.changes_layout().diff;
        self.damage.rects.push(d);
    }

    fn pick(&mut self, k: usize, c: Choice) {
        if let Some(v) = &mut self.r.changes.conflict
            && k < v.choices.len()
        {
            v.choices[k] = if v.choices[k] == Some(c) { None } else { Some(c) };
            // A choice replaces a hand edit.
            v.manual[k] = None;
            // Move on to the next unresolved conflict.
            let n = v.choices.len();
            v.cur = (0..n).map(|i| (k + 1 + i) % n).find(|&i| !v.is_resolved(i)).unwrap_or(k);
        }
        let d = self.changes_layout().diff;
        self.damage.rects.push(d);
    }

    fn save_conflict(&mut self) {
        let Some(v) = &self.r.changes.conflict else { return };
        if v.resolved() < v.choices.len() {
            let left = v.choices.len() - v.resolved();
            return self
                .set_notice(format!("{left} conflict{} still need a choice.", if left == 1 { "" } else { "s" }));
        }
        let text = v.render();
        let path = v.path.clone();
        self.r.changes.conflict = None;
        self.run_change_op(crate::work::ChangeOp::SaveResolved(path, text), "Saving");
    }

    pub(super) fn conflict_key(&mut self, k: Key) -> bool {
        let Some(v) = &mut self.r.changes.conflict else { return false };
        // Editing a conflict by hand: the keys go to the text.
        if let Some((e, area)) = &mut v.editing {
            let e = *e;
            match k {
                Key::Esc => v.editing = None,
                Key::CtrlEnter => {
                    let lines = area.lines().to_vec();
                    v.editing = None;
                    v.manual[e] = Some(lines);
                    v.choices[e] = None;
                    let n = v.choices.len();
                    v.cur = (0..n).map(|i| (e + 1 + i) % n).find(|&i| !v.is_resolved(i)).unwrap_or(e);
                }
                Key::Enter => area.newline(),
                Key::Char(c) => area.insert(c.encode_utf8(&mut [0; 4])),
                Key::Tab => area.insert("    "),
                Key::Backspace => area.backspace(),
                Key::CtrlBackspace => area.delete_word(),
                Key::Delete => area.delete(),
                Key::Left => area.left(),
                Key::Right => area.right(),
                Key::Up => {
                    area.vertical(false);
                }
                Key::Down => {
                    area.vertical(true);
                }
                Key::Home => area.home(),
                Key::End => area.end(),
                Key::Ctrl('a') => area.select_all(),
                Key::Ctrl('v') => {
                    if let Some(t) = crate::platform::clipboard() {
                        area.insert(&t);
                    }
                }
                _ => return true,
            }
            let d = self.changes_layout().diff;
            self.damage.rects.push(d);
            return true;
        }
        let n = v.choices.len();
        let cur = v.cur.min(n.saturating_sub(1));
        match k {
            Key::Char('o') => self.pick(cur, Choice::Ours),
            Key::Char('t') => self.pick(cur, Choice::Theirs),
            Key::Char('b') => self.pick(cur, Choice::OursThenTheirs),
            Key::Char('B') => self.pick(cur, Choice::TheirsThenOurs),
            Key::Char('e') if n > 0 => {
                let start = v.edit_start(cur);
                let mut area = crate::text_area::TextArea::new(&start.join("\n"));
                area.select_all();
                area.right();
                v.editing = Some((cur, area));
            }
            Key::Char('n') | Key::Down if n > 0 => v.cur = (cur + 1) % n,
            Key::Char('p') | Key::Up if n > 0 => v.cur = (cur + n - 1) % n,
            Key::PageDown => v.top += 20,
            Key::PageUp => v.top = v.top.saturating_sub(20),
            Key::Enter => self.save_conflict(),
            _ => return false,
        }
        let d = self.changes_layout().diff;
        self.damage.rects.push(d);
        true
    }

    pub(super) fn conflict_wheel(&mut self, n: i64) {
        if let Some(v) = &mut self.r.changes.conflict {
            v.top = (v.top as i64 + n).max(0) as usize;
            let d = self.changes_layout().diff;
            self.damage.rects.push(d);
        }
    }

    pub(super) fn conflict_click(&mut self, h: KHit) {
        let path = self.r.changes.conflict.as_ref().map(|c| c.path.clone());
        match h {
            KHit::Pick(k, c) => self.pick(k, c),
            KHit::Save => self.save_conflict(),
            KHit::TakeOurs | KHit::TakeTheirs => {
                if let Some(p) = path {
                    self.r.changes.conflict = None;
                    let ours = h == KHit::TakeOurs;
                    self.run_change_op(crate::work::ChangeOp::TakeSide(p, ours), "Resolving");
                }
            }
            KHit::Split => self.run_refop(crate::work::RefOp::RebaseSplit),
            KHit::Continue if self.editing_commit() => self.go_on(),
            KHit::Continue => {
                if let Some(kind) = self.r.changes.in_progress {
                    self.run_change_op(crate::work::ChangeOp::Continue(kind), "Continuing");
                }
            }
            KHit::Abort => self.ask_abort(),
            KHit::AllOurs => self.ask_take_all(true),
            KHit::AllTheirs => self.ask_take_all(false),
        }
    }

    /// Every conflicted file with one side: ask first, naming the files
    /// (the other side's changes in them are dropped; rule 8).
    pub(super) fn ask_take_all(&mut self, ours: bool) {
        let paths: Vec<String> = self
            .r
            .changes
            .status
            .as_ref()
            .map(|s| s.entries.iter().filter(|e| e.conflicted).map(|e| e.path.to_string()).collect())
            .unwrap_or_default();
        if paths.is_empty() {
            return self.set_notice("No file has conflicts.".into());
        }
        let side = if ours { "ours (HEAD)" } else { "theirs (the incoming side)" };
        let other = if ours { "theirs" } else { "ours" };
        let n = paths.len();
        let list: Vec<&str> = paths.iter().take(6).map(String::as_str).collect();
        let more = if n > 6 { format!(" and {} more", n - 6) } else { String::new() };
        self.open_dialog(menu::DialogKind::Ask(menu::Ask {
            title: format!("Take {side} for all {n} conflicted file{}?", if n == 1 { "" } else { "s" }),
            text: format!(
                "{}{more}: each file becomes {side} as a whole; {other} changes in them are dropped and the files are marked resolved. Abort the operation to get everything back.",
                list.join(", ")
            ),
            choices: vec![(
                format!("Take {} for all", if ours { "ours" } else { "theirs" }),
                crate::work::RefOp::TakeSideAll(paths, ours),
                true,
            )],
        }));
    }

    /// Abort throws away the resolutions so far: ask first (rule 8).
    fn ask_abort(&mut self) {
        let Some(kind) = self.r.changes.in_progress else { return };
        self.open_dialog(menu::DialogKind::Ask(menu::Ask {
            title: format!("Abort the {kind}?"),
            text: format!(
                "The repository goes back to how it was before the {kind}. Conflicts you resolved and changes you staged for it are thrown away."
            ),
            choices: vec![(format!("Abort the {kind}"), crate::work::RefOp::Abort(kind), true)],
        }));
    }

    /// The banner for a stopped operation, at the top of the left pane.
    pub(super) fn paint_op_banner(&mut self, cv: &mut Canvas, r: Rect, hits: &mut Vec<(Rect, changes_view::CHit)>) {
        let Some(kind) = self.r.changes.in_progress else { return };
        let (ui, semi) = (self.f.ui, self.f.semi);
        let conflicts = self.r.changes.conflicts;
        let stop = self.r.changes.stop.clone();
        cv.fill(r, BG());
        cv.fill(Rect::new(r.x, r.y, self.px(3.0).max(2), r.h), if conflicts > 0 { DEL() } else { MOD() });
        cv.fill(Rect::new(r.x, r.bottom() - 1, r.w, 1), BORDER_SOFT());
        // Two rows: the state on top, the buttons below, right-aligned. In
        // three the all-files buttons have the middle one.
        let (two, three) = (r.h > self.px(50.0), r.h > self.px(80.0));
        let below = |y: i32| Rect::new(r.x, r.y + y, r.w, self.px(38.0));
        let (row1, row2, row3) = if two {
            (Rect::new(r.x, r.y, r.w, self.px(30.0)), below(self.px(28.0)), below(self.px(60.0)))
        } else {
            (r, r, r)
        };
        let base = (row1.y as f32 + row1.h as f32 / 2.0 + self.pf(4.5)).round();
        let mut x = r.right() - self.px(10.0);
        let buttons = [
            ("Abort…", KHit::Abort, true),
            ("All theirs…", KHit::AllTheirs, conflicts > 1),
            ("All ours…", KHit::AllOurs, conflicts > 1),
            ("Take apart", KHit::Split, stop.as_ref().is_some_and(|s| s.edit && !s.apart)),
            ("Continue", KHit::Continue, conflicts == 0),
        ];
        // The all-files buttons only show with several conflicts, taking
        // apart only where a commit is being edited.
        let all_files = |k: KHit| matches!(k, KHit::AllOurs | KHit::AllTheirs);
        let shown = buttons.into_iter().filter(|b| b.2 || !(all_files(b.1) || b.1 == KHit::Split));
        let (upper, lower): (Vec<_>, Vec<_>) = shown.partition(|b| !three || all_files(b.1));
        let placed = [(row2, upper), (row3, lower)].into_iter().flat_map(|(row, buttons)| {
            // Narrower buttons rather than some outside the pane.
            let n = buttons.len().max(1) as f32;
            let text: f32 = buttons.iter().map(|b| self.te.measure(semi, self.pf(11.5), b.0)).sum();
            let spare = r.w as f32 - self.pf(20.0) - self.pf(6.0) * (n - 1.0) - text;
            let pad = (spare / n).clamp(self.pf(8.0), self.pf(22.0));
            buttons.into_iter().enumerate().map(move |(i, b)| (row, i == 0, pad, b))
        });
        let placed: Vec<_> = placed.collect();
        for (row, first, pad, (label, hit, enabled)) in placed {
            if first {
                x = r.right() - self.px(10.0);
            }
            let w = (self.te.measure(semi, self.pf(11.5), label) + pad) as i32;
            let b = Rect::new(x - w, row.y + self.px(5.0), w, row.h - self.px(10.0));
            let hot = self.is_hot(Hot::Change(hits.len()));
            // Continue is the primary action, Abort the dangerous one; the
            // all-files choices are plain buttons (they ask first anyway).
            // With a commit taken apart, committing its parts comes first.
            let main = hit == KHit::Continue && !stop.as_ref().is_some_and(|s| s.apart);
            let (bg, border, fg) = match (main || !enabled, hit, hot) {
                (true, ..) => {
                    let (bg, fg) = self.primary_colors(Hot::Change(hits.len()), enabled);
                    (bg, bg, fg)
                }
                (false, KHit::Abort, true) => (DEL_BG(), DEL(), DEL_TEXT()),
                (false, KHit::Abort, false) => (BG_PANEL(), DANGER_BORDER(), DEL()),
                (false, _, true) => (CONTROL_HOVER(), BORDER_HOVER(), TEXT()),
                (false, _, false) => (BG_PANEL(), BORDER_SOFT(), TEXT_2()),
            };
            cv.round_border(b, self.pf(5.0), border, bg);
            self.te.draw(
                cv,
                semi,
                self.pf(11.5),
                b.x as f32 + pad / 2.0,
                (b.y as f32 + b.h as f32 / 2.0 + self.pf(4.0)).round(),
                label,
                fg,
                w as f32,
            );
            if enabled {
                hits.push((b, changes_view::CHit::Conflict(hit)));
            }
            x = b.x - self.px(6.0);
        }
        // The state, in the space the buttons leave (never under them).
        let tx = r.x as f32 + self.pf(14.0);
        let room = if two { r.w as f32 - self.pf(28.0) } else { x as f32 - self.pf(12.0) - tx };
        let k = title_case(kind);
        let texts = match &stop {
            Some(s) if s.edit => {
                let does = if s.apart { "Taken apart" } else { "Editing" };
                let (at, all) = (format!("{does}: {}", s.short), format!(" · {} of {}", s.nr, s.of));
                vec![format!("{at} {}{all}", s.subject), format!("{at}{all}"), at]
            }
            // Which commit has the conflicts.
            Some(s) if conflicts > 0 => {
                let files = if conflicts == 1 { "1 file".to_string() } else { format!("{conflicts} files") };
                let at = format!("{k} stopped at {}", s.short);
                vec![
                    format!("{at} {} · {} of {} · conflicts in {files}", s.subject, s.nr, s.of),
                    format!("{at} · {} of {} · conflicts in {files}", s.nr, s.of),
                    format!("{at} · {conflicts}"),
                ]
            }
            _ => Vec::new(),
        };
        let long = if conflicts > 0 {
            format!("{k} stopped · {conflicts} conflicted file{}", if conflicts == 1 { "" } else { "s" })
        } else {
            format!("{k} stopped · all conflicts resolved")
        };
        let short = if conflicts > 0 { format!("{k} stopped · {conflicts}") } else { format!("{k} stopped") };
        let text = texts
            .into_iter()
            .chain([long, short, format!("{k} stopped")])
            .find(|t| self.te.measure(semi, self.pf(12.5), t) <= room)
            .unwrap_or_default();
        self.te.draw(cv, semi, self.pf(12.5), tx, base, &text, TEXT(), room.max(0.0));
        let _ = ui;
    }

    /// The most that a conflict's buttons can say in a pane of this width.
    fn picks_say(&mut self, b: &Block, n: usize, width: f32) -> Say {
        let semi = self.f.semi;
        [Say::Branches, Say::Keys, Say::Least]
            .into_iter()
            .find(|say| {
                let title = self.te.measure(semi, self.pf(12.0), &say.title(n, n));
                title <= self.title_room(b, *say, width)
            })
            .unwrap_or(Say::Bare)
    }

    /// What the buttons of conflict `b` leave for its title.
    fn title_room(&mut self, b: &Block, say: Say, width: f32) -> f32 {
        let (semi, fs) = (self.f.semi, self.pf(11.5));
        let button = |p: &(String, Choice)| self.te.measure(semi, fs, &p.0) + self.pf(pick_pad(say) + PICK_GAP);
        let buttons: f32 = picks(b, say).iter().map(button).sum();
        let (start, after) = say.edges();
        width - self.pf(start + after + 4.0) - buttons
    }

    /// The conflict view in the diff pane.
    pub(super) fn paint_conflict(&mut self, cv: &mut Canvas, r: Rect, hits: &mut Vec<(Rect, changes_view::CHit)>) {
        let (ui, semi, mono) = (self.f.ui, self.f.semi, self.f.mono);
        cv.fill(r, BG());
        // The buttons as long as they can be. The file's name gets a row of its
        // own when they leave too little room for it.
        let mut words = |save: &str| -> f32 {
            [save, "Take theirs", "Take ours"].iter().map(|l| self.te.measure(semi, self.pf(11.5), l)).sum()
        };
        let [longest, shorter, shortest] = SAVE_LABELS.map(|save| (save, words(save)));
        // Three buttons: the space inside, between them and at the end.
        let around = |pad: f32| self.pf(3.0 * pad + 2.0 * 6.0 + 10.0);
        let beside = |w: f32| w + around(FILE_PAD) + self.pf(24.0 + NAME_MIN) <= r.w as f32;
        let fits = [longest, shorter, shortest].into_iter().find(|(_, w)| beside(*w));
        let (wide, (save, w)) = (fits.is_some(), fits.unwrap_or(shortest));
        let pad = if w + around(FILE_PAD) <= r.w as f32 { FILE_PAD } else { FILE_PAD / 2.0 };
        let bar = Rect::new(r.x, r.y, r.w, self.px(if wide { 32.0 } else { 60.0 }));
        cv.fill(Rect::new(bar.x, bar.bottom() - 1, bar.w, 1), BORDER_SOFT());
        let base = (bar.y as f32 + self.pf(16.0 + 4.5)).round();
        let row2 = if wide { 0 } else { self.px(28.0) };
        let Some(v) = self.r.changes.conflict.take() else {
            self.te.draw(
                cv,
                ui,
                self.pf(12.5),
                r.x as f32 + self.pf(16.0),
                bar.bottom() as f32 + self.pf(26.0),
                "Loading the conflicts…",
                TEXT_4(),
                r.w as f32,
            );
            return;
        };
        let n = v.choices.len();
        // File buttons first, right to left, so the title fits cleanly into the remaining room.
        let mut x = r.right() - self.px(10.0);
        let all = v.resolved() == n;
        for (label, hit, primary, enabled) in [
            (save, KHit::Save, true, all),
            ("Take theirs", KHit::TakeTheirs, false, true),
            ("Take ours", KHit::TakeOurs, false, true),
        ] {
            let w = (self.te.measure(semi, self.pf(11.5), label) + self.pf(pad)) as i32;
            let b = Rect::new(x - w, bar.y + row2 + self.px(4.0), w, self.px(24.0));
            let hot = self.is_hot(Hot::Change(hits.len()));
            let fg = if !enabled {
                TEXT_4()
            } else {
                let (bg, border, fg) = match (primary, hot) {
                    (true, _) => {
                        let (bg, fg) = self.primary_colors(Hot::Change(hits.len()), true);
                        (bg, bg, fg)
                    }
                    (false, true) => (CONTROL_HOVER(), BORDER_HOVER(), TEXT()),
                    (false, false) => (BG_PANEL(), BORDER_SOFT(), TEXT_2()),
                };
                cv.round_border(b, self.pf(5.0), border, bg);
                fg
            };
            let lb = base + row2 as f32 - self.pf(0.5);
            self.te.draw(cv, semi, self.pf(11.5), b.x as f32 + self.pf(pad / 2.0), lb, label, fg, w as f32);
            if enabled {
                hits.push((b, changes_view::CHit::Conflict(hit)));
            }
            x = b.x - self.px(6.0);
        }
        let tx = r.x as f32 + self.pf(14.0);
        let end = if wide { x as f32 } else { r.right() as f32 };
        let room = (end - tx - self.pf(10.0)).max(0.0);
        let count_s = format!(" · {}/{n}", v.resolved());
        let cw = self.te.measure(ui, self.pf(12.0), &count_s);
        let path_w = (room - cw).max(0.0);
        let fs = self.pf(12.0);
        let path_s = super::fit_middle(&mut self.te, semi, fs, &v.path, path_w);
        let end = self.te.draw(cv, semi, fs, tx, base, &path_s, TEXT(), path_w + 2.0);
        if room >= cw + self.pf(24.0) {
            self.te.draw(cv, ui, self.pf(12.0), end, base, &count_s, TEXT_3(), cw + 2.0);
        }
        // Rows.
        let body = Rect::new(r.x, bar.bottom(), r.w, r.bottom() - bar.bottom());
        let rows = v.rows();
        let lh = self.px(20.0);
        let fit = (body.h / lh).max(1) as usize;
        let blocks = v.blocks();
        let say = blocks.first().map_or(Say::Least, |b| self.picks_say(b, n, r.w as f32));
        // Keep the current conflict's header on screen.
        let mut top = v.top.min(rows.len().saturating_sub(fit));
        if let Some(hr) = rows.iter().position(|row| matches!(row, Row::Head(k) if *k == v.cur))
            && (hr < top || hr >= top + fit)
        {
            top = hr.saturating_sub(2);
        }
        let clip = cv.clip();
        for (j, row) in rows.iter().enumerate().skip(top).take(fit + 1) {
            let y = body.y + (j - top) as i32 * lh;
            let rr = Rect::new(body.x, y, body.w, lh);
            // Headers are painted also outside the repainted part: their
            // buttons are click targets (FF-70).
            if !matches!(row, Row::Head(_)) && clip.intersect(rr).is_empty() {
                continue;
            }
            let lb = (y as f32 + lh as f32 / 2.0 + self.pf(4.0)).round();
            // A gutter for the OURS/THEIRS tags, code aligned after it.
            let tx = body.x as f32 + self.pf(GUTTER);
            match row {
                Row::Text(t) => {
                    self.te.draw(
                        cv,
                        mono,
                        self.pf(12.0),
                        tx,
                        lb,
                        &t.replace('\t', "    "),
                        TEXT_2(),
                        body.w as f32 - self.pf(40.0),
                    );
                }
                Row::Gap(n) => {
                    cv.fill(rr, BG_PANEL());
                    let t = format!("… {n} unchanged lines");
                    self.te.draw(cv, ui, self.pf(11.5), tx, lb, &t, TEXT_3(), body.w as f32);
                }
                Row::Head(k) => {
                    let b = blocks[*k];
                    let on = *k == v.cur;
                    cv.fill(rr, HUNK_BG());
                    cv.fill(Rect::new(rr.x, rr.y, rr.w, 1), BORDER_SOFT());
                    if on {
                        cv.fill(Rect::new(rr.x, rr.y, self.px(2.0).max(2), rr.h), ACCENT());
                    }
                    let edited = v.manual.get(*k).is_some_and(|m| m.is_some());
                    let editing = v.editing.as_ref().is_some_and(|x| x.0 == *k);
                    let t = if editing {
                        format!("Conflict {} of {n} · editing: Ctrl+Enter keeps, Esc cancels", k + 1)
                    } else if edited {
                        format!("Conflict {} of {n} · edited by hand (e edits again)", k + 1)
                    } else {
                        say.title(k + 1, n)
                    };
                    let tc = if on { TEXT() } else { TEXT_2() };
                    let (start, after) = say.edges();
                    let tx = body.x as f32 + self.pf(start);
                    // Longer words ("edited by hand") take what is left.
                    let most = self.title_room(b, say, r.w as f32).max(0.0);
                    let e =
                        if say == Say::Bare { tx } else { self.te.draw(cv, semi, self.pf(12.0), tx, lb, &t, tc, most) };
                    let mut bx = e + self.pf(after);
                    let chosen = v.choices[*k];
                    for (label, c) in picks(b, say) {
                        let pad = self.pf(pick_pad(say));
                        let w = self.te.measure(semi, self.pf(11.5), &label) + pad;
                        let br = Rect::new(bx as i32, y + self.px(1.0), w as i32, lh - self.px(2.0));
                        let sel = chosen == Some(c);
                        let hot = self.is_hot(Hot::Change(hits.len()));
                        // Ours and theirs carry their rows' colours calmly.
                        let side = match c {
                            Choice::Ours => OURS_FG(),
                            Choice::Theirs => THEIRS_FG(),
                            _ => TEXT_2(),
                        };
                        let (bg, border, fg) = match (sel, hot) {
                            (true, _) => (ACCENT_SOFT_HOVER(), ACCENT_BORDER(), ACCENT_FG()),
                            (false, true) => (CONTROL_HOVER(), BORDER_HOVER(), TEXT()),
                            _ => (BG_PANEL(), BORDER_SOFT(), side),
                        };
                        cv.round_border(br, self.pf(4.0), border, bg);
                        self.te.draw(cv, semi, self.pf(11.5), br.x as f32 + pad / 2.0, lb, &label, fg, w);
                        hits.push((br, changes_view::CHit::Conflict(KHit::Pick(*k, c))));
                        bx += w + self.pf(PICK_GAP);
                    }
                }
                Row::Edit(i) => {
                    cv.fill(rr, BG_INPUT());
                    cv.fill(Rect::new(rr.x, rr.y, self.px(2.0).max(2), rr.h), ACCENT());
                    if let Some((_, area)) = &v.editing {
                        let line = area.lines().get(*i).cloned().unwrap_or_default();
                        let shown = line.replace('\t', "    ");
                        self.te.draw(cv, mono, self.pf(12.0), tx, lb, &shown, TEXT(), body.w as f32 - self.pf(40.0));
                        let (cl, cc) = area.cursor();
                        if cl == *i {
                            let before: String = line.chars().take(cc).collect::<String>().replace('\t', "    ");
                            let cx = tx + self.te.measure(mono, self.pf(12.0), &before);
                            cv.fill(
                                Rect::new(cx as i32, y + self.px(3.0), self.px(1.5).max(1), lh - self.px(6.0)),
                                ACCENT(),
                            );
                        }
                    }
                }
                Row::Ours(t) | Row::Theirs(t) | Row::Result(t) => {
                    let (bg, mark, fg) = match row {
                        Row::Ours(..) => (OURS_BG(), "OURS", OURS_FG()),
                        Row::Theirs(..) => (THEIRS_BG(), "THEIRS", THEIRS_FG()),
                        _ => (ADD_BG(), "", ADD()),
                    };
                    cv.fill(rr, bg);
                    cv.fill(Rect::new(rr.x, rr.y, self.px(2.0).max(2), rr.h), fg);
                    // The side's name on the first row of its block.
                    let first = j == 0
                        || !matches!(
                            (&rows[j - 1], row),
                            (Row::Ours(..), Row::Ours(..)) | (Row::Theirs(..), Row::Theirs(..))
                        );
                    if !mark.is_empty() && first {
                        let mx = rr.x as f32 + self.pf(12.0);
                        self.te.draw(cv, semi, self.pf(10.5), mx, lb, mark, fg, self.pf(52.0));
                    }
                    self.te.draw(
                        cv,
                        mono,
                        self.pf(12.0),
                        tx,
                        lb,
                        &t.replace('\t', "    "),
                        TEXT(),
                        body.w as f32 - self.pf(40.0),
                    );
                }
            }
        }
        let hint = "o ours · t theirs · b both · e edit · ↑↓ conflicts · Enter saves";
        let hw = self.te.measure(ui, self.pf(11.0), hint);
        let hy = r.bottom() as f32 - self.pf(10.0);
        if rows.len() < fit && hw + self.pf(32.0) < r.w as f32 {
            self.te.draw(cv, ui, self.pf(11.0), r.right() as f32 - hw - self.pf(16.0), hy, hint, TEXT_3(), hw + 2.0);
        }
        self.r.changes.conflict = Some(ConflictView { top, ..v });
    }
}

fn title_case(s: &str) -> String {
    let mut c = s.chars();
    c.next().map_or_else(String::new, |f| f.to_uppercase().collect::<String>() + c.as_str())
}

/// `HEAD`, a branch, or a long "commit (message)" label, kept short.
fn short_label(l: &str) -> String {
    let l = l.trim();
    if l.chars().count() > 28 { format!("{}…", l.chars().take(27).collect::<String>()) } else { l.to_string() }
}
