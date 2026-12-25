# Build: core

The first package of "one Project is one mux session, one agent is one tab, and `o` opens one
and goes there". It lands what the other packages build against: the stricter Mux facade, its
contract and its fake, and today's real adapter keeping to them. The adapter does not move to
tabs here. Branch `b-core`, on top of `land2` at `2994692`.

The packages named below come after this one: `iface` (verbs and shapes), `mux` (the adapter
moves to tabs and shows a session for real), `daemon` (what happens behind the verbs) and
`surfaces` (browser and command line).

This file stands in for the entries in `PLAN.md` and `MANIFEST.md`. Neither was edited. What
they should get is at the end.

## What was built

- **The title of a seat** (`maykr-core/src/seat.rs`): `uac`, `sentinel tb-12`. It is what a
  person calls the seat inside its Project. It names no Project and is never read back.
- **A stopped session is absent and in no list** (`maykr-core/src/mux.rs`). `Ending::Stopped` is
  gone. What a list holds beside the sessions that run is those that ended by themselves.
- **Show a session to the human** (`Mux::switch_to`, `Switched`), with a default that says "this
  mux shows no session by itself". No verb calls it yet.
- **The contract** (`maykr-testkit/src/mux_contract.rs`) has 33 cases, five of them new. Four
  that spoke of a stopped session say "absent" now. The case about an Arena that cannot be
  reached asks for a switch too.
- **The fake** (`maykr-testkit/src/fake_mux.rs`) takes a stopped session away and still tells it
  in `stopped()`. `shows` says which apps are there, none at the beginning. `switched` gives
  every switch that was asked for, with the terminal it was asked from.
- **The real adapter** (`adapters/mux-rex/src/mux.lua`, `lib.rs`): a stop closes the terminal of
  the session, as before, and then takes the empty session of the mux tool away. It keeps the
  default for a switch.
- **The four muxes that stand before the real one**: `Minting` and `Launching` hand a switch on.
  `Seating` says no for a seat the Slayer took by hand, "the Slayer sits in that terminal", and
  asks nobody. `Watched` passes it like any other call.
- **API and CLI**: the word `stopped` is no state of a session any more.

## The interface as it stands

```rust
// maykr-core
impl SeatAddress {
    pub fn title(&self) -> String;
}
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Switched {
    Yes { apps: Vec<String> }, // never empty
    No { why: String },
}
pub enum Ending {
    Exited { code: Option<i32> },
}
pub trait Mux {
    // default: Ok(Switched::No { why: "this mux shows no session by itself".to_owned() })
    fn switch_to(
        &mut self,
        arena: &ArenaName,
        id: &SummonId,
        from: Option<&str>,
    ) -> Result<Switched, MuxError>;
}

// maykr-testkit
impl FakeMux {
    pub fn shows(&self, arena: &ArenaName, apps: &[&str]);
    pub fn switched(&self) -> Vec<(ArenaName, SummonId, Option<String>)>;
}
pub const SWITCHED_WITHIN: Duration = Duration::from_secs(2); // mux_contract
```

What an answer means, for whoever builds on it:

```text
Yes { apps }   these apps said that they show it now
No { why }     no app is there, none did it, the Arena has no such session, or the Slayer
               sits in that terminal
Err(..)        the Arena cannot be reached, or the mux failed
```

- An adapter that was cut off while an app did not react says `No`. An error after three seconds
  makes the whole Arena count as away.
- `from` is a hint. A terminal the mux does not know is no error.
- The contract runs where no app is connected, so it holds the `No` only. That a `Yes` is true
  is for the tests of `mux` and for eyes.

## Decided

- A stop takes away what held the session only when nothing else is in it. A terminal that a
  person opened in there is theirs. It stays, with the session of the mux tool it needs, and
  nothing done under the id later takes it: no stop, no forget, no start. The plan says that the
  stop destroys the session, and a test that was there says that it closes no terminal but its
  own. Both hold this way. So the server can have two sessions with the label of one id: the one
  that is theirs, and a new one. Whatever is asked about the id is asked of the new one.
- A session whose terminal is gone is absent, whoever closed it. The script says `closed` of it.
  The library checks its label before it leaves it out of the list. So a label that maykr did
  not write still stops the list, as before.
- A stop first closes the terminal, which comes back when the program is gone, and only then
  takes the rest away. It does not trust the second step to end a program.
- A stop of a session that had ended by itself does nothing. How it ended stays to be read until
  it is forgotten or its id starts again.
- Who follows an Arena hears of a stop as `Changed::Ended`, as before. A mux may tell
  `Forgotten` after it: the real one does, the fake does not.
- For the fake a switch is no side effect: nothing changes that a daemon would have to find again
  after a crash. Whether somebody looks at the session stays what the test said.
- The fake says first whether the session is there, then whether an app is. It shows one that
  ended by itself, too: its terminal is there.
- For the watch over the Arenas a `No` is an answer, however long it took.
- No reader tells "stopped" from "absent". This was checked again on this base. The one
  comparison that is not in the design, in `seat_take` (`maykr-api/src/api.rs:786`), asks about a
  terminal the Slayer opened, not about a session of the mux.

## Decided (please confirm)

1. The contract measures the two seconds a switch may take (`SWITCHED_WITHIN`). The facade
   promises them, and everybody who asks the daemon something waits for as long. The quicker of
   two answers counts, because a host under load can hold up a single one.
2. What a user sees of this package: after a session was stopped, which is the normal end after
   a report, `maykr session show <seat>` answers `no_such_session` and points to
   `maykr session list`. The list of ended sessions, and the eight the tick keeps, are those that
   ended by themselves: a crash, or a program a person quit. How the daemon saw a session end
   stands on its bead, as before.

## Open

- **Until `daemon` is in, a stopped session leaves its directory for good**: the plan, the
  settings and the name of the conversation. The engine forgets only what the mux lists, and a
  directory goes when its session is forgotten. A token file that could not be removed at the
  stop stays there too; its token is dead. Harmless while nothing is installed, and the reason
  that `daemon` is part of the first install.
- When `daemon` removes the directory at the stop, the name of the conversation goes with it.
  Nothing resumes one today. A resume needs that name kept per seat.
- Until `mux` is in, a terminal that a person closes by hand leaves an empty session on the
  server of the mux tool, as does a stop that is cut off between its two steps. It is in no list,
  so nobody forgets it. It takes one of the 64 places until its id is stopped, forgotten or
  started again.
- A terminal that a person opened in the session of a program that then ended by itself goes with
  the forget or the next start, as before.
- The real adapter keeps the default for a switch. Between `iface` and `mux` a switch therefore
  says no without a question to the server, and the watch counts that as a sign of life of the
  Arena.
- The check of a new version of the mux tool (`adapters/mux-rex/src/provision.rs:425`) is looser
  than the contract: after a stop it asks only that nothing runs. It should ask for "absent" and
  an empty list. The file belongs to `mux`.

## Tested

- The new tests were seen red before their code, where they could be. The title was red only as
  a compile error. The three cases about a switch were green from the start, because the default
  has to pass them. Two tests came after their code:
  `a_test_sees_what_was_stopped_though_the_mux_has_it_no_more` and
  `a_session_whose_terminal_is_closed_is_none_and_the_one_that_runs_is_the_session`.
- So faults were put into the code one at a time: the title 3, the fake's switch 20 and its stop
  5, the wrappers 12, the adapter and the default 13. A test noticed each of the 53.
- Against the real mux tool, on private servers: 57 tests of `contract`, 41 of `there`, 12 of
  `terminals`, 7 of `provision`, 1 of `token`. The 67 of `two_hosts` pass without a second host,
  that is, they did not run.
- `adapters/mux-rex/src/lib.rs` has a test of how a session stands that needs no server. CI skips
  every test with the real tool. There this one holds that a closed terminal means "absent".

## Outside the plan's file list, with the coordinator's yes

- `maykr-cli/tests/cli/session.rs`: two tests listed and showed a stopped session.
- `maykr-core/src/lib.rs`: `Switched` is exported.
- `maykr-api/tests/api/seating.rs` and `maykr-daemon/tests/{away,launch}.rs`: the tests of the
  wrappers.

## Untrue now, and not of this package

- `docs/port/watch.md`: lines 15, 20 and 21 (the example) and 76 speak of a stopped session that
  is listed.
- `maykr-cli/src/commands.rs:713`, the help of `session show`: "else the last that ended" should
  say "that ended by itself".

## Wording for PLAN.md

Three entries that stand there say something else now.

- Lines 438 to 440, "`start` under an id ...". For the end of it: "`list` gives the sessions that
  run and those that ended by themselves, with their launch spec. `send` to a session that does
  not run is refused; `stop` is safe to repeat, and a stopped session is absent."
- Lines 851 to 853, "the facade says how a session ended". New: "Decided: the facade says how a
  session ended by itself. `SessionState::Ended` carries an `Ending`: exited, with the exit code
  when it left one. A stopped session has no ending, it is absent (package `core`). A stop after
  the end leaves it as it was. The engine does not read it."
- Lines 876 to 879, "how a session ended is read from rex alone". For its second half: "`stop`
  closes the terminal and then destroys the empty session, so nothing is left of it. The next
  start under the id clears away one that exited."

And the entry of the package, under the step that holds the tabs:

      Done, package `core`: the Mux facade the rest builds against, its contract (33 cases), its
      fake, and today's adapter keeping to it. Notes: `docs/build/core.md`.
      Decided: a stopped session is absent at once and in no list. The mux keeps no record that
      it was stopped; the daemon knows. What is listed as ended ended by itself, and only of
      that the tick keeps the newest 8.
      Decided: `Mux::switch_to` brings a session before the human. It is for an action a person
      just took and is called by no rule and no tick. `Yes` names the apps that show it, `No`
      says why none does; neither changes the session. `No` comes within two seconds and is no
      error, so an app that does not react never makes an Arena count as away.
      Decided: a seat the Slayer took by hand is not gone to.
      Decided: the name of a seat for people is `SeatAddress::title`: `uac`, `sentinel tb-12`.
      Decided: a stop closes the session's own terminal and no other. One that a person opened
      beside it stays.
      Open: until package `daemon` a stopped session leaves its directory for good. So nothing is
      installed before it is in.
      Open: `daemon` removes that directory at the stop, and the name of the conversation with
      it. A session that is to resume one needs the name kept per seat.

For the row "Mux" of the contracts in `MANIFEST.md`: "start by id (safe to repeat), list, state,
send, stop (nothing is left of it), show it to the human, watch, set mode".
