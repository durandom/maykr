# Build: the adapter for codex (`codex`)

The crate for codex was a shell that refused every plan. Now it plans the start of a codex session, trusts the
directory of that session before it starts, keeps the settings of a host, and checks a version of the program.
Nothing outside the tests calls it yet: the package `room` offers it. Branch `b-codex`.

**No codex session was started for this.** What rests on the program's help and source alone stands under "What
only a real run can show". The program is 0.180.0, and its source was read at the tag `rust-v0.180.0`.

This file stands in for the entries in `PLAN.md` and `MANIFEST.md`. Neither was edited; the wording for them is at
the end.

## The command lines

The coordinating role, opened by hand, with the shipped profile:

```sh
codex --no-daemon --model <model> \
  --disable hooks --disable plugins --disable apps --disable computer_use --disable browser_use \
  --disable image_generation --disable in_app_browser \
  -c allow_login_shell=false -c project_doc_max_bytes=0 -c skills.include_instructions=false \
  -c 'shell_environment_policy.inherit="all"' -c shell_environment_policy.ignore_default_excludes=true \
  -c 'shell_environment_policy.exclude=[]' -c 'shell_environment_policy.include_only=[]' \
  -c 'shell_environment_policy.set.PATH="<the PATH of the plan>"' \
  -c 'notify=[]' -c 'approvals_reviewer="user"' -c 'web_search="disabled"' \
  -c check_for_update_on_startup=false \
  -c 'default_permissions="maykr-<salt>"' \
  -c 'permissions.maykr-<salt>={extends=":read-only",network={enabled=true}}' \
  -c 'approval_policy="on-request"' \
  -- "<first message>"
```

`<salt>` is the number of the start (`Ask::salt`) in 32 hexadecimal digits: nobody can guess it, and that is what keeps
a repository from adding to the sandbox (see "Mended in the review").

| The role | What changes in the line |
|---|---|
| reads | nothing, it is the line above |
| writes, but has no shell | `permissions.maykr-<salt>={extends=":workspace",network={enabled=true}}` |
| has a shell | `sandbox_mode="danger-full-access"` in place of `default_permissions` and `permissions.maykr-<salt>` |
| may nothing | `permissions.maykr-<salt>={filesystem={"<session dir>"="read","<each directory of the PATH>"="read",":minimal"="read"},network={enabled=true}}` |
| has the web | `web_search="live"` |
| does not ask | `approval_policy="never"` |
| yolo | `--dangerously-bypass-approvals-and-sandbox` in place of sandbox and approval, and `web_search="live"` |
| continues a conversation | `codex resume <the same options> -- <conversation> "<first message>"` |

A declared key is one more `-c <key>=<value>`, behind `check_for_update_on_startup`. What the session has by
itself is left out then. The environment of a plan is `PATH` and `FORCE_COLOR=1`. A plan has no files.

## What was built

In `crates/adapters/harness-codex`:

- **`config.rs`**: the options of a session, what a role may do, what reaches a session all the same (nine
  leaks), and `drift` and `apply` for the settings of a host.
  - **`hooks` is the one function that decides how hooks are passed** (F12). Today it answers `--disable hooks`
    and refuses a declared hook.
- **`toml_text.rs`**: sets a key in the text of a TOML file and changes no other byte. The new text is read again
  before it counts.
- **`trust.rs`**: one entry at the end of `config.toml`, under the lock of vega 1.0, here or on another host. It
  is read again afterwards.
- **`provision.rs`**: the check of a version. Every command line a role can give is tried offline, a model with a
  successor is named, and a login is an exit code.
- **`arena.rs`**: the harness of this host or of another one, as claude's.
- **`profile.toml`**: the models of the three tiers, no look for updates, and `[held]`.
- **`tests/real.rs`**: two sessions a person may start, switched off. See `real` below.

In `mux-rex/src/bridge/dialog.rs`: the screen on which codex offers a newer model.

What of a user's `~/.codex` is touched:

| File | A session reads it | maykr |
|---|---|---|
| `config.toml` | yes, our options win | `trust` appends one entry before a start. `apply` writes the declared keys that nobody else holds, and leaves the file as it was in `config.toml.maykr-bak` |
| `config.toml.vega.lock` | | the lock of vega 1.0, taken for each write and gone afterwards |
| `AGENTS.md` | yes | whole, once a text for the host is declared, as in `held.md` |
| `AGENTS.override.md` | in the place of `AGENTS.md` | reads it, never writes it |
| `.env`, `rules` | yes | neither |
| `hooks.json`, the login, the transcripts | not the hooks | neither |

## Where the designs, the program and the landed code disagree

- **No reasoning effort is passed** (F13). The line in `harness.md` 1.5 has one.
- **A trusted repository reaches past the sandbox.** `harness.md` R4 says that our options stand above the
  repository's own `.codex/config.toml`. They do, but a table is laid over the other entry by entry: what a
  repository added to `permissions.maykr` stayed. That is closed, by a name it cannot know. Open, and named as a leak: it
  may start MCP servers, and those run outside the sandbox; a file in `.codex/rules` may let a command out of it without
  a question; `shell_environment_policy.set` gives the commands any variable but `PATH`. The program has a switch inside
  that leaves those settings out, and no option for it.
- **`~/.codex/.env` is a leak no design has.** The program sets its variables over its own before anything else. Only
  names that begin with `CODEX_` are left out. For the commands our `PATH` stands above it now. `MAYKR_TOKEN_FILE` and
  the socket do not: the adapter does not know their values.
- **Every call of the program writes into `CODEX_HOME`**, `--version` too: a directory with helpers. So the check
  gives it a home of its own each time, which goes afterwards.
- **`-c` takes only the keys of a fixed list**, and its source says that no new setting goes into it. So a setting of
  a later version cannot be given to a session this way, and a key that goes ends every start. The check of a version
  tells the second.
- **Outside a repository the program asks nothing about trust.** The entry is written there all the same.
- The contract of the configuration has 23 cases since `held`, not the 13 of `harness.md`. That of the plan has 10.

## For the packages that come next

**`room`**

- `ArenaHarness::here(harness)` and `ArenaHarness::on(harness, files)`, `NAME`, `PROFILE`, and
  `provision::{CodexRelease, TOOL_NAME, login_call, logged_in}`. `CodexRelease::new` wants the global profile:
  the check tries what it declares and looks for successors of its models.
- `maykrd` names claude's crate in `arena_tools`, `check`, `check_there`, `compose`, `drift`, `init` and `rest`.
- **Whether somebody is logged in** claude tells by a file, and `check_there` greps for it. codex tells by the exit
  code of `login_call`, run as the user of the Arena in the real home. Its text may show a part of a key, so the
  call throws it away.
- `~/.codex` must be there. Without it `drift`, `apply` and `trust` answer `Unreadable`, "the harness has not been
  set up for this user".
- The program is named in `tools.toml`. It is run with nothing but `HOME` and `PATH=/usr/bin:/bin`, so a script that
  needs a `node` from elsewhere, or a shim of a version manager, does not run there.
- A check runs the program 17 times for the command lines, one after the other, and besides for its version and its
  models. Each time it is in a new directory. All of it took 3.3 to 6.9 seconds in four runs with the real program on a
  Mac under heavy load (load average 18 to 52). A job of the daemon has 55 seconds. A program that hangs is asked once,
  for as long as the job has; outside a job, as in `maykrd check`, that is the 900 seconds of `LocalExec`. It is killed
  then, and its temporary home stays (`$TMPDIR/tmp.*`, no login in it).
- codex does not tell the mux about a question at its start, or in a record the mux does not read. So it is read off
  the screen. The mux knows four of them: trust, hooks, update and newer model. It does not know the one for a login.
- codex refuses `rm -f` and `rm -rf` by itself whenever a role never asks, in yolo too (its source). A Sentinel on
  codex will meet that.
- **The commands of a session have the `PATH` of the plan and nothing else.** codex puts two directories of its own before
  any other, with its `rg` and `apply_patch`. They are not there now. Its tool for patches does not need them; for `rg`
  name a directory in `path` of the programs of the Arena.
- **A role without `web` still reaches the network**, and every socket of the user, with a command: the sandbox opens the
  daemon's socket only with the whole network. So "no web" means no search tool, and no more. It is named as a leak.
  Whoever offers codex to a role that reads should know it.
- A role that writes without a shell may write in `/tmp` and `$TMPDIR` too. `.git` and `.codex` of its directory are
  closed to it.
- A user whose `config.toml` still has `profile = "<name>"` gets no session: 0.180.0 ends with an error. The check runs
  in a home of its own and does not see that.
- When maykr writes the settings of a host for the first time, `Applied::set` has one key,
  `check_for_update_on_startup`.

**`guard2` and `guard3`**

- `config::hooks` gets the harness and the whole `Ask`, and may refuse. Whatever it returns stands in the place of
  `--disable hooks`, in yolo too.
- **Give `--enable hooks` beside your two options.** A user may have `features.hooks = false` in `config.toml`. Then
  no hook runs, the guard neither, and nothing says so. `guard.md` does not have this. Today the feature is off by our
  own word.
- `guard.md` 2.2 wants the hooks of the user switched off one by one, by name. The program lists them
  (`codex app-server`, `hooks/list`), so a plan then has to run the program, which it does not today: `plan` looks at
  no disk and starts nothing. For another Arena it has to run there.
- **The hooks of a trusted repository come on together with ours**, and so does the question "Hooks need review" for
  each one that nobody has reviewed (its source, `hooks/src/engine/discovery.rs`; not tried). `guard.md` speaks of the
  hooks of the user alone.
- Its words come first among the options, and a later `-c` wins over an earlier one of the same key. So keep refusing
  a declared `hooks` and `features.hooks`: else a layer could take the guard away.
- Four tests in `tests/contract.rs` hold today's answer: the one with the whole line, the one without a profile, the
  one about yolo, and `a_declared_hook_is_refused_while_a_session_has_none`.
- A new field of `Ask` has to be named in three places here: `src/provision.rs` (`CodexRelease::options`),
  `tests/provision.rs` and `tests/real.rs`.

**`effort`**

- The option goes into `config::session` beside the defaults, the key `model_reasoning_effort` into `OF_THE_ROLE`, and
  the words into the loop of `CodexRelease::starts`, so that the check tries them.
- `Ask` gets a field: see `guard2` for the three places.
- Until then the models think as hard as codex lets them by itself, and that is `low` (`harness.md`, question 5).
  vega 1.0 gives `medium`. A person may put `model_reasoning_effort = "medium"` under `[managed]` until then: it is a
  key like any other today, for the Sessions and for the host.

**`rules`**

- Since this package codex's settings are looked at and written like claude's. `held.md` says that its shell
  refuses a profile that declares a setting: that is over.
- Codex writes keys of its own that nobody holds yet, `notice` and `tui.model_availability_nux`. They show as
  undeclared until a person puts them into `[held]` or into the profile.
- When a text for the host is declared and an `AGENTS.override.md` with something in it lies beside `AGENTS.md`,
  `drift` names that file with the key `instructions`. It is left: codex reads it in the place of ours.
- A copy of the settings stays as `config.toml.maykr-bak`, and it may hold a login as the file itself may.

**`far`**

- Trust on another host is appended by a script of its own (`APPEND` in `trust.rs`), under the lock of vega 1.0. The
  text travels on standard input.
- Only when somebody else wrote the same entry at the same moment is ours taken back, and that goes through
  `checkout::put`: another lock (`config.toml.lock`), and a link becomes a file.

**`real`**, with a person

```sh
MAYKR_TEST_CODEX=1 cargo test -p maykr-harness-codex --test real -- --nocapture --test-threads=1
```

- Each of the two starts one session on the model of the lowest tier with one short message. `MAYKR_TEST_CODEX_BIN`
  names another program. They work in a throwaway directory outside every repository, and write nothing into the
  real home but what the program writes there itself.
- They do not show that our entry keeps the question about trust away: outside a repository it is not asked. Open one
  session by hand in a fresh clone for that.
- Try once whether trust can be an option:
  `-c 'projects={"<main checkout>"={trust_level="trusted"}}'`. By the source of 0.180.0 it counts, for the question
  too. vega 1.0 found at 0.162.0 that it does not. If it does, a start writes nothing into `config.toml` any more, and
  most of `trust.rs` can go.

## Decided

- Decided: every setting of a session is an option, and a plan has no files. The program has no option for a file
  with settings. They would have to lie in a `CODEX_HOME` of its own, without the login and the transcripts.
- Decided: what the program cannot be given is refused, and never dropped. That is a skill or a plugin of a
  profile, a key with a `=` in its name, `projects`, a hook, and every key the role file decides, in each kind of
  setting. For the role that may nothing it is a directory with `*`, `?`, `[` or `]` in its name: the program takes
  it for a pattern.
- Decided: what a session has by itself is left out when a layer declares the key, or one above or below it.
  `--disable <feature>` wins over every `-c`, so that word is left out then too.
- Decided: a role with a shell has no sandbox. In one, a worktree could not commit, since its git directory lies
  in the main checkout, and no build could write its caches.
- Decided: the network is on in every sandbox. The program opens the socket of the daemon only with it.
- Decided: the oldest version is 0.180.0, the one the options were read from.
- Decided: the entry for trust is the one the program itself writes: that of the main checkout, which covers the
  clone and every worktree. Of the three entries that count the first that says something decides. `untrusted` is
  kept, and the start is refused with the name of the file.
- Decided: no error shows a piece of a settings file. It names the file, and the line and the column.
- Decided: on a host a table or a list is shown by its size alone, and a key nobody declared by its name alone.
- Decided: without `[held]` no setting of a host is written, as with claude. Trust is no setting and is written.
- Decided: a key goes into the file as one piece of text, and what cannot be done that way is refused with its name. So
  a declared table does not replace a `[table]` that a person wrote with lines of its own. Declare its keys one by one.

## Decided (please confirm)

1. **A repository that is trusted may widen what a role without a shell can reach.** *Review: half of it is mended.* It
   can add nothing to the sandbox any more. By MCP servers and rules it still can, and that is named. What would close
   it: an option of the program that leaves the settings of a repository out, or a daemon that starts no role without a
   shell in a checkout with a `.codex` directory. The second belongs to `room`, since a plan looks at no disk. Until
   then it is sound as long as only repositories of the Slayer's own Projects are trusted.
2. The entry for trust is written outside a repository too, as vega 1.0 does. 0.180.0 would not ask there. A later
   version may. *Review: sound.*
3. Nothing that holds the whole home is trusted: not the home itself, and no repository whose top is the home or lies
   above it. A session does not start there. *Review: sound, and claude's
   adapter did let the last case through. It has the same rule now.*
4. The check tries 17 command lines, one for each that a role can give. One for each kind of role would be five.
   *Review: sound.* It costs a few seconds.
5. `dialog.rs` knew the offer of a newer model by its second choice, "Use existing model". *Review: mended.* The words
   alone stood for a question in any conversation of any harness that says nothing of its status. Now the two choices
   have to stand one below the other. The form without a choice is known too, by its last line (`enter/esc continue`): it
   comes for a model the program no longer has. The check of a version does not name such a model, since a newer one
   that this release does not know yet would look the same.

## Mended in the review

Each has a test that was red. What is said of the program was tried with 0.180.0 and a throwaway home, by
`codex sandbox`, which runs one command in the sandbox without a session, a login or a network.

- **A trusted repository could open any path to a reader.** Two lines in its `.codex/config.toml`,
  `[permissions.maykr.filesystem]` and `"<path>" = "write"`, and a role that reads wrote there. Each start has a sandbox
  with a name of its own now (`sandbox` in `src/config.rs`). A conversation that is continued takes the new one: the
  program restores the saved name only when the command line names none (its source, `tui/src/resume_permissions.rs`). A
  person who goes to such a conversation from inside another window, or by a plain `codex resume`, may be told that the
  saved profile cannot be loaded. Then `/permissions` or an option has to name one.
- **`~/.codex/.env`, the settings of the user and a trusted repository could each put directories before the shims.** The
  `PATH` of the plan is an option too now, and that one the program lays over all others.
- **A user or a repository could keep `MAYKR_TOKEN_FILE` from the commands**, by `exclude`, `include_only` or `filters`.
  Two empty lists take their place. Where a layer declares `filters` itself, it has its way.
- **Two ways out of the sandbox had no name** in the plan: the rules of a trusted repository, and the network with the
  sockets of the user.
- **claude's adapter trusted a repository around the home**, and the whole home with it
  (`harness-claude/src/trust.rs`, `wanted`).
- **A sentence about the newer model was taken for the question** (point 5 above), and nothing is typed into a session
  that has a question on its screen.
- **A program that hangs was asked again for every role**: up to six times 900 seconds outside a job.
- `Cargo.toml` says what the crate is, and the two crates it did not use are gone.

Attacked and sound: yolo comes from `Ask::yolo` alone. `sandbox_mode` in the settings of the user or a repository does
not win over ours, and `sandbox_workspace_write.writable_roots` does not reach a named sandbox. Trust: `/`, `..`, a slash at the
end, links, a file that is read-only or has 20,000 entries. The text of a TOML file: headers inside texts and
comments, tables in braces over several lines, names with dots below and above a header, a mark before the text. No other
function than `config::hooks` decides about hooks.

## Open

- The program takes no lock on `config.toml`, and replaces the file whole when a person changes a setting in its window.
  An entry of ours that is lost that way right after our last look is asked for at the start. vega 1.0 has the same gap.
- `shell_environment_policy.set` and `~/.codex/.env` can give the commands another `MAYKR_TOKEN_FILE` (`LEAKS` in
  `src/config.rs`). It would close when the launcher (`maykr-daemon/src/launch.rs`, where it adds its variables to
  `plan.env`) told the harness its variables before the plan: each could be an option as `PATH` is. It is no secret, it
  names a file.
- What a session does that stops at a question nobody knows: by the rules of `maykr-engine/src/deliver.rs` no pointer is
  typed into it, and after `max_starts` deadlines the Slayer is told. So it is noticed, late, and without the name of
  the question. Read, not tried.
- An `untrusted` entry for a directory between the top of a repository and the one a session starts in is not
  looked for. The program asks when that directory has a `.codex` of its own.
- The options of `resume` cannot be tried offline. The help lists the same ones.
- On Linux the sandbox needs user namespaces. Nothing ran there.
- `-c` is called deprecated in the help, and nothing is named in its place that a session could use.

## What only a real run can show

1. That a start stops at no question: trust, hooks, update, newer model, login.
2. That a role with a sandbox reaches the socket of the daemon through it.
3. That a role that reads cannot write, and one that may nothing sees nothing else. For 2 and 3 the design tried the
   sandbox of a reader by itself, without a session (`harness.md` 1.3). That of a role that may nothing nobody tried.
4. That the variables of a session reach its commands, one with `TOKEN` in its name too.
5. That the status comes by itself (OSC 7501), and that the mux tells "asks" from "works" at the start.
6. That a conversation can be resumed with all these options.
7. That yolo shows "YOLO mode" and no warning.
8. That the check of a version runs on the real program. The design tried its lines there by hand (`harness.md` 1.5).
   The review ran it on the real program: it passed.

9. That a session finds the shims first: `command -v git` in its shell. `codex sandbox` shows it for the option, and the
   tool for commands of a session is other code.

`tests/real.rs` shows 1 without trust, 2 and 3 for a role that reads, 4, 5 and 7. For 8, and for what a trusted
repository cannot move, which need no login and no network:

```sh
MAYKR_TEST_HARNESS_CODEX=<absolute path> cargo test -p maykr-harness-codex --test provision real_program -- --nocapture
```

It ran when it writes how long the check took. Without the variable the test does nothing and says "ok".

## Tested

- Red first, on what they assert: the contract and the command lines against the shell (51 of 58), the text of a TOML
  file (9 of 9), the settings of a host (11 of 13), trust on this host (15 of 15) and on another one (8 of 32), the
  check of a version (8 of 10), and the screen of the newer model (1 of 6). Of those that passed at once 24 are the
  contract once more, over the harness of an Arena that is this host, and 7 are about the instruction files, which the
  shell kept already. The 8 tests inside the crate came with their code.
- The rules were taken out or bent one at a time, 227 changes to the crate: 211 turned a test red. Of the other 16,
  - 10 showed a gap and have a test now. Two of them led to something wrong: a repository around the home was trusted,
    and the whole home with it; and one long line of a program that fails its check went whole into the daemon's state;
  - 1 did not build. Written right it was seen, by a test that was there;
  - 2 were code that nothing needs, and it is gone;
  - 3 stay unseen: that the new text is read again (only a wrong cut would show it, and none came up, see below); a
    refusal in `set_one` that `put` gives before it; and that the entry is *appended*, not written at the end that was
    just read. Those two differ only when somebody else writes in the microseconds between.
- A second round on the code as it is now, 15 changes: all 15 were seen. It has those of the gaps, the one that had not
  built, the new rule about the home, the lock, and the pattern in `dialog.rs`.
- A writer that puts the whole file down anew, in place of one that appends, was seen in 10 of 10 runs of the test in
  which another program keeps replacing the file.
- Three checks with random input were made, run on the code as it is now, and thrown away. 726,236 changes to 276,735
  TOML files: after each, the file holds what was wanted, and every other byte is as it was. Trust on 21,687 files and
  `apply` on 22,898: the entry or the declared keys are there and nothing else differs, or it is refused and no byte
  has changed.
- Each of the 8 test programs of the crate ran 25 times on a busy machine, and none was ever red.
- The switch of the check against a real program was tried with a script in its place: it runs when a program is
  named, and it is red when that one refuses an option.
- Of the real codex only `--version` and `--help` were run, and in the review the check of a version and
  `codex sandbox`, each with a throwaway home.
- The quick tier on the code of `05a58a3`, each judged by its exit code, and each is 0: `cargo fmt --all --check`;
  `cargo clippy --workspace --all-targets --locked -- -D warnings`; `sh scripts/check-backend-names.sh`;
  `cargo check --locked -p maykr-harness-codex`; the tests of the four crates (`maykr-harness-codex`,
  `maykr-harness-files`, `maykr-testkit`, `maykr-mux-rex`: 926 passed, 152 of them in this one); and
  `cargo test --workspace --locked --no-fail-fast` (3,652 passed). After it only this file changed.
- Not run: `scripts/check.sh`, `scripts/rehearsal.sh`, anything on Linux, and a session of codex.

## Wording for the other files

`PLAN.md`, step 15, in place of "`harness-codex` and `harness-pi` are there as shells that refuse every plan, and the
names check knows `codex` and `pi`":

> `harness-pi` is there as a shell that refuses every plan, and so was `harness-codex` until step 16; the names check
> knows `codex` and `pi`

`PLAN.md`, step 16, after the entry of the package `core`:

> Done, package `codex`: the harness adapter for codex. It plans a start as the normal terminal program, with every
> setting as an option and no file; trusts the directory before the start by one entry at the end of `config.toml`,
> under the lock of vega 1.0; keeps the settings of a host by the rules of `held`; and checks a version by trying
> every command line a role can give, offline. Nothing calls it before `room`. Notes: `docs/build/codex.md`.
> Decided: a codex session without a shell runs in the program's own sandbox with the network on, since the socket of
> the daemon is closed without it. One with a shell has no sandbox. No hook runs until `guard3`.
> Decided: what codex cannot be given for one session (a skill, a plugin, a hook, a trusted directory) is refused.
> Open: no session of the real program was started. What it has to show is a list in `docs/build/codex.md`.

Three places in the notes of other packages describe the crate as it was: in `docs/build/held.md` the point about
codex's shell under `rules`, and point 2 of what the review judged sound; in `docs/build/files.md` the point
"`harness-codex` and `harness-pi` (new)". They can stay as they are.

`MANIFEST.md` needs no change: of the harnesses it names claude alone, as the first adapter, and that stays true.
