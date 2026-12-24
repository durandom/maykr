//! The ArenaExec facade over ssh.
//!
//! One call is one `ssh`. Nobody is there to answer a question, so none is
//! asked: batch mode, a host key that is known already or no connection, a
//! limit for the connecting and one for the whole call.
//!
//! # What stands on the command line
//!
//! A command line can be read by every user of a host. So what `ssh` is
//! given there is the same text for every call, but for one number: a
//! small script that reads the call from its standard input. The program,
//! its arguments and its variables come first on that input, quoted for
//! the shell, `$1` bytes of them; what follows is the command's own
//! standard input. The arguments of the command itself are arguments
//! there, as they are here: a secret belongs in none of them. A variable
//! is set by the shell and never stands in a command line.
//!
//! # What an answer is
//!
//! `ssh` ends with 255 for a failure of its own, and with the command's
//! exit code otherwise, which may be 255 too. And a login shell may print
//! whatever it likes before the command. So the script marks where the
//! output of the command begins and, with the exit code, where it ends,
//! with a word no other call has. Without the first mark the command never
//! started; without the second one nobody knows how far it got. Both are
//! `Unreachable`, and nothing else is.
//!
//! The options are those of vega 1.0
//! (`plugins/secrets/src/git_credential.rs`, `ssh`), and two more: no
//! `RemoteCommand` of a configuration file, and no banner in the output.

use std::ffi::OsString;
use std::io::{Read, Write};
use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicU64, Ordering};
use std::thread;
use std::time::{Duration, Instant};

use thiserror::Error;
use vega_core::{ArenaExec, ArenaName, Call, ExecError, Ran};

/// Where `ssh` is unless the daemon's configuration says otherwise.
pub const DEFAULT_PROGRAM: &str = "/usr/bin/ssh";

/// How long a connection may take to come about, in seconds.
pub const CONNECT_TIMEOUT: u32 = 10;

/// How long one call may take unless told otherwise.
pub const DEFAULT_PATIENCE: Duration = Duration::from_secs(120);

/// What runs on the Arena. It is read by the login shell of its user,
/// whichever that is, so it is one line without a single quote or a
/// backslash inside the quoted part. `dd` reads byte by byte: not one
/// byte of the command's own input is lost.
const FAR_SCRIPT: &str = concat!(
    r#"exec env -i HOME="$HOME" PATH=/usr/bin:/bin /bin/sh -c 'head=$(dd bs=1 count="$1" 2>/dev/null); "#,
    r##"case $head in *"#vega2-call") eval "$head";; "##,
    r#"*) echo "the call did not arrive whole" >&2; exit 97;; esac' sh"#
);

/// The last word of a call, so that half a call is never run.
const END: &str = "#vega2-call";

/// Why an Arena cannot be reached this way as it is configured.
#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum TargetError {
    /// The word could be taken for an option or for more than a name.
    #[error(
        "{word:?} is no {what} for ssh: letters, digits, dots, dashes and underscores, starting with a letter or a digit"
    )]
    BadWord { what: &'static str, word: String },

    #[error("the program {program:?} is not an absolute path")]
    NotAbsolute { program: PathBuf },
}

/// Runs commands on one Arena that is another host.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SshExec {
    arena: ArenaName,
    user: Option<String>,
    host: String,
    program: PathBuf,
    env: Vec<(OsString, OsString)>,
    patience: Duration,
}

/// The rule of the mux's adapter for the same two words.
fn check_word(what: &'static str, word: &str) -> Result<(), TargetError> {
    let allowed = |c: char| c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '_');
    let plain = word.starts_with(|c: char| c.is_ascii_alphanumeric());
    if plain && word.chars().all(allowed) {
        return Ok(());
    }
    let word = word.to_owned();
    Err(TargetError::BadWord { what, word })
}

/// A word as a POSIX shell reads it back unchanged.
fn quoted(word: &str) -> String {
    format!("'{}'", word.replace('\'', r"'\''"))
}

fn is_name(name: &str) -> bool {
    let first = name.starts_with(|c: char| c.is_ascii_alphabetic() || c == '_');
    first && name.chars().all(|c| c.is_ascii_alphanumeric() || c == '_')
}

/// The call as the script on the Arena reads it.
fn head(call: &Call, mark: &str) -> Result<String, String> {
    let words = std::iter::once(&call.program).chain(&call.args);
    if words
        .chain(call.env.values())
        .any(|word| word.contains('\0'))
    {
        return Err("a word of the command holds a zero byte".to_owned());
    }
    if let Some(name) = call.env.keys().find(|name| !is_name(name)) {
        return Err(format!("{name:?} is no name of a variable"));
    }
    let mut head =
        format!("cd \"$HOME\" || exit 97\nprintf '%s\\n' {mark}\nprintf '%s\\n' {mark} >&2\n(\n");
    for (name, value) in &call.env {
        head.push_str(&format!("export {name}={}\n", quoted(value)));
    }
    // Without `exec`: for a program that is not there, the shell of a Mac
    // then says 126 in place of 127.
    let words = std::iter::once(&call.program).chain(&call.args);
    head.push_str(&words.map(|word| quoted(word)).collect::<Vec<_>>().join(" "));
    head.push_str(&format!(
        "\n)\nprintf '%s %s\\n' {mark} \"$?\"\nexit 0\n{END}"
    ));
    Ok(head)
}

/// What stands behind the first mark.
fn behind<'t>(text: &'t str, mark: &str) -> Option<&'t str> {
    let at = text.find(&format!("{mark}\n"))?;
    Some(&text[at + mark.len() + 1..])
}

/// The first line that says something.
fn first_line(text: &str) -> &str {
    let line = text.lines().map(str::trim).find(|line| !line.is_empty());
    line.unwrap_or("ssh said nothing")
}

/// Reads what one `ssh` left.
fn read_answer(mark: &str, stdout: &str, stderr: &str) -> Result<Ran, String> {
    let Some(output) = behind(stdout, mark) else {
        return Err(format!(
            "the command was not started: {}",
            first_line(stderr)
        ));
    };
    let complained = behind(stderr, mark).unwrap_or(stderr);
    let end = output.rfind(&format!("{mark} "));
    let code = end.and_then(|at| output[at + mark.len() + 1..].trim_end().parse().ok());
    let (Some(end), Some(code)) = (end, code) else {
        return Err(format!(
            "the connection ended before the command did, and how far it got is not known: {}",
            first_line(complained)
        ));
    };
    Ok(Ran {
        code: Some(code),
        stdout: output[..end].to_owned(),
        stderr: complained.to_owned(),
    })
}

fn read_all(mut from: impl Read + Send + 'static) -> thread::JoinHandle<String> {
    thread::spawn(move || {
        let mut bytes = Vec::new();
        let _ = from.read_to_end(&mut bytes);
        String::from_utf8_lossy(&bytes).into_owned()
    })
}

impl SshExec {
    /// Commands for `arena` run on `host` as `user`; without a user, `ssh`
    /// chooses. Nothing is connected here.
    pub fn new(arena: ArenaName, user: Option<&str>, host: &str) -> Result<Self, TargetError> {
        if let Some(user) = user {
            check_word("user", user)?;
        }
        check_word("host", host)?;
        Ok(Self {
            arena,
            user: user.map(str::to_owned),
            host: host.to_owned(),
            program: DEFAULT_PROGRAM.into(),
            env: Vec::new(),
            patience: DEFAULT_PATIENCE,
        })
    }

    /// The same, with this `ssh`.
    pub fn with_program(mut self, program: impl Into<PathBuf>) -> Result<Self, TargetError> {
        self.program = program.into();
        if !self.program.is_absolute() {
            let program = self.program;
            return Err(TargetError::NotAbsolute { program });
        }
        Ok(self)
    }

    /// One more variable for `ssh` itself, such as the socket of an agent
    /// that holds the key. It does not reach the Arena.
    #[must_use]
    pub fn env(mut self, name: impl Into<OsString>, value: impl Into<OsString>) -> Self {
        self.env.push((name.into(), value.into()));
        self
    }

    /// The same, with another limit for one call. A command that is given
    /// up on may run on there.
    #[must_use]
    pub fn with_patience(mut self, patience: Duration) -> Self {
        self.patience = patience;
        self
    }

    /// Everything that stands on the command line of `ssh`, for a call
    /// whose text has this many bytes.
    fn args(&self, bytes: usize) -> Vec<String> {
        let mut args = vec!["-T".to_owned()];
        for option in [
            "BatchMode=yes",
            "StrictHostKeyChecking=yes",
            &format!("ConnectTimeout={CONNECT_TIMEOUT}"),
            "ServerAliveInterval=5",
            "ServerAliveCountMax=3",
            "ClearAllForwardings=yes",
            "ForwardAgent=no",
            "PermitLocalCommand=no",
            "RemoteCommand=none",
            "ControlPath=none",
            "LogLevel=ERROR",
        ] {
            args.extend(["-o".to_owned(), option.to_owned()]);
        }
        if let Some(user) = &self.user {
            args.extend(["-l".to_owned(), user.clone()]);
        }
        args.extend(["--".to_owned(), self.host.clone()]);
        args.push(format!("{FAR_SCRIPT} {bytes}"));
        args
    }

    fn ask(&self, call: &Call) -> Result<Ran, String> {
        static NEXT: AtomicU64 = AtomicU64::new(0);
        let nth = NEXT.fetch_add(1, Ordering::Relaxed);
        let since = std::time::SystemTime::UNIX_EPOCH.elapsed();
        let since = since.map_or(0, |since| since.as_nanos());
        let mark = format!("vega2-{}-{nth}-{since}", std::process::id());
        let head = head(call, &mark)?;

        let program = self.program.display();
        let mut child = Command::new(&self.program)
            .args(self.args(head.len()))
            .env_clear()
            .env("PATH", "/usr/bin:/bin")
            .envs(self.env.iter().cloned())
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .map_err(|error| format!("{program} cannot be run: {error}"))?;
        // From a thread of its own: the text may be larger than a pipe
        // takes at once, and the command need not read it.
        if let Some(mut pipe) = child.stdin.take() {
            let text = call.stdin.clone().unwrap_or_default();
            thread::spawn(move || {
                let _ = pipe.write_all(head.as_bytes());
                let _ = pipe.write_all(text.as_bytes());
            });
        }
        let stdout = child.stdout.take().map(read_all);
        let stderr = child.stderr.take().map(read_all);
        let started = Instant::now();
        loop {
            match child.try_wait() {
                Ok(Some(_)) => break,
                Ok(None) if started.elapsed() < self.patience => {
                    thread::sleep(Duration::from_millis(2));
                }
                Ok(None) => {
                    let _ = child.kill();
                    let _ = child.wait();
                    return Err(format!(
                        "no answer within {:?}, and how far the command got is not known",
                        self.patience
                    ));
                }
                Err(error) => {
                    let _ = child.kill();
                    let _ = child.wait();
                    return Err(format!("{program} could not be waited for: {error}"));
                }
            }
        }
        let collect = |reader: Option<thread::JoinHandle<String>>| {
            let read = reader.and_then(|reader| reader.join().ok());
            read.unwrap_or_default()
        };
        read_answer(&mark, &collect(stdout), &collect(stderr))
    }
}

impl ArenaExec for SshExec {
    fn run(&self, arena: &ArenaName, call: &Call) -> Result<Ran, ExecError> {
        let unreachable = |reason: String| ExecError::Unreachable {
            arena: arena.clone(),
            reason,
        };
        if *arena != self.arena {
            return Err(unreachable(format!(
                "{} is the arena {}, and no other",
                self.host, self.arena
            )));
        }
        self.ask(call).map_err(unreachable)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn exec() -> SshExec {
        SshExec::new("triton".parse().unwrap(), Some("agent"), "triton").unwrap()
    }

    #[test]
    fn nobody_is_asked_anything_and_the_connecting_has_a_limit() {
        let args = exec().args(7);
        let has = |option: &str| args.windows(2).any(|two| two == ["-o", option]);
        for option in [
            "BatchMode=yes",
            "StrictHostKeyChecking=yes",
            "ConnectTimeout=10",
            "ServerAliveInterval=5",
            "ForwardAgent=no",
            "ClearAllForwardings=yes",
        ] {
            assert!(has(option), "{option}: {args:?}");
        }
        let at = args.iter().position(|arg| arg == "--").unwrap();
        assert_eq!(args[at - 2..at + 2], ["-l", "agent", "--", "triton"]);
        // One word follows the host, and it varies by the number alone.
        assert_eq!(args.len(), at + 3);
        assert_eq!(args[at + 2], format!("{FAR_SCRIPT} 7"));
        // Without a user, ssh chooses.
        let plain = SshExec::new("triton".parse().unwrap(), None, "triton").unwrap();
        assert!(!plain.args(7).contains(&"-l".to_owned()));
    }

    #[test]
    fn a_user_or_a_host_that_is_more_than_a_name_is_refused() {
        let new = |user, host| SshExec::new("triton".parse().unwrap(), user, host);
        for word in ["", "-oProxyCommand=x", "a b", "a@b", "a;b", "$(id)", "a/b"] {
            assert!(new(None, word).is_err(), "{word:?}");
            assert!(new(Some(word), "triton").is_err(), "{word:?}");
        }
        assert!(new(Some("agent"), "triton.tail1234.ts.net").is_ok());
        assert!(exec().with_program("ssh").is_err());
    }

    #[test]
    fn a_call_no_shell_can_carry_is_refused_before_anything_runs() {
        let none: &[&str] = &[];
        assert!(head(&Call::new("echo", &["a\0b"]), "m").is_err());
        let bad = Call::new("echo", none).env("A=1; rm", "x");
        assert!(head(&bad, "m").is_err());
    }

    /// The shell sets a variable itself. A program that is given it, such
    /// as `env`, would show it on its command line for a moment.
    #[test]
    fn a_variable_is_set_by_the_shell_and_handed_to_no_program() {
        let call = Call::new("/bin/cat", &["-u"]).env("SECRET", "it's one");
        let head = head(&call, "m").unwrap();
        let holds = |line: &&str| line.contains("SECRET") || line.contains("one");
        let lines: Vec<&str> = head.lines().filter(holds).collect();
        assert_eq!(lines, [r"export SECRET='it'\''s one'"]);
    }

    #[test]
    fn an_answer_is_what_stands_between_the_marks() {
        let read = |out: &str, err: &str| read_answer("mark-1", out, err);
        let ran = read(
            "hello from .bashrc\nmark-1\nout\nmark-1 3\n",
            "motd\nmark-1\nerr\n",
        );
        let wanted = Ran {
            code: Some(3),
            stdout: "out\n".to_owned(),
            stderr: "err\n".to_owned(),
        };
        assert_eq!(ran, Ok(wanted));
        let refused = read("", "Permission denied (publickey).\n").unwrap_err();
        assert!(
            refused.contains("not started") && refused.contains("denied"),
            "{refused}"
        );
        let cut = read("mark-1\nhalf an ans", "mark-1\nclosed\n").unwrap_err();
        assert!(cut.contains("not known") && cut.contains("closed"), "{cut}");
    }
}
