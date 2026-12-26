//! Tags: lightweight, annotated and signed ones (FF-36), and what a tag
//! says about itself.

use crate::git::{Git, GitError};
use crate::refops::{OpError, check_tag_name, run, why};

type R = Result<String, OpError>;

/// Creates tag `name` at `at`. With a message it is an annotated tag, with
/// `sign` also a signed one (GPG, SSH or X.509, as the user's Git is set
/// up); without a message it is only a name.
pub fn create(git: &Git, name: &str, at: &str, message: &str, sign: bool) -> R {
    let (name, message) = (name.trim(), message.trim());
    check_tag_name(git, name).map_err(OpError::Failed)?;
    if run(git, &["rev-parse", "--verify", "--quiet", &format!("refs/tags/{name}")]).is_ok() {
        return Err(OpError::Failed(format!("a tag named {name} already exists")));
    }
    let short = run(git, &["rev-parse", "--short", &format!("{at}^{{}}")]).unwrap_or_else(|_| at.to_string());
    if message.is_empty() {
        if sign {
            return Err(OpError::Failed("a signed tag needs a message".into()));
        }
        // Said out loud: `tag.gpgSign` would ask for a message in an editor.
        run(git, &["tag", "--no-sign", name, at])?;
        return Ok(format!("Tagged {short} as {name}"));
    }
    // Lines that start with # belong to the message.
    let mut args = vec!["tag", "--cleanup=whitespace", "-F", "-"];
    args.extend(if sign { &["-s"][..] } else { &["-a", "--no-sign"][..] });
    args.extend([name, at]);
    let made = git.run_with(&args, Some(message.as_bytes()), &[], 1 << 16);
    match made {
        Ok(_) if sign => Ok(format!("Tagged {short} as {name}, signed")),
        Ok(_) => Ok(format!("Tagged {short} as {name}")),
        Err(GitError::Failed { stderr, .. }) if sign => Err(OpError::Failed(sign_error(&stderr))),
        Err(e) => Err(why(e)),
    }
}

/// Why signing failed: the signing program's own words, not Git's
/// "gpg failed to sign the data".
fn sign_error(stderr: &str) -> String {
    let lines: Vec<&str> = stderr.lines().map(str::trim).filter(|l| !l.is_empty()).collect();
    let general = |l: &&&str| {
        ["failed to sign the data", "unable to sign the tag", "message has been left"].iter().any(|g| l.contains(g))
            || l.starts_with("[GNUPG:]")
    };
    let why = lines
        .iter()
        .find(|l| l.contains("signing failed"))
        .or(lines.iter().rfind(|l| !general(l)))
        .map(|l| ["gpg: ", "error: ", "fatal: ", "signing failed: "].iter().fold(*l, |l, p| l.trim_start_matches(p)))
        .unwrap_or("the signing program gave no reason");
    format!("Git could not sign the tag: {why}")
}

/// Whether the user's Git signs tags by default (`tag.gpgSign`).
pub fn signs_by_default(git: &Git) -> bool {
    run(git, &["config", "--get", "--type=bool", "tag.gpgSign"]).is_ok_and(|v| v == "true")
}

/// What an annotated tag says about itself.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Info {
    pub tagger: String,
    pub email: String,
    /// Unix seconds.
    pub time: i64,
    pub message: String,
    pub signature: Signature,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Signature {
    None,
    /// Git checked it: whose it is.
    Good(String),
    /// Git could not check it, or it is wrong, and why.
    Unproven(String),
}

/// Reads tag `name` and checks its signature. `None` for a lightweight tag.
pub fn info(git: &Git, name: &str) -> Result<Option<Info>, String> {
    let full = format!("refs/tags/{name}");
    let format = "--format=%(refname)%1f%(objecttype)%1f%(taggername)%1f%(taggeremail:trim)%1f%(taggerdate:unix)%1f%(contents:subject)%1f%(contents:body)%1f%(if)%(contents:signature)%(then)signed%(end)%1e";
    let out = git.run_with(&["for-each-ref", format, &full], None, &[], 1 << 20).map_err(|e| why(e).to_string())?;
    let out = String::from_utf8_lossy(&out).into_owned();
    // `v1` also matches `v1/x`.
    let mut found = out.split('\x1e').map(|t| t.trim_start().split('\x1f').collect::<Vec<_>>());
    let Some(f) = found.find(|f| f.len() == 8 && f[0] == full) else {
        return Err(format!("There is no tag {name} (any more)"));
    };
    if f[1] != "tag" {
        return Ok(None);
    }
    let message = format!("{}\n\n{}", f[5].trim(), f[6].trim()).trim().to_string();
    Ok(Some(Info {
        tagger: f[2].to_string(),
        email: f[3].to_string(),
        time: f[4].parse().unwrap_or(0),
        message,
        signature: if f[7].trim() == "signed" { verify(git, name) } else { Signature::None },
    }))
}

fn verify(git: &Git, name: &str) -> Signature {
    let checked = git.command(&["verify-tag", name]).output();
    let Ok(out) = checked else { return Signature::Unproven("Git could not be started".into()) };
    let text = String::from_utf8_lossy(&out.stderr).into_owned();
    let line = |what: &str| text.lines().map(str::trim).find(|l| l.contains(what)).map(str::to_string);
    if out.status.success() {
        // `Good "git" signature for me@x with …`, `gpg: Good signature from "Me <me@x>"`.
        return Signature::Good(line("Good ").unwrap_or_default().trim_start_matches("gpg: ").to_string());
    }
    let why = ["No public key", "BAD signature", "allowedSignersFile", "No principal"].iter().find_map(|w| line(w));
    let why = why.or_else(|| text.lines().map(str::trim).rfind(|l| !l.is_empty()).map(str::to_string));
    let why = why.unwrap_or_else(|| "no reason given".into());
    Signature::Unproven(why.trim_start_matches("gpg: ").trim_start_matches("error: ").to_string())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    fn repo(name: &str) -> (PathBuf, Git) {
        let dir = std::env::temp_dir().join(format!("ffwd-tags-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let g = Git { root: dir.clone() };
        for a in [
            &["init", "-q", "-b", "main"][..],
            &["config", "user.name", "ffwd test"],
            &["config", "user.email", "test@example.invalid"],
            &["config", "commit.gpgsign", "false"],
            &["config", "tag.gpgsign", "false"],
            &["commit", "-q", "--allow-empty", "-m", "first"],
        ] {
            g.output(a).unwrap();
        }
        (dir, g)
    }

    fn kind(g: &Git, tag: &str) -> String {
        run(g, &["cat-file", "-t", &format!("refs/tags/{tag}")]).unwrap()
    }

    #[test]
    fn lightweight_and_annotated() {
        let (dir, g) = repo("kinds");
        create(&g, "v1", "HEAD", " ", false).unwrap();
        assert_eq!((kind(&g, "v1").as_str(), info(&g, "v1").unwrap()), ("commit", None));
        let text = "First release\n\n#42 is fixed\n# Notes\n- one\n- two";
        create(&g, "v1/rc", "HEAD", text, false).unwrap_err();
        create(&g, "v2", "HEAD", text, false).unwrap();
        create(&g, "v2.1", "HEAD", "other", false).unwrap();
        let i = info(&g, "v2").unwrap().unwrap();
        assert_eq!((i.message.as_str(), i.signature), (text, Signature::None), "every line is kept");
        assert_eq!((i.tagger.as_str(), i.email.as_str(), i.time > 0), ("ffwd test", "test@example.invalid", true));
        assert_eq!(kind(&g, "v2"), "tag");
        assert!(create(&g, "v2", "HEAD", "", false).unwrap_err().to_string().contains("already exists"));
        assert!(info(&g, "nope").is_err());
        let refs = crate::refs::load(&g).unwrap();
        let annotated = |n: &str| refs.refs.iter().find(|r| &*r.name == n).unwrap().annotated;
        assert!(!annotated("v1") && annotated("v2"));
        // Deleting names the way back, with the message.
        let m = crate::refops::delete_tag(&g, "v2").unwrap();
        let back = m.split_once("git tag ").unwrap().1.split(' ').collect::<Vec<_>>();
        g.output(&[&["tag"], &back[..]].concat()).unwrap();
        assert_eq!(info(&g, "v2").unwrap().unwrap().message, text);
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// `tag.gpgSign` must not make Git wait for an editor nobody sees, nor
    /// sign what was not to be signed.
    #[test]
    fn signing_by_default_does_not_hang() {
        let (dir, g) = repo("default");
        assert!(!signs_by_default(&g));
        g.output(&["config", "tag.gpgSign", "yes"]).unwrap();
        g.output(&["config", "core.editor", "exit 7 #"]).unwrap();
        assert!(signs_by_default(&g));
        create(&g, "v1", "HEAD", "", false).unwrap();
        create(&g, "v2", "HEAD", "text", false).unwrap();
        assert_eq!(info(&g, "v2").unwrap().unwrap().signature, Signature::None);
        // No command that ffwd starts opens an editor.
        let e = g.run_with(&["tag", "-a", "v3"], None, &[], 1 << 16).unwrap_err().to_string();
        assert!(e.contains("no tag message"), "{e}");
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Signs with a key made for this test, and checks it.
    #[test]
    fn signed_with_ssh() {
        let (dir, g) = repo("signed");
        let key = dir.join("signing-test");
        let made = std::process::Command::new("ssh-keygen")
            .args(["-q", "-t", "ed25519", "-N", "", "-C", "ffwd test", "-f"])
            .arg(&key)
            .status();
        if !made.is_ok_and(|s| s.success()) {
            eprintln!("skipped: no ssh-keygen");
            return;
        }
        let public = key.with_extension("pub").to_string_lossy().replace('\\', "/");
        g.output(&["config", "gpg.format", "ssh"]).unwrap();
        g.output(&["config", "user.signingkey", &public]).unwrap();
        assert!(create(&g, "v1", "HEAD", "", true).unwrap_err().to_string().contains("needs a message"));
        let m = create(&g, "v1", "HEAD", "Signed release\n\nWith a body.", true).unwrap();
        assert!(m.ends_with("as v1, signed"), "{m}");
        let i = info(&g, "v1").unwrap().unwrap();
        assert_eq!(i.message, "Signed release\n\nWith a body.", "without the signature");
        assert!(
            matches!(&i.signature, Signature::Unproven(w) if w.contains("allowedSignersFile")),
            "{:?}",
            i.signature
        );
        let text = std::fs::read_to_string(key.with_extension("pub")).unwrap();
        let mut words = text.split(' ');
        let line = format!("test@example.invalid {} {}\n", words.next().unwrap(), words.next().unwrap());
        std::fs::write(dir.join("signers"), line).unwrap();
        let signers = dir.join("signers").to_string_lossy().replace('\\', "/");
        g.output(&["config", "gpg.ssh.allowedSignersFile", &signers]).unwrap();
        let good = info(&g, "v1").unwrap().unwrap().signature;
        assert!(matches!(&good, Signature::Good(w) if w.contains("test@example.invalid")), "{good:?}");
        // A key that is not there: Git's reason, and no tag.
        g.output(&["config", "user.signingkey", "/nowhere/key.pub"]).unwrap();
        let e = create(&g, "v2", "HEAD", "text", true).unwrap_err().to_string();
        assert!(e.starts_with("Git could not sign the tag: ") && !e.ends_with(": "), "{e}");
        assert!(info(&g, "v2").is_err());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn says_why_signing_failed() {
        let gpg = "error: gpg failed to sign the data:\ngpg: skipped \"me\": No secret key\n[GNUPG:] FAILURE sign 17\ngpg: signing failed: No secret key\n\nerror: unable to sign the tag\nThe tag message has been left in .git/TAG_EDITMSG";
        assert_eq!(sign_error(gpg), "Git could not sign the tag: No secret key");
        let ssh = "error: user.signingkey needs to be configured for ssh signing\nerror: unable to sign the tag\nThe tag message has been left in .git/TAG_EDITMSG";
        assert_eq!(
            sign_error(ssh),
            "Git could not sign the tag: user.signingkey needs to be configured for ssh signing"
        );
    }
}
