# A second Arena

What the branch `p-arenas` builds, so that sessions can run on another host than the daemon's.
Written for `PLAN.md` and `MANIFEST.md`, which this branch does not touch: the wording proposed
for both stands at the end.

## 1. Which way a call came

Before this, `trust = "none"` and `listen` were refused together. So the factory, which runs
with `none`, could not have a session on another host: it cannot fetch its brief.

Done: every call says which way it came, `CameFrom::Socket` or `CameFrom::Network`, in the
`Credentials` that go to `Api::identify`. The daemon's listener sets it. With `trust = "none"` a
call without a token is the Slayer only by the socket in the daemon's home. Over the network the
rules are those of `trust = "login"`: no token is nobody, and a token is what it stands for.
`trust = "none"` and `listen` may now stand in one file.

Decided (please confirm): this turns one invariant of the manifest and one decision of step 12e.
It opens less than vega 1.0, which had no such rule, and nothing that was closed under `login`.

Decided: the kind of the listener says which way a call came, never the address of the caller.
TCP on the loopback address is the network too: whatever forwards to it may come from anywhere.

Decided: what nobody said the way of came over the network. A line on the wire has no word for
it, and a line that has one is refused.

What follows for people:

- From another host the Slayer comes through ssh as the daemon's user, or logs in.
- A session on another host that drops its token is nobody.
- A session on the daemon's host that drops its token still is the Slayer, as in step 12e.

## 2. A command that broke off, and one that never began

Before this, every command that gave no answer was `ExecError::Unreachable`. The engine gives a
start back only when nothing was done for certain, so the mux cannot be asked by such commands.

Done: `ExecError::BrokeOff` stands beside `Unreachable`. A command that was given up on, or whose
connection ended before it did, broke off. `Unreachable` now says that the command never began:
nobody answered, `ssh` cannot be run, or no time was left. The contract of `ArenaExec` has a case
for it, which the daemon's own host, the ssh adapter and the double with its own files pass.

Decided: `ssh` gives up connecting after five seconds, not ten. A call of the mux ends after nine:
with ten, a host that is not there would be a command that may have begun. vega 1.0 waits five too
(`plugins/secrets/src/git_credential.rs`). It holds for every command on an Arena.

Decided: a mark that is lost with the connection, in the moment after the command began there, is
told as "never began". The start that is then given back is safe to do twice: a session is started
by its id. The head of the ssh adapter says so.

Decided: an Arena is tidied after a command that never began as after one that broke off. The
commands before it, of the same start, may have left something.

## 3. The mux of an Arena is asked on that Arena

Done: `RexMux::with_arena_over(arena, server, exec, program)`. Whoever runs commands on the Arena
runs the mux's tool there, with the script and the input it gets on the daemon's host. The launch
spec, with the token, goes in on standard input. The whole contract of the mux passes with every
server asked this way (`mux-rex/tests/there.rs`): the tool and the sockets have names there that
are not there on this host, so a call that ran here would find nothing.

Decided (please confirm): the mux is asked on its Arena, and not from the daemon's host by the
tool's own ssh, as PLAN step 8 had it. That way was never run. It is not known which exit status
the tool gives there, whether its `--timeout` bounds the connection, and whether it starts a server
there. This way has none of these questions, uses the one login every other command uses, and each
host keeps its own version of the tool. It is not what vega 1.0 did: 1.0's adapter for this mux
acts on its own host and refuses the rest (`docs/design/mux-decoupling.md` there).

Decided (please confirm): the service of that host starts the mux's server there, never the daemon.
`--autostart=false` and `REX_AUTOSTART=0` go with every call. No server means "cannot be reached".

Decided: a call of the mux there has nine seconds, the way included, as here. One that was cut off
has "failed", and its start is not given back. Only a command that never began gives a start back.
The exit codes 126 and 127 mean "cannot be reached" too: the tool cannot be run there.

Decided: `follow` refuses for such an Arena, before anything is run. The words for its server name
another server on the daemon's host. Nothing calls `follow` today, the daemon asks at every beat.
The bench of the contract says of which Arenas its mux tells changes; both cases that follow stay
in force for a server on this host, and a mux that does not follow has to say so.

Not known: how the tool finds the account's own server when a command comes over ssh. Its
environment is nearly empty then. The rule built in is a guess: `XDG_RUNTIME_DIR` is set to
`/run/user/<uid>` where that directory exists. A Mac as a second Arena has no such rule. No test
can ask an account's own server. `mux = "socket:<path>"` needs no guess, and the contract runs on
it. When `own` does not find the server on a real host, name the socket.

Meant: the calls of this mux are commands on the Arena, so the daemon's count of absences sees one
that hangs twice (`away.rs`). It counts as a mux that did not answer: a call that fails after three
seconds or more leaves the whole Arena alone for a minute. And it counts as a command that broke
off: when the Arena is asked again, it is tidied. A test holds both.

## 4. The words in the configuration

Done: in `arenas.toml`, `mux` says which server of its host an Arena uses, `own` or
`socket:<path>`, and `reach` says which host that is. In `tools.toml`, `[arena.<name>] mux` is the
path of the mux's tool on that host. The daemon asks the mux of such an Arena by the way every
command goes there, which is the one it keeps its count of absences on.

Decided: the word `mux = "ssh:<host>"` is gone, and a file that has it is refused with what to
write. No install has it. Kept, it would have said again what `reach` says. An Arena that names a
mux and no way is the daemon's own host, as before.

Decided: an Arena on another host must name the tool, always by a path. The daemon does not place
it. Without the key no Project with a role there is opened: the daemon's log and `maykrd check`
say which key is missing. The daemon starts all the same, for the other Projects.

Decided: the table of an Arena on the daemon's own host must not name one. Its mux is asked with
the `mux` at the top of the file, and a key that does nothing would mislead.

Decided: `maykrd check` asks the tool there for its version, as it asks git and the harness.

Open, as in PLAN step 10j: the daemon does not manage the mux's tool on another host, and
`maykr tool list` does not name it there. A server that holds the sessions runs with it.

## 5. The rehearsal with two Arenas

Done: scenario 10 runs with `trust = "none"` and `listen`, as the first install will. Nobody logs
in there: the Slayer comes by the socket. The scenario asks the same daemon over TCP without a
token, with the real programs, and is nobody. The second Arena has a private mux server behind a
socket, and every call of it goes through the stand-in for `ssh`, to the tool under a path of that
Arena. The part in which the second Arena stops answering plays on the same stage. That a login
works over TCP is held by the tests of the API alone now: no rehearsal does it any more.

What one beat costs, counted by the rehearsal and printed by it. The daemon's process rests for
the count, so that nobody else asks for a beat, and the daemon it would make beats in the test:

- 2 commands to the second Arena when nothing is in hand. Both ask the mux for its sessions.
- 5 commands with one session in work there. Four ask for the sessions: which Arenas answer, the
  seat, its lease, and what has ended. One asks for the state of that one session, whose token
  dies with it.

Every command is one login over ssh and takes the mux's script along, 12 KB. Computed from that
and not measured: with a beat every two seconds, a second Arena on which nothing happens costs
86,400 logins and about 1 GB a day, and that for every Project with a role there. The core does
one thing at a time, so the time of a login is time in which no call is answered. How long a login
takes on a real host is not known.

Open, the first lever: one list of the sessions per Arena and beat, kept in `Watched` until a verb
changes something there. It can answer all five questions and needs no change in the engine. Build
it when a real host shows the time, and before a second host carries daily work.

Decided: the second Arena now leaves the stage when its clone is made, and not after a number of
commands. Its mux is asked at every beat, so a number does not say how far a start has come.

## 6. Two lines of `maykrd check`

Done: for an Arena on another host the check now asks its mux for the sessions, the way the daemon
does. And while a daemon runs over this home, the check has the `maykr` of that host ask for
`maykr health`, at the address the sessions there are given. A wrong address costs three starts
and fifteen minutes otherwise (`max_starts = 3`, `receipt_deadline = 300`). Scenario 10 runs both
with the real programs.

Decided: `health` needs no token, so the check sends none there. When no daemon runs, nothing is
asked and the check says so.

Open: a mux server that does not run there is told by this line of the check and by the daemon's
log ("cannot ask"), and by nothing else. "Cannot be reached" comes at once, so it is no absence of
the Arena: the Slayer gets no notice, and the work for that Arena waits. After a restart of that
host this is the likely fault. A notice for it is a step of its own.
