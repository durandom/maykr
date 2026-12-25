# Port: the daemon as a job of its host (`maykrd service`)

One daemon serves the whole factory. Started by hand it ends with its terminal, and a reboot ends
it for good. With this port launchd starts it: at every login, and again after a failure. That is
the first half of the design, as the critic cut it. A daemon that renews itself is not in it.

This text is for PLAN.md, which this branch does not touch. The wording is at the end.

## Done

- `maykrd --service`: the same daemon, as the job runs it. Its log is `maykrd.log` in the state
  directory, for its owner alone. A start moves a log above 10 MB aside, to `maykrd.log.1`. Why a
  start failed is a line of the log, and so is a panic. The exit codes stay: 0 after a signal,
  not 0 after a failure.
- `maykrd service install [--program <path>]` writes the definition of the job,
  `~/Library/LaunchAgents/maykrd.plist`. It names the program by the path `maykrd` was started by,
  or by the one given. It starts nothing and asks launchd nothing.
- `maykrd service start` hands the definition to launchd and waits until the daemon listens. When
  the start fails, it says why. It is refused while a daemon runs that launchd did not start.
- `maykrd service stop` ends the daemon over this home, whoever started it, and comes back when
  it is gone. The daemon finishes the job it has in hand first.
- `maykrd service status` says: the definition (this home's, another one, none) and the program
  it names, whether launchd holds the job (yes, no, unknown), which process runs and who started
  it, the log and its last line, and what to do next.
- `maykrd service remove` takes the definition away and ends nothing. It says that launchd holds
  the job until the next logout, and until then starts the daemon again after a failure.
- `maykrd check` has one line about it. No definition is a note: a reboot ends the daemon.
- A Session is refused by all five commands, as the browser refuses one.
- So is a `HOME` that is no absolute path. launchd reads the definitions of a user below their
  home directory, and nowhere else.

All of it is in `crates/adapters/maykrd`: `src/service.rs`, a module beside `check`, `init` and
`drift`. No verb, no facade, no file of configuration and no dependency came in. `maykr-client`
was there for the tests and is used by the program now: it knows what a Session is.

An upgrade is by hand until the second half is built:

```
build the new maykrd
maykrd service stop
put it where the definition names it (maykrd service status says where)
maykrd check
maykrd service start
```

## Decided

- One job per user, named `maykrd`. A second home of the same user has no job of its own: once the
  definition is written for it, `start` puts its daemon in the place of the other one.
- The definition is ours when it is word for word what `install` writes for this home, with the
  program it names. Any other one is not written over, not started and not removed. A person looks
  at it and takes it away by hand.
- Of what `launchctl` answers only the exit code is read: 0 is yes, 113 is no such job, 112 is
  nobody logged in at the screen. Its manual says that the text is no API. Another code, or no
  answer within 10 seconds, is "unknown". Unknown is not no: nothing is started then.
- `start` first takes out a job that launchd holds already. launchd goes by the definition it was
  given, and not by what the file says now.
- `start` waits for the socket, not for the lock. A look at the lock holds it for a moment, and a
  daemon that starts in that moment would be refused.
- A start that cannot succeed (a configuration that does not read, a lock somebody holds):
  launchd tries again about every ten seconds, for good. `start` says so, `status` shows it with
  the last line of the log, and `stop` ends it. Once the reason is gone no command is needed.
- `stop` sends SIGTERM to the process that holds the lock. It waits 90 seconds at most and kills
  nothing. Then it takes the job out of launchd: a job whose starts fail would bring a daemon
  back. The definition stays, so the next login starts one.
- `stop` leaves a job alone when no definition names it for this home. A user has one job, and a
  throwaway home must not take the real daemon down. After a `remove` the job is such a one. When
  it fails again and again, `install` and then `stop` takes it out; `stop` says so.
- In `maykrd check` only a definition whose program went away is a problem: the next login would
  start nothing. Without a definition the daemon runs as it did, so that is a note, and the exit
  code stays 0.
- `ProcessType` is Interactive. launchd slows down any other kind, and the checks of the gate run
  below the daemon. `ExitTimeOut` is 60: the programs of one job may take 55 seconds.
- The definition holds `MAYKR_CONFIG_DIR` and `MAYKR_STATE_DIR`, each only when that tree is
  moved, and no other variable of whoever wrote it.
- `launchctl`, `kill` and `ps` are named by their absolute paths. The user's number is that of
  the owner of their home directory: the standard library has no call for it, and maykr has
  neither `libc` nor unsafe code.

## Decided (please confirm)

1. launchd starts the daemon again, after a failed end only. In vega 1.0 the login job started
   the daemon once, and step 10c took over that it "needs starting, not supervising". Here one
   daemon is the whole factory, and no app starts it again as the old terminal app does for 1.0.
2. It starts at login, not at boot. A start at boot needs root, and has no keychain and no ssh
   agent. On a host without a person at its screen that means automatic login there, or a person
   after every reboot. **Which of the two holds on the daemon's host?** If neither does, a start
   that detaches from its terminal is needed as well. That is not built.
3. Whoever is the daemon's user may use `maykrd service`. A Session is refused by the tool. Under
   `trust = "none"` that is a rail for a sloppy agent, not a proof.
4. For later, and it decides the shape of the second half: may the daemon be renewed while
   Sessions run, or while an Arena is away?
5. `stop` also takes this home's job out of launchd. The cut asked for the signal and the wait
   alone. Without it no command ends the tries of a job whose starts fail, and the next `start`
   would find the job still held.

## Left out

- The self-upgrade, see "Later". With it: `restart` (it is `stop`, then `start`), `rollback`, and
  the check of a new version before it is used.
- Other systems. The daemon's host has launchd. On a host without it `install` is refused, and
  `maykrd check` says that a reboot ends the daemon.
- A test against the real launchd. The job has one name per user, so such a test would touch the
  real job of whoever runs it.
- A job for the mux's server. The daemon never starts one.

## Later: the daemon renews itself

What has to come first:

1. Step 11 with this port. It shows three facts: whether macOS asks at the screen for a new
   program file, which every version is; whether ssh works from a daemon no terminal started;
   whether the mux's server is back after a login.
2. The Slayer's answer to question 4.
3. A rule for how the form of a file changes. No version reads the form before its own, so the
   first release that changes one could never be taken into use, and has no way back.
4. A place for `maykrd` and `maykr-hud` that is on no Session's `PATH`, see "Open".
5. The change of `scripts/release.sh` by the port `config`, or both changes in one hand.

What to keep of the design: the daemon renews itself by ending, and the job starts the version
the link names. What not to repeat:

- As one tool with the CLI and the shim, the daemon falls under the rules of the tool manager. A
  Session anywhere, or an Arena that is away, would stop its renewal.
- "Can it start" is the wrong check. A start opens no ledger and no token store. The new program
  has to read every one of them, and the record of the backups, before it is used.
- "Every Arena, then the daemon" is not what the manager does. It takes the tools in the order
  they were added, those of the daemon's host first, and goes on after a failure. Nothing on the
  wire compares versions.
- A way back that writes below the state directory while the daemon is down has to hold the
  daemon's lock. Otherwise the next try of launchd runs in between.
- The CI has no macOS runner. It can prove the archive for Linux, where no daemon runs.
- The release table is read at a start only, so an upgrade is not one command yet.

## Open

- **Where `maykrd` lies.** The directory of the Sessions' CLI (`maykr` in `tools.toml`) is the
  first one on the `PATH` of every Session on the daemon's host (`session_path` in `seats.rs`).
  `maykrd` and `maykr-hud` must not lie there. `maykrd service` refuses a Session, but `maykrd
  init` writes into the Slayer's configuration, and plain `maykrd` takes the lock while the daemon
  is down. Both refuse nobody. No check looks at this.
- A later version that writes another definition has to know this one. Otherwise it takes it for
  somebody else's, and a person has to remove it by hand.
- The lock's file names its holder, and is written just after the lock is taken. In the moment
  between, it still names the daemon before, and a `stop` signals that number. To close it the
  daemon has to empty the file when it ends, and `maykr-daemon` was not to be changed here.
- The log is moved aside at a start only. A daemon that runs for months writes on into one file.
  One older log is kept.
- `status` and `start` tell the daemon of the job by its argument `--service`. Somebody who types
  that is taken for launchd as long as launchd holds the job.
- The daemon also ends well when its last listener is gone. No way to that is known. If there is
  one, launchd starts no new daemon after it.
- That a panic of the running program reaches the log is not shown by a test: the daemon has none
  to provoke. The function that does it has one.
- When another daemon has the lock as soon as the told one lets go of it, and launchd holds no
  job of this home, `stop` says that the told one has ended and no word about the other.
- When `ps` gives no answer, `status` and `start` take the daemon for one started by hand. That
  is a guess, and the next step they name ends a daemon that launchd started.
- The program reaches `start`, `stop` and `status` through a few lines of `main.rs` that no test
  runs: run by the program, the three ask the real launchd. The tests call them in the library.
- A test that is killed leaves the daemon behind that its loop of the shell started.
- With an unusable `HOME`, `maykrd check` has no line about the service at all.
- When the log cannot be opened, the daemon of the job fails without a word. The definition names
  no file for what a job says, and launchd keeps none. `status` shows the tries, and an old last
  line or none.

## Needs the real world

A stand-in took every call for launchd, so nothing here shows that launchd does as it is told.
That is for step 11. No secret is involved. Seen on a real Mac, by calls that only read: the
three exit codes, and that the system's own reader takes the definition.

- `install`, `start`, `status` and `stop` over the real home. Then `kill -9`: the daemon is back.
- A reboot and a login at the screen: the daemon is back. The mux's server must be back too.
- Whether macOS shows or asks something at the screen: for the new job in the background, for a
  new program file, before the daemon reads a mounted backup place.
- ssh to a second Arena from a daemon that no terminal started.
- Whether the mux tool finds the server of the daemon's own account. It is the one tool that
  inherits the environment, and launchd gives little. `mux = "socket:<path>"` needs no guess.
- `maykrd service start` over ssh, while somebody is logged in at the screen and while nobody is.

## Reused from vega 1.0

From `plugins/post/src/service.rs`: the escapes of a definition (`xml`), the launchd half of
`login_body`, the log moved aside above 10 MB, the wait until the lock is free. From
`tests/login_service.rs`: the stand-in for `launchctl`.

Not reused: `terminate` calls `libc`. `reexec` and `Upgrade` hand the lock over to a new program,
which a daemon that ends does not need. `env -i` would take the ssh agent of the login away.
`launchctl` was found on the `PATH`, and the line `state = ` was read out of its text.

vega 1.0 never started its daemon again by a service. What keeps it up is `relay start`, which
detaches, and the old terminal app. Its login job runs `relay start` once and is there since
2026-12-14.

## Tested

51 tests in `crates/adapters/maykrd/tests/service.rs`, over throwaway homes. They prove the text
of the definition, the calls that are made and how the daemon ends. Two of them run a real
`maykrd` below a loop of the shell in place of launchd. Killed, it is back, and a bead made
before is there. Told to stop, it stays down. The first of the two needs the tool of the work
store, named as for the tests of its adapter.

The tests came first and were seen red. The two with the loop, and those that closed a gap, were
green at once and were shown red with planted errors.

Mutations, each made, the test seen red, taken back. At the end all 84 were made once more in the
final code, and every one was seen red:

- The log: readable for others, written anew at every start, not moved aside, moved away under a
  daemon that runs, without a word about a failed start or a panic.
- The definition: a new start after every end, no start at login, slowed down, without
  `--service`, another name, a variable missing or too many, a character not escaped. Another
  definition written over or removed, a file that others may write, a program that is none.
- launchd: 113 not taken for a no, 112 not for a missing login, an unknown answer or none taken
  for a no, no limit for an answer.
- `status`: the tries not shown, or shown after a good end, without a job, or beside the daemon
  of the job. Every daemon, or none, taken for the one of the job.
- `start`: beside a daemon started by hand, by somebody else's definition or by none, over the
  old job, without waiting, with an old failure for the reason of this one.
- `stop`: no signal, a kill, no wait, the job left in launchd, the job of another home ended.
- The look at the lock: makes the file, takes the lock for itself, says that it is always free.
- `check`: silent, a problem without a definition, content with a program that went away.
- A good end told as a failure. The socket a killed daemon left, in the way of the next one. A
  Session let in.

Five passed every test at first: no limit for an answer, a daemon started like the job while
launchd holds none, a look at the lock that made the file, one that took the lock for itself, and
a `stop` that did not wait until launchd had let go. Each has a test now.

## Second look

A second reader went through the branch, planted errors of their own and mended what they found.
The 43 tests of the builder became 51. The 84 errors the builder planted were not planted again
after these mends.

Mended:

- `maykrd service stop` ended the daemon and then failed on a definition it could not read. The
  answer did not say that the daemon was gone. It says both now.
- With `HOME` empty or relative, `maykrd service install` wrote the definition into the directory
  it was run in, and said that launchd starts the daemon at every login. Such a `HOME` is
  refused now.
- `maykrd service stop` waited until the lock was free. launchd tries a job whose starts fail
  again and again, also while a daemon runs that somebody started by hand. Its next try can take
  the lock in the moment that one lets go of it. `stop` then waited out its patience and said
  that the daemon it had told still had a job in hand, which was not so. It waits now until that
  process does not hold the lock, and goes on to ask launchd to let go of the job. That launchd
  then ends what it started is its own doing: no test shows it.
- The test that kills the daemon waited until something listened and the lock named another
  holder. A killed daemon still takes a call for a moment, and a free lock names none. So the
  wait could end too early: of 60 kills with 50 looks each, 13 looks were wrong, and the whole
  run failed there once in about forty. It waits for a holder that is another process now.
- Three tests are named for what they show, as the critic asked: the text of the definition, the
  call that asks launchd to let go of a job, the hook for a panic alone.

32 errors were planted, one at a time, and taken back. 21 turned a test red at once, two of
them in the lines of the mended `stop`. Eight passed every test, and each has a test now:

- the state tree made for everybody to read;
- the escapes of a definition undone in the wrong order;
- a tree of the home written into the definition without its escapes;
- a definition that cannot be read, taken for none;
- a lock that is held and names nobody, taken for free;
- a `stop` that promises a start at the next login where no definition is;
- an answer of launchd that nobody knows, taken for a job it holds;
- "nobody is logged in" after a `bootout`, not taken for a job that is gone.

Three pass every test still:

- `ps` without `-ww`. On the Mac this was read on, `ps` cuts no line short when its output is no
  terminal, so nothing shows the difference there.
- A signal that fails because the daemon has just ended, taken for a failure. It needs the daemon
  to end between two looks.
- A `ps` that gives no answer, taken for the daemon of the job. `ps` has a fixed path, and no
  test can put another program there.

## For PLAN.md

The step, under the next free letter:

> - [x] 12x. **The daemon as a job of its host.** A daemon started by hand ends with its terminal,
>   and a reboot ends it for good. `maykrd service install|start|stop|status|remove` makes it a
>   job of launchd: started at every login, and again after a failure. `maykrd --service` is what
>   the job runs, with its log in the state directory.
>   Decided: a module of `maykrd` like `check` and `init`. No facade, no verb, no row in the
>   manifest: no rule and no reaction calls it.
>   Decided: a daemon that was told to stop stays down until the next login. A start that cannot
>   succeed is tried again about every ten seconds, and `maykrd service status` shows it.
>   Decided (please confirm): a new start after a failed end only; at login, not at boot; for the
>   daemon's user and no Session.
>   Open: the daemon's host needs automatic login at its screen, or a person after a reboot.
>   Open: `maykrd` must not lie beside the Sessions' CLI, and nothing checks it.
>   Open: the daemon that renews itself. What comes first is in `docs/port/service.md`.

In step 10c, "Reused from vega 1.0", in place of `"the daemon needs starting, not supervising":
no restart loop, no child supervisor, state in files;`:

> "the daemon needs starting, not supervising": no restart loop and no child supervisor in maykr,
> state in files. Since 12x launchd starts the daemon again after a failure, and maykr does not;

Step 11 names no way to start the daemon. It is `maykrd service install`, `maykrd check`,
`maykrd service start`.
