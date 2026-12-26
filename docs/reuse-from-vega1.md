# What vega 1.0 has that maykr can reuse

Written 2026-12-23 from a read of `../vega` at `0fc1f92d`. Nothing there was built or run.
Verdicts: **copy** (fits a 2.0 contract nearly as is), **adapt** (logic right, wiring not),
**design only** (reuse rules and lessons, not code), **leave**. Sizes are lines of Rust unless
said otherwise. Where only a design doc or a module header was read, the section says so.

## Highest value

1. `crates/vega-shim` (466 lines): find the real tool, block recursion, exec unchanged. Copy.
2. `plugins/post/src/delivery.rs`: the pointer rules as a state machine without I/O, 38 tests. Copy.
3. `crates/vega-herdr/src/draft.rs`, `dialog.rs`: draft guard and dialog kinds from screen text. Copy.
4. `plugins/secrets/src/git_credential.rs`: App JWT to a one-repository token, as a git helper. Copy.
5. `vega/src/generations.rs`: versions side by side, atomic switch, journal, rollback. Adapt.
6. `plugins/mux/src/worktree.rs`, `worktree/hooks.rs`: `wt switch` with hooks run in line. Adapt.
7. `plugins/gate/src/segments.rs`: a verdict bound to the diff, reused at landing. Design only.
8. On Rex, 1.0 held automatic pointers on purpose: no guarded write. 2.0 plans to type there.

## 1. Shims

- Where: `crates/vega-shim/src/lib.rs` (466, needs only `memchr`); `shims/git` (158), `shims/gh`
  (172), `shims/bd` (771); `shims/activate.sh` (26 lines of sh). Rules:
  `docs/design/agent-tooling-principles.md` P2 to P4.
- What: `resolve_real` walks `PATH` and skips its own directory, hard links to itself and any
  other vega shim build (a signature string in the binary). `enter` sets a per-tool marker with
  the pid and counts hops (limit 8); a loop ends with exit 126 and a stderr line. `exec_real`
  replaces the process, so stdout, TTY, signals and exit code are the original's. `first_time`
  gives a hint once per session. `activate.sh` puts the shim directory first on `PATH` only in a
  non-interactive shell with an agent marker. `shims/git` catches a panic in its own check and
  lets the push run with one stderr line; `shims/gh` denies with exit 1 and names the replacement.
- Tests: 5 in the crate; `shims/git/tests/recursion.rs`, `shim.rs`, `shims/bd/tests/recursion.rs`
  (two shims on `PATH`, wrapper loops, hard links, no real tool); `shims/activate.test.sh`.
- Verdict: **copy** `vega-shim` and `activate.sh` into the shim crate of step 10. **Adapt** the
  shims themselves: 2.0 asks the daemon, 1.0 decides locally. **Leave** `shims/bd`: it routes
  to 1.0's sync and does not deny.
- Comes along: `session_id`, `pane_key`, `is_pane` know the old multiplexer's ids; `shims/git`
  links the whole `vega-gate` crate. Activation is installed per harness by `plugins/config`
  (a session-start hook for Claude, zsh startup files for Codex); 2.0 loads none of the user's
  hooks, so `PATH` must be set in the launch environment.

## 2. Pointer delivery into a terminal session

- Where: `plugins/post/src/delivery.rs` (1774, half of it tests), `native_relay.rs` (441, the
  loop that types), `terminals.rs` (`send_hc_with`, `send_guard`), `quota.rs`;
  `crates/vega-herdr/src/draft.rs` (241), `dialog.rs` (198).
- What: `Delivery::decide(pane, unread, ack floor)` answers Type, Read or Wait. Free (`idle`,
  `done`) gets a pointer; `blocked` and `unknown` wait; parent and peer mail is also typed while
  `working` (the harness queues it), never while `blocked`. One line carries the unread count.
  No second line until the session worked again or its ack floor moved. A pointer unread for
  five minutes is repeated once; after an overload it backs off 2, 5, 15 minutes, then holds.
  A closed session with unread mail becomes one bounce per sender. State survives a restart.
- Draft guard: `draft(screen)` answers None, Text, Opaque or Unknown for Claude Code, Codex and
  pi; the relay types only on None, and a failed read is never "empty". It tells Claude's dim
  suggestion from typed text by the dim attribute; on a plain-text read it fails closed.
- Dialogs: status `blocked` is the gate; `dialog::classify` names the kind from the text.
- Bound to the old multiplexer: the status per session, the turn counter and `Guard::IfIdle`, a
  send the multiplexer itself refuses when the session is not idle
  (`terminals::automatic_pointers()` is false without it). Not bound: `decide`, `draft`,
  `classify`, `quota`.
- Tests: 38 in `delivery.rs` (they cover `draft` too), 3 in `dialog.rs`, 9 in `quota.rs`.
- Verdict: **copy** `delivery.rs`, `draft.rs`, `dialog.rs` beside `vega-engine`. **Adapt** the
  loop: 2.0's `Engine` calls `mux.send(pointer)` without status or screen
  (`crates/vega-engine/src/engine.rs`), and the Mux facade has neither a screen read nor an
  agent status. **Leave** `native_relay.rs` (NATS key-value store, registry, pause files).
- Comes along: unread count and ack floor come from the NATS stream; in 2.0 from the work store.

## 3. The multiplexer interface and its Rex backend

- Where: `crates/vega-herdr/src/mux/mod.rs` (434: trait `Mux`, `Caps`, `Guard`, `Events`),
  `mux/rex.rs` (875) and `mux/rex/*.rs` (654), `docs/design/mux-decoupling.md` (571, the
  capability and operation map against API revision 31).
- What: the Rex adapter reads the screen with `terminal.format` plus `blob_read` (plain text),
  reads status from `terminal.program_status` (OSC 7501: idle, working, done, blocked, error,
  else unknown), sends paste then Enter on one connection and never replays an uncertain send.
  It acts on its own host only; another host is reached through that host's daemon.
- The map says for Rex: `atomic_idle_send` false, so automatic pointers are held; "a screen
  read or `terminal.input_mode` cannot close that race".
- Tests: `crates/vega-herdr/tests/mux/rex_contract.rs` (640) against a fake `rex`. The doc says
  input, spawn, exit and events were never run on a real server (vega-105f.19.4 open).
- Verdict: **design only** for trait and map: 2.0's `mux-rex` passed its contract on real rex
  1.0.1. **Adapt** two pieces into it when the facade grows them: `read` (`rex.rs:504`) and
  the status mapping (`rex.rs:129`, `:185`). **Leave** the sidecar store and the events stream.
- Comes along: `vega-herdr`'s `state`, `platform`, `Failure`; the host registry lives in NATS.

## 4. Git credentials for agents

- Where: `plugins/secrets/src/git_credential.rs` (431), `git_credential/tests.rs` (9 tests),
  `plugins/secrets/tests/git_credential.rs` (5 tests), `docs/design/sentinel-git-credentials.md`.
- What: a git credential helper. `get` checks HTTPS, `github.com` and an exact `owner/repo`,
  then pipes the request over ssh to a forced command on the admin host. There
  `Policy::authorize` checks caller and repository, `jwt` signs RS256 in memory, `mint` asks
  for a token for that one repository with `contents: write`, and the expiry is checked.
  Nothing is cached; every failure is closed and value-free. Tests make their key at run time.
- Verdict: **copy** parsing, policy, `jwt`, `mint`, `check_expiry` and the tests into the Forge
  adapter. **Adapt** the transport: the minter can sit behind 2.0's API instead of ssh.
- Comes along: `crates/vega-secrets` (844; age ciphertext per secret, one identity per host)
  holds the PEM; `jsonwebtoken`, `ureq`, `time`. 2.0 also wants the branch's CI result; 1.0's
  token asks for `contents: write` only.

## 5. Gate

- Where: `plugins/gate/src` (about 3770): `segments.rs`, `push.rs`, `record.rs`, `start.rs`,
  `verdict.rs`; `plugins/gate/tests/cli.rs` (25 tests), `segments.rs` (7); `docs/design/gate.md`.
- What: 1.0's gate is a review by another model before a push, not a check run. Its key is a
  hash of the diff of the configured paths (index lines dropped) plus config and rubric at the
  target. A pass on a branch is found again when the coordinator pushes the merge, and survives
  a rebase that changes no line. A new head replaces the running review; a late verdict cannot
  apply to it. `push::decide` is the push guard: only `git push`, every updated branch, fail
  open on its own errors, a recorded skip. The project check is an argv in `.vega/land.toml`,
  run by `vega uac land`; `scripts/check-stamp.sh` reuses a pass only for the same clean tree.
- Verdict: **adapt** `push.rs` (argv parsing, destinations) for the push shim. **Design only**
  for the key: 2.0 binds a verdict to (bead, head, base), 1.0 to the change. **Leave**
  `start.rs` (the reviewer machinery).
- Comes along: verdicts are beads written with `bd`; reviewers run in the old multiplexer.
  Read: the doc, and `segments.rs` and `push.rs` by outline; `start.rs`, `verdict.rs` not read.

## 6. Worktrees

- Where: `plugins/mux/src/worktree.rs` (213, 4 tests), `worktree/hooks.rs` (358, 2 tests),
  `plugins/uac/src/land/prune.rs` (451, 16 tests), `githooks/wt-guard` (60 lines of sh, with
  `wt-guard.test.sh`).
- What: `wt_switch` runs `wt -C <repo> switch [--create] <branch> [--base] --no-cd --format=json`
  and never `--yes`: approving a Project's hooks stays with the human, and "needs approval"
  is its own error. With setup hooks it passes `--no-hooks` and runs each phase with
  `wt hook <phase>` under a 90 s deadline, so the worktree is ready before the session starts.
  Prune removes only through `wt remove --foreground --format=json`, only clean worktrees with
  no session in them, and keeps what it cannot prove. `wt-guard` is a post-checkout hook that
  prints the fix when a worktree was made without `wt`.
- Verdict: **adapt** `worktree.rs` and `hooks.rs` as the worktrunk adapter (replace `Failure`,
  drop the builder call). **Copy** `wt-guard`. **Adapt** prune's checks for cleanup.
- Comes along: prune reads the live session inventory of the old multiplexer.

## 7. Install and upgrade

- Where: `vega/src/generations.rs` (1286), `public_dirs.rs` (440), `vega/tests/generations.rs`
  (30 tests), `vega/help/install.md`, `scripts/install-cli.sh`, `crates/vega-build` (189, 5
  tests), `docs/design/single-binary.md`, `docs/design/upgrade.md`.
- What: a build is staged in `generations/<id>/`, smoke-tested there and selected by an atomic
  rename of one `current` link. A journal finishes or undoes a publication that was cut off.
  Rollback of one name or all; three generations and seven days are kept. Ownership of a file
  found in place needs a receipt, identical bytes or an attestation. A running daemon re-execs
  at a quiet point and hands its lock and delivery state on (from the doc; code not read).
  `vega-build` stamps `<ver> (release, <sha>)` or `<ver>-dev (...)` from git in `build.rs`.
- Verdict: **adapt** the generation store for the Tool facade (the version before stays on
  disk) and for 2.0's own binaries. **Copy** `vega-build`. **Leave** the flat-install
  migration, attestation and compatibility names: 2.0 has no old install.
- Comes along: `scripts/install-receipt.py` (Python), mise.

## 8. CLI conventions

- Where: `crates/vega-plugin/src/lib.rs` (445, 7 tests: `lint_guide`, `assert_guide`),
  `scripts/cli-contracts.py` (102 lines of Python) with `tests/cli-contracts/*.json`,
  `scripts/inline-md.test.sh`, `Failure` and `print_failure` in `crates/vega-herdr/src/lib.rs`.
- What: each binary's `--help`, `--skill`, `--version`, unknown command and bad flag are run in
  an empty environment and compared with a reviewed fixture; a refresh is a deliberate command.
  Texts over 15 lines live in `.md` files and are embedded. An error is code, message, hint.
- Verdict: **adapt** the fixture check (rewrite in Rust; 2.0 has no Python). **Copy**
  `lint_guide` if 2.0 serves guides. **Leave** output helpers: 1.0 has no shared TOON module.

## 9. Roles and briefs

- Where: `docs/design/uac-role.md` (150), `docs/design/uac-rules.md` (53), the sentinel footer
  in `plugins/mux/src/unix.rs` (`footer_text`), `.beads/PRIME.md` (60), `plugins/mux/src/hook.rs`.
- Not yet in `crates/vega-daemon/roles/*.toml`: report once, and failure is never only prose;
  no acknowledgement or progress mail; follow-up work becomes a bead linked `discovered-from`;
  a brief is self-contained (target, scope, constraints, done-when); never rebase pushed
  history; never raise timeouts or weaken assertions to get a gate green; never approve a trust
  or permission prompt; a close reason names what changed, each gate's real result, the commits
  and the follow-ups; notes are appended, never replaced. A session without a human must not
  open a question dialog: `hook.rs` denies it and names the command to ask with.
- Verdict: **design only**. The texts name 1.0 commands throughout.
- How large a model: `bead_tier` in `crates/vega-herdr/src/steering/tier.rs` (37) and the policy in
  `plugins/mux/help/spawn.md`. A `tier:` label on the bead wins; two or an unknown one are an error.
  **Adapt** (done, `docs/port/tiers.md`). Not taken: a tier from the kind of the bead, a reason that
  must be given for flagship, the note on the bead before a start.

## 10. Steering and the Work view

- Where: `docs/design/beads-steering.md` (317), `plugins/post/src/steering.rs` and
  `steering/*.rs` (about 6000 with tests), `crates/vega-api/src/lib.rs` (`ProjectCardV1`),
  `docs/research/beads-tui.md` (the survey behind the btui fork).
- What: preview is a durable event; apply sends its id and rechecks revision and member set.
  A `steer:*` label without a matching event is a conflict: shown, and it blocks dispatch and
  landing; the last hold stays until resolved. `steering.get` returns `BoardV1` (card,
  Decisions, Ready, Active, Held) or `TicketV1` with the reason a ticket cannot run. Dispatch
  limits: two slots, eight starts per UTC day, 20 % quota headroom; unknown capacity blocks.
- Verdict: **leave** the code: 2.0's steering is built, and its go covers later children where
  1.0's did not. **Design only**: the conflict rule for label edits that went around the
  daemon, and `BoardV1`/`TicketV1` as the starting shape for step 12.
- Comes along: a SQLite journal, the vegad socket, `bd`. Only the design doc and the file list
  were read. The btui fork is not in this repository.

## 11. Session lifecycle lessons

- Where: `docs/design/vegad.md` ("Supervision", "Hygiene"), `plugins/post/src/supervise.rs`
  (886, 19 tests), `quota.rs` (9 tests), `hygiene.rs` (485), `crates/vega-herdr/src/launch.rs`
  (1060, 19 tests) with `docs/design/launch-trust.md`, `crates/vega-transcript` (650).
- Rules: absence proves nothing (no status or an unchanged screen is "unverifiable": wait or
  inspect, never stop, retry or clean up). A turn that ends on a rate limit looks like silence
  and needs another next step; it is read from the last eight lines above the input box. A
  report sent before the newest brief is stale. A new worktree makes the harness ask for
  folder trust and the session sits at a dialog, so 1.0 writes the trust entry before launch.
  A Codex session stops at "Hooks need review" after any hook change. The daemon reports stale
  items once a day and never cleans up by itself.
- Verdict: **design only** for supervision and hygiene. **Copy** the `quota.rs` classifier.
  **Adapt** the trust writing of `launch.rs` into the harness adapter. **Copy**
  `vega-transcript` (no multiplexer dependency) when an end reason is read from the log.
- Not found: a postmortem or incident document. Lessons sit inline in `vegad.md`,
  `pane-control.md` and `gate.md`. Of `supervise.rs` and `hygiene.rs` only the headers were read.

## 12. Other

- `output_within` in `crates/vega-herdr/src/lib.rs`: a bounded subprocess that drains its pipes
  and kills the process group at the deadline. **Copy** for `ArenaExec` and the adapters.
- `plugins/history` (354, 6 tests) with `docs/design/history.md`: events copied into a store of
  their own, read and exported through filters. **Leave**: a work store keeps every change already.
  **Design only** for the rule: every filter that is given must hold, and `since` is inclusive. For
  a span **adapt** the checks of `crates/vega-schedule/src/when.rs`: `parse_duration` in
  `plugins/post` panics when the last character is not ASCII, and overflows on a long number.
- `crates/vega-ci-watch` (2888): one poller per host, conditional requests, a verdict per head.
  **Adapt** for the Forge's "CI status for a head".
- `plugins/uac/src/land.rs` (965, 31 tests) and `docs/design/orchestration.md` "UAC landing
  contract": frozen head, receipts, resume without repeating a merge, three push attempts.
  **Design only** for the Forge's `land`; read in the help text, not in the code.
- `plugins/notify` (2596 with its tests) and `docs/design/notify.md`: what tells the Slayer that
  something waits. **Copied** for the Bell: `minutes` and the comparison of `is_quiet`
  (`src/routing.rs`), `strip_controls` with its test (`src/main.rs`). **Design only**: the rules and
  the times. **Leave** the rest. It never rang a phone, so the times were agreed and not tried.
- `docs/design/triton-builder.md`, `docs/design/secrets.md` (grants for a key-poor Arena):
  **design only**; headings read.
- `plugins/browser` and `shims/agent-browser` (about 11,000 together): **design only**. Two facts
  about the tool were taken, no code (`docs/port/browser.md`): a launch knows whose browser it is,
  and 1.0 had to find out. The shared signed-in browser with its relay (`dev/proxy.rs`,
  `dev/shared.rs`, `dev/wire.rs`) waits for an Arena with a desktop.
- `vega/src/statusline.rs` (1250, 5 tests): the line of a Session in 3 ms, with no child process.
  **Adapt**: names, bar and branch by hand, the branch reader's test as it is; the rest stays there.
- **Leave**: `plugins/bd`, `crates/vega-bd-sync`, NATS post and registry, the catalog of lanista,
  capacity, janitor, theme, uber, Windows.
