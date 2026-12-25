# Build: putting the harness files of a host right (`rules`)

`maykrd drift` shows how the harness files of a host differ from what is declared. The new `maykrd apply` writes
exactly that and nothing else, and a person starts it. The instruction file of every harness is now one plain
text of the configuration. Branch `b-rules`, on top of `core` and `held`.

This file stands in for the entries in `PLAN.md` and `MANIFEST.md`. Neither was edited; the wording for them is
at the end. Who owns what while vega 1.0 runs on the same host, and the steps on a host, are in
`docs/port/beside.md`.

## The texts

```
<config>/instructions.md        for every harness without a text of its own
<config>/harness/codex.md       for codex alone, in place of the one above
```

- A text is on the host byte for byte: `~/.claude/CLAUDE.md`, `~/.codex/AGENTS.md`, `~/.pi/agent/AGENTS.md`.
  Nothing is joined, and there is no line "managed by".
- It is what the person says to every use of the harness, with maykr or without. maykr gives it to no Session.
  codex reads its file in a Session all the same: a line like "stop and ask" would stop a Sentinel there. That is
  one reason for a text of its own.
- Without a text the file is the person's, and it is left alone.
- maykr never writes a text. `maykrd check` has the command that makes a file its own source.
- **A text that names a product of ours is refused, with file and line.** That is the word vega, vegad, maykr or
  maykrd in any case, or a name that starts with `vega_` or `maykr_`. So is an empty text, one that cannot be
  read, and a link that leads nowhere. Then nothing is written at all, for no harness and on no host.

## How it is used

The home is made up, and so is every value in it. Other programs write there too: one has a hook, and vega 1.0
has its status line. `claude.toml` is older than the table `[held]`.

**1. What the check says of the files.** The other lines of `maykrd check` are left out here.

```
$ maykrd check
  note,instructions claude@ganymede,no text is declared; ~/.claude/CLAUDE.md (2 lines) is left alone,cp /home/agent/.claude/CLAUDE.md /home/agent/.config/maykr/instructions.md
  note,instructions codex@ganymede,no text is declared; ~/.codex/AGENTS.md (1 line) is left alone,cp /home/agent/.codex/AGENTS.md /home/agent/.config/maykr/harness/codex.md
  note,instructions pi@ganymede,no text is declared; ~/.pi/agent/AGENTS.md (2 lines) is left alone,it is the text of `instructions claude@ganymede`: the command there does
```

**2. The profile without the table.** Nothing of the settings is written, and the output has what to add.

```
$ maykrd drift
drift[0]{arena,file,key,how,declared,found}:
held[0]{harness,key,owner}:
undeclared[3]{arena,file,key}:
  ganymede,/home/agent/.claude/settings.json,enabledPlugins
  ganymede,/home/agent/.claude/settings.json,env.EDITOR
  ganymede,/home/agent/.claude/settings.json,model
left[3]{arena,file,key,how,why}:
  ganymede,/home/agent/.claude/settings.json,env.DISABLE_AUTOUPDATER,missing,the profile has no [held]
  ganymede,/home/agent/.claude/settings.json,hooks,changed,the profile has no [held]
  ganymede,/home/agent/.claude/settings.json,statusLine,changed,the profile has no [held]
/home/agent/.config/maykr/harness/claude.toml has no table [held]: nobody has said who else writes the settings of a host, so none is written. Add the table at the end of that file. This is the one maykr ships; an empty one says that nobody else writes them:
  [held]
  "vega 1.0" = [
      "statusLine",
      ...
  "others" = ["hooks"]
nothing was written, and `maykrd apply` would write nothing
```

**3. The person** puts that table at the end of `claude.toml`, runs the two `cp` commands of the check, and adds a
line to the text of codex.

```
$ maykrd check
  ok,instructions claude@ganymede,~/.claude/CLAUDE.md is instructions.md,
  wrong,instructions codex@ganymede,"~/.codex/AGENTS.md is not harness/codex.md: 0 lines more, 1 less","maykrd apply; or, to keep the change, copy the file over the source: cp /home/agent/.codex/AGENTS.md /home/agent/.config/maykr/harness/codex.md"
  ok,instructions pi@ganymede,~/.pi/agent/AGENTS.md is instructions.md,
```

**4. The look, and the write.**

```
$ maykrd drift
drift[2]{arena,file,key,how,declared,found}:
  ganymede,/home/agent/.claude/settings.json,env.DISABLE_AUTOUPDATER,missing,"'1'",""
  ganymede,/home/agent/.codex/AGENTS.md,instructions,changed,a text of 2 lines,a text of 1 lines
held[9]{harness,key,owner}:
  claude,autoCompactEnabled,vega 1.0
  ...
  claude,hooks,others
  ...
undeclared[3]{arena,file,key}:
  ganymede,/home/agent/.claude/settings.json,enabledPlugins.mine@home
  ganymede,/home/agent/.claude/settings.json,env.EDITOR
  ganymede,/home/agent/.claude/settings.json,model
nothing was written: `maykrd apply` writes the rows of `drift`, and no other key

$ maykrd apply
written[2]{arena,harness,file}:
  ganymede,claude,/home/agent/.claude/settings.json
  ganymede,codex,/home/agent/.codex/AGENTS.md
keys[1]{arena,harness,key,how}:
  ganymede,claude,env.DISABLE_AUTOUPDATER,set
what a file held before lies beside it as <file>.maykr-bak, until the next write. What an instruction file held before the first one stays as <file>.before-maykr, which is empty where there was no file
every file is as declared now
```

A second `maykrd apply` writes nothing and says so.

**5. A text that is refused.**

```
$ maykrd apply
maykrd: "/home/agent/.config/maykr/instructions.md" is refused: line 3 names vega. This text is read in every session of the person, also where neither runs, so it names no product of ours
nothing was written
```

What each command does:

| Command | Writes | Exit 0 | Exit 1 |
|---|---|---|---|
| `maykrd drift [--arena <a>]` | nothing | everything was looked at, whatever differs | something could not be looked at, or the configuration is refused |
| `maykrd apply [--arena <a>]` | the rows of `drift` | every file is as declared now | something is not: it stands under `left`, `failed` or `not_looked_at`. Or the configuration is refused, and nothing was written |
| `maykrd check` | nothing | no line says `missing` or `wrong` | one does |

And what each table of the first two says:

| Table | Its rows |
|---|---|
| `drift` | What `apply` writes. `how` is `changed`, `missing`, or `default` for a key that is set once and is then the person's |
| `held` | The keys that somebody else writes, and who. From the profile, not from a host |
| `undeclared` | The keys of a host that nobody declared and nobody is said to hold. Names only: a value may be a login |
| `left` | What differs too and is not written, and why: the profile has no table `[held]`, or the Arena is another host |
| `not_set_up` | A harness that nobody has set up for the user of that host. Nothing is made up for it |
| `not_looked_at` | What could not be compared, and why |
| `written`, `keys`, `failed` | What `apply` did |

The first three stand there with 0 rows too. The others only when there is something to say.

## What was built

- **`maykr-daemon`** (`profiles.rs`):
  - `for_hosts(home, harness)` reads what is declared for the hosts: the global layer with the text in it,
    whether that layer has a file, and which file the text is from. It takes the place of `profiles::global`.
  - `common_text` and `own_text` name the two files. `names_ours` finds the lines that a text may not have.
  - `[held]` in a file of a Project or a Role is refused with the name of that file. The answer named the
    directory before.
  - A layer that is a link leading nowhere is refused, for a Session too. It was taken for no file.
- **`maykrd drift`** (`drift.rs`) looks at claude, codex and pi, and has the tables above. What is declared is
  read first, for all three: one refused file ends it, and every refused file is named.
- **`maykrd apply`** (`apply.rs`, new) looks, has the adapter write each harness that has a row in `drift`, and
  looks again. The answer is what was written and what the second look found. One harness that fails stops no
  other.
- **`maykrd check`** (`check_texts.rs`, new) has one line for every instruction file of a host, and one for every
  file of the configuration that is refused.
- `maykrd apply` is refused inside a Session, as `maykrd service` is.

## For the packages that come next

**Whoever merges `rules` and `codex`**

The merge was tried with `b-codex` at 5e67b2f, in a throwaway directory.

- git merges the two without a conflict, but `drift.rs` does not compile. `DIR` and `instructions_file` of
  `harness-codex` lie in its module `config` now: put `config::` into the two paths.
- That is all this host needs. The tests of `maykrd` named under "Tested" hold, and on a made-up home `apply` wrote
  `check_for_update_on_startup` into `config.toml` and left the rest of the file as it was.
- Another host needs a second step. codex's adapter can look there now, and `Kind::drift` does not ask it to: a
  profile with a setting for a host gives a row in `not_looked_at` for each other host, and `drift` ends with 1.
  - `Kind::on`: an arm for codex with `files`, by `maykr_harness_codex::ArenaHarness::on`, as claude has one.
  - `Kind::drift`: the way around the adapter stays for pi alone, and the refusal goes.
  - `a_harness_that_cannot_be_compared_on_another_host_is_said`: its first half now finds that setting in `left`.
    It is the only test that fails.
- The shipped profile of codex has a `[held]` now. So a `codex.toml` without one gets the same explanation as
  claude's, with the table of codex. `Kind::shipped_table` takes everything from `[held]` to the end of the file:
  that table has to stay the last one.
- codex's adapter names an `AGENTS.override.md`, which codex reads in place of our text. `drift` has it under
  `undeclared`, without a profile too.

**`room`**

- `Kind` in `drift.rs` is the one place that knows a harness by its directory, its instruction file, its shipped
  profile and its adapter. Its table `KINDS` can take over.
- `hint` says that `maykrd init` writes a missing profile, and says so for claude alone, since `init` writes no
  other. When it does, the condition goes.
- A harness is looked at when it has a profile or a text. One that nobody has set up on a host is a quiet row,
  unless `tools.toml` names a program for it there: then it is a problem.

**`far`**

- One place keeps another host from being written: `Drifts::add` in `drift.rs`, where a row goes to `left` with
  `ELSEWHERE`. One place writes: the loop in `apply.rs`, with `kind.here()`.
- What says so has to change with it: the fix "by hand" in `check_texts.rs`, the test
  `another_host_is_looked_at_and_nothing_is_written_there`, and the last section of `docs/port/beside.md`.

**`guard2`**

- The call in `check.rs` is one block of three lines, right after the one of `check_there`.
- The hook of the guard is for Sessions, so it does not belong into the global layer. What that layer says of
  `hooks` is what `apply` writes into the Slayer's own settings as soon as nobody holds that key.
- `hooks = {}` stands there today. On the day the line `"others"` leaves `[held]`, `apply` deletes every hook of
  the host. `drift` shows it before, as one row.

## Decided

- Decided: `apply` trusts no look of before. What is still open is what the look after it finds. So after an
  error, too, the answer says what was written and what was not.
- Decided: a refused file of one harness stops `drift` as well. It would show one half and look whole.
- Decided: a home without the table `[held]` gets its texts and no settings. The output names the file and prints
  the table maykr ships, ready to be put at its end.
- Decided: without any profile no key is called undeclared. Every one would be.
- Decided: `check` counts the lines a file has more and less than its source. A line that only moved is neither:
  "the same lines in another order".
- Decided: of a file without a source `check` says how many lines it has and in which of them it names a product
  of ours. The command has whole paths, in quotes where the shell needs them. Two different texts never get one
  source: the first is for all, the next one for its harness alone.
- Decided: a file that is empty or cannot be read gets no such command.
- Decided: of another host `check` looks at these files only when a text is declared. They are nobody's source.

## Decided (please confirm)

1. `maykrd apply` ends with 1 as long as anything is left, also when it did all it can. So with a second Arena
   that differs it is 1 until `far`. `--arena <this host>` gives 0.
2. `maykrd apply` is refused inside a Session. As with `maykrd service` that is a rail for a sloppy agent, not a
   proof.
3. An instruction file that is not its text is `wrong` in `maykrd check`, which then ends with 1. The design has
   that word. It stays so until somebody runs `apply` or copies the file over the text.
4. A layer of a Project or a Role that is a link leading nowhere refuses the configuration. Nobody asked for
   that. It was passed over without a word, and with it whatever it keeps out of a Session.

## Open

- **`[held]` counts for every host.** The manifest says that the daemon takes a settings file whole when 1.0 has
  left the host. With one table for all hosts it can do so when 1.0 has left the last one.
- Nobody looks by itself. A text that was changed on a host is found by whoever runs `check` or `drift`.
- `maykrd check` waits twice for a host that does not answer, 5 seconds each, when a text is declared: once for
  the line of the Arena and once for its files.
- A refused `tools.toml` stops `apply` as well, though nothing that is written comes from it. It says which
  harness the daemon runs where, and how another host is reached.
- An Arena of this host may name the home of another user. `apply` writes there as whoever runs it: it fails, or
  the files belong to the wrong user after it.
- A path with a double quote in it comes out of the output with a single one, so a command with such a path does
  not work. Every table of `maykrd` does that.
- codex reads `~/.codex/AGENTS.override.md` in place of our file when it is there. With the package `codex` it
  shows in `drift`. `check` still says `ok` for our file, and `apply` that every file is as declared: both are
  true, and the text reaches no session all the same.

## Tested

| Check | Exit | |
|---|---|---|
| `cargo fmt --all --check` | 0 | |
| `cargo clippy --workspace --all-targets --locked -- -D warnings` | 0 | |
| `sh scripts/check-backend-names.sh` | 0 | |
| `cargo test --locked -p maykr-daemon -p maykrd` | 0 | 630 passed, 0 failed, 0 ignored. Before: 604 |
| `cargo test --workspace --locked --no-fail-fast` | 0 | 3531 passed, 0 failed, 0 ignored |

- 26 tests are new: 7 in `maykr-daemon/tests/profiles.rs`, 18 in `maykrd/tests/apply.rs`, one in `drift.rs`. The
  nine of the design are among them by name.
- Red first, on what they assert, with functions that did nothing: 23 of them. Three were written after the code
  and seen red with a fault in it: `an_empty_table_of_held_keys_says_that_nobody_else_writes`,
  `no_source_is_offered_two_texts_and_one_arena_can_be_written_alone` and
  `settings_that_cannot_be_read_stop_their_harness_and_nothing_of_them_is_shown`.
- Each new rule was broken once, 129 changes in all: `profiles.rs` 28, `drift.rs` 47, `apply.rs` 15,
  `check_texts.rs` with its call 32, `main.rs` 7. A test notices every one.
- At first four were not noticed: the reason of a row in `left`, and three about another host. The home of the
  stand-in for that host lay on this disk under the same path, so whoever read it here found the same. Now it is in
  its place only while a command runs there.
- The outputs in this file are of the built program over a made-up home. The script that runs it refuses every
  other home and every other configuration.
- Merged with `b-codex`, `b-iface` and `b-guard1` in a throwaway directory, with the two paths named above put
  right: the library, `apply` and `check` of `maykrd` pass.
- Not tried: a real home, and a real claude, codex or pi. `scripts/check.sh` and `scripts/rehearsal.sh` were not
  run.

## Not in the list of files

- `crates/adapters/maykrd/src/check_texts.rs` is new. `check.rs` is edited by another package at the same time, so
  the lines about the texts are a file of their own, as `check_there.rs`, `check_bell.rs` and `check_alarms.rs`
  are. `check.rs` itself has three lines more.
- `crates/adapters/maykrd/tests/check.rs`: one line. The test of `drift` there looked for a key nobody declared in
  the table `drift`. It has a table of its own now.

## Wording for the other files

`PLAN.md`, step 9, in place of "Open: nothing installs that file into the tree, and no verb shows drift or applies
it. Step 11.":

> Done with `rules`: `maykrd init` puts that file into the tree, `maykrd drift` shows how a host differs, and
> `maykrd apply` puts it right.

`PLAN.md`, step 9, in place of "Decided: the take-over of a host's own harness files, designed and tested, applied to
no real home.":

> Decided: the take-over of a host's own harness files runs beside vega 1.0 and does not wait for its end (Slayer,
> 2026-12-25). The instruction files whole, the shared settings files key by key (`[held]` in the global profile).
> `maykrd apply` does it, and a person starts it. It was applied to no real home yet.

`PLAN.md`, step 10j, "3. The profile.", in place of "Applying it stays an install step.":

> `maykrd apply` writes what it shows, and a person starts it (step 16, package `rules`).

`PLAN.md`, step 15, after "Without that table maykr writes no settings there.":

> `maykrd drift` prints the table that an older file lacks.

`PLAN.md`, prerequisites, in place of "vega 1.0 keeps running on ganymede and triton beside maykr; they share no name,
path or variable.":

> vega 1.0 keeps running on ganymede and triton beside maykr. They share no name and no variable. They share the
> settings files of the harnesses, split by keys; `docs/port/beside.md` names the owner of each.

`PLAN.md`, step 16, after the entry of `held`:

> Done, package `rules`: a person sees how a host differs and puts it right. `maykrd drift` looks at claude, codex
> and pi. It names what differs, what others hold, and what nobody declared. `maykrd apply` writes the rows of the
> first table and nothing else. Notes: `docs/build/rules.md`. Who owns what beside vega 1.0, and the steps on a
> host: `docs/port/beside.md`.
> Decided: the instruction file of a host is one text of the configuration, byte for byte: `instructions.md`, or a
> harness's own `harness/<name>.md`. A text that names a product of ours, or is empty, is refused with its line, and
> then nothing is written on any host. maykr writes no text itself: `maykrd check` has the command that makes a file
> its own source.
> Decided: `maykrd check` and `maykrd drift` never show a text or the value of a key nobody declared. They count
> lines.
> Decided: `[held]` stands in the global file alone. In a file of a Project or a Role it is refused, and that file
> is named.
> Decided (please confirm): `maykrd apply` ends with 1 as long as anything is left, and is refused inside a Session.
> Open: on another host nothing is written yet (package `far`).
> Open: `[held]` counts for every host, so a settings file is taken whole when vega 1.0 has left the last one.

`MANIFEST.md`, where the instruction files are named, after "are the daemon's, whole, and name no product of ours":

> , from one text the Slayer writes; a harness may have a text of its own

`MANIFEST.md`, the sentence after it, if `[held]` stays one table for all hosts:

> The daemon takes such a file whole when 1.0 has left the hosts.

`docs/port/config.md`, "Decided (please confirm)", point 3, in place of "So `maykrd drift` does not name `statusLine`,
and nothing is written there while 1.0 holds the key.":

> So `maykrd drift` names `statusLine` as held by vega 1.0 and not as a difference, and nothing is written there
> while 1.0 holds the key.

`docs/port/config.md`, "What has to come first", in place of point 4:

> 4. The Slayer's word. Done with `rules`: an install step, `maykrd apply` beside `maykrd drift`. No verb, and no
>    Session takes it.
