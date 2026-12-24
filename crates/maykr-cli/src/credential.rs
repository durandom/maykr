//! `maykr git-credential`: the credential helper `git` asks in a session.
//!
//! A session has no credential of its own for the forge. Its `git` is told
//! by its environment to ask this helper, and the helper asks the daemon
//! with the token of the session: a short-lived token that may write
//! contents to the repository of the Project, and to nothing else.
//!
//! It speaks the protocol of `gitcredentials`: the operation is the one
//! argument, what is asked for comes on stdin as `key=value` lines, and
//! the credential goes out on stdout. The secret is never an argument,
//! never part of an address and never stored: `store` does nothing, and
//! `erase`, which git calls when the forge did not take the token, only
//! tells the session what to do. When no credential is to be had the helper
//! says `quit=true`, so git asks no other helper and no person, and says
//! what to do on stderr, which git passes on.

use maykr_api::{Envelope, ErrorCode, Reply, Request, Response, Transport, Verb};
use maykr_core::Repository;

use crate::{ERROR, Env, OK, Output, USAGE};

/// The name the helper is called by: the first word after `maykr`.
pub const WORD: &str = "git-credential";

/// What stands in for the secret wherever a credential is shown.
pub const NOT_SHOWN: &str = "not shown";

const USAGE_LINE: &str = "usage: maykr git-credential <get|store|erase>";

/// What a session does that gets no token, or one the forge does not take,
/// for a reason it cannot mend.
const TELL_THE_SLAYER: &str = "comment on your bead what was refused and end with \
     `maykr report waiting --slayer`";

/// The helper gives nothing and tells git to stop asking.
fn quit(why: &str) -> Output {
    Output {
        stdout: "quit=true\n".to_owned(),
        stderr: format!("maykr {WORD}: {why}\n"),
        code: ERROR,
    }
}

/// The helper has nothing to give and was not asked for anything.
fn told(stderr: String) -> Output {
    Output {
        stdout: String::new(),
        stderr,
        code: OK,
    }
}

/// The repository git asks about, from the lines it sent.
fn asked(input: &str) -> Result<Repository, String> {
    let mut protocol = None;
    let mut host = None;
    let mut path = None;
    // The description ends with an empty line or with the input.
    for line in input.lines().take_while(|line| !line.is_empty()) {
        match line.split_once('=') {
            Some(("protocol", value)) => protocol = Some(value),
            Some(("host", value)) => host = Some(value),
            Some(("path", value)) => path = Some(value),
            _ => {}
        }
    }
    if protocol != Some("https") {
        return Err("a forge token is handed out over https only".to_owned());
    }
    let Some(host) = host else {
        return Err("git named no host".to_owned());
    };
    let Some(path) = path else {
        let why = "git named no repository: credential.useHttpPath must be true, \
                   as the environment of a session sets it";
        return Err(why.to_owned());
    };
    Repository::new(host, path).map_err(|error| format!("{host}/{path}: {error}"))
}

/// Runs the helper once. `operation` is what follows `git-credential` on
/// the command line, `input` what git wrote to stdin.
pub fn run(operation: &[String], input: &str, env: &Env, transport: &mut dyn Transport) -> Output {
    let operation = match operation {
        [only] => only.as_str(),
        _ => "",
    };
    match operation {
        "get" => {}
        // Nothing is kept: every push asks anew.
        "store" => return told(String::new()),
        "erase" => {
            let whose = asked(input).map_or_else(
                |_| "the remote".to_owned(),
                |repository| repository.to_string(),
            );
            return told(format!(
                "maykr {WORD}: {whose} did not take the token it was given: the token has run \
                 out, or the forge does not know it. None is kept: run the same git command \
                 again and it gets a new one. If that one is refused too, {TELL_THE_SLAYER}\n"
            ));
        }
        _ => {
            return Output {
                stdout: String::new(),
                stderr: format!("{USAGE_LINE}\n"),
                code: USAGE,
            };
        }
    }
    let repository = match asked(input) {
        Ok(repository) => repository,
        Err(why) => return quit(&why),
    };
    let token = match env.session_token() {
        Ok(token) => token,
        Err(why) => return quit(&why),
    };
    let envelope = Envelope {
        token,
        request: Request::new(Verb::ForgeCredential { repository }),
    };
    match transport.call(&envelope) {
        Ok(Response::Done(Reply::ForgeCredential {
            username,
            secret,
            expires,
            ..
        })) => {
            let expiry = expires.unix_millis() / 1000;
            Output {
                stdout: format!(
                    "username={username}\npassword={secret}\npassword_expiry_utc={expiry}\n"
                ),
                stderr: String::new(),
                code: OK,
            }
        }
        Ok(Response::Done(_)) => quit("the daemon answered something else"),
        Ok(Response::Refused(error)) => {
            let next = match error.code {
                ErrorCode::NoCredential => {
                    ". A session writes to the repository of its project alone: push the \
                     branch of your worktree to `origin`"
                        .to_owned()
                }
                ErrorCode::Unavailable => {
                    format!(". Try once more; if it stays so, {TELL_THE_SLAYER}")
                }
                _ => String::new(),
            };
            quit(&format!("{} ({}){next}", error.message, error.code))
        }
        Err(error) => quit(&error.to_string()),
    }
}
