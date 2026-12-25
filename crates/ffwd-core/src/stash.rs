//! Stashes: save, apply, pop, rename and drop, through the `git` CLI.
//! Dropping keeps the stash commit under `refs/ffwd/backup/` and names the
//! command that brings it back (AGENTS.md rule 8); renaming stores the new
//! entry before the old one is dropped, so a failure never loses it.

use crate::git::{Git, by_command_line};
use crate::refops::{OpError, conflicts, run, why};
use std::path::PathBuf;

type R = Result<String, OpError>;

/// The index of `stash@{n}`.
fn index(name: &str) -> Option<usize> {
    name.strip_prefix("stash@{")?.strip_suffix('}')?.parse().ok()
}

fn sha(git: &Git, name: &str) -> Result<String, OpError> {
    run(git, &["rev-parse", "--verify", "--quiet", &format!("{name}^{{commit}}")])
        .map_err(|_| OpError::Failed(format!("{name} does not exist (any more)")))
}

/// Keeps stash commit `id` as `refs/ffwd/backup/stash-<time>-<sha>`.
fn backup(git: &Git, id: &str) -> Result<String, OpError> {
    let secs = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs());
    let name = format!("refs/ffwd/backup/stash-{secs}-{}", &id[..id.len().min(10)]);
    run(git, &["update-ref", &name, id])?;
    Ok(name)
}

/// What a save does with untracked files and the index.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct SaveOptions {
    pub untracked: bool,
    pub keep_index: bool,
}

/// Stashes the working changes (`git stash push`).
pub fn save(git: &Git, message: &str, o: SaveOptions) -> R {
    let before = run(git, &["rev-parse", "--verify", "--quiet", "refs/stash"]).ok();
    let mut args = vec!["stash", "push"];
    if o.untracked {
        args.push("--include-untracked");
    }
    if o.keep_index {
        args.push("--keep-index");
    }
    let message = message.trim();
    if !message.is_empty() {
        args.extend(["-m", message]);
    }
    run(git, &args)?;
    // "No local changes to save" exits 0 and adds nothing.
    if run(git, &["rev-parse", "--verify", "--quiet", "refs/stash"]).ok() == before {
        return Err(OpError::Failed("There are no changes to stash".into()));
    }
    Ok(if message.is_empty() { "Stashed the changes".into() } else { format!("Stashed \"{message}\"") })
}

/// A copy of the index to work on, removed when done with.
struct IndexCopy(PathBuf);

impl IndexCopy {
    fn of(git: &Git) -> Result<IndexCopy, OpError> {
        let index = git.root.join(run(git, &["rev-parse", "--git-path", "index"])?);
        let ns = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_nanos());
        let copy = IndexCopy(index.with_file_name(format!("ffwd-index-{}-{ns}", std::process::id())));
        std::fs::copy(&index, &copy.0).map_err(|e| OpError::Failed(format!("could not copy the index: {e}")))?;
        Ok(copy)
    }

    fn run(&self, git: &Git, args: &[&str]) -> Result<(), OpError> {
        git.run_env(args, &[("GIT_INDEX_FILE", self.0.as_os_str())], None, &[], 1 << 20).map(|_| ()).map_err(why)
    }
}

impl Drop for IndexCopy {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.0);
    }
}

/// Stashes the staged and unstaged changes of `paths` only (FF-38). With
/// `untracked`, the new files among them too. Everything else stays as it
/// is and is not in the stash.
pub fn save_files(git: &Git, message: &str, paths: &[String], untracked: bool) -> R {
    let names: Vec<&str> = paths.iter().map(String::as_str).collect();
    if names.is_empty() {
        return Err(OpError::Failed("Select the files to stash first".into()));
    }
    // Git hands the names on to its own helpers, so they must fit one line.
    if by_command_line(&names).len() > 1 {
        return Err(OpError::Failed(
            "These are too many files to stash by name: pick fewer, or stash everything".into(),
        ));
    }
    // Letter, name, letter, name…
    let staged = git.run_with(&["diff", "--cached", "--name-status", "--no-renames", "-z"], None, &[], 64 << 20);
    let staged = String::from_utf8_lossy(&staged.map_err(why)?).into_owned();
    let fields: Vec<&str> = staged.split('\0').collect();
    let picked: std::collections::HashSet<&str> = names.iter().copied().collect();
    let (mine, others): (Vec<_>, Vec<_>) =
        fields.as_chunks::<2>().0.iter().map(|&[l, p]| (l, p)).partition(|(_, p)| picked.contains(p));
    // Git records the whole index in every stash, and does not know a file
    // whose deletion is staged. Then it stashes from a copy of the index in
    // which neither is staged.
    let gone = mine.iter().filter(|(l, _)| *l == "D");
    let unstage: Vec<&str> = others.iter().chain(gone).map(|(_, p)| *p).collect();
    let mine: Vec<&str> = mine.iter().map(|(_, p)| *p).collect();
    let top = || run(git, &["rev-parse", "--verify", "--quiet", "refs/stash"]).ok();
    let before = top();
    let nothing = || OpError::Failed("There are no changes to stash in these files".into());
    let message = message.trim();
    let mut args = vec!["stash", "push"];
    if untracked {
        args.push("--include-untracked");
    }
    if !message.is_empty() {
        args.extend(["-m", message]);
    }
    args.push("--");
    args.extend(&names);
    if unstage.is_empty() {
        run(git, &args)?;
    } else {
        let copy = IndexCopy::of(git)?;
        for part in by_command_line(&unstage) {
            copy.run(git, &[&["reset", "-q", "--"], part].concat())?;
        }
        copy.run(git, &args)?;
        // The picked files leave the real index only once they are safe.
        if top() == before {
            return Err(nothing());
        }
        for part in by_command_line(&mine) {
            run(git, &[&["reset", "-q", "--"], part].concat())
                .map_err(|e| OpError::Failed(format!("The files are stashed, but still staged: {e}")))?;
        }
    }
    if top() == before {
        return Err(nothing());
    }
    let what = if names.len() == 1 { names[0].to_string() } else { format!("{} files", names.len()) };
    Ok(if message.is_empty() { format!("Stashed {what}") } else { format!("Stashed {what} as \"{message}\"") })
}

/// Applies `name` to the working tree; `pop` also drops it when it applied
/// cleanly (Git keeps it on conflicts).
pub fn apply(git: &Git, name: &str, pop: bool) -> R {
    sha(git, name)?;
    let verb = if pop { "pop" } else { "apply" };
    match run(git, &["stash", verb, name]) {
        Ok(_) if pop => Ok(format!("Applied and dropped {name}")),
        Ok(_) => Ok(format!("Applied {name}; the stash is kept")),
        Err(e) => match conflicts(git, "") {
            Some(OpError::Conflicts { files, .. }) => Err(OpError::Failed(format!(
                "{name} applied with conflicts in {files} file{}: resolve them in Local Changes. The stash is kept",
                if files == 1 { "" } else { "s" }
            ))),
            _ => Err(e),
        },
    }
}

/// Drops `name`, keeping its commit as a backup ref.
pub fn drop(git: &Git, name: &str) -> R {
    let id = sha(git, name)?;
    let message = run(git, &["log", "-1", "--format=%gs", "-g", name]).unwrap_or_default();
    backup(git, &id)?;
    run(git, &["stash", "drop", name])?;
    let short = &id[..id.len().min(10)];
    let m = if message.is_empty() { String::new() } else { format!(" -m \"{}\"", message.replace('"', "'")) };
    Ok(format!("Dropped {name}. Bring it back with: git stash store{m} {short}"))
}

/// Drops several stashes (FF-38), the highest index first so the names
/// stay valid; each is kept as a backup and its restore command named.
pub fn drop_many(git: &Git, names: &[String]) -> R {
    let mut v: Vec<&String> = names.iter().collect();
    v.sort_by_key(|n| std::cmp::Reverse(index(n).unwrap_or(0)));
    v.dedup();
    let mut back = Vec::new();
    for n in &v {
        let m = drop(git, n)?;
        if let Some((_, cmd)) = m.split_once("Bring it back with: ") {
            back.push(cmd.to_string());
        }
    }
    Ok(format!("Dropped {} stashes. Bring them back with: {}", v.len(), back.join("; ")))
}

/// Gives `name` a new message. The stash moves to the top (stash@{0}).
pub fn rename(git: &Git, name: &str, message: &str) -> R {
    let message = message.trim();
    if message.is_empty() {
        return Err(OpError::Failed("Type a message first".into()));
    }
    let n = index(name).ok_or_else(|| OpError::Failed(format!("{name} is not a stash")))?;
    let id = sha(git, name)?;
    if sha(git, "stash@{0}")? == id {
        // Storing the commit refs/stash already points to adds no entry:
        // keep a backup, drop the old entry, store it under the new message.
        let backup = backup(git, &id)?;
        run(git, &["stash", "drop", "stash@{0}"])?;
        run(git, &["stash", "store", "-m", message, &id]).map_err(|e| {
            OpError::Failed(format!("{e}. The stash is kept as {backup}: git stash store -m \"{message}\" {id}"))
        })?;
        return Ok(format!("Renamed the stash to \"{message}\""));
    }
    // Store first: the old entry is now one further down.
    run(git, &["stash", "store", "-m", message, &id])?;
    let old = format!("stash@{{{}}}", n + 1);
    if sha(git, &old).ok().as_deref() != Some(id.as_str()) {
        return Err(OpError::Failed(format!(
            "Stored the renamed stash as stash@{{0}}, but {old} is not the old one; nothing was dropped"
        )));
    }
    run(git, &["stash", "drop", &old])?;
    Ok(format!("Renamed the stash to \"{message}\" (now stash@{{0}})"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::{Path, PathBuf};

    fn repo(name: &str) -> (PathBuf, Git) {
        let dir = std::env::temp_dir().join(format!("ffwd-stash-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let g = Git { root: dir.clone() };
        for a in [
            &["init", "-q", "-b", "main"][..],
            &["config", "user.name", "ffwd test"],
            &["config", "user.email", "test@example.invalid"],
            &["config", "commit.gpgsign", "false"],
            &["config", "core.autocrlf", "false"],
        ] {
            g.output(a).unwrap();
        }
        std::fs::write(dir.join("a.txt"), "one\n").unwrap();
        g.output(&["add", "."]).unwrap();
        g.output(&["commit", "-q", "-m", "first"]).unwrap();
        (dir, g)
    }

    fn list(g: &Git) -> Vec<String> {
        let out = g.output(&["stash", "list", "--format=%gs"]).unwrap();
        String::from_utf8(out).unwrap().lines().map(|l| l.rsplit(": ").next().unwrap_or(l).to_string()).collect()
    }

    fn read(dir: &Path, f: &str) -> String {
        std::fs::read_to_string(dir.join(f)).unwrap_or_default()
    }

    #[test]
    fn drop_several() {
        let (dir, g) = repo("many");
        for k in 0..3 {
            std::fs::write(dir.join("a.txt"), format!("{k}\n")).unwrap();
            save(&g, &format!("s{k}"), SaveOptions::default()).unwrap();
        }
        let m = drop_many(&g, &["stash@{0}".to_string(), "stash@{2}".to_string()]).unwrap();
        assert_eq!(list(&g), ["s1"], "{m}");
        assert!(m.starts_with("Dropped 2 stashes.") && m.matches("git stash store").count() == 2, "{m}");
        let _ = std::fs::remove_dir_all(&dir);
    }

    fn show(g: &Git) -> Vec<String> {
        let out = g.output(&["stash", "show", "--include-untracked", "--name-only", "stash@{0}"]).unwrap();
        String::from_utf8(out).unwrap().lines().map(str::to_string).collect()
    }

    fn status(g: &Git) -> Vec<String> {
        let out = g.output(&["status", "--porcelain", "-uall"]).unwrap();
        String::from_utf8(out).unwrap().lines().map(str::to_string).collect()
    }

    /// Only the picked files go: not what else is staged, not other new
    /// files, not files that their names would match as patterns.
    #[test]
    fn save_only_some_files() {
        let (dir, g) = repo("some");
        for f in ["b.txt", "[ab].txt", "c.txt"] {
            std::fs::write(dir.join(f), "one\n").unwrap();
        }
        g.output(&["add", "."]).unwrap();
        g.output(&["commit", "-q", "-m", "files"]).unwrap();
        for f in ["a.txt", "b.txt", "[ab].txt", "c.txt", "new.txt", "other.txt"] {
            std::fs::write(dir.join(f), "two\n").unwrap();
        }
        // Staged and changed again: both versions must survive.
        g.output(&["add", "a.txt", "c.txt"]).unwrap();
        std::fs::write(dir.join("a.txt"), "three\n").unwrap();
        std::fs::write(dir.join("c.txt"), "three\n").unwrap();
        let v = |p: &[&str]| p.iter().map(|s| s.to_string()).collect::<Vec<_>>();
        let m = save_files(&g, "", &v(&["[ab].txt", "c.txt", "new.txt"]), true).unwrap();
        assert_eq!(m, "Stashed 3 files");
        let mut got = show(&g);
        got.sort();
        assert_eq!(got, ["[ab].txt", "c.txt", "new.txt"]);
        assert_eq!(status(&g), ["MM a.txt", " M b.txt", "?? other.txt"]);
        assert_eq!((read(&dir, "c.txt"), read(&dir, "a.txt")), ("one\n".into(), "three\n".into()));
        // No scratch index is left behind.
        let left = std::fs::read_dir(dir.join(".git")).unwrap().flatten();
        assert_eq!(left.filter(|e| e.file_name().to_string_lossy().starts_with("ffwd-index")).count(), 0);
        // And back, next to the changes that stayed.
        apply(&g, "stash@{0}", true).unwrap();
        assert_eq!((read(&dir, "c.txt"), read(&dir, "new.txt")), ("three\n".into(), "two\n".into()));
        assert_eq!(read(&dir, "a.txt"), "three\n");
        // One file, with nothing else staged, under a message.
        g.output(&["reset", "-q"]).unwrap();
        let m = save_files(&g, " try ", &v(&["b.txt"]), false).unwrap();
        assert_eq!((m.as_str(), show(&g)), ("Stashed b.txt as \"try\"", v(&["b.txt"])));
        assert!(
            matches!(save_files(&g, "", &v(&["b.txt"]), false), Err(OpError::Failed(m)) if m.contains("no changes"))
        );
        assert!(save_files(&g, "", &[], false).is_err());
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// A staged rename goes and comes back as one change.
    #[test]
    fn save_a_staged_rename() {
        let (dir, g) = repo("rename");
        std::fs::write(dir.join("b.txt"), "b\n").unwrap();
        g.output(&["add", "b.txt"]).unwrap();
        g.output(&["mv", "a.txt", "z.txt"]).unwrap();
        save_files(&g, "", &["z.txt".to_string(), "a.txt".to_string()], false).unwrap();
        assert_eq!(status(&g), ["A  b.txt"]);
        assert!(dir.join("a.txt").exists() && !dir.join("z.txt").exists());
        apply(&g, "stash@{0}", true).unwrap();
        assert!(!dir.join("a.txt").exists() && dir.join("z.txt").exists());
        // A staged deletion alone, too.
        g.output(&["reset", "-q", "--hard"]).unwrap();
        g.output(&["rm", "-q", "a.txt"]).unwrap();
        save_files(&g, "", &["a.txt".to_string()], false).unwrap();
        assert_eq!((read(&dir, "a.txt").as_str(), show(&g)), ("one\n", vec!["a.txt".to_string()]));
        assert_eq!(status(&g), Vec::<String>::new());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn save_apply_pop_rename_drop() {
        let (dir, g) = repo("all");
        assert!(matches!(save(&g, "x", SaveOptions::default()), Err(OpError::Failed(m)) if m.contains("no changes")));
        std::fs::write(dir.join("a.txt"), "two\n").unwrap();
        std::fs::write(dir.join("new.txt"), "new\n").unwrap();
        // Without untracked files the new file stays.
        save(&g, "first stash", SaveOptions::default()).unwrap();
        assert_eq!(read(&dir, "a.txt"), "one\n");
        assert_eq!(read(&dir, "new.txt"), "new\n");
        save(&g, "with untracked", SaveOptions { untracked: true, keep_index: false }).unwrap();
        assert!(!dir.join("new.txt").exists());
        assert_eq!(list(&g), ["with untracked", "first stash"]);
        // Apply keeps it; pop drops it.
        apply(&g, "stash@{0}", false).unwrap();
        assert_eq!(read(&dir, "new.txt"), "new\n");
        assert_eq!(list(&g).len(), 2);
        std::fs::remove_file(dir.join("new.txt")).unwrap();
        apply(&g, "stash@{0}", true).unwrap();
        assert_eq!(list(&g), ["first stash"]);
        std::fs::remove_file(dir.join("new.txt")).unwrap();
        // Rename moves it to the top under the new message.
        std::fs::write(dir.join("a.txt"), "three\n").unwrap();
        save(&g, "top", SaveOptions::default()).unwrap();
        assert_eq!(list(&g), ["top", "first stash"]);
        rename(&g, "stash@{1}", "renamed").unwrap();
        assert_eq!(list(&g), ["renamed", "top"]);
        // The top one too (Git's store adds nothing for the current tip).
        rename(&g, "stash@{0}", "renamed again").unwrap();
        assert_eq!(list(&g), ["renamed again", "top"]);
        // Drop keeps a backup ref and names the way back.
        let id = String::from_utf8(g.output(&["rev-parse", "stash@{0}"]).unwrap()).unwrap().trim().to_string();
        let msg = drop(&g, "stash@{0}").unwrap();
        assert!(msg.contains("git stash store"), "{msg}");
        let backups =
            String::from_utf8(g.output(&["for-each-ref", "--format=%(objectname)", "refs/ffwd/backup/"]).unwrap())
                .unwrap();
        assert!(backups.contains(&id));
        assert!(matches!(drop(&g, "stash@{9}"), Err(OpError::Failed(_))));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn apply_with_conflicts_keeps_the_stash() {
        let (dir, g) = repo("conflict");
        std::fs::write(dir.join("a.txt"), "stashed\n").unwrap();
        save(&g, "s", SaveOptions::default()).unwrap();
        std::fs::write(dir.join("a.txt"), "committed\n").unwrap();
        g.output(&["commit", "-q", "-am", "second"]).unwrap();
        let e = apply(&g, "stash@{0}", true).unwrap_err();
        assert!(e.to_string().contains("conflicts in 1 file"), "{e}");
        assert_eq!(list(&g), ["s"]);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
