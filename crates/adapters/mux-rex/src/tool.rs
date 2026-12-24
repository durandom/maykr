//! How the adapter runs the `rex` command line: which server it names, what
//! it takes from the daemon's environment, and how long it waits. It runs
//! it on the daemon's host, or has it run on the host of the Arena.

use std::ffi::{OsStr, OsString};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::Duration;

use maykr_bounded::{Failure, Job, Limit};
use maykr_core::{ArenaExec, ArenaName, Call as Asked, ExecError};

use crate::ConfigError;

/// The exit status with which `rex` says "the server could not be reached".
const EXIT_UNREACHABLE: i32 = 4;

/// The exit codes with which the shell of another host says that a program
/// cannot be run, and that it is not there.
const EXIT_NOT_RUN: [i32; 2] = [126, 127];

/// Where Linux keeps a directory for each account that is logged in, under
/// the number of the account.
const RUNTIME_DIRS: &str = "/run/user";

/// Tells the tool what a login of the account is told, and a command that
/// comes over `ssh` is not. `$1` is `RUNTIME_DIRS`, the rest the tool and
/// its arguments.
///
/// Not known: whether that is all the tool needs to find the account's own
/// server. No test asks such a server.
const AS_LOGGED_IN: &str = r#"own=$1/$(id -u)
shift
[ ! -d "$own" ] || export XDG_RUNTIME_DIR="$own"
exec "$@""#;

/// Where the rex server of an Arena is.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Server(Place);

#[derive(Debug, Clone, PartialEq, Eq)]
enum Place {
    Own,
    Socket(PathBuf),
    Ssh {
        user: Option<String>,
        host: String,
        port: Option<u16>,
    },
}

impl Server {
    /// The server of the daemon's own account on the daemon's machine.
    pub fn own() -> Self {
        Self(Place::Own)
    }

    /// A server that listens on a socket of the daemon's machine. The path
    /// must be absolute.
    pub fn socket(path: impl Into<PathBuf>) -> Result<Self, ConfigError> {
        let path = path.into();
        if !path.is_absolute() {
            return Err(ConfigError::SocketNotAbsolute { path });
        }
        if path.to_str().is_none() {
            return Err(ConfigError::SocketNotText { path });
        }
        Ok(Self(Place::Socket(path)))
    }

    /// The personal server of the account `user` on the machine `host`,
    /// reached with the daemon's own `ssh`. Without a user, `ssh` chooses.
    pub fn ssh(user: Option<&str>, host: &str) -> Result<Self, ConfigError> {
        if let Some(user) = user {
            check_ssh_word("user", user)?;
        }
        check_ssh_word("host", host)?;
        Ok(Self(Place::Ssh {
            user: user.map(str::to_owned),
            host: host.to_owned(),
            port: None,
        }))
    }

    /// The same server, on another port than the one `ssh` chooses. Does
    /// nothing for a server that is not reached with `ssh`.
    pub fn port(mut self, port: u16) -> Self {
        if let Place::Ssh { port: at, .. } = &mut self.0 {
            *at = Some(port);
        }
        self
    }

    /// The command that runs the tool with these arguments on the host of
    /// the server. As on this host they name a socket (`address`), and no
    /// server of the account's own: the tool has to find that one.
    pub fn command(&self, program: &str, args: &[String]) -> Asked {
        let asked = match &self.0 {
            Place::Own => {
                let mut words = vec![RUNTIME_DIRS.to_owned(), program.to_owned()];
                words.extend_from_slice(args);
                Asked::sh(AS_LOGGED_IN, &words)
            }
            _ => Asked::new(program, args),
        };
        asked.env("REX_AUTOSTART", "0")
    }

    /// What `rex -S` is given to reach the server. Nothing for the daemon's
    /// own server: `rex` finds that one by itself.
    pub fn address(&self) -> Option<String> {
        match &self.0 {
            Place::Own => None,
            Place::Socket(path) => {
                // Checked in `socket`: the path is text.
                let path = path.to_str().unwrap_or_default();
                Some(format!("unix://{}", percent_encoded(path)))
            }
            Place::Ssh { user, host, port } => {
                let mut address = "ssh://".to_owned();
                if let Some(user) = user {
                    address.push_str(user);
                    address.push('@');
                }
                address.push_str(host);
                if let Some(port) = port {
                    address.push_str(&format!(":{port}"));
                }
                Some(address)
            }
        }
    }
}

/// A user or host name is handed to `ssh` inside an address. It may hold
/// letters, digits, dots, dashes and underscores, and starts with none of
/// the marks, so it can be neither an option nor a second part of the
/// address.
fn check_ssh_word(what: &'static str, word: &str) -> Result<(), ConfigError> {
    let allowed = |c: char| c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '_');
    let starts_plain = word.starts_with(|c: char| c.is_ascii_alphanumeric());
    if !starts_plain || !word.chars().all(allowed) {
        return Err(ConfigError::BadSshWord {
            what,
            word: word.to_owned(),
        });
    }
    Ok(())
}

/// The path as it stands in an address: every byte that is not a letter, a
/// digit or one of `/-._~` as `%XX`.
fn percent_encoded(path: &str) -> String {
    let mut out = String::with_capacity(path.len());
    for byte in path.bytes() {
        if byte.is_ascii_alphanumeric() || matches!(byte, b'/' | b'-' | b'.' | b'_' | b'~') {
            out.push(char::from(byte));
        } else {
            out.push_str(&format!("%{byte:02X}"));
        }
    }
    out
}

/// One run of `rex do`: the script stands on the command line, its
/// arguments go in on standard input as one JSON text. The arguments of a
/// start hold the token of the session, and a command line can be read by
/// every user of the machine.
#[derive(Clone, PartialEq, Eq)]
pub(crate) struct Call {
    pub program: PathBuf,
    pub args: Vec<String>,
    /// The arguments of the script, for its standard input.
    pub input: String,
    /// How long `rex` itself waits for a connection and for each answer.
    pub patience: Duration,
}

/// The arguments of the script may hold a token: they are not shown.
impl std::fmt::Debug for Call {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Call")
            .field("program", &self.program)
            .field("args", &self.args)
            .field("patience", &self.patience)
            .finish_non_exhaustive()
    }
}

impl Call {
    /// The call that runs `script` with `arguments` against `server`.
    ///
    /// The server is always named on the command line, never through the
    /// environment, and a server that is not running is never started: an
    /// Arena without a server cannot be reached, and that is an answer.
    pub fn script(
        program: &Path,
        server: &Server,
        patience: Duration,
        script: &str,
        arguments: &str,
    ) -> Self {
        let mut args = Vec::new();
        if let Some(address) = server.address() {
            args.extend(["-S".to_owned(), address]);
        }
        args.extend([
            "--autostart=false".to_owned(),
            "--timeout".to_owned(),
            format!("{}ms", patience.as_millis().max(1)),
            "--color".to_owned(),
            "never".to_owned(),
            "do".to_owned(),
            // One word, so a script that begins with a Lua comment is not
            // taken for an option.
            format!("--eval={script}"),
            "--args".to_owned(),
            "-".to_owned(),
        ]);
        Self {
            program: program.to_owned(),
            args,
            input: arguments.to_owned(),
            patience,
        }
    }

    /// How long the call may take. `rex` bounds its own waiting by
    /// `patience`, and says so when it cannot reach the server. Should it
    /// not come back all the same, it is killed after twice that plus a
    /// second, and the call has failed: nobody knows then how far it got.
    fn limit(&self) -> Duration {
        self.patience * 2 + Duration::from_secs(1)
    }

    /// Has the call run on the host of `arena`, where `server` is, and
    /// gives what it wrote to standard output. It takes no longer than a
    /// call on this host: the way there is part of that time.
    pub fn run_there(
        &self,
        server: &Server,
        exec: &dyn ArenaExec,
        arena: &ArenaName,
    ) -> Result<String, Fault> {
        let program = self.program.display().to_string();
        let asked = server.command(&program, &self.args).stdin(&self.input);
        let ran = {
            let _limit = Job::begin(self.limit());
            exec.run(arena, &asked)
        };
        match ran {
            Ok(ran) if ran.code.is_some_and(|code| EXIT_NOT_RUN.contains(&code)) => {
                Err(Fault::Unreachable(first_line(&ran.stderr)))
            }
            Ok(ran) => read(&program, ran.code, ran.stdout, &ran.stderr),
            Err(ExecError::Unreachable { reason, .. }) => Err(Fault::Unreachable(reason)),
            // It may have reached the server and done its work.
            Err(ExecError::BrokeOff { reason, .. }) => Err(Fault::Failed(reason)),
        }
    }

    /// Runs the call on this host with its arguments on standard input and
    /// gives what it wrote to standard output.
    pub fn run(&self) -> Result<String, Fault> {
        let mut command = Command::new(&self.program);
        command.args(&self.args);
        for name in inherited_selectors(std::env::vars_os().map(|(name, _)| name)) {
            command.env_remove(name);
        }
        command.env("REX_AUTOSTART", "0");

        let program = self.program.display();
        let limit = Limit::Own(self.limit());
        let input = self.input.clone().into_bytes();
        // With what it started: for another host that is an `ssh`.
        let ran =
            maykr_bounded::run(&mut command, Some(input), limit).map_err(|why| match why {
                Failure::NotRun(error) => {
                    Fault::Unreachable(format!("{program} cannot be run: {error}"))
                }
                // It may have reached the server and done its work.
                Failure::GaveUp(after) => {
                    Fault::Failed(format!("{program} gave no answer within {after:?}"))
                }
                Failure::Lost(error) => {
                    Fault::Failed(format!("{program} could not be waited for: {error}"))
                }
            })?;
        read(&program.to_string(), ran.code, ran.stdout, &ran.stderr)
    }
}

/// Reads what the tool left: its output, or why there is none.
fn read(program: &str, code: Option<i32>, stdout: String, stderr: &str) -> Result<String, Fault> {
    let said = first_line(stderr);
    match code {
        Some(0) => Ok(stdout),
        Some(EXIT_UNREACHABLE) => Err(Fault::Unreachable(said)),
        Some(code) => Err(Fault::Failed(format!(
            "{program} exited with {code}: {said}"
        ))),
        None => Err(Fault::Failed(format!(
            "{program} was ended by a signal: {said}"
        ))),
    }
}

/// Why a call gave no answer.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Fault {
    /// The server could not be asked.
    Unreachable(String),
    /// The server was asked and the call failed.
    Failed(String),
}

/// The variables of the daemon's environment that would make `rex` act on
/// another server, session or terminal than the one the call names: all
/// that start with `REX_`. A daemon that was started inside a rex terminal
/// inherits them.
pub(crate) fn inherited_selectors(names: impl Iterator<Item = OsString>) -> Vec<OsString> {
    names
        .filter(|name| name.as_encoded_bytes().starts_with(b"REX_"))
        .collect()
}

/// The first line that says something, without the tool's "Error: ".
fn first_line(text: &str) -> String {
    let line = text.lines().find(|line| !line.trim().is_empty());
    let line = line.unwrap_or("it said nothing").trim();
    line.strip_prefix("Error: ").unwrap_or(line).to_owned()
}

/// The name under which `rex` is found on the daemon's `PATH`.
pub(crate) fn default_program() -> &'static OsStr {
    OsStr::new("rex")
}

#[cfg(test)]
mod tests {
    use super::*;

    const PATIENCE: Duration = Duration::from_millis(2500);

    fn call(server: &Server) -> Call {
        let arguments = r#"{"op":"survey"}"#;
        Call::script(Path::new("rex"), server, PATIENCE, "-- a script", arguments)
    }

    fn args(server: &Server) -> Vec<String> {
        call(server).args
    }

    /// What every call ends with, whatever the server.
    const REST: [&str; 9] = [
        "--autostart=false",
        "--timeout",
        "2500ms",
        "--color",
        "never",
        "do",
        "--eval=-- a script",
        "--args",
        "-",
    ];

    #[test]
    fn the_arguments_of_the_script_go_in_on_standard_input_not_on_the_command_line() {
        let call = call(&Server::own());

        assert_eq!(call.input, r#"{"op":"survey"}"#);
        assert!(!call.args.iter().any(|arg| arg.contains("survey")));
        // And they are not shown with the call.
        assert!(!format!("{call:?}").contains("survey"));
    }

    #[test]
    fn the_daemons_own_server_is_not_named() {
        assert_eq!(Server::own().address(), None);
        assert_eq!(args(&Server::own()), REST);
    }

    #[test]
    fn a_server_on_another_host_is_named_by_user_and_host_before_the_command() {
        let triton = Server::ssh(Some("builder"), "triton").unwrap();

        assert_eq!(triton.address().as_deref(), Some("ssh://builder@triton"));
        let args = args(&triton);
        assert_eq!(args[..2], ["-S", "ssh://builder@triton"]);
        assert_eq!(args[2..], REST);
    }

    #[test]
    fn a_server_on_another_host_may_leave_the_user_to_ssh_and_name_a_port() {
        let plain = Server::ssh(None, "triton.tail1234.ts.net").unwrap();
        assert_eq!(
            plain.address().as_deref(),
            Some("ssh://triton.tail1234.ts.net")
        );

        let port = Server::ssh(Some("builder"), "triton").unwrap().port(2222);
        assert_eq!(port.address().as_deref(), Some("ssh://builder@triton:2222"));

        // A port means nothing for a server that is not reached with ssh.
        assert_eq!(Server::own().port(2222), Server::own());
    }

    #[test]
    fn a_user_or_host_that_could_be_an_option_or_more_than_a_name_is_refused() {
        for host in [
            "",
            "-oProxyCommand=x",
            "triton/tmp/x.sock",
            "tri ton",
            "a@b",
            "a:22",
            ".triton",
        ] {
            let refused = Server::ssh(Some("builder"), host);
            assert!(
                matches!(refused, Err(ConfigError::BadSshWord { what: "host", .. })),
                "{host:?}: {refused:?}"
            );
        }
        for user in ["", "-l", "buil der", "a@b", "root:x"] {
            let refused = Server::ssh(Some(user), "triton");
            assert!(
                matches!(refused, Err(ConfigError::BadSshWord { what: "user", .. })),
                "{user:?}: {refused:?}"
            );
        }
    }

    #[test]
    fn a_server_on_a_socket_is_named_by_its_path_with_marks_escaped() {
        let plain = Server::socket("/tmp/maykr-1/s.sock").unwrap();
        assert_eq!(
            plain.address().as_deref(),
            Some("unix:///tmp/maykr-1/s.sock")
        );
        assert_eq!(args(&plain)[..2], ["-S", "unix:///tmp/maykr-1/s.sock"]);

        let spaced = Server::socket("/Users/a b/Application Support/ü#?%/s.sock").unwrap();
        assert_eq!(
            spaced.address().as_deref(),
            Some("unix:///Users/a%20b/Application%20Support/%C3%BC%23%3F%25/s.sock")
        );
    }

    #[test]
    fn a_socket_path_that_is_not_absolute_is_refused() {
        assert!(matches!(
            Server::socket("s.sock"),
            Err(ConfigError::SocketNotAbsolute { .. })
        ));
    }

    #[test]
    fn on_its_own_host_the_tool_gets_the_same_arguments() {
        let socket = Server::socket("/there/s.sock").unwrap();
        let wanted = Asked::new("/there/rex", &args(&socket)).env("REX_AUTOSTART", "0");
        assert_eq!(socket.command("/there/rex", &args(&socket)), wanted);

        // A shell goes before it for the server that has no address.
        let own = Server::own().command("/there/rex", &REST.map(str::to_owned));
        assert_eq!(own.program, "/bin/sh");
        assert_eq!(own.args[3..5], ["/run/user", "/there/rex"]);
        assert_eq!(own.args[5..], REST);
        assert_eq!(own.env, wanted.env);
    }

    #[test]
    fn the_tool_is_told_of_the_directory_of_its_account_where_there_is_one() {
        let dirs = std::env::temp_dir().join(format!("maykr-runtime-{}", std::process::id()));
        let told = || {
            let mut shell = Command::new("/bin/sh");
            shell.args(["-c", AS_LOGGED_IN, "sh"]).arg(&dirs);
            shell.args(["/bin/sh", "-c", r#"echo "${XDG_RUNTIME_DIR-none} $1""#]);
            shell.args(["sh", "an argument"]);
            shell.env_clear().env("PATH", "/usr/bin:/bin");
            let said = shell.output().expect("a shell").stdout;
            String::from_utf8(said).expect("text")
        };
        assert_eq!(told(), "none an argument\n");

        let id = Command::new("id").arg("-u").output().expect("id").stdout;
        let own = dirs.join(String::from_utf8(id).expect("a number").trim());
        std::fs::create_dir_all(&own).expect("a directory");
        let there = told();
        std::fs::remove_dir_all(&dirs).expect("cleared away");
        assert_eq!(there, format!("{} an argument\n", own.display()));
    }

    #[test]
    fn a_patience_below_a_millisecond_is_still_a_time() {
        let call = Call::script(Path::new("rex"), &Server::own(), Duration::ZERO, "", "{}");
        assert_eq!(call.args[2], "1ms");
    }

    #[test]
    fn only_the_tools_own_variables_are_taken_from_the_environment() {
        let names = [
            "PATH",
            "REX_SERVER",
            "HOME",
            "REX_BLOCK",
            "REX_",
            "XREX_SERVER",
        ];
        let names = names.into_iter().map(OsString::from);

        assert_eq!(
            inherited_selectors(names),
            ["REX_SERVER", "REX_BLOCK", "REX_"]
        );
    }

    #[test]
    fn the_first_line_that_says_something_is_the_reason() {
        assert_eq!(first_line("\n  Error: no server \nUsage:\n"), "no server");
        assert_eq!(first_line("plain\n"), "plain");
        assert_eq!(first_line(" \n"), "it said nothing");
    }
}
