//! The working tree: what changed, staging (whole files or single hunks)
//! and committing. Everything runs the `git` CLI on a worker thread, so the
//! user's hooks, signing and config apply exactly as on the command line.

use crate::diff::{FileDiff, LineKind, parse_patch};
use crate::git::{Git, GitError, by_command_line};

/// One changed path. `staged` and `unstaged` are Git's X and Y status
/// letters (`.` means unchanged on that side, `?` untracked).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Entry {
    pub path: Box<str>,
    /// The source of a staged rename or copy.
    pub old_path: Option<Box<str>>,
    pub staged: u8,
    pub unstaged: u8,
    pub conflicted: bool,
}

impl Entry {
    pub fn untracked(&self) -> bool {
        self.unstaged == b'?'
    }

    /// An ignored file or folder (shown only on request; FF-35).
    pub fn ignored(&self) -> bool {
        self.unstaged == b'!'
    }

    /// An ignored path as an entry of the unstaged list.
    pub fn ignored_entry(path: &str) -> Entry {
        Entry { path: path.into(), old_path: None, staged: b'.', unstaged: b'!', conflicted: false }
    }

    /// Shown in the staged list.
    pub fn in_staged(&self) -> bool {
        !self.conflicted && self.staged != b'.' && self.staged != b'?'
    }

    /// Shown in the unstaged list (conflicts too: they need the user).
    pub fn in_unstaged(&self) -> bool {
        self.conflicted || self.unstaged != b'.'
    }

    /// The letter shown for a side.
    pub fn letter(&self, side: Side) -> u8 {
        match side {
            _ if self.conflicted => b'U',
            Side::Staged => self.staged,
            Side::Unstaged if self.untracked() => b'A',
            Side::Unstaged if self.ignored() => b'I',
            Side::Unstaged => self.unstaged,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Side {
    Unstaged,
    Staged,
}

#[derive(Clone, Debug, Default)]
pub struct WorkStatus {
    pub entries: Vec<Entry>,
    /// More than `MAX_ENTRIES` changes: the rest is not listed.
    pub truncated: bool,
}

impl WorkStatus {
    pub fn side(&self, side: Side) -> Vec<&Entry> {
        self.entries.iter().filter(|e| if side == Side::Staged { e.in_staged() } else { e.in_unstaged() }).collect()
    }
}

/// The target is 100k changed files (SPEC §3); beyond that the list stops.
pub const MAX_ENTRIES: usize = 200_000;

/// Reads the working tree's state (`git status --porcelain=v2 -z`).
/// The most ignored paths listed.
pub const MAX_IGNORED: usize = 10_000;

/// Ignored files, a wholly ignored folder as one `dir/` entry (so a
/// `target/` or `node_modules/` stays one line), at most [`MAX_IGNORED`].
pub fn ignored(git: &Git) -> Result<Vec<String>, GitError> {
    let out =
        git.output_limited(&["ls-files", "-z", "--others", "--ignored", "--exclude-standard", "--directory"], 8 << 20)?;
    Ok(out
        .split(|&b| b == 0)
        .filter(|p| !p.is_empty())
        .take(MAX_IGNORED)
        .map(|p| String::from_utf8_lossy(p).into_owned())
        .collect())
}

pub fn load(git: &Git) -> Result<WorkStatus, GitError> {
    let out = git.output_limited(&["status", "--porcelain=v2", "-z", "--untracked-files=all"], 256 << 20)?;
    Ok(parse_status(&out))
}

pub fn parse_status(out: &[u8]) -> WorkStatus {
    let mut s = WorkStatus::default();
    let mut it = out.split(|&b| b == 0).peekable();
    let text = |b: &[u8]| -> Box<str> { String::from_utf8_lossy(b).into() };
    while let Some(e) = it.next() {
        if s.entries.len() >= MAX_ENTRIES {
            s.truncated = true;
            break;
        }
        // Fields are separated by spaces; the path is the last field and
        // may itself contain spaces, so split a fixed number of times.
        match e.first() {
            Some(b'1') => {
                let f: Vec<&[u8]> = e.splitn(9, |&b| b == b' ').collect();
                if f.len() == 9 && f[1].len() == 2 {
                    s.entries.push(Entry {
                        path: text(f[8]),
                        old_path: None,
                        staged: f[1][0],
                        unstaged: f[1][1],
                        conflicted: false,
                    });
                }
            }
            Some(b'2') => {
                let f: Vec<&[u8]> = e.splitn(10, |&b| b == b' ').collect();
                let orig = it.next().map(text);
                if f.len() == 10 && f[1].len() == 2 {
                    s.entries.push(Entry {
                        path: text(f[9]),
                        old_path: orig,
                        staged: f[1][0],
                        unstaged: f[1][1],
                        conflicted: false,
                    });
                }
            }
            Some(b'u') => {
                let f: Vec<&[u8]> = e.splitn(11, |&b| b == b' ').collect();
                if f.len() == 11 {
                    s.entries.push(Entry {
                        path: text(f[10]),
                        old_path: None,
                        staged: b'U',
                        unstaged: b'U',
                        conflicted: true,
                    });
                }
            }
            Some(b'?') if e.len() > 2 => s.entries.push(Entry {
                path: text(&e[2..]),
                old_path: None,
                staged: b'.',
                unstaged: b'?',
                conflicted: false,
            }),
            _ => {}
        }
    }
    s.entries.sort_by(|a, b| a.path.cmp(&b.path));
    s
}

/// The raw patch of one side of `e` (what `diff` parses and what hunk
/// staging cuts hunks from).
fn raw_patch(git: &Git, e: &Entry, side: Side) -> Result<Vec<u8>, GitError> {
    raw_patch_with(git, e, side, false)
}

/// The patch, with `-w` when `ignore_ws`. Staging always uses the exact
/// patch (`ignore_ws` false): its hunks and lines are what gets applied.
fn raw_patch_with(git: &Git, e: &Entry, side: Side, ignore_ws: bool) -> Result<Vec<u8>, GitError> {
    let base = ["diff", "--no-color", "--no-ext-diff", "-U3"];
    let mut args: Vec<&str> = base.to_vec();
    if ignore_ws {
        args.push("-w");
    }
    if e.untracked() && side == Side::Unstaged {
        // An untracked file: everything is added. Exit code 1 = "differs".
        let null = if cfg!(windows) { "NUL" } else { "/dev/null" };
        args.extend(["--no-index", "--", null, &e.path]);
        return git.run_with(&args, None, &[1], 32 << 20);
    }
    if side == Side::Staged {
        args.push("--cached");
        args.push("-M");
    }
    args.push("--");
    if let (Side::Staged, Some(old)) = (side, &e.old_path) {
        args.push(old);
    }
    args.push(&e.path);
    git.output_limited(&args, 32 << 20)
}

/// The diff of one side of a changed file.
pub fn diff(git: &Git, e: &Entry, side: Side) -> Result<FileDiff, GitError> {
    diff_with(git, e, side, false)
}

/// The diff of one side, with changes in whitespace only left out when
/// `ignore_ws`. Such a diff is for reading: its hunks and lines don't
/// match the patch that staging applies.
pub fn diff_with(git: &Git, e: &Entry, side: Side, ignore_ws: bool) -> Result<FileDiff, GitError> {
    Ok(parse_patch(&e.path, &raw_patch_with(git, e, side, ignore_ws)?))
}

/// Splits a one-file patch into its header and hunks.
pub fn split_hunks(patch: &[u8]) -> (Vec<u8>, Vec<Vec<u8>>) {
    let mut header = Vec::new();
    let mut hunks: Vec<Vec<u8>> = Vec::new();
    for line in patch.split_inclusive(|&b| b == b'\n') {
        if line.starts_with(b"@@") {
            hunks.push(line.to_vec());
        } else if let Some(h) = hunks.last_mut() {
            h.extend_from_slice(line);
        } else {
            header.extend_from_slice(line);
        }
    }
    (header, hunks)
}

fn why(e: GitError) -> String {
    match e {
        GitError::Failed { stderr, .. } if !stderr.trim().is_empty() => {
            let lines: Vec<&str> = stderr.lines().map(str::trim).filter(|l| !l.is_empty()).collect();
            let pick = lines
                .iter()
                .rev()
                .find(|l| l.starts_with("fatal:") || l.starts_with("error:"))
                .or(lines.last())
                .copied()
                .unwrap_or("git reported an error");
            pick.trim_start_matches("fatal: ").trim_start_matches("error: ").to_string()
        }
        e => e.to_string(),
    }
}

/// Is there a commit yet? (`git restore --staged` needs one.)
fn has_head(git: &Git) -> bool {
    git.output_limited(&["rev-parse", "--verify", "--quiet", "HEAD"], 256).is_ok()
}

/// Stages whole files (also deletions and untracked files).
pub fn stage(git: &Git, paths: &[&str]) -> Result<(), String> {
    for chunk in by_command_line(paths) {
        let mut args = vec!["add", "-A", "--"];
        args.extend_from_slice(chunk);
        git.run_with(&args, None, &[], 1 << 20).map_err(why)?;
    }
    Ok(())
}

/// Unstages whole files; the working tree keeps them.
pub fn unstage(git: &Git, paths: &[&str]) -> Result<(), String> {
    let head = has_head(git);
    for chunk in by_command_line(paths) {
        let mut args = if head { vec!["restore", "--staged", "--"] } else { vec!["rm", "--cached", "-r", "-q", "--"] };
        args.extend_from_slice(chunk);
        git.run_with(&args, None, &[], 1 << 20).map_err(why)?;
    }
    Ok(())
}

/// A part of a shown diff: a whole hunk, or some of its changed lines.
/// It carries the hunk as it was shown; an operation refuses when the file
/// has a different one there by now (FF-74).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Part {
    pub hunk: usize,
    /// Indexes of the hunk's body lines (0 = the line after the `@@`
    /// header); `None` = all of it.
    pub lines: Option<Vec<usize>>,
    shown: Vec<(LineKind, Box<str>)>,
}

impl Part {
    pub fn of(d: &FileDiff, hunk: usize, lines: Option<Vec<usize>>) -> Option<Part> {
        let shown = hunk_body(d, hunk);
        (!shown.is_empty()).then_some(Part { hunk, lines, shown })
    }

    /// Every changed line of the hunk is in it.
    fn takes_everything(&self) -> bool {
        let changed = |k: LineKind| matches!(k, LineKind::Add | LineKind::Del);
        let all = self.shown.iter().filter(|l| changed(l.0)).count();
        let (del, add) = self.counts();
        del + add == all
    }

    /// Lines this part removes and adds.
    pub fn counts(&self) -> (usize, usize) {
        let n = |k: LineKind| {
            let picked = |i: usize| self.lines.as_ref().is_none_or(|v| v.contains(&i));
            self.shown.iter().enumerate().filter(|(i, l)| l.0 == k && picked(*i)).count()
        };
        (n(LineKind::Del), n(LineKind::Add))
    }
}

/// The body lines of hunk `hunk`, without its header.
fn hunk_body(d: &FileDiff, hunk: usize) -> Vec<(LineKind, Box<str>)> {
    let mut at = 0;
    let mut out = Vec::new();
    for l in &d.lines {
        if l.kind == LineKind::Hunk {
            at += 1;
        } else if at == hunk + 1 {
            out.push((l.kind, l.text.clone()));
        }
    }
    out
}

/// Lines added minus lines removed in a raw hunk.
fn growth(hunk: &[u8]) -> i64 {
    hunk.split(|&b| b == b'\n').skip(1).fold(0, |n, l| match l.first() {
        Some(b'+') => n + 1,
        Some(b'-') => n - 1,
        _ => n,
    })
}

/// Moves the starting lines of a hunk header (`@@ -a,b +c,d @@ …`).
fn shift_header(line: &[u8], old: i64, new: i64) -> Vec<u8> {
    let text = String::from_utf8_lossy(line);
    let mut words: Vec<String> = text.splitn(4, ' ').map(str::to_string).collect();
    if words.len() < 4 {
        return line.to_vec();
    }
    for (word, by) in [(1, old), (2, new)] {
        let (sign, rest) = words[word].split_at(1);
        let (start, count) = rest.split_once(',').map_or((rest, None), |(s, c)| (s, Some(c)));
        let Ok(at) = start.parse::<i64>() else { return line.to_vec() };
        words[word] = match count {
            Some(c) => format!("{sign}{},{c}", (at + by).max(0)),
            None => format!("{sign}{}", (at + by).max(0)),
        };
    }
    words.join(" ").into_bytes()
}

/// The patch that holds just `parts` of `e`'s diff. `reverse`: it will be
/// applied with `-R`. Fails when a part is not what was shown any more.
fn patch_of(git: &Git, e: &Entry, side: Side, parts: &[Part], reverse: bool) -> Result<Vec<u8>, String> {
    let raw = raw_patch(git, e, side).map_err(why)?;
    let now = parse_patch(&e.path, &raw);
    let (header, hunks) = split_hunks(&raw);
    let shown_hunks = now.lines.iter().filter(|l| l.kind == LineKind::Hunk).count();
    let mut out = header;
    let mut last = None;
    // How far the lines after a hunk move: with all of the diff, and with
    // the parts taken so far. The difference corrects the later headers, so
    // every hunk is applied exactly where it was shown.
    let (mut whole, mut taken) = (0, 0);
    for (i, h) in hunks.iter().enumerate() {
        let mine: Vec<&Part> = parts.iter().filter(|p| p.hunk == i).collect();
        if let Some(p) = mine.first() {
            if mine.len() > 1 || hunk_body(&now, i) != p.shown {
                break;
            }
            if now.truncated && i + 1 >= shown_hunks {
                return Err("the diff is too long to show this part fully: use the whole file".into());
            }
            let body = match &p.lines {
                None => h.clone(),
                Some(l) => select_lines(h, l, reverse),
            };
            let end = body.iter().position(|&b| b == b'\n').map_or(body.len(), |n| n + 1);
            let by = taken - whole;
            out.extend(if reverse { shift_header(&body[..end], -by, 0) } else { shift_header(&body[..end], 0, by) });
            out.extend_from_slice(&body[end..]);
            if !out.ends_with(b"\n") {
                out.push(b'\n');
            }
            taken += growth(&body);
            last = Some(i);
        }
        whole += growth(h);
    }
    if parts.is_empty() || last != parts.iter().map(|p| p.hunk).max() {
        return Err(format!(
            "{} changed since this diff was shown, so nothing was done. It shows the new state now",
            e.path
        ));
    }
    Ok(out)
}

/// Stages (from the unstaged side) or unstages (from the staged side) parts
/// of `e`. An untracked file's whole hunk stages the file.
pub fn toggle_parts(git: &Git, e: &Entry, side: Side, parts: &[Part]) -> Result<(), String> {
    let reverse = side == Side::Staged;
    let mut patch = patch_of(git, e, side, parts, reverse)?;
    if e.untracked() && side == Side::Unstaged {
        if parts.iter().all(|p| p.lines.is_none()) {
            return stage(git, &[&e.path]);
        }
        // Git can't stage part of a file it doesn't track yet: mark it
        // as intended to add, then its diff is an ordinary one.
        git.run_with(&["add", "-N", "--", &e.path], None, &[], 1 << 16).map_err(why)?;
        patch = patch_of(git, &Entry { unstaged: b'A', ..e.clone() }, side, parts, reverse)?;
    }
    let mut args = vec!["apply", "--cached", "--recount", "--whitespace=nowarn"];
    if reverse {
        args.push("-R");
    }
    args.push("-");
    git.run_with(&args, Some(&patch), &[], 1 << 20).map_err(why)?;
    Ok(())
}

/// Keeps only the chosen changed lines of one hunk. `chosen` holds the
/// indexes of the hunk's body lines (0 = the line after the `@@` header)
/// to keep. For a forward patch, an unchosen `+` is dropped and an
/// unchosen `-` becomes context; `reverse` (unstaging) swaps the roles,
/// because the patch is applied with `-R`.
pub fn select_lines(hunk: &[u8], chosen: &[usize], reverse: bool) -> Vec<u8> {
    let mut out = Vec::with_capacity(hunk.len());
    let mut dropped = false;
    for (i, line) in hunk.split_inclusive(|&b| b == b'\n').enumerate() {
        if i == 0 {
            out.extend_from_slice(line); // the @@ header; --recount fixes it
            continue;
        }
        let keep = chosen.contains(&(i - 1));
        // "\ No newline at end of file" belongs to the line before it.
        if line.starts_with(b"\\") && dropped {
            continue;
        }
        dropped = !keep && line.first() == Some(if reverse { &b'-' } else { &b'+' });
        match line.first() {
            _ if dropped => {}
            Some(b'+') | Some(b'-') if !keep => {
                out.push(b' ');
                out.extend_from_slice(&line[1..]);
            }
            _ => out.extend_from_slice(line),
        }
    }
    out
}

/// What a discard removed, kept so it can be put back. Each file's exact
/// bytes were written to Git's object store first (`git hash-object -w
/// --no-filters`), so nothing is lost until Git's garbage collection.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Backup {
    pub files: Vec<Saved>,
}

/// One file around a discard: the blobs of its bytes, `None` for no file.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Saved {
    pub path: String,
    pub before: Option<String>,
    /// What the discard left. Undo only replaces exactly this.
    pub after: Option<String>,
}

/// The blob ids of the files' exact bytes (`None`: no file), stored when
/// `keep`. No filters: line endings and LFS files must come back as they
/// are on disk.
fn blobs(git: &Git, paths: &[&str], keep: bool) -> Result<Vec<Option<String>>, String> {
    let mut out = vec![None; paths.len()];
    let mut there = Vec::new();
    for (i, path) in paths.iter().enumerate() {
        let full = git.root.join(path);
        if full.is_symlink() {
            return Err(format!("{path} is a symbolic link, which ffwd cannot back up"));
        }
        if full.is_file() {
            there.push(i);
        }
    }
    let mut args = vec!["hash-object", "--no-filters"];
    if keep {
        args.push("-w");
    }
    // One process for all of them; names Git misreads in a list go alone.
    let (odd, plain): (Vec<usize>, Vec<usize>) =
        there.into_iter().partition(|&i| paths[i].starts_with('"') || paths[i].contains(['\n', '\r']));
    if !plain.is_empty() {
        let list: String = plain.iter().flat_map(|&i| [paths[i], "\n"]).collect();
        let all = [&args[..], &["--stdin-paths"]].concat();
        let ids = git.run_with(&all, Some(list.as_bytes()), &[], (plain.len() + 1) * 128).map_err(why)?;
        let ids = String::from_utf8_lossy(&ids);
        if ids.lines().count() != plain.len() {
            return Err("Git did not read every file, so nothing was changed".into());
        }
        for (&i, id) in plain.iter().zip(ids.lines()) {
            out[i] = Some(id.trim().to_string());
        }
    }
    for i in odd {
        let id = git.run_with(&[&args[..], &["--", paths[i]]].concat(), None, &[], 4096).map_err(why)?;
        out[i] = Some(String::from_utf8_lossy(&id).trim().to_string());
    }
    Ok(out)
}

/// Backs `paths` up, runs `f`, and notes what it left.
fn with_backup(git: &Git, paths: &[&str], f: impl FnOnce() -> Result<(), String>) -> Result<Backup, String> {
    let before = blobs(git, paths, true)?;
    f()?;
    let after = blobs(git, paths, false)?;
    let mut files: Vec<Saved> = paths
        .iter()
        .zip(before.into_iter().zip(after))
        .map(|(p, (before, after))| Saved { path: p.to_string(), before, after })
        .collect();
    // Submodules and other folders: nothing here to put back.
    files.retain(|s| s.before != s.after);
    Ok(Backup { files })
}

/// Throws away the unstaged changes of `entries` (untracked files are
/// deleted), after backing each file up. Staged changes stay.
pub fn discard(git: &Git, entries: &[Entry]) -> Result<Backup, String> {
    let paths: Vec<&str> = entries.iter().map(|e| &*e.path).collect();
    with_backup(git, &paths, || {
        let tracked: Vec<&str> = entries.iter().filter(|e| !e.untracked() && !e.conflicted).map(|e| &*e.path).collect();
        for chunk in by_command_line(&tracked) {
            let mut args = vec!["restore", "--worktree", "--"];
            args.extend_from_slice(chunk);
            git.run_with(&args, None, &[], 1 << 20).map_err(why)?;
        }
        for e in entries.iter().filter(|e| e.untracked()) {
            std::fs::remove_file(git.root.join(&*e.path)).map_err(|err| format!("{}: {err}", e.path))?;
        }
        Ok(())
    })
}

/// Throws away parts of `e`'s unstaged changes, after backing the file up.
/// Everything else in the file, and what is staged, stays.
pub fn discard_parts(git: &Git, e: &Entry, parts: &[Part]) -> Result<Backup, String> {
    if e.conflicted {
        return Err("resolve the conflicts first".into());
    }
    let patch = patch_of(git, e, Side::Unstaged, parts, true)?;
    let (header, hunks) = split_hunks(&patch);
    let new_file = header.split(|&b| b == b'\n').any(|l| l.starts_with(b"new file mode"));
    let gone = header.split(|&b| b == b'\n').any(|l| l.starts_with(b"deleted file mode"));
    // All of a new or deleted file: that is the file, not a part of it.
    if (new_file || gone) && hunks.len() == 1 && parts[0].takes_everything() {
        return discard(git, std::slice::from_ref(e));
    }
    if gone {
        return Err("a deleted file comes back as a whole: discard the file instead".into());
    }
    let mut one = plain_header(&header, new_file);
    one.extend(hunks.concat());
    with_backup(git, &[&e.path], || {
        let args = ["apply", "-R", "--recount", "--whitespace=nowarn", "-"];
        git.run_with(&args, Some(&one), &[], 1 << 20).map_err(why).map(|_| ())
    })
}

/// A patch header that only changes text: no mode change to take back, and
/// a new file reads as a changed one (`--- a/x` for `--- /dev/null`).
fn plain_header(header: &[u8], new_file: bool) -> Vec<u8> {
    let lines: Vec<&[u8]> = header.split_inclusive(|&b| b == b'\n').collect();
    let target = lines.iter().find_map(|l| l.strip_prefix(b"+++ ".as_slice()));
    let mut out = Vec::with_capacity(header.len());
    for l in lines {
        if ["old mode", "new mode", "new file mode", "index "].iter().any(|w| l.starts_with(w.as_bytes())) {
            continue;
        }
        match target.filter(|_| new_file && l.starts_with(b"--- ")) {
            Some(t) => {
                out.extend_from_slice(b"--- ");
                // `b/x`, or quoted: `"b/\303\244.txt"`.
                let at = usize::from(t.starts_with(b"\""));
                out.extend_from_slice(&t[..at]);
                out.push(b'a');
                out.extend_from_slice(&t[(at + 1).min(t.len())..]);
            }
            None => out.extend_from_slice(l),
        }
    }
    out
}

/// Puts back what a discard removed: all of it, or, when a file is not as
/// the discard left it, nothing. Newer work is never overwritten.
pub fn restore_backup(git: &Git, b: &Backup) -> Result<(), String> {
    let paths: Vec<&str> = b.files.iter().map(|s| s.path.as_str()).collect();
    let now = blobs(git, &paths, false)?;
    if let Some((s, _)) = b.files.iter().zip(now).find(|(s, now)| s.after != *now) {
        return Err(format!("{} has changed since, so nothing was restored", s.path));
    }
    let back: Vec<(&str, &str)> = b.files.iter().filter_map(|s| Some((&*s.path, s.before.as_deref()?))).collect();
    write_blobs(git, &back)?;
    for s in b.files.iter().filter(|s| s.before.is_none()) {
        std::fs::remove_file(git.root.join(&s.path)).map_err(|e| format!("{}: {e}", s.path))?;
    }
    Ok(())
}

/// Writes stored blobs to their files (path, id): one process for all, and
/// no file is held in memory as a whole.
fn write_blobs(git: &Git, files: &[(&str, &str)]) -> Result<(), String> {
    use std::io::{BufRead, BufReader, Read, Write};
    use std::process::Stdio;
    if files.is_empty() {
        return Ok(());
    }
    let ids: String = files.iter().flat_map(|f| [f.1, "\n"]).collect();
    // All of them must still be there before the first file is touched.
    let known = git.run_with(&["cat-file", "--batch-check"], Some(ids.as_bytes()), &[], (files.len() + 1) * 256);
    let known = String::from_utf8_lossy(&known.map_err(why)?).into_owned();
    if let Some(i) = (0..files.len()).find(|&i| !known.lines().nth(i).is_some_and(|l| l.contains(" blob "))) {
        return Err(format!("the kept copy of {} is gone, so nothing was restored", files[i].0));
    }
    let mut child = git
        .command(&["cat-file", "--batch"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|e| format!("could not start git: {e}"))?;
    let (Some(mut stdin), Some(stdout)) = (child.stdin.take(), child.stdout.take()) else {
        return Err("could not talk to git".into());
    };
    let writer = std::thread::spawn(move || stdin.write_all(ids.as_bytes()));
    let mut out = BufReader::with_capacity(64 * 1024, stdout);
    // `<id> blob <size>`, the bytes, a line end; in the order asked.
    let mut one = |path: &str| -> std::io::Result<()> {
        let mut head = String::new();
        out.read_line(&mut head)?;
        let size: u64 = head.trim_end().rsplit(' ').next().and_then(|n| n.parse().ok()).ok_or_else(cut)?;
        let full = git.root.join(path);
        if let Some(dir) = full.parent() {
            std::fs::create_dir_all(dir)?;
        }
        let mut file = std::fs::File::create(&full)?;
        if std::io::copy(&mut (&mut out).take(size), &mut file)? != size {
            return Err(cut());
        }
        out.read_exact(&mut [0])
    };
    let done = files.iter().try_for_each(|(path, _)| one(path).map_err(|e| format!("{path}: {e}")));
    drop(out);
    let _ = writer.join();
    let _ = child.wait();
    done
}

fn cut() -> std::io::Error {
    std::io::Error::new(std::io::ErrorKind::UnexpectedEof, "Git did not return the kept copy")
}

/// Adds `pattern` to the repository's `.gitignore` (once).
pub fn ignore(git: &Git, pattern: &str) -> Result<(), String> {
    let p = git.root.join(".gitignore");
    let old = std::fs::read_to_string(&p).unwrap_or_default();
    if old.lines().any(|l| l.trim() == pattern) {
        return Ok(());
    }
    let mut text = old;
    if !text.is_empty() && !text.ends_with('\n') {
        text.push('\n');
    }
    text.push_str(pattern);
    text.push('\n');
    std::fs::write(&p, text).map_err(|e| format!(".gitignore: {e}"))
}

#[derive(Clone, Debug, Default)]
pub struct CommitOptions {
    pub amend: bool,
    /// `--no-verify`: skip the pre-commit and commit-msg hooks.
    pub no_verify: bool,
    /// `--signoff`.
    pub signoff: bool,
}

/// Commits the index with `message` (subject, blank line, description).
/// Returns the new commit's short id and subject.
pub fn commit(git: &Git, message: &str, opts: &CommitOptions) -> Result<String, String> {
    if message.trim().is_empty() && !opts.amend {
        return Err("the commit message is empty".into());
    }
    // Lines that start with # belong to the message (FF-79).
    let mut args = vec!["commit", "--cleanup=whitespace", "-F", "-"];
    if opts.amend {
        args.push("--amend");
    }
    if opts.no_verify {
        args.push("--no-verify");
    }
    if opts.signoff {
        args.push("--signoff");
    }
    git.run_with(&args, Some(message.as_bytes()), &[], 1 << 20).map_err(why)?;
    let out = git.output_limited(&["log", "-1", "--format=%h %s"], 4096).map_err(why)?;
    Ok(String::from_utf8_lossy(&out).trim().to_string())
}

/// The last commit's full message (for amend).
pub fn last_message(git: &Git) -> Result<String, GitError> {
    let out = git.output_limited(&["log", "-1", "--format=%B"], 1 << 20)?;
    Ok(String::from_utf8_lossy(&out).trim_end().to_string())
}

/// Joins a subject and a description as Git expects.
pub fn message(subject: &str, description: &str) -> String {
    let (s, d) = (subject.trim(), description.trim_end());
    if d.trim().is_empty() { format!("{s}\n") } else { format!("{s}\n\n{d}\n") }
}

#[cfg(test)]
mod tests {

    #[test]
    fn ignored_paths_fold_folders() {
        use crate::git::Git;
        let dir = std::env::temp_dir().join(format!("ffwd-ignored-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("target/debug")).unwrap();
        let g = Git { root: dir.clone() };
        g.output(&["init", "-q", "-b", "main"]).unwrap();
        std::fs::write(dir.join(".gitignore"), "target/\n*.log\n").unwrap();
        std::fs::write(dir.join("target/debug/a.o"), "x").unwrap();
        std::fs::write(dir.join("target/debug/b.o"), "x").unwrap();
        std::fs::write(dir.join("run.log"), "x").unwrap();
        std::fs::write(dir.join("kept.txt"), "x").unwrap();
        let mut v = super::ignored(&g).unwrap();
        v.sort();
        assert_eq!(v, ["run.log", "target/"], "a whole folder is one entry");
        let e = super::Entry::ignored_entry("run.log");
        assert!(e.ignored() && e.in_unstaged() && !e.untracked());
        assert_eq!(e.letter(super::Side::Unstaged), b'I');
        let _ = std::fs::remove_dir_all(&dir);
    }

    use super::*;
    use std::path::PathBuf;

    #[test]
    fn parses_porcelain_v2() {
        let out = b"1 .M N... 100644 100644 100644 aaa bbb src/a b.rs\0\
2 R. N... 100644 100644 100644 ccc ddd R100 new.rs\0old.rs\0\
u UU N... 100644 100644 100644 100644 e f g conflict.txt\0\
? new dir/file.txt\0# branch.oid x\0";
        let s = parse_status(out);
        let names: Vec<&str> = s.entries.iter().map(|e| &*e.path).collect();
        assert_eq!(names, vec!["conflict.txt", "new dir/file.txt", "new.rs", "src/a b.rs"]);
        let ren = s.entries.iter().find(|e| &*e.path == "new.rs").unwrap();
        assert_eq!(ren.old_path.as_deref(), Some("old.rs"));
        assert!(ren.in_staged() && !ren.in_unstaged());
        let m = s.entries.iter().find(|e| &*e.path == "src/a b.rs").unwrap();
        assert!(m.in_unstaged() && !m.in_staged());
        let c = s.entries.iter().find(|e| e.conflicted).unwrap();
        assert!(c.in_unstaged() && !c.in_staged());
        assert_eq!(s.side(Side::Unstaged).len(), 3);
        assert_eq!(s.side(Side::Staged).len(), 1);
    }

    #[test]
    fn splits_hunks() {
        let p = b"diff --git a/x b/x\n--- a/x\n+++ b/x\n@@ -1,2 +1,2 @@\n-a\n+b\n c\n@@ -9 +9 @@\n-y\n+z\n\\ No newline at end of file\n";
        let (h, hunks) = split_hunks(p);
        assert!(h.ends_with(b"+++ b/x\n"));
        assert_eq!(hunks.len(), 2);
        assert!(hunks[1].ends_with(b"\\ No newline at end of file\n"));
    }

    #[test]
    fn message_join() {
        assert_eq!(message(" Fix it ", ""), "Fix it\n");
        assert_eq!(message("Fix", "Why:\n- a\n"), "Fix\n\nWhy:\n- a\n");
    }

    fn repo(name: &str) -> (PathBuf, Git) {
        let dir = std::env::temp_dir().join(format!("ffwd-changes-{name}-{}", std::process::id()));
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
        (dir, g)
    }

    fn lines(n: usize, change: Option<(usize, &str)>) -> String {
        (0..n)
            .map(|i| match change {
                Some((at, s)) if at == i => format!("{s}\n"),
                _ => format!("line {i}\n"),
            })
            .collect()
    }

    /// Stage one of two hunks, commit, then unstage and stage files: the
    /// index and history end up exactly as intended.
    #[test]
    fn hunk_staging_and_commit() {
        let (dir, g) = repo("hunks");
        std::fs::write(dir.join("f.txt"), lines(40, None)).unwrap();
        stage(&g, &["f.txt"]).unwrap();
        assert_eq!(
            commit(&g, &message("first", ""), &CommitOptions::default()).unwrap().split_once(' ').unwrap().1,
            "first"
        );
        // Two separate hunks: line 2 and line 30.
        let mut text = lines(40, Some((2, "two")));
        text = text.replace("line 30\n", "thirty\n");
        std::fs::write(dir.join("f.txt"), &text).unwrap();
        std::fs::write(dir.join("new.txt"), "hello\n").unwrap();
        let st = load(&g).unwrap();
        let f = st.entries.iter().find(|e| &*e.path == "f.txt").unwrap().clone();
        let d = diff(&g, &f, Side::Unstaged).unwrap();
        assert_eq!(d.lines.iter().filter(|l| l.kind == crate::diff::LineKind::Hunk).count(), 2);
        // Stage the second hunk only.
        toggle_parts(&g, &f, Side::Unstaged, &part(&g, &f, Side::Unstaged, 1, None)).unwrap();
        let cached = String::from_utf8(g.output(&["diff", "--cached"]).unwrap()).unwrap();
        assert!(cached.contains("+thirty") && !cached.contains("+two"), "{cached}");
        // The untracked file shows as all added, and stages whole.
        let n = load(&g).unwrap().entries.into_iter().find(|e| &*e.path == "new.txt").unwrap();
        assert!(n.untracked());
        let nd = diff(&g, &n, Side::Unstaged).unwrap();
        assert!(nd.lines.iter().any(|l| l.kind == crate::diff::LineKind::Add && &*l.text == "hello"), "{nd:?}");
        toggle_parts(&g, &n, Side::Unstaged, &part(&g, &n, Side::Unstaged, 0, None)).unwrap();
        // Unstage the staged hunk again from the staged side, then restage.
        let f2 = load(&g).unwrap().entries.into_iter().find(|e| &*e.path == "f.txt").unwrap();
        toggle_parts(&g, &f2, Side::Staged, &part(&g, &f2, Side::Staged, 0, None)).unwrap();
        assert!(
            !String::from_utf8(g.output(&["diff", "--cached", "--", "f.txt"]).unwrap()).unwrap().contains("thirty")
        );
        toggle_parts(&g, &f2, Side::Unstaged, &part(&g, &f2, Side::Unstaged, 1, None)).unwrap();
        let out =
            commit(&g, &message("second", "only the thirty hunk\nand new.txt"), &CommitOptions::default()).unwrap();
        assert!(out.ends_with("second"));
        let body = last_message(&g).unwrap();
        assert_eq!(body, "second\n\nonly the thirty hunk\nand new.txt");
        // What is left: the "two" change, unstaged.
        let left = load(&g).unwrap();
        assert_eq!(left.entries.len(), 1);
        assert!(left.entries[0].in_unstaged() && !left.entries[0].in_staged());
        stage(&g, &["f.txt"]).unwrap();
        assert!(load(&g).unwrap().entries[0].in_staged());
        unstage(&g, &["f.txt"]).unwrap();
        assert!(!load(&g).unwrap().entries[0].in_staged());
        // Amend keeps the message when none is given... and an empty
        // message without amend is refused.
        assert!(commit(&g, "  ", &CommitOptions::default()).is_err());
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Ignoring whitespace hides a change in indentation only, keeps a
    /// real change, and leaves the staging patch exact.
    #[test]
    fn whitespace_only_changes_can_be_hidden() {
        let (dir, g) = repo("ws");
        std::fs::write(dir.join("f.txt"), lines(40, None)).unwrap();
        stage(&g, &["f.txt"]).unwrap();
        commit(&g, &message("first", ""), &CommitOptions::default()).unwrap();
        let text = lines(40, Some((2, "    line 2"))).replace(
            "line 30
", "thirty
",
        );
        std::fs::write(dir.join("f.txt"), &text).unwrap();
        let f = load(&g).unwrap().entries.into_iter().find(|e| &*e.path == "f.txt").unwrap();
        let hunks = |d: &FileDiff| d.lines.iter().filter(|l| l.kind == crate::diff::LineKind::Hunk).count();
        assert_eq!(hunks(&diff_with(&g, &f, Side::Unstaged, false).unwrap()), 2);
        let shown = diff_with(&g, &f, Side::Unstaged, true).unwrap();
        assert_eq!(hunks(&shown), 1, "{shown:?}");
        assert!(shown.lines.iter().any(|l| &*l.text == "thirty"));
        assert!(!shown.lines.iter().any(|l| l.text.contains("    line 2")));
        // Staging hunk 0 still stages the indentation change.
        toggle_parts(&g, &f, Side::Unstaged, &part(&g, &f, Side::Unstaged, 0, None)).unwrap();
        let cached = String::from_utf8(g.output(&["diff", "--cached"]).unwrap()).unwrap();
        assert!(cached.contains("+    line 2") && !cached.contains("thirty"), "{cached}");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn line_selection_rules() {
        let h = b"@@ -1,3 +1,3 @@\n ctx\n-old\n+new\n+more\n";
        // Keep only "+new" (body line 2): -old becomes context, +more goes.
        let f = select_lines(h, &[2], false);
        assert_eq!(f, b"@@ -1,3 +1,3 @@\n ctx\n old\n+new\n".to_vec());
        // Reverse (unstage) keeping "-old": +lines unchosen become context.
        let r = select_lines(h, &[1], true);
        assert_eq!(r, b"@@ -1,3 +1,3 @@\n ctx\n-old\n new\n more\n".to_vec());
        // A dropped last line takes "no newline" with it.
        let h = b"@@ -1 +1,3 @@\n a\n+b\n+c\n\\ No newline at end of file\n";
        assert_eq!(select_lines(h, &[1], false), b"@@ -1 +1,3 @@\n a\n+b\n".to_vec());
        assert_eq!(shift_header(b"@@ -10,2 +12,3 @@ fn x\n", 0, -2), b"@@ -10,2 +10,3 @@ fn x\n".to_vec());
        assert_eq!(shift_header(b"@@ -9 +9 @@\n", 1, 0), b"@@ -10 +9 @@\n".to_vec());
    }

    /// Stage two of three added lines, then discard the rest and undo it.
    #[test]
    fn line_staging_discard_and_undo() {
        let (dir, g) = repo("lines");
        std::fs::write(dir.join("f.txt"), "a\nb\n").unwrap();
        stage(&g, &["f.txt"]).unwrap();
        commit(&g, "first", &CommitOptions::default()).unwrap();
        std::fs::write(dir.join("f.txt"), "a\nb\nx1\nx2\nx3\n").unwrap();
        let e = load(&g).unwrap().entries.remove(0);
        // Body lines: " a"? With -U3 the hunk is " a\n b\n+x1\n+x2\n+x3".
        toggle_parts(&g, &e, Side::Unstaged, &part(&g, &e, Side::Unstaged, 0, Some(&[2, 4]))).unwrap();
        let staged = String::from_utf8(g.output(&["show", ":f.txt"]).unwrap()).unwrap();
        assert_eq!(staged, "a\nb\nx1\nx3\n");
        // Unstage x3 again from the staged side.
        let e = load(&g).unwrap().entries.remove(0);
        let sd = diff(&g, &e, Side::Staged).unwrap();
        let x3 =
            sd.lines.iter().filter(|l| l.kind != crate::diff::LineKind::Hunk).position(|l| &*l.text == "x3").unwrap();
        toggle_parts(&g, &e, Side::Staged, &part(&g, &e, Side::Staged, 0, Some(&[x3]))).unwrap();
        assert_eq!(String::from_utf8(g.output(&["show", ":f.txt"]).unwrap()).unwrap(), "a\nb\nx1\n");
        // Discard the unstaged rest (and an untracked file), then undo.
        std::fs::write(dir.join("junk.txt"), "junk\n").unwrap();
        let entries = load(&g).unwrap().entries;
        let b = discard(&g, &entries).unwrap();
        assert_eq!(
            std::fs::read_to_string(dir.join("f.txt")).unwrap(),
            "a\nb\nx1\n",
            "the worktree now equals the index"
        );
        assert!(!dir.join("junk.txt").exists());
        restore_backup(&g, &b).unwrap();
        assert_eq!(std::fs::read_to_string(dir.join("f.txt")).unwrap(), "a\nb\nx1\nx2\nx3\n");
        assert_eq!(std::fs::read_to_string(dir.join("junk.txt")).unwrap(), "junk\n");
        // Ignore once, never twice.
        ignore(&g, "junk.txt").unwrap();
        ignore(&g, "junk.txt").unwrap();
        assert_eq!(std::fs::read_to_string(dir.join(".gitignore")).unwrap(), "junk.txt\n");
        assert!(load(&g).unwrap().entries.iter().all(|e| &*e.path != "junk.txt"));
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// The part of a file's diff as the window shows it.
    fn part(g: &Git, e: &Entry, side: Side, hunk: usize, lines: Option<&[usize]>) -> Vec<Part> {
        vec![Part::of(&diff(g, e, side).unwrap(), hunk, lines.map(<[usize]>::to_vec)).unwrap()]
    }

    fn entry(g: &Git, path: &str) -> Entry {
        load(g).unwrap().entries.into_iter().find(|e| &*e.path == path).unwrap()
    }

    /// Thirty numbered lines, with changes far enough apart for three hunks.
    fn three_hunks(g: &Git) -> String {
        let base: Vec<String> = (1..=30).map(|i| format!("line {i}")).collect();
        std::fs::write(g.root.join("f.txt"), base.join("\n") + "\n").unwrap();
        stage(g, &["f.txt"]).unwrap();
        commit(g, "first", &CommitOptions::default()).unwrap();
        let mut now = base;
        now[28] = "LINE 29".into();
        now.insert(15, "added B".into());
        now.insert(15, "added A".into());
        now.remove(1);
        let text = now.join("\n") + "\n";
        std::fs::write(g.root.join("f.txt"), &text).unwrap();
        text
    }

    fn read(g: &Git, f: &str) -> String {
        std::fs::read_to_string(g.root.join(f)).unwrap()
    }

    /// Discard the middle hunk, then one line of the last: the rest of the
    /// file stays, and each undo brings back exactly what went.
    #[test]
    fn discard_a_hunk_and_a_line() {
        let (dir, g) = repo("parts");
        let all = three_hunks(&g);
        let e = entry(&g, "f.txt");
        let b1 = discard_parts(&g, &e, &part(&g, &e, Side::Unstaged, 1, None)).unwrap();
        let without = all.replace("added A\nadded B\n", "");
        assert_eq!(read(&g, "f.txt"), without);
        // Only the new line of the last change goes; the old one is gone still.
        let p = part(&g, &e, Side::Unstaged, 1, None);
        assert_eq!(p[0].counts(), (1, 1));
        let d = diff(&g, &e, Side::Unstaged).unwrap();
        let at = hunk_body(&d, 1).iter().position(|l| l.0 == LineKind::Add).unwrap();
        let b2 = discard_parts(&g, &e, &part(&g, &e, Side::Unstaged, 1, Some(&[at]))).unwrap();
        assert_eq!(read(&g, "f.txt"), without.replace("LINE 29\n", ""));
        restore_backup(&g, &b2).unwrap();
        assert_eq!(read(&g, "f.txt"), without);
        restore_backup(&g, &b1).unwrap();
        assert_eq!(read(&g, "f.txt"), all);
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// The same text in many places: a part still lands where it was shown,
    /// for staging and for discarding, with earlier hunks left out.
    #[test]
    fn parts_land_where_they_were_shown() {
        let (dir, g) = repo("repeats");
        let block = "{\n    same\n    same\n    same\n}\n".repeat(12);
        std::fs::write(dir.join("f.txt"), &block).unwrap();
        stage(&g, &["f.txt"]).unwrap();
        commit(&g, "first", &CommitOptions::default()).unwrap();
        // Two lines go at the top, one comes at line 38 of the original.
        let mut lines: Vec<&str> = block.lines().collect();
        lines.insert(37, "    same");
        lines.drain(1..5);
        std::fs::write(dir.join("f.txt"), lines.join("\n") + "\n").unwrap();
        let e = entry(&g, "f.txt");
        let d = diff(&g, &e, Side::Unstaged).unwrap();
        let last = d.lines.iter().filter(|l| l.kind == LineKind::Hunk).count() - 1;
        assert!(last > 0);
        toggle_parts(&g, &e, Side::Unstaged, &part(&g, &e, Side::Unstaged, last, None)).unwrap();
        let mut want: Vec<&str> = block.lines().collect();
        want.insert(37, "    same");
        let staged = String::from_utf8(g.output(&["show", ":f.txt"]).unwrap()).unwrap();
        assert_eq!(staged, want.join("\n") + "\n", "staged at its own place");
        unstage(&g, &["f.txt"]).unwrap();
        let e = entry(&g, "f.txt");
        discard_parts(&g, &e, &part(&g, &e, Side::Unstaged, last, None)).unwrap();
        let mut want: Vec<&str> = block.lines().collect();
        want.drain(1..5);
        assert_eq!(read(&g, "f.txt"), want.join("\n") + "\n", "discarded at its own place");
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// The file changed after its diff was shown: number 1 is another hunk
    /// now, so nothing is staged or discarded.
    #[test]
    fn a_part_that_is_no_longer_there_is_refused() {
        let (dir, g) = repo("moved");
        let all = three_hunks(&g);
        let e = entry(&g, "f.txt");
        let shown = part(&g, &e, Side::Unstaged, 1, None);
        let newer = all.replace("line 10\n", "line 10, edited\n");
        std::fs::write(dir.join("f.txt"), &newer).unwrap();
        for r in [toggle_parts(&g, &e, Side::Unstaged, &shown), discard_parts(&g, &e, &shown).map(|_| ())] {
            let m = r.unwrap_err();
            assert!(m.contains("changed since this diff was shown"), "{m}");
        }
        assert_eq!(read(&g, "f.txt"), newer);
        assert!(!entry(&g, "f.txt").in_staged());
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// New files (untracked, also with a name git quotes) lose single lines;
    /// all of their lines are the file. A deletion comes back as a whole.
    #[test]
    fn discard_parts_of_new_and_deleted_files() {
        let (dir, g) = repo("new-parts");
        std::fs::write(dir.join("old.txt"), "a\nb\n").unwrap();
        stage(&g, &["old.txt"]).unwrap();
        commit(&g, "first", &CommitOptions::default()).unwrap();
        let name = "n\u{e4}w file.txt";
        std::fs::write(dir.join(name), "one\ntwo\nthree").unwrap();
        let e = entry(&g, name);
        discard_parts(&g, &e, &part(&g, &e, Side::Unstaged, 0, Some(&[1]))).unwrap();
        assert_eq!(read(&g, name), "one\nthree");
        assert!(entry(&g, name).untracked(), "still untracked");
        let b = discard_parts(&g, &e, &part(&g, &e, Side::Unstaged, 0, None)).unwrap();
        assert!(!dir.join(name).exists());
        restore_backup(&g, &b).unwrap();
        assert_eq!(read(&g, name), "one\nthree");
        std::fs::remove_file(dir.join("old.txt")).unwrap();
        let e = entry(&g, "old.txt");
        let m = discard_parts(&g, &e, &part(&g, &e, Side::Unstaged, 0, Some(&[0]))).unwrap_err();
        assert!(m.contains("comes back as a whole"), "{m}");
        discard_parts(&g, &e, &part(&g, &e, Side::Unstaged, 0, None)).unwrap();
        assert_eq!(read(&g, "old.txt"), "a\nb\n");
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Windows line endings survive a partial discard, and what is staged is
    /// not touched by it.
    #[test]
    fn discard_a_part_keeps_line_endings_and_the_index() {
        let (dir, g) = repo("crlf-part");
        g.output(&["config", "core.autocrlf", "true"]).unwrap();
        std::fs::write(dir.join("f.txt"), "a\r\nb\r\nc\r\n").unwrap();
        stage(&g, &["f.txt"]).unwrap();
        commit(&g, "first", &CommitOptions::default()).unwrap();
        std::fs::write(dir.join("f.txt"), "a\r\nb\r\nc\r\nstaged\r\n").unwrap();
        stage(&g, &["f.txt"]).unwrap();
        let index = g.output(&["show", ":f.txt"]).unwrap();
        std::fs::write(dir.join("f.txt"), "a\r\nb\r\nc\r\nstaged\r\nx\r\ny\r\n").unwrap();
        let e = entry(&g, "f.txt");
        let d = diff(&g, &e, Side::Unstaged).unwrap();
        let x = hunk_body(&d, 0).iter().position(|l| l.1.trim_end() == "x").unwrap();
        discard_parts(&g, &e, &part(&g, &e, Side::Unstaged, 0, Some(&[x]))).unwrap();
        assert_eq!(read(&g, "f.txt"), "a\r\nb\r\nc\r\nstaged\r\ny\r\n");
        assert_eq!(g.output(&["show", ":f.txt"]).unwrap(), index);
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Every line of the message is the user's, also one that starts with #.
    #[test]
    fn a_message_keeps_its_lines() {
        let (dir, g) = repo("message-lines");
        std::fs::write(dir.join("a.txt"), "a\n").unwrap();
        g.output(&["add", "."]).unwrap();
        let text = "#12: first\n\n# Why\n\n#13 is fixed, too\n- one";
        commit(&g, text, &CommitOptions::default()).unwrap();
        assert_eq!(last_message(&g).unwrap(), text);
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// File names are names, not patterns: `[ab].txt` is not `a.txt`.
    #[test]
    fn names_with_brackets_touch_only_their_file() {
        let (dir, g) = repo("brackets");
        for f in ["[ab].txt", "a.txt"] {
            std::fs::write(dir.join(f), "old\n").unwrap();
        }
        g.output(&["add", "."]).unwrap();
        commit(&g, "first", &CommitOptions::default()).unwrap();
        for f in ["[ab].txt", "a.txt"] {
            std::fs::write(dir.join(f), "mine\n").unwrap();
        }
        stage(&g, &["[ab].txt"]).unwrap();
        let staged = String::from_utf8(g.output(&["diff", "--cached", "--name-only"]).unwrap()).unwrap();
        assert_eq!(staged, "[ab].txt\n");
        unstage(&g, &["[ab].txt"]).unwrap();
        discard(&g, &[entry(&g, "[ab].txt")]).unwrap();
        assert_eq!(read(&g, "[ab].txt"), "old\n");
        assert_eq!(read(&g, "a.txt"), "mine\n", "nobody asked to discard this one");
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// More names than fit one command line (32,767 characters on Windows).
    #[test]
    fn many_files_with_long_names() {
        let (dir, g) = repo("many-names");
        let names: Vec<String> = (0..400).map(|i| format!("{i:0100}.txt")).collect();
        let v: Vec<&str> = names.iter().map(String::as_str).collect();
        for n in &v {
            std::fs::write(dir.join(n), "old\n").unwrap();
        }
        stage(&g, &v).unwrap();
        assert_eq!(load(&g).unwrap().side(Side::Staged).len(), v.len());
        commit(&g, "first", &CommitOptions::default()).unwrap();
        for n in &v {
            std::fs::write(dir.join(n), "mine\n").unwrap();
        }
        stage(&g, &v).unwrap();
        unstage(&g, &v).unwrap();
        let b = discard(&g, &load(&g).unwrap().entries).unwrap();
        assert_eq!((b.files.len(), load(&g).unwrap().entries.len()), (v.len(), 0));
        restore_backup(&g, &b).unwrap();
        assert_eq!(load(&g).unwrap().side(Side::Unstaged).len(), v.len());
        assert_eq!(read(&g, v[399]), "mine\n");
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Undo brings back the very bytes that were discarded, whatever Git's
    /// filters make of them (line endings here; LFS works the same way).
    #[test]
    fn undo_restores_the_exact_bytes() {
        let (dir, g) = repo("bytes");
        std::fs::write(dir.join("f.txt"), "one\r\ntwo\r\n").unwrap();
        g.output(&["config", "core.autocrlf", "true"]).unwrap();
        stage(&g, &["f.txt"]).unwrap();
        commit(&g, "first", &CommitOptions::default()).unwrap();
        let mine = b"one\r\nTWO\r\nmixed\n";
        std::fs::write(dir.join("f.txt"), mine).unwrap();
        let b = discard(&g, &load(&g).unwrap().entries).unwrap();
        assert_eq!(std::fs::read(dir.join("f.txt")).unwrap(), b"one\r\ntwo\r\n");
        restore_backup(&g, &b).unwrap();
        assert_eq!(std::fs::read(dir.join("f.txt")).unwrap(), mine);
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Work done after a discard is never overwritten by its undo.
    #[test]
    fn undo_refuses_over_newer_edits() {
        let (dir, g) = repo("newer");
        std::fs::write(dir.join("f.txt"), "a\n").unwrap();
        stage(&g, &["f.txt"]).unwrap();
        commit(&g, "first", &CommitOptions::default()).unwrap();
        std::fs::write(dir.join("f.txt"), "discarded\n").unwrap();
        std::fs::write(dir.join("new.txt"), "discarded too\n").unwrap();
        let b = discard(&g, &load(&g).unwrap().entries).unwrap();
        std::fs::write(dir.join("f.txt"), "newer work\n").unwrap();
        let e = restore_backup(&g, &b).unwrap_err();
        assert!(e.contains("f.txt has changed since"), "{e}");
        assert_eq!(std::fs::read_to_string(dir.join("f.txt")).unwrap(), "newer work\n");
        assert!(!dir.join("new.txt").exists(), "all or nothing");
        // With the newer work out of the way it goes through.
        std::fs::write(dir.join("f.txt"), "a\n").unwrap();
        restore_backup(&g, &b).unwrap();
        assert_eq!(std::fs::read_to_string(dir.join("f.txt")).unwrap(), "discarded\n");
        assert_eq!(std::fs::read_to_string(dir.join("new.txt")).unwrap(), "discarded too\n");
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Discarding a deletion brings the file back; its undo deletes it again.
    #[test]
    fn undo_of_a_discarded_deletion() {
        let (dir, g) = repo("deletion");
        std::fs::write(dir.join("f.txt"), "a\n").unwrap();
        stage(&g, &["f.txt"]).unwrap();
        commit(&g, "first", &CommitOptions::default()).unwrap();
        std::fs::remove_file(dir.join("f.txt")).unwrap();
        let b = discard(&g, &load(&g).unwrap().entries).unwrap();
        assert!(dir.join("f.txt").exists());
        restore_backup(&g, &b).unwrap();
        assert!(!dir.join("f.txt").exists());
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Part of an untracked file can be staged.
    #[test]
    fn partial_staging_of_an_untracked_file() {
        let (dir, g) = repo("untracked-lines");
        std::fs::write(dir.join("a.txt"), "a\n").unwrap();
        stage(&g, &["a.txt"]).unwrap();
        commit(&g, "first", &CommitOptions::default()).unwrap();
        std::fs::write(dir.join("n.txt"), "one\ntwo\n").unwrap();
        let e = load(&g).unwrap().entries.into_iter().find(|e| &*e.path == "n.txt").unwrap();
        toggle_parts(&g, &e, Side::Unstaged, &part(&g, &e, Side::Unstaged, 0, Some(&[1]))).unwrap();
        assert_eq!(String::from_utf8(g.output(&["show", ":n.txt"]).unwrap()).unwrap(), "two\n");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn unstage_before_the_first_commit() {
        let (dir, g) = repo("initial");
        std::fs::write(dir.join("a.txt"), "a\n").unwrap();
        stage(&g, &["a.txt"]).unwrap();
        assert!(load(&g).unwrap().entries[0].in_staged());
        unstage(&g, &["a.txt"]).unwrap();
        let e = &load(&g).unwrap().entries[0];
        assert!(e.untracked() && !e.in_staged());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_failing_hook_reports_its_message() {
        let (dir, g) = repo("hook");
        std::fs::write(dir.join("a.txt"), "a\n").unwrap();
        stage(&g, &["a.txt"]).unwrap();
        let hooks = dir.join(".git").join("hooks");
        std::fs::create_dir_all(&hooks).unwrap();
        std::fs::write(hooks.join("pre-commit"), "#!/bin/sh\necho 'lint failed: a.txt' >&2\nexit 1\n").unwrap();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(hooks.join("pre-commit"), std::fs::Permissions::from_mode(0o755)).unwrap();
        }
        let e = commit(&g, "x", &CommitOptions::default()).unwrap_err();
        assert!(e.contains("lint failed"), "{e}");
        // Skipping hooks commits.
        commit(&g, "x", &CommitOptions { no_verify: true, ..Default::default() }).unwrap();
        let _ = std::fs::remove_dir_all(&dir);
    }
}
