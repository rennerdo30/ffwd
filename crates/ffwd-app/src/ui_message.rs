//! The commit message's extras (FF-35): the repository's template, recent
//! messages, co-authors and the sign-off. They are in the menu beside the
//! checkboxes; what will be added to the message shows as chips above the
//! Commit button.

use super::changes_view::{CFocus, CHit};
use super::menu::{MenuAct, MenuItem, item, sep};
use super::*;
use crate::text_area::TextArea;
use ffwd_core::message::{Setup, mail, person};

/// Commits looked at for people to suggest: the newest ones.
const LOOK_AT: usize = 20_000;
/// Co-authors remembered for the top of the list.
const REMEMBERED: usize = 10;
/// The setting for signing off, per repository.
const SIGN_OFF: &str = "commit.signoff";

/// What the menu and the chips do.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum MessageAct {
    Recent,
    Template,
    AddCoAuthor,
    RemoveCoAuthor(String),
    SignOff(bool),
    SkipHooks(bool),
    PushAfter(bool),
}

/// The name in `Name <mail>`.
fn name_of(person: &str) -> &str {
    person.split_once('<').map_or(person, |(n, _)| n).trim()
}

impl Ui {
    /// Whether commits here are signed off: the repository's own setting,
    /// else the general one.
    pub(super) fn signs_off(&self) -> bool {
        let own = self.current_repo_settings().and_then(|r| r.get(SIGN_OFF));
        own.or_else(|| self.settings.get(SIGN_OFF)) == Some("true")
    }

    pub(super) fn load_message_setup(&mut self) {
        let (Some(g), Some(t)) = (self.git_for_tab(), self.tabs.get(self.cur_tab)) else { return };
        let sink = (self.sinks)(t.id);
        crate::work::spawn("message-setup", &sink, move |sink| {
            sink(Msg::MessageSetup(ffwd_core::message::setup(&g)));
        });
    }

    pub(super) fn on_message_setup(&mut self, s: Setup) {
        self.r.changes.setup = s;
        self.fill_template();
    }

    /// The template into the empty fields, once for every commit.
    pub(super) fn fill_template(&mut self) {
        let c = &self.r.changes;
        let empty = c.subject.text().is_empty() && c.desc.is_empty();
        if empty && !c.amend && !c.template_shown && c.setup.template.is_some() {
            self.use_template();
        }
    }

    fn use_template(&mut self) {
        if let Some(t) = self.r.changes.setup.template.clone() {
            self.set_message(&t);
            self.r.changes.template_shown = true;
            self.changes_dirty();
        }
    }

    /// The fields hold the template and nothing else.
    pub(super) fn only_template(&self) -> bool {
        let c = &self.r.changes;
        let text = ffwd_core::changes::message(c.subject.text(), &c.desc.text());
        c.setup.template.as_ref().is_some_and(|t| t.trim() == text.trim())
    }

    /// `m` into the subject and the description.
    pub(super) fn set_message(&mut self, m: &str) {
        let (subject, rest) = m.split_once('\n').unwrap_or((m, ""));
        let c = &mut self.r.changes;
        c.subject = TextField::new(subject.trim());
        c.desc = TextArea::new(rest.trim_start_matches('\n'));
    }

    /// The message as it stands in the fields.
    pub(super) fn changes_message(&self) -> String {
        let c = &self.r.changes;
        ffwd_core::changes::message(c.subject.text(), &c.desc.text()).trim_end().to_string()
    }

    /// The newest committed messages, newest first.
    pub(super) fn recent_messages(&self) -> Vec<String> {
        let back = |m: &String| m.replace('\u{1}', "\n").replace('\u{2}', "|");
        self.state.get_list("commit.recent").iter().map(back).collect()
    }

    pub(super) fn message_menu(&self) -> Vec<MenuItem> {
        let c = &self.r.changes;
        let act = |a| MenuAct::Message(a);
        let mut v = Vec::new();
        if !self.state.get_list("commit.recent").is_empty() {
            v.push(item("Recent messages… (Ctrl+R: the last one)", act(MessageAct::Recent)));
        }
        if c.setup.template.is_some() {
            v.push(item("Use the commit template", act(MessageAct::Template)));
        }
        if !v.is_empty() {
            v.push(sep());
        }
        v.push(item("Add a co-author…", act(MessageAct::AddCoAuthor)));
        for p in &c.co_authors {
            v.push(item(format!("Remove {}", name_of(p)), act(MessageAct::RemoveCoAuthor(p.clone()))));
        }
        v.push(sep());
        let toggles = [
            ("Sign off commits here", self.signs_off(), MessageAct::SignOff as fn(bool) -> MessageAct),
            ("Skip the hooks", c.skip_hooks, MessageAct::SkipHooks),
            ("Push after the commit", self.push_after_commit(), MessageAct::PushAfter),
        ];
        for (label, on, to) in toggles {
            let label = if on { format!("✓ {label}") } else { label.to_string() };
            v.push(item(label, act(to(!on))));
        }
        v
    }

    pub(super) fn message_act(&mut self, a: MessageAct) {
        match a {
            MessageAct::Recent => self.open_picker(PMode::Messages),
            MessageAct::Template => self.use_template(),
            MessageAct::AddCoAuthor => self.open_picker(PMode::People),
            MessageAct::RemoveCoAuthor(p) => self.r.changes.co_authors.retain(|c| *c != p),
            MessageAct::SkipHooks(on) => self.r.changes.skip_hooks = on,
            MessageAct::PushAfter(on) => self.set_push_after(on),
            MessageAct::SignOff(on) => {
                // A rule of the project, so it is kept for this repository.
                let value = if on { "true" } else { "false" };
                match self.current_repo_settings_mut() {
                    Some(r) => r.set_string(SIGN_OFF, value),
                    None => self.settings.set_string(SIGN_OFF, value),
                }
            }
        }
        self.message_chips_changed();
    }

    pub(super) fn set_push_after(&mut self, on: bool) {
        self.settings.set_string("commit.push", if on { "true" } else { "false" });
    }

    /// The chips' row came or went: the lists above make room.
    fn message_chips_changed(&mut self) {
        self.damage.rects.push(self.changes_layout().left);
    }

    fn open_picker(&mut self, mode: PMode) {
        self.people = if mode == PMode::People { self.known_people() } else { Vec::new() };
        self.palette = Some(Palette { input: TextField::default(), items: Vec::new(), sel: 0, mode });
        self.filter_palette();
    }

    /// People to suggest: earlier co-authors, then the authors of the newest
    /// commits, the busiest first. Not the user, and not who is in already.
    fn known_people(&self) -> Vec<String> {
        let c = &self.r.changes;
        let mut seen: HashSet<String> = c.co_authors.iter().chain(&c.setup.me).map(|p| mail(p)).collect();
        let mut out: Vec<String> = self.state.get_list("commit.co_authors");
        out.retain(|p| seen.insert(mail(p)));
        let mut by_mail: HashMap<String, (usize, String)> = HashMap::new();
        for c in self.r.commits.iter().take(LOOK_AT) {
            let e = by_mail.entry(c.email.to_lowercase()).or_insert_with(|| (0, format!("{} <{}>", c.author, c.email)));
            e.0 += 1;
        }
        let mut rest: Vec<(usize, String)> =
            by_mail.into_values().filter(|(_, p)| person(p).is_some() && seen.insert(mail(p))).collect();
        rest.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| a.1.cmp(&b.1)));
        out.extend(rest.into_iter().map(|x| x.1));
        out
    }

    /// The picker's entries for `query`, best first.
    pub(super) fn picker_items(&self, mode: PMode, query: &str) -> Vec<PItem> {
        let q = query.trim().to_lowercase();
        let entry = |label: String, hint: String, action| PItem { label, hint, kind: RefKind::Head, action };
        let mut scored: Vec<(i32, PItem)> = Vec::new();
        if mode == PMode::Messages {
            for (i, m) in self.recent_messages().into_iter().enumerate() {
                let Some(s) = fuzzy(&q, &m) else { continue };
                let (first, rest) = m.split_once('\n').unwrap_or((m.as_str(), ""));
                let hint = match rest.lines().filter(|l| !l.trim().is_empty()).count() {
                    0 => String::new(),
                    1 => "1 more line".to_string(),
                    n => format!("{n} more lines"),
                };
                scored.push((s - i as i32, entry(first.to_string(), hint, PAction::Message(m.clone()))));
            }
        } else {
            for (i, p) in self.people.iter().enumerate() {
                let Some(s) = fuzzy(&q, p) else { continue };
                let hint = p.split_once('<').map_or("", |(_, m)| m.trim_end_matches('>')).to_string();
                let rank = s * 4 - (i as i32).min(40);
                scored.push((rank, entry(name_of(p).to_string(), hint, PAction::CoAuthor(p.clone()))));
            }
            // Somebody who has no commits here yet.
            if let Some(p) = person(query) {
                scored.push((1000, entry(format!("Add {p}"), String::new(), PAction::CoAuthor(p))));
            }
        }
        scored.sort_by_key(|x| std::cmp::Reverse(x.0));
        scored.into_iter().take(10).map(|x| x.1).collect()
    }

    pub(super) fn picker_hint(mode: PMode) -> &'static str {
        match mode {
            PMode::Jump => "Type a branch, tag, SHA or command",
            PMode::Repos => "Open a repository: type its name or a folder path",
            PMode::People => "Add a co-author: a name, or Name <mail>",
            PMode::Messages => "Use a recent commit message",
        }
    }

    pub(super) fn add_co_author(&mut self, p: String) {
        let mut known = self.state.get_list("commit.co_authors");
        known.retain(|k| mail(k) != mail(&p));
        known.insert(0, p.clone());
        known.truncate(REMEMBERED);
        self.state.set_list("commit.co_authors", &known);
        self.r.changes.co_authors.push(p);
        self.message_chips_changed();
    }

    pub(super) fn use_message(&mut self, m: &str) {
        self.set_message(m);
        self.r.changes.focus = CFocus::Subject;
        self.changes_dirty();
    }

    /// The chips' row is there.
    pub(super) fn has_message_chips(&self) -> bool {
        !self.r.changes.co_authors.is_empty() || self.signs_off()
    }

    /// What will be added to the message: each chip goes away on a click.
    pub(super) fn paint_message_chips(&mut self, cv: &mut Canvas, r: Rect, hits: &mut Vec<(Rect, CHit)>) {
        let ui = self.f.ui;
        let size = self.pf(11.5);
        let mut chips: Vec<(String, CHit)> = Vec::new();
        if self.signs_off() {
            chips.push(("Signed off by you".into(), CHit::DropSignOff));
        }
        for (i, p) in self.r.changes.co_authors.iter().enumerate() {
            chips.push((format!("with {}", name_of(p)), CHit::DropCoAuthor(i)));
        }
        let mut x = r.x;
        let n = chips.len();
        for (i, (label, hit)) in chips.into_iter().enumerate() {
            let w = (self.te.measure(ui, size, &label) + self.pf(34.0)) as i32;
            let base = (r.y as f32 + r.h as f32 / 2.0 + self.pf(4.0)).round();
            // The last ones that do not fit are counted.
            let more = format!("+{}", n - i);
            let more_w = self.te.measure(ui, size, &more) as i32 + self.px(8.0);
            let reserve = if i + 1 < n { more_w } else { 0 };
            if x + w + reserve > r.right() {
                self.te.draw(cv, ui, size, x as f32 + self.pf(4.0), base, &more, TEXT_3(), more_w as f32);
                break;
            }
            let c = Rect::new(x, r.y, w, r.h);
            let hot = self.is_hot(Hot::Change(hits.len()));
            cv.fill_round(c, self.pf(6.0), if hot { CONTROL_HOVER() } else { ACCENT_SOFT() });
            let fg = if hot { TEXT() } else { ACCENT_FG() };
            self.te.draw(cv, ui, size, x as f32 + self.pf(9.0), base, &label, fg, w as f32);
            let (cx, cy, s) = (c.right() as f32 - self.pf(12.0), c.y as f32 + c.h as f32 / 2.0, self.pf(3.0));
            cv.stroke(&[(cx - s, cy - s), (cx + s, cy + s)], self.pf(1.3), fg);
            cv.stroke(&[(cx - s, cy + s), (cx + s, cy - s)], self.pf(1.3), fg);
            hits.push((c, hit));
            x = c.right() + self.px(6.0);
        }
    }

    /// Demo: a message with a co-author, signed off.
    pub fn demo_message(&mut self) {
        self.set_message(
            "Keep the toolbar's rhythm on small windows\n\nThe gaps shrank before the labels did.\n\n#214",
        );
        self.r.changes.focus = CFocus::Desc;
        self.r.changes.co_authors = vec!["Maya Lin <maya.lin@example.dev>".into()];
        self.message_act(MessageAct::SignOff(true));
        self.damage.full = true;
    }
}
