use std::ffi::OsStr;
use std::fmt;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};

#[derive(Debug)]
pub enum GitError {
    Spawn(std::io::Error),
    Failed { args: String, code: Option<i32>, stderr: String },
    NotARepository(PathBuf),
}

impl fmt::Display for GitError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            GitError::Spawn(e) => write!(f, "could not start git: {e}"),
            GitError::Failed { args, code, stderr } => {
                write!(f, "git {args} failed ({}): {}", code.map_or("signal".into(), |c| c.to_string()), stderr.trim())
            }
            GitError::NotARepository(p) => write!(f, "{} is not a Git repository", p.display()),
        }
    }
}

impl std::error::Error for GitError {}

static PROGRAM: std::sync::OnceLock<String> = std::sync::OnceLock::new();

/// Chooses the git binary (setting `git.path` or `FFWD_GIT`), once, at
/// start. Without it ffwd runs `git` from `PATH`.
pub fn set_program(path: &str) {
    let p = path.trim();
    if !p.is_empty() {
        let _ = PROGRAM.set(p.to_string());
    }
}

/// The git binary ffwd runs.
pub fn program() -> &'static str {
    PROGRAM.get().map_or("git", String::as_str)
}

/// Put before the subcommand by the few commands that use Git's patterns
/// (`:(glob)…`, `:(exclude)…`) on purpose.
pub const PATTERNS: &str = "--glob-pathspecs";

/// Commands that read what follows `--` as patterns by default.
const BY_FILE: [&str; 12] = [
    "add",
    "checkout",
    "diff",
    "diff-tree",
    "difftool",
    "format-patch",
    "log",
    "mergetool",
    "reset",
    "restore",
    "rm",
    "stash",
];

/// Do these arguments name files? Then `[id].tsx` must not mean `i.tsx`
/// (FF-75). Only such commands say so: hooks and tools inherit the setting,
/// and a commit hook may well run `git diff -- '*.rs'`.
fn names_files(args: &[&str]) -> bool {
    let options = args.iter().position(|a| *a == "--").map(|n| &args[..n]);
    let listed = args.iter().any(|a| a.starts_with("--pathspec-from-file"));
    let Some(options) = options.or(listed.then_some(args)) else { return false };
    options.iter().any(|a| BY_FILE.contains(a)) && !options.contains(&PATTERNS)
}

/// Windows allows 32,767 characters for a whole command line.
const NAMES_PER_COMMAND: usize = 24_000;

/// Splits file names into parts that each fit one command line.
pub fn by_command_line<'a, 'b>(names: &'b [&'a str]) -> Vec<&'b [&'a str]> {
    let mut parts = Vec::new();
    let (mut from, mut len) = (0, 0);
    for (i, n) in names.iter().enumerate() {
        // Quotes and the space between two names.
        let l = n.len() + 3;
        if len + l > NAMES_PER_COMMAND && i > from {
            parts.push(&names[from..i]);
            (from, len) = (i, 0);
        }
        len += l;
    }
    if from < names.len() {
        parts.push(&names[from..]);
    }
    parts
}

/// A repository handle that runs `git` with a fixed working tree.
#[derive(Clone, Debug)]
pub struct Git {
    pub root: PathBuf,
}

impl Git {
    /// Resolves the top level of the repository that contains `path`.
    pub fn discover(path: &Path) -> Result<Git, GitError> {
        let probe = Git { root: path.to_path_buf() };
        let out = probe.output(&["rev-parse", "--show-toplevel"]).map_err(|_| GitError::NotARepository(path.into()))?;
        let top = String::from_utf8_lossy(&out).trim().to_string();
        if top.is_empty() {
            return Err(GitError::NotARepository(path.into()));
        }
        Ok(Git { root: PathBuf::from(top) })
    }

    /// Starts git so that [`Killable::kill`] ends it together with every
    /// helper it starts (ssh, `git-remote-*`), even orphaned ones.
    pub fn spawn_killable(&self, args: &[&str]) -> Result<(Child, Killable), GitError> {
        let mut cmd = self.command(args);
        cmd.stdout(Stdio::piped()).stderr(Stdio::piped());
        #[cfg(unix)]
        {
            use std::os::unix::process::CommandExt;
            cmd.process_group(0);
        }
        let child = cmd.spawn().map_err(GitError::Spawn)?;
        let k = Killable::new(&child);
        Ok((child, k))
    }

    /// Ends the process `pid` that ffwd started, with its children on
    /// Windows (git starts helpers such as `git-remote-https`).
    pub fn kill_tree(pid: u32) {
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            const CREATE_NO_WINDOW: u32 = 0x0800_0000;
            let _ = Command::new("taskkill")
                .args(["/PID", &pid.to_string(), "/T", "/F"])
                .stdin(Stdio::null())
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .creation_flags(CREATE_NO_WINDOW)
                .status();
        }
        #[cfg(not(windows))]
        {
            let _ = Command::new("kill")
                .args(["-TERM", &pid.to_string()])
                .stdin(Stdio::null())
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .status();
        }
    }

    pub fn command(&self, args: &[&str]) -> Command {
        let mut cmd = Command::new(program());
        // Stable, machine-readable output whatever the user's config says.
        cmd.args(["-c", "color.ui=false", "-c", "core.quotepath=false", "-c", "log.showSignature=false"]);
        cmd.args(args).current_dir(&self.root).stdin(Stdio::null());
        cmd.env("GIT_TERMINAL_PROMPT", "0").env("GIT_OPTIONAL_LOCKS", "0").env("LC_ALL", "C");
        // Nobody would see an editor, and Git would wait for it forever.
        cmd.env("GIT_EDITOR", "true").env("GIT_SEQUENCE_EDITOR", "true");
        if names_files(args) {
            cmd.env("GIT_LITERAL_PATHSPECS", "1");
        }
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            // A GUI process must not flash a console window per git call.
            const CREATE_NO_WINDOW: u32 = 0x0800_0000;
            cmd.creation_flags(CREATE_NO_WINDOW);
        }
        cmd
    }

    pub fn spawn(&self, args: &[&str]) -> Result<Child, GitError> {
        self.command(args).stdout(Stdio::piped()).stderr(Stdio::piped()).spawn().map_err(GitError::Spawn)
    }

    /// Runs git to completion and returns stdout. Output above `limit` bytes
    /// is cut, so a pathological repository cannot exhaust memory.
    pub fn output_limited(&self, args: &[&str], limit: usize) -> Result<Vec<u8>, GitError> {
        let t = std::time::Instant::now();
        let mut child = self.spawn(args)?;
        // stderr drains on its own thread so a chatty git can never block on
        // a full pipe while we read stdout.
        let err_reader = child.stderr.take().map(|se| {
            std::thread::spawn(move || {
                let mut err = Vec::new();
                let _ = se.take(64 * 1024).read_to_end(&mut err);
                err
            })
        });
        let mut out = Vec::new();
        if let Some(so) = child.stdout.take() {
            let _ = so.take(limit as u64).read_to_end(&mut out);
        }
        let err = err_reader.and_then(|t| t.join().ok()).unwrap_or_default();
        // Dropping stdout early may make git exit on SIGPIPE; that is fine
        // once we have read as much as we accept.
        let status = child.wait().map_err(GitError::Spawn)?;
        note(args, status.code(), &err, t);
        if !status.success() && out.len() < limit {
            return Err(GitError::Failed {
                args: args.join(" "),
                code: status.code(),
                stderr: String::from_utf8_lossy(&err).into_owned(),
            });
        }
        Ok(out)
    }

    /// Runs git with `input` on standard input; exit codes in `ok` count
    /// as success (`git diff --no-index` exits 1 when files differ).
    /// Returns stdout, capped at `limit` bytes.
    pub fn run_with(&self, args: &[&str], input: Option<&[u8]>, ok: &[i32], limit: usize) -> Result<Vec<u8>, GitError> {
        self.run_env(args, &[], input, ok, limit)
    }

    /// `run_with`, with more environment variables.
    pub fn run_env(
        &self,
        args: &[&str],
        env: &[(&str, &OsStr)],
        input: Option<&[u8]>,
        ok: &[i32],
        limit: usize,
    ) -> Result<Vec<u8>, GitError> {
        let t = std::time::Instant::now();
        let mut cmd = self.command(args);
        cmd.envs(env.iter().copied());
        cmd.stdout(Stdio::piped()).stderr(Stdio::piped());
        if input.is_some() {
            cmd.stdin(Stdio::piped());
        }
        let mut child = cmd.spawn().map_err(GitError::Spawn)?;
        let writer = match (child.stdin.take(), input) {
            (Some(mut si), Some(data)) => {
                let data = data.to_vec();
                Some(std::thread::spawn(move || {
                    use std::io::Write;
                    let _ = si.write_all(&data);
                }))
            }
            _ => None,
        };
        // With a progress hook on this thread, stderr's progress lines
        // ("Updating files:  45% (…)\r") go to it as they arrive (FF-48).
        let hook = PROGRESS.with(|p| p.borrow().clone());
        let err_reader = child.stderr.take().map(|se| {
            std::thread::spawn(move || match hook {
                Some(h) => read_progress(se, &*h),
                None => {
                    let mut err = Vec::new();
                    let _ = se.take(64 * 1024).read_to_end(&mut err);
                    err
                }
            })
        });
        let mut out = Vec::new();
        if let Some(so) = child.stdout.take() {
            let mut so = so;
            let _ = (&mut so).take(limit as u64).read_to_end(&mut out);
            let _ = std::io::copy(&mut so, &mut std::io::sink());
        }
        if let Some(w) = writer {
            let _ = w.join();
        }
        let err = err_reader.and_then(|t| t.join().ok()).unwrap_or_default();
        let status = child.wait().map_err(GitError::Spawn)?;
        let code = status.code();
        note(args, code, &err, t);
        if status.success() || code.is_some_and(|c| ok.contains(&c)) {
            return Ok(out);
        }
        Err(GitError::Failed { args: args.join(" "), code, stderr: String::from_utf8_lossy(&err).into_owned() })
    }

    pub fn output(&self, args: &[&str]) -> Result<Vec<u8>, GitError> {
        self.output_limited(args, 256 * 1024 * 1024)
    }
}

/// One git command an operation ran, for the activity log.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Ran {
    /// The arguments after `git` (without ffwd's fixed `-c` options).
    pub args: String,
    pub code: Option<i32>,
    /// What git wrote to stderr, capped.
    pub stderr: String,
    pub ms: u32,
}

thread_local! {
    static RECORD: std::cell::RefCell<Option<Vec<Ran>>> = const { std::cell::RefCell::new(None) };
    static PROGRESS: std::cell::RefCell<Option<ProgressHook>> = const { std::cell::RefCell::new(None) };
}

/// Receives git's progress lines (called from a reader thread).
pub type ProgressHook = std::sync::Arc<dyn Fn(String) + Send + Sync>;

/// Runs `f` with `hook` receiving the progress lines of every git command
/// it runs on this thread, at most one every 150 ms (FF-48).
pub fn with_progress<T>(hook: ProgressHook, f: impl FnOnce() -> T) -> T {
    let outer = PROGRESS.with(|p| p.replace(Some(hook)));
    let out = f();
    PROGRESS.with(|p| p.replace(outer));
    out
}

/// Reads stderr to the end (keeping 64 KiB), passing each progress line
/// (ended by `\r` or `\n`) to `hook`, throttled.
fn read_progress(mut se: impl Read, hook: &(dyn Fn(String) + Send + Sync)) -> Vec<u8> {
    let mut err = Vec::new();
    let mut line = Vec::new();
    let mut last: Option<std::time::Instant> = None;
    let mut buf = [0u8; 4096];
    while let Ok(n) = se.read(&mut buf) {
        if n == 0 {
            break;
        }
        for &b in &buf[..n] {
            if err.len() < 64 * 1024 {
                err.push(b);
            }
            if b == b'\r' || b == b'\n' {
                let due = last.is_none_or(|t| t.elapsed().as_millis() >= 150);
                if !line.is_empty() && due {
                    hook(String::from_utf8_lossy(&line).trim().to_string());
                    last = Some(std::time::Instant::now());
                }
                line.clear();
            } else if line.len() < 512 {
                line.push(b);
            }
        }
    }
    err
}

/// At most this many commands and this much stderr per command are kept.
const MAX_RAN: usize = 200;
const MAX_RAN_STDERR: usize = 16 * 1024;

/// Runs `f` and returns the git commands it ran on this thread (an
/// operation's worker), for the activity log. Nests: an inner recording
/// does not hide commands from the outer one's caller.
pub fn recording<T>(f: impl FnOnce() -> T) -> (T, Vec<Ran>) {
    let outer = RECORD.with(|r| r.replace(Some(Vec::new())));
    let out = f();
    let ran = RECORD.with(|r| r.replace(outer)).unwrap_or_default();
    if !ran.is_empty() {
        RECORD.with(|r| {
            if let Some(v) = r.borrow_mut().as_mut() {
                v.extend(ran.iter().cloned());
                v.truncate(MAX_RAN);
            }
        });
    }
    (out, ran)
}

/// Records a finished command when this thread is recording.
pub fn note(args: &[&str], code: Option<i32>, stderr: &[u8], t: std::time::Instant) {
    RECORD.with(|r| {
        if let Some(v) = r.borrow_mut().as_mut()
            && v.len() < MAX_RAN
        {
            let e = &stderr[..stderr.len().min(MAX_RAN_STDERR)];
            v.push(Ran {
                args: args.join(" "),
                code,
                stderr: String::from_utf8_lossy(e).into_owned(),
                ms: t.elapsed().as_millis().min(u32::MAX as u128) as u32,
            });
        }
    });
}

/// Lossy UTF-8 into a boxed str: repository text is never trusted to be valid.
pub fn text(b: &[u8]) -> Box<str> {
    String::from_utf8_lossy(b).into()
}

/// Ends a git process ffwd started with everything it started: a job
/// object on Windows, the process group elsewhere.
pub struct Killable {
    pid: u32,
    /// The job handle (0 when none could be made; then a tree kill).
    #[cfg(windows)]
    job: isize,
}

impl Killable {
    fn new(child: &Child) -> Killable {
        #[cfg(windows)]
        {
            use std::os::windows::io::AsRawHandle;
            use windows_sys::Win32::Foundation::CloseHandle;
            use windows_sys::Win32::System::JobObjects::{AssignProcessToJobObject, CreateJobObjectW};
            // SAFETY: plain Win32 calls on a handle we own and the child's
            // live process handle; failures fall back to a tree kill.
            let job = unsafe {
                let job = CreateJobObjectW(std::ptr::null(), std::ptr::null());
                if !job.is_null() && AssignProcessToJobObject(job, child.as_raw_handle()) == 0 {
                    CloseHandle(job);
                    std::ptr::null_mut()
                } else {
                    job
                }
            };
            Killable { pid: child.id(), job: job as isize }
        }
        #[cfg(not(windows))]
        Killable { pid: child.id() }
    }

    pub fn kill(&self) {
        #[cfg(windows)]
        {
            if self.job != 0 {
                // SAFETY: the handle is ours and still open (closed on drop).
                unsafe {
                    windows_sys::Win32::System::JobObjects::TerminateJobObject(self.job as _, 1);
                }
                return;
            }
            Git::kill_tree(self.pid);
        }
        #[cfg(not(windows))]
        {
            // The whole process group (git was started as its leader).
            let _ = Command::new("kill")
                .args(["-TERM", "--", &format!("-{}", self.pid)])
                .stdin(Stdio::null())
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .status();
        }
    }
}

#[cfg(windows)]
impl Drop for Killable {
    fn drop(&mut self) {
        if self.job != 0 {
            // SAFETY: closing our own handle once; the processes keep running
            // (no kill-on-close), only an explicit kill ends them.
            unsafe {
                windows_sys::Win32::Foundation::CloseHandle(self.job as _);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn progress_lines_reach_the_hook_throttled() {
        let got = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
        let g2 = got.clone();
        let hook = move |l: String| g2.lock().unwrap().push(l);
        let input = b"Updating files:  50% (1/2)\rUpdating files: 100% (2/2), done.\nerror: x\n";
        let err = read_progress(&input[..], &hook);
        assert_eq!(err, input, "stderr is kept whole");
        assert_eq!(*got.lock().unwrap(), ["Updating files:  50% (1/2)"], "then throttled for 150 ms");
        // A real command: its stderr lines reach the hook set on this thread.
        let dir = std::env::temp_dir().join(format!("ffwd-git-progress-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let g = Git { root: dir.clone() };
        g.output(&["init", "-q", "-b", "main"]).unwrap();
        let got = std::sync::Arc::new(std::sync::Mutex::new(Vec::<String>::new()));
        let g3 = got.clone();
        let hook: ProgressHook = std::sync::Arc::new(move |l| g3.lock().unwrap().push(l));
        let _ = with_progress(hook, || g.run_with(&["switch", "-c", "other"], None, &[], 1024));
        assert!(got.lock().unwrap().iter().any(|l| l.contains("other")), "{:?}", got.lock().unwrap());
        assert!(PROGRESS.with(|p| p.borrow().is_none()), "the hook ends with the call");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn recording_collects_the_commands_of_this_thread() {
        let g = Git { root: std::env::temp_dir() };
        let ((), ran) = recording(|| {
            let _ = g.output(&["--version"]);
            let _ = g.run_with(&["rev-parse", "--verify", "--quiet", "no-such-ref-ffwd"], None, &[], 1024);
        });
        assert_eq!(ran.len(), 2);
        assert_eq!(ran[0].args, "--version");
        assert_eq!(ran[0].code, Some(0));
        assert_ne!(ran[1].code, Some(0));
        // Not recording: nothing is kept.
        let _ = g.output(&["--version"]);
        let ((), again) = recording(|| {});
        assert!(again.is_empty());
    }
}
