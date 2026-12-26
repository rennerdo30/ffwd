//! What goes into a commit message besides the user's own words (FF-35):
//! the repository's template, co-authors, and who signs off.

use crate::git::Git;
use crate::refops::run;

/// What the user's Git says about commit messages.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Setup {
    /// `Name <mail>`, as commits will have it.
    pub me: Option<String>,
    /// The text of `commit.template`, without its comment lines.
    pub template: Option<String>,
}

/// The longest template that is read.
const MAX_TEMPLATE: u64 = 64 * 1024;

pub fn setup(git: &Git) -> Setup {
    let get = |args: &[&str]| run(git, &[&["config", "--get"], args].concat()).ok().filter(|v| !v.is_empty());
    let me = match (get(&["user.name"]), get(&["user.email"])) {
        (Some(n), Some(m)) => Some(format!("{n} <{m}>")),
        _ => None,
    };
    let comment = get(&["core.commentChar"]).filter(|c| c != "auto").unwrap_or_else(|| "#".into());
    // Relative ones start at the top of the working tree.
    let template = get(&["--type=path", "commit.template"]).and_then(|p| {
        use std::io::Read;
        let mut text = Vec::new();
        std::fs::File::open(git.root.join(p)).ok()?.take(MAX_TEMPLATE).read_to_end(&mut text).ok()?;
        let text = without_comments(&String::from_utf8_lossy(&text), &comment);
        (!text.is_empty()).then_some(text)
    });
    Setup { me, template }
}

/// A template explains itself in comment lines, which are not part of the
/// message.
fn without_comments(text: &str, comment: &str) -> String {
    let lines: Vec<&str> = text.lines().filter(|l| !l.starts_with(comment)).map(str::trim_end).collect();
    lines.join("\n").trim().to_string()
}

/// `Name <mail>` in tidy form, or `None` when it is not one.
pub fn person(text: &str) -> Option<String> {
    let (name, rest) = text.trim().split_once('<')?;
    let (name, mail) = (name.trim(), rest.strip_suffix('>')?.trim());
    let ok = !name.is_empty() && mail.contains('@') && !mail.contains(['<', '>', ' ']) && !text.contains('\n');
    ok.then(|| format!("{name} <{mail}>"))
}

/// The mail address of `Name <mail>`, to compare people by.
pub fn mail(person: &str) -> String {
    person.rsplit_once('<').map_or(person, |(_, m)| m.trim_end_matches('>')).trim().to_lowercase()
}

/// `Key: value`, as in `Signed-off-by: Ada <ada@example.org>`.
fn is_trailer(line: &str) -> bool {
    line.split_once(": ").is_some_and(|(k, v)| {
        !k.is_empty() && !v.trim().is_empty() && k.chars().all(|c| c.is_ascii_alphanumeric() || c == '-')
    })
}

const CO_AUTHOR: &str = "Co-authored-by";

/// Adds a line for every co-author that the message does not have yet, in
/// the block of trailers at its end.
pub fn with_co_authors(message: &str, people: &[String]) -> String {
    let body = message.trim_end();
    let has = |p: &String| {
        body.lines()
            .any(|l| l.split_once(": ").is_some_and(|(k, v)| k.eq_ignore_ascii_case(CO_AUTHOR) && mail(v) == mail(p)))
    };
    let mut new: Vec<&String> = Vec::new();
    for p in people {
        if !has(p) && !new.iter().any(|n| mail(n) == mail(p)) {
            new.push(p);
        }
    }
    if new.is_empty() {
        return message.to_string();
    }
    // The subject alone is never a trailer, whatever it looks like.
    let in_block = body.rsplit_once("\n\n").is_some_and(|(_, last)| last.lines().all(is_trailer));
    let lines: Vec<String> = new.iter().map(|p| format!("{CO_AUTHOR}: {p}")).collect();
    format!("{body}{}{}\n", if in_block { "\n" } else { "\n\n" }, lines.join("\n"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn people() {
        assert_eq!(person(" Ada  <ada@example.org> ").as_deref(), Some("Ada <ada@example.org>"));
        for no in ["Ada", "<a@b>", "Ada <ada>", "Ada <a@b> x", "Ada <a b@c>", "Ada <a@b\n>"] {
            assert_eq!(person(no), None, "{no}");
        }
        assert_eq!(mail("Ada <ADA@Example.org>"), "ada@example.org");
    }

    #[test]
    fn co_authors_go_into_the_trailers() {
        let ada = "Ada <ada@example.org>".to_string();
        let bob = "Bob <bob@example.org>".to_string();
        let both = [ada.clone(), bob.clone()];
        assert_eq!(
            with_co_authors("Add x\n", &both),
            "Add x\n\nCo-authored-by: Ada <ada@example.org>\nCo-authored-by: Bob <bob@example.org>\n"
        );
        // Next to other trailers, and not twice.
        let m = "Add x\n\nBecause.\n\nFixes: #12\nco-authored-by: ADA <Ada@example.org>\n";
        assert_eq!(
            with_co_authors(m, &both),
            "Add x\n\nBecause.\n\nFixes: #12\nco-authored-by: ADA <Ada@example.org>\nCo-authored-by: Bob <bob@example.org>\n"
        );
        assert_eq!(with_co_authors(m, &[ada.clone(), ada.clone()]), m);
        // Neither the subject nor text with a colon is a trailer block.
        for m in ["fix: x", "fix: x\n\nNote: this\nand that"] {
            assert_eq!(with_co_authors(m, std::slice::from_ref(&bob)), format!("{m}\n\nCo-authored-by: {bob}\n"));
        }
    }

    #[test]
    fn reads_the_template_and_the_committer() {
        let dir = std::env::temp_dir().join(format!("ffwd-message-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join(".github")).unwrap();
        let g = Git { root: dir.clone() };
        for a in [
            &["init", "-q", "-b", "main"][..],
            &["config", "user.name", "Ada"],
            &["config", "user.email", "ada@example.org"],
            &["config", "commit.gpgsign", "false"],
            &["config", "commit.template", ".github/message.txt"],
        ] {
            g.output(a).unwrap();
        }
        let me = Some("Ada <ada@example.org>".to_string());
        assert_eq!(setup(&g), Setup { me: me.clone(), template: None }, "the file is missing");
        std::fs::write(
            dir.join(".github/message.txt"),
            "# At most 50 characters\r\n[TICKET] \r\n\r\nWhy:\r\n# done\r\n",
        )
        .unwrap();
        assert_eq!(setup(&g), Setup { me, template: Some("[TICKET]\n\nWhy:".into()) });
        // Signing off is Git's own, after the co-authors.
        std::fs::write(dir.join("a"), "a").unwrap();
        g.output(&["add", "a"]).unwrap();
        let text = with_co_authors("Add a\n", &["Bob <bob@example.org>".to_string()]);
        let o = crate::changes::CommitOptions { signoff: true, ..Default::default() };
        crate::changes::commit(&g, &text, &o).unwrap();
        assert_eq!(
            crate::changes::last_message(&g).unwrap(),
            "Add a\n\nCo-authored-by: Bob <bob@example.org>\nSigned-off-by: Ada <ada@example.org>"
        );
        let _ = std::fs::remove_dir_all(&dir);
    }
}
