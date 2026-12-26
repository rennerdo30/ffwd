//! A new tag (FF-36): its name, an optional message, and whether to sign
//! it, in one dialog; and what an existing tag says about itself. The rest
//! of the dialog (frame, buttons, error) is in ui_menu.rs.

use super::menu::{Ask, DHit, Dialog, DialogKind};
use super::*;
use crate::text_area::TextArea;
use crate::work::RefOp;
use ffwd_core::tags::{Info, Signature};

/// Lines of a tag's message shown before the rest is only counted.
const SHOWN_LINES: usize = 20;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum TagField {
    Name,
    Message,
    Sign,
}

pub struct TagForm {
    /// The commit (or name) it is put on.
    pub at: String,
    pub name: TextField,
    pub message: TextArea,
    pub sign: bool,
    pub focus: TagField,
    /// The user decided about signing: Git's setting no longer does.
    decided: bool,
}

impl TagForm {
    fn move_focus(&mut self, back: bool) {
        use TagField::*;
        self.focus = match (self.focus, back) {
            (Name, false) | (Sign, true) => Message,
            (Message, false) | (Name, true) => Sign,
            (Sign, false) | (Message, true) => Name,
        };
    }

    fn toggle_sign(&mut self) {
        self.sign = !self.sign;
        self.decided = true;
    }

    /// Why the tag cannot be created like this.
    fn problem(&self) -> Option<String> {
        let name = self.name.text().trim();
        if name.is_empty() {
            return Some("Type a name first.".into());
        }
        if let Err(e) = ffwd_core::refs::check_ref_name(name) {
            return Some(e);
        }
        (self.sign && self.message.is_empty()).then(|| "A signed tag needs a message.".into())
    }
}

impl Ui {
    /// The dialog for a new tag at `at`. Whether it starts with signing on
    /// comes from Git's own setting, read on a worker.
    pub(super) fn open_tag_dialog(&mut self, at: String) {
        self.open_dialog(DialogKind::Tag(Box::new(TagForm {
            at,
            name: TextField::default(),
            message: TextArea::default(),
            sign: false,
            focus: TagField::Name,
            decided: false,
        })));
        let (Some(g), Some(t)) = (self.git_for_tab(), self.tabs.get(self.cur_tab)) else { return };
        let sink = (self.sinks)(t.id);
        crate::work::spawn("tag-sign", &sink, move |sink| {
            sink(Msg::TagsSigned(ffwd_core::tags::signs_by_default(&g)));
        });
    }

    fn tag_form(&mut self) -> Option<&mut TagForm> {
        match self.dialog.as_mut().map(|d| &mut d.kind) {
            Some(DialogKind::Tag(f)) => Some(f),
            _ => None,
        }
    }

    pub(super) fn on_tags_signed(&mut self, on: bool) {
        if let Some(f) = self.tag_form().filter(|f| !f.decided && f.sign != on) {
            f.sign = on;
            let r = self.dialog_rect();
            self.damage.rects.push(r);
        }
    }

    pub(super) fn tag_confirm(&mut self) {
        let Some(f) = self.tag_form() else { return };
        let problem = f.problem();
        let op = RefOp::CreateTag(f.name.text().trim().to_string(), f.at.clone(), f.message.text(), f.sign);
        if problem.is_some() && f.name.text().trim().is_empty() {
            f.focus = TagField::Name;
        } else if problem.is_some() && f.sign && f.message.is_empty() {
            f.focus = TagField::Message;
        }
        if let Some(d) = &mut self.dialog {
            d.busy = problem.is_none();
            d.error.clone_from(&problem);
        }
        let r = self.dialog_rect();
        self.damage.rects.push(r);
        if problem.is_none() {
            self.run_refop(op);
        }
    }

    pub(super) fn tag_key(&mut self, k: Key) {
        let Some(f) = self.tag_form() else { return };
        match (f.focus, k) {
            (_, Key::Esc) => return self.close_dialog(),
            (_, Key::CtrlEnter) | (TagField::Name | TagField::Sign, Key::Enter) => return self.tag_confirm(),
            (_, Key::Tab) => f.move_focus(false),
            (_, Key::BackTab) => f.move_focus(true),
            (TagField::Name, Key::Down) => f.focus = TagField::Message,
            (TagField::Name, k) => {
                let n = &mut f.name;
                match k {
                    // Tag names can't hold spaces: type "-" (FF-36).
                    Key::Char(' ') => n.insert("-"),
                    Key::Char(c) => n.insert(c.encode_utf8(&mut [0; 4])),
                    Key::Backspace => n.backspace(),
                    Key::CtrlBackspace => n.delete_word(),
                    Key::Delete => n.delete(),
                    Key::Left => n.left(),
                    Key::Right => n.right(),
                    Key::Home => n.home(),
                    Key::End => n.end(),
                    Key::Ctrl('a') => n.select_all(),
                    Key::Ctrl('v') => {
                        if let Some(t) = crate::platform::clipboard() {
                            let words: Vec<&str> = t.lines().next().unwrap_or("").split_whitespace().collect();
                            n.insert(&words.join("-"));
                        }
                    }
                    _ => {}
                }
            }
            (TagField::Message, k) => {
                let m = &mut f.message;
                match k {
                    Key::Enter => m.newline(),
                    Key::Up if !m.vertical(false) => f.focus = TagField::Name,
                    Key::Up => {}
                    Key::Down => {
                        m.vertical(true);
                    }
                    Key::Char(c) => m.insert(c.encode_utf8(&mut [0; 4])),
                    Key::Backspace => m.backspace(),
                    Key::CtrlBackspace => m.delete_word(),
                    Key::Delete => m.delete(),
                    Key::Left => m.left(),
                    Key::Right => m.right(),
                    Key::Home => m.home(),
                    Key::End => m.end(),
                    Key::Ctrl('a') => m.select_all(),
                    Key::Ctrl('v') => {
                        if let Some(t) = crate::platform::clipboard() {
                            m.insert(&t);
                        }
                    }
                    _ => {}
                }
            }
            (TagField::Sign, Key::Char(' ')) => f.toggle_sign(),
            (TagField::Sign, Key::Up) => f.focus = TagField::Message,
            (TagField::Sign, _) => {}
        }
        // The name says what is wrong with it while it is typed.
        let name = f.name.text().trim().to_string();
        let error = if name.is_empty() { None } else { ffwd_core::refs::check_ref_name(&name).err() };
        if let Some(d) = &mut self.dialog {
            d.error = error;
        }
        let r = self.dialog_rect();
        self.damage.rects.push(r);
    }

    pub(super) fn tag_click(&mut self, hit: DHit) {
        let Some(f) = self.tag_form() else { return };
        match hit {
            DHit::Field => f.focus = TagField::Name,
            DHit::Message => f.focus = TagField::Message,
            DHit::Toggle => {
                f.focus = TagField::Sign;
                f.toggle_sign();
            }
            DHit::Choice(_) | DHit::Cancel => {}
        }
        let r = self.dialog_rect();
        self.damage.rects.push(r);
    }

    /// The fields, from `y` down.
    pub(super) fn paint_tag_form(
        &mut self,
        cv: &mut Canvas,
        f: &TagForm,
        x0: f32,
        y: f32,
        inner: f32,
        hits: &mut Vec<(Rect, DHit)>,
    ) {
        let ui = self.f.ui;
        let size = self.pf(13.0);
        let caret_w = self.px(1.5).max(1);
        let frame = |on: bool| if on { ACCENT() } else { BORDER() };
        // Name.
        let nr = Rect::new(x0 as i32, y as i32 - self.px(12.0), inner as i32, self.px(36.0));
        let on = f.focus == TagField::Name;
        cv.round_border(nr, self.pf(7.0), frame(on), BG_INPUT());
        let base = (nr.y as f32 + nr.h as f32 / 2.0 + self.pf(4.5)).round();
        let tx = nr.x as f32 + self.pf(12.0);
        let maxw = inner - self.pf(24.0);
        if f.name.text().is_empty() {
            self.te.draw(cv, ui, size, tx, base, "Name, such as v1.2.0", TEXT_4(), maxw);
        } else {
            if f.name.all_selected() {
                let w = self.te.measure(ui, size, f.name.text()).min(maxw);
                let sel = Rect::new(tx as i32 - 2, nr.y + self.px(8.0), w as i32 + 4, nr.h - self.px(16.0));
                cv.fill_round(sel, self.pf(3.0), BG_TEXT_SELECT());
            }
            self.te.draw(cv, ui, size, tx, base, f.name.text(), TEXT(), maxw);
        }
        if on {
            let cx = tx + self.te.measure(ui, size, &f.name.text()[..f.name.cursor()]);
            cv.fill(Rect::new(cx as i32 + 1, nr.y + self.px(9.0), caret_w, nr.h - self.px(18.0)), ACCENT());
        }
        hits.push((nr, DHit::Field));
        // Message.
        let mr = Rect::new(nr.x, nr.bottom() + self.px(10.0), nr.w, self.px(112.0));
        let on = f.focus == TagField::Message;
        cv.round_border(mr, self.pf(7.0), frame(on), BG_INPUT());
        let first_line = mr.y as f32 + self.pf(23.0);
        let lh = self.pf(18.0);
        if f.message.is_empty() {
            let hint = "Message (optional): who, when and why are kept with the tag";
            self.te.draw(cv, ui, size, tx, first_line, hint, TEXT_4(), maxw);
        }
        let old = cv.set_clip(cv.clip().intersect(mr.inset(self.px(2.0), self.px(2.0))));
        let fit = ((mr.h as f32 - self.pf(10.0)) / lh).max(1.0) as usize;
        let (row, col) = f.message.cursor();
        let top = row.saturating_sub(fit.saturating_sub(1));
        let color = if f.message.all_selected() { ACCENT_FG() } else { TEXT() };
        for (k, line) in f.message.lines().iter().enumerate().skip(top).take(fit) {
            let ly = first_line + (k - top) as f32 * lh;
            self.te.draw(cv, ui, size, tx, ly, line, color, maxw);
            if on && k == row {
                let cx = tx + self.te.measure(ui, size, &line[..col.min(line.len())]);
                cv.fill(Rect::new(cx as i32 + 1, (ly - self.pf(13.0)) as i32, caret_w, self.px(17.0)), ACCENT());
            }
        }
        cv.set_clip(old);
        hits.push((mr, DHit::Message));
        // Sign.
        let hot = self.is_hot(Hot::Dialog(hits.len())) || f.focus == TagField::Sign;
        let label = "Sign it with your GPG or SSH key";
        let b = self.checkbox(cv, x0 as i32 - self.px(6.0), mr.bottom() + self.px(10.0), label, f.sign, hot);
        hits.push((b, DHit::Toggle));
    }

    /// Reads what tag `name` says about itself, and shows it.
    pub(super) fn show_tag(&mut self, name: String) {
        let (Some(g), Some(t)) = (self.git_for_tab(), self.tabs.get(self.cur_tab)) else { return };
        let sink = (self.sinks)(t.id);
        crate::work::spawn("tag-info", &sink, move |sink| {
            let info = ffwd_core::tags::info(&g, &name);
            sink(Msg::TagInfo(name, info));
        });
    }

    pub(super) fn on_tag_info(&mut self, name: String, info: Result<Option<Info>, String>) {
        let i = match info {
            Ok(Some(i)) => i,
            Ok(None) => return self.set_notice(format!("{name} is a lightweight tag: it has no message")),
            Err(e) => return self.set_notice(e),
        };
        let lines: Vec<&str> = i.message.lines().collect();
        let mut text = lines.iter().take(SHOWN_LINES).copied().collect::<Vec<_>>().join("\n");
        if lines.len() > SHOWN_LINES {
            text += &format!("\n… and {} more lines", lines.len() - SHOWN_LINES);
        }
        let when = fmt::date_and_age(i.time, self.now, self.r.tz);
        text += &format!("\n\nTagged by {} <{}>, {when}", i.tagger, i.email);
        match &i.signature {
            Signature::None => {}
            Signature::Good(whose) => text += &format!("\nSigned, and the signature is good: {whose}"),
            Signature::Unproven(why) => text += &format!("\nSigned, but Git cannot prove the signature: {why}"),
        }
        self.open_dialog(DialogKind::Ask(Ask { title: format!("Tag {name}"), text, choices: Vec::new() }));
    }

    /// Demo: a tag about to be created.
    pub fn demo_tag_dialog(&mut self, at: String) {
        self.open_dialog(DialogKind::Tag(Box::new(TagForm {
            at,
            name: TextField::new("v0.3.0"),
            message: TextArea::new("Release 0.3.0\n\nSelect several commits, stash single files."),
            sign: true,
            focus: TagField::Message,
            decided: true,
        })));
    }
}

/// The question's frame needs more room for the fields.
pub(super) const TAG_DIALOG_H: f32 = 330.0;

/// Whether this is the dialog for a new tag.
pub(super) fn is_tag(d: &Dialog) -> bool {
    matches!(d.kind, DialogKind::Tag(_))
}
