# Port: seat

The Slayer opens a harness session by hand, in a terminal of the mux, and makes it the session
of the role that coordinates a Project. In 1.0 that was `vega uac claim`. Branch `p-seat`.

This file stands in for the entries in `PLAN.md` and `MANIFEST.md`. Neither was edited: other
ports write there too. What they should get is at the end.

## What was done

- **Facade `Terminals`** (`maykr-core/src/terminals.rs`): `find`, `state`, `view`,
  `send_if_unchanged`, for terminals the daemon did not start. It can neither start, stop, close
  nor rename one, and it types nothing blindly.
- **Its fake and its contract** (`maykr-testkit`): six cases. The fake and the Rex adapter pass
  the same ones. Rex runs them on a private server.
- **The Rex side** (`adapters/mux-rex/src/terminals.rs`, `mux.lua`): `find` records the program
  in front of the terminal. `state`, `view` and `send_if_unchanged` look at it again. Another
  program in front means: the input is unknown, nothing is typed.
- **Crate `maykr-terminal`** (`adapters/terminal`): the name of the caller's terminal from its
  environment, and the processes above the caller. Only `maykr-cli/src/main.rs` uses it.
- **Ledger**: `LedgerState.seated`, one entry per taken seat, and its place in the ledger file.
  A ledger file from before loads.
- **Engine** (`maykr-engine/src/seated.rs`, `session.rs`, `engine.rs`): `take_seat`,
  `leave_seat`. A closed terminal frees the seat. What its session had received and not reported
  is a crash, so `r7-seat` wakes the seat. A report keeps seat and terminal. `may_work` knows
  `seated`. A taken seat takes no place under `cap`, in both branches of the count.
- **`Seating`** (`maykr-api/src/seating.rs`): a mux in front of the real one. It lists a taken
  seat as a running session while its terminal is there. It stands at `open` and at `sweep`.
- **Verbs** `seat_take` and `seat_leave`, the code `no_terminal`, `in_use` for a seat that is
  filled. `Projects::by_hand` gives the terminals and the role's text. The daemon's Projects
  hand both on.
- **Commands** `maykr seat take` and `maykr seat leave`, the token file per terminal, the order
  of tokens in the client.
- **Onboarding**: the last line of `maykr onboard --apply` names `maykr seat take`.

Not built, as the critic cut it: the hold rule, taking a seat right after a report, `Seating`
where a tool upgrade counts sessions, the waiting mail in the answer of `take`.

Left out by the design: adopting a Sentinel, 1.0's registry and resume, the role's tool limits
in a session by hand, a list of seats.

## How it works

    maykr seat take                 # from inside the session, in a checkout or with --project
    maykr seat leave                # in that terminal
    maykr seat leave uac@maykr      # the Slayer, from elsewhere

1. The command reads the name of its terminal from the environment and lists the processes
   above it. Both go to the daemon as a claim.
2. The daemon asks the mux of the role's Arena. The terminal must be there, and the program in
   front of it must be one of the processes named. Otherwise: `no_terminal`.
3. The daemon looks into the ledger of every Project. A terminal holds one seat.
4. It mints a token, writes the seat into the ledger, and answers with the role's text.
   When the ledger cannot be written, the token dies.
5. The CLI keeps the token in `~/.config/maykr-cli/seats/<terminal>`, mode 0600, and shows it
   nowhere. From then on every command in that terminal goes with it.
6. Mail and summons for the seat are typed into the terminal as a pointer, by the rules every
   pointer has: only into an input box that was seen empty and has not changed.
7. `maykr brief` lists the summons that wait. `maykr brief <summon>` fetches one. A report
   finishes it. The session goes on.
8. `maykr seat leave`, or closing the terminal, gives the seat back. The daemon then starts a
   session of its own when work comes for the seat.

The order of tokens in the client: the token of a session of the daemon, then the file of the
seat in this terminal, then the Slayer's login. `maykr seat take` alone always goes with the
login.

## Decided

- `Terminals` uses the mux's own types for state, view and what was seen and sent.
- A terminal is known by three things: its name, the instance of the server, and the program in
  front with its process number and name. A server that starts again brings a terminal back
  under its name. It is another terminal then: its seat is free and nothing is typed.
- Rex is asked only about a full name as it gives one. A label, a part of a name or a pattern
  finds nothing. A test on a private server holds that the name in the environment is that name.
- The id of a session by hand is `<ledger cursor>:by-hand:<seat>`. It can repeat over time.
  Terminals are told apart by their name, never by this id.
- `seat_take` is for the seat of the coordinating role, in the Arena of that role, and for no
  other seat.
- `seat_take` answers `in_use` while a session of the daemon runs for the seat, while one has
  reported and is not gone, while the ledger holds a receipt of another session, and while
  another terminal that is there holds it. When the Arena cannot be asked it answers
  `unavailable`: nothing is assumed.
- A second take, a leave and a closed terminal all count what the session before had received
  and not reported as a crash. `r7-seat` wakes the seat again.
- `seat_leave` for a seat that is not taken changes nothing and says `was_taken: false`. A
  session leaves only its own seat. The Slayer leaves any, and without a name the coordinating
  seat of the Project.
- `brief` without an id, asked by a session by hand, answers `summons`: the open summons of the
  seat, each with `received`. An empty list is no error. Asking is no receipt.
- The reply to a report carries `goes_on` for a seat taken by hand. The CLI then says that the
  session goes on. Before, it said that the token was dead.
- The sweep knows a token by hand by the rule name in its summon id, and reads `seated`. It never
  asks the mux about it. When the ledger cannot be read, it ends nothing.
- `Seating` asks `Projects::by_hand` only when the ledger holds a taken seat. Without terminals
  to ask, a taken seat is unknown, not free: no second session starts.
- A terminal that another Project's ledger still names, and that is gone, does not block a take.
- After a lost answer there is no list to look at. For both verbs the CLI says: ask again, it is
  safe. A second take gives a new token and ends the old one. A second leave changes nothing.
- The Project of `seat take`: `--project`, then `MAYKR_PROJECT`, then the repository of the
  checkout, as `maykr onboard` names it. With one Project only the daemon takes that one, as for
  every command. `seat leave` does not look at the checkout.
- `maykr-terminal` leaves the command's own process out of the list. Typed at a shell prompt,
  `maykr seat take` is refused: the program in front is the command itself, and it does not stay.
- A name of a terminal becomes a file name only when it is made of letters, digits, `-`, `_` and
  `:`, and is at most 128 bytes long. Any other name is no terminal to the CLI.
- The file is picked by the name alone, and the name is what the environment says. That fails to
  the safe side: with the file a caller is the seat, and a seat may do less than the Slayer. The
  code says so (`maykr-client/src/seat.rs`).
- A file of a seat that is empty, or that others can read, is refused with the code `seat_file`.
  It is never a way back to the login. Where the directory of the seats is a file, no seat is
  taken.
- `maykr seat leave` without a name removes the file whatever the daemon says. With a name it
  touches no file.
- `maykr seat leave` with a file that cannot be used removes the file and asks the daemon nothing.
  A call without the token is nobody's, or the Slayer's under `trust = "none"`, and never the
  seat's. The seat stays taken until `maykr seat leave` is run again, as the Slayer then.
- `maykr logout` in a taken terminal gives back the token of the seat. It neither uses nor
  removes the login of the device.
- Only `maykr` asks which terminal it runs in. The HUD, started in a taken terminal, calls with
  the Slayer's login as before: a person looks at it.
- When the token cannot be kept, the CLI gives the seat back with that token, and says whether
  the daemon took it back.
- `maykr seat take` prints the seat, the Arena, the terminal, the tracker, the text of the role
  and four lines on what differs by hand. It prints no mail and names `maykr inbox`.
- The text of the role is what a session of the daemon is told: the house text, then the role
  file (`launch::told`).
- The daemon looks for the terminal with the mux as it is, not with the launcher in front.
- `maykr seat take` is a command of the Slayer. `maykr seat leave` is for both.

## Decided (please confirm)

- A Session the Slayer opened ends with its terminal, or with `maykr seat leave`. A report only
  finishes the summons. The manifest says that a Session ends with its report.
- Onboarding does not take the seat by itself. It is one more command.
- While the daemon's own session of the role works, `seat take` is refused until it has reported.
- Right after that report, `seat take` is still refused until the program is gone. The Slayer
  asks again a few seconds later.
- The session in a taken seat may not steer and may not answer decisions, like every session.
  The Slayer uses the browser or another terminal.
- After the terminal closes, the daemon starts its own session of the role at the next wake.
- The harness quits and the terminal stays open: the seat stays taken, nothing is typed into the
  shell, and the Slayer gets the notice that exists for a pointer that could not be typed.
- A taken seat does not hold up a tool upgrade. While the upgrade runs its writes are refused,
  like everybody's. The design had it the other way round; the critic turned it.
- A second `seat take` from the same terminal is allowed and gives a new token.
- The session in a taken seat runs without the role's limits and without shims. Its harness can
  do what the Slayer's shell can, a push past the gate included. The text of the role is the
  only fence: the guard is not asked either, since that session runs on the Slayer's own settings
  (`docs/port/guard.md`).
- The names are `take` and `leave`. Claim and release mean beads here.
- A dot is no sign of a terminal's name for the CLI. Rex uses none today.

## Open

- There is no list of the seats taken by hand. A refusal names the terminal that holds a seat.
- The house text and the role file say that a report ends the Session. `seat take` prints four
  lines that say what differs. A guide for the role (port `guide`) could say it in one place.
- Nothing removes the file of a terminal that was closed without `maykr seat leave`. Its token is
  dead, so the files only pile up. A server that starts again brings a terminal back under its
  name: commands there are refused then, and the refusal names `maykr seat take` and
  `maykr seat leave`.
- An older `maykr` in a taken terminal does not know the file and calls as the Slayer.
- `MAYKR_PROJECT` set to another Project in a taken terminal: every command of the seat is
  refused with `other_project`, as for every session.
- A terminal on an Arena that is another host was not tried. The design left it out.
- With a person at the input box a draft is the normal state. Pointers will often wait.
- The rule file does not refuse a rule with the id `by-hand`. The sweep would take the token of
  a session of such a rule for the token of a seat that was left, and end it. No rule of the
  default set is called so. The check belongs into `maykr-core/src/rule/validate.rs`, which
  this port did not touch.
- `maykr seat leave <seat>`, typed in the terminal that holds that seat, gives the seat back and
  keeps the file. That terminal answers `dead_token` until `maykr seat leave` is typed there.
- `maykr logout` in a taken terminal ends the token of the seat, and the ledger keeps the seat
  taken. The daemon starts no session of its own for it, and types its pointers to a session
  that cannot fetch them, until `maykr seat take` or `maykr seat leave` is typed. The refusal
  there says that the seat is not held any more. That is not so yet.

## What needs the real world

No secret is needed. On the daemon's host, with the Slayer's own Rex server and a harness that
is logged in:

- that the harness hands `REX_BLOCK` to the commands it runs;
- that the program Rex names in front of the terminal is one of the processes above such a
  command. On a private server the script in front was named `bash`, with its own process number;
- that a look by the daemon changes nothing on the Slayer's screen. The script attaches to the
  Slayer's session to read the terminal;
- one real pointer into an empty input box, and none into a draft;
- how often pointers wait on a draft in the first week, and how many notices that brings.

## For MANIFEST.md and PLAN.md

Not written there. Proposed:

- MANIFEST, vocabulary, **Session**: "A Session the Slayer opened by hand and seated with
  `maykr seat take` ends with its terminal or with `maykr seat leave`. Its reports finish
  summons."
- MANIFEST, facades: `Terminals` beside `Mux`, with the adapter `mux-rex` and the fake.
- MANIFEST, commands: `maykr seat take`, `maykr seat leave [<seat>]`; verbs `seat_take`,
  `seat_leave`; codes `no_terminal`, and `in_use` for a seat.
- PLAN, step 12f: the "Open" on the session that onboards is done by this port. The decisions
  and the open points above belong under it.

## Checks

See the hand-back of the branch for the four checks and their exit codes.

Mutation-tested by hand, each mutation put in, the tests run, taken out: the rules of the
engine, eleven of the API, fifteen of the client and the CLI, and three seams (the look at the
program in front in the Rex script, the name of the variable, the wiring in the binary). Every
one was caught by a test.

A second pair of eyes did the same again, with 105 single mutations over the engine, the API,
`Seating`, the Rex side, the ledger file, the client, the CLI and the binary. 28 of them were
held by no test:

- 20 have a test now. Two of them matter most. Nothing is typed once another program is in
  front, also where the screen still stands as it was seen: the contract case passed without
  that check in the Rex script, because the screen changes when the program leaves. And the
  binary hands a take the processes above it and its checkout: without them no take finds its
  terminal, and the test of the binary looked at the name of the terminal alone.
- One was a condition that decided nothing. It is gone.
- Six cannot turn a test red alone. Five are one of several checks for one thing, and only all
  of them taken out do: the full name of a terminal (three checks), the look only while the
  program is in front (two), the file of a seat never read for a session of the daemon (two).
  The sixth is `Seating` at the sweep: a token by hand is passed over before the mux is asked.
- One has no test: a block of the mux that is no terminal. The bench opens none.

It found one defect. `maykr seat leave` with a file that cannot be used went to the daemon
without a token. Under `trust = "none"` such a call is the Slayer's: it gave back the
coordinating seat of the Project, whichever terminal held it. See "Decided".
