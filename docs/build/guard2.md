# Build: the guard is asked (`guard2`)

`guard1` built the guard, and nothing asked it. Now claude asks it before every command of every Session
the daemon starts, whatever the role, with yolo and without, and no Session starts where it does not answer.
Branch `b-guard2`, on `main` with `guard1` (`a6781ba`).

What the owner of a host reads is `docs/port/guard.md`. This file stands in for the entries in `PLAN.md` and
`MANIFEST.md`. Neither was edited; what they should get is at the end.

## What was built

- **`Ask::guard`** (`maykr-core/src/harness.rs`): the words a harness runs before every command. `GuardCall::words`
  refuses none, and a program without its whole path, so no harness plans a Session with such a one.
- **The contract for a harness that asks** (`maykr-testkit/src/harness_contract.rs`): a list of its own,
  `harness_guard_contract!`, with `the_guard_is_asked_before_every_command_in_yolo_too` (yolo, asking, what the
  role may, a resumed conversation: 16 Sessions) and `a_session_without_a_guard_is_not_planned`. The bench says what a plan would have
  asked, read as the program reads it. The fake and claude call it.
- **The hook of claude** (`adapters/harness-claude/src/config.rs`): one function decides the hooks of a Session. It
  puts the guard first in `hooks.PreToolUse`, before what a layer declares there, for `Bash`, `Monitor` and `PowerShell`, without a
  shell, for ten seconds at most, and with `onFailure: "block"`. A profile that says anything about `disableAllHooks` is refused.
- **`guard.toml`** (`maykr-daemon/src/guard_rules.rs`, new): for all and for one Project. Without the file for all the
  shipped rules count. `maykrd init` writes them down.
- **The key `guard` of `tools.toml`** (`programs.rs`): only for a tool a person placed. Left out, it is the daemon's own copy, on its
  own host and on every Arena. No word stands for "no guard".
- **The tool is placed by the daemon** (`adapters/maykrd/src/arena_tools.rs`, `compose.rs`): `maykr tool upgrade dcg`, below
  `<state>/tools` here and `<work>/.maykr/tools` there. The hook names the path that stays (`use/dcg/dcg`).
- **The trial before every start** (`adapters/maykrd/src/seats.rs`): the rules go to `<session>/guard/rules.toml`, and the
  very words of the hook run on the Arena with the two questions of `TRIAL`. The first must end with 0, the second with 2.
  Otherwise nothing starts, and the reason says what mends it. This host and another go the same way through the code.
- **`maykrd check`** (`check.rs`, `check_there.rs`, `check_guard_rules.rs`, new): asks the tool on every Arena, says what places a missing one, and
  names each word in a `guard.toml` that counts for nothing. The names of a Project are asked with those for all beneath them.
- **Stand-ins** (`adapters/maykrd/tests/guard/mod.rs`, new) for the tool and for the program behind the shims. The stage of the
  rehearsal and of the demo has the stand-in for the tool on both hosts, and the real `maykr-shim`.
- **A scene of the rehearsal**, `a_command_that_destroys_is_refused_in_an_opened_session_without_checks`, and in every other
  scene with a look at the reports: each Session that started had the guard in its settings, and it said no to `git reset --hard` and
  nothing to `git status`.

  **What the scene does not prove**: that claude asks. The program in the Session is the stand-in. It takes the words out of its
  settings and runs them itself. So the scene shows that the words are there, before every command and to block on a failure,
  and that they answer as they must.

## The interface as it stands

```rust
// maykr-core
pub struct Ask { /* as before, and */ pub guard: GuardCall }
impl GuardCall { pub fn words(&self) -> Result<(&str, &[String]), String>; }

// maykr-daemon
pub struct Place { /* as before, and */ pub guard: GuardCall }
pub struct Setup { /* as before, and */ pub guard: GuardCall } // for a launcher without a `Placing`
pub fn guard_rules::load(home: &Home, project: Option<&ProjectKey>, shipped: GuardRules)
    -> Result<GuardRules, FilesError>;
pub struct ArenaPrograms { /* as before, and */ pub guard: Option<PathBuf> } // and `Programs`

// maykr-testkit
pub trait GuardBench: HarnessBench { fn asked(&self, plan: &Plan) -> Vec<GuardCall>; }
harness_guard_contract!(|| Box::new(Bench::new()));
```

### For `guard3` and `pi`

- Implement `GuardBench` and call `harness_guard_contract!`. When all three do, its cases can join the common list.
- `ask.guard.words()` gives the program and its words, and refuses what no Session may have.
- The rules, the trial and the place of the tool are there for every harness. Nothing of `maykrd` has to change.
- `adapters/harness-codex/src/provision.rs` and its `tests/real.rs` hand in an empty `GuardCall`, since codex plans without asking for one
  today. With `guard3` both need a real one.

## Decided

- The hook is written after the keys of the profile, by one function that is a list of events and entries.
- An own copy is told by its path (`tools/use/dcg/dcg`), so the fix names the command of the daemon or the person.
- The tool of the guard stands before git where the tools of an Arena are listed.
- No line of `maykrd check` calls anything of another Arena ok when something there is wrong, that of the guard as little as the others.
- Where the worktree has the home in it, it is not named to the guard. claude is not made to trust such a directory either, so
  no Session comes of it.
- A refused start leaves the directory of the Session, as every other step that fails does. The next start of the seat uses it.
- A Session in a seat taken by hand gets nothing: the daemon plans nothing for it.
- Rules and tool are read when the daemon starts, as every other file of the configuration.

## Decided (please confirm)

1. **`"core.git:reset-hard" = "let"` is refused**, by the daemon when it opens the Project and by `maykrd check`. With it the second
   command of the trial would go, and no Session would start for a reason nobody understands.
2. **A profile that says `disableAllHooks = false` is refused too.** Nothing is to be said about that key at all.
3. **A Session is not planned without a guard**, by contract. The design had only the start that is refused.
4. **After the install the daemon runs for a moment without the tool.** Only a daemon that runs can place it, so `maykrd check`
   names it as missing before the first start, and nothing starts until `maykr tool upgrade dcg` was run
   (`docs/port/tabs.md`, step 9). The other way would be an install step of its own.

## Open

- **No real claude was asked.** `adapters/harness-claude/tests/real.rs` now wants the guard to be asked by the real program, when
  somebody sets `MAYKR_TEST_CLAUDE`. It was not run. Also untried: that the refusal arrives, that the agent takes the other way,
  that `!` goes around it.
- **Commands of a skill** run while it loads, without the hook. There is an event for them, `PreSkillShellCommand`, from 2.1.332. An older
  version shows a warning about an event it does not know, and stops at it. It can be added when the oldest version goes up.
- **A hook of a layer that rewrites a command** (`updatedInput`) may change it after the guard judged it. maykr ships none.
- **A policy of the host** can switch hooks off (`allowManagedHooksOnly`, `disableAllHooks`). `leaks` says so. Nothing looks for it.
- **`maykrd check` notices a `maykr-shim` from before the guard** (since the review), but not one that belongs to another version of the
  tool. For that it would have to write rules. The trial before a start does.
- **On the daemon's own host the `maykr-shim` is a person's**, and the daemon places the tool. Both go up together, or no Session starts.
- **The archive needs `xz` on Linux.** Nothing checks that before the upgrade fails.
- The trial costs two more commands at a start, on another Arena two more round trips.
- A refusal is not told to the daemon, as the design has it.
- What the guard does not see stands in `docs/build/guard1.md`, with the question about `redirect-truncate-dynamic-path` and the groups that are
  off. Nothing of that was changed.

## Tested

On commit `bc50058`, one after the other. After it only this note was added.

| Check | Exit | Tests |
|---|---|---|
| `sh scripts/check.sh` | 0 | 3,489 passed, 0 failed, 674 left out |
| `sh scripts/check.sh --full` | 0 | 4,163 passed, 0 failed, none left out; 93 lines "not run" for want of a second host, another tool or a switch, and these count as passed |
| `sh scripts/rehearsal.sh` | 0 | 10 passed, `demo.test.sh` ok |

- **Faults.** 40 were put into the code, one at a time: 10 in the hook of claude, 12 in the trial and the rules of a Session, 7 in
  what the check and `init` say, 5 in the files and keys of the daemon crate, 3 in where the tool lies, 2 in the launcher, 1 in the words
  of a guard. All 40 were noticed at once.
- **Not everything was red first.** Some code was written before its tests: the hook, the trial and the lines of the check. The faults
  are what shows that these tests hold something.
- **The tool in these tests is a stand-in.** The real one was asked in the tests of `guard1` alone, which the full check ran. The real tool
  was never placed by the daemon in a test, since that needs the network, and never asked by a Session.
- **Old tests that say something else now**: those that said a Session has no hook (`contract.rs` and `exit.rs` of claude) say that it has
  one, the guard. Every test of `maykrd` that starts Sessions or checks a home has a stand-in for the tool.
- **Not tried**: a real harness, another host, Linux.

## Wording for the other files

### `MANIFEST.md`

The rule that begins "Agents are steered by shims and by the `maykr` CLI's own answers, not by a check before every tool
call" gets, at its end:

> One thing is asked before every command: whether it destroys what nothing brings back (Slayer, 2026-12-25). The answer
> is given on the Arena, without the daemon. No answer is a no.

### `PLAN.md`

Step 11, in the list of what the settings file of a Session holds, beside the role's permissions:

> and one hook, the guard, asked before every command (see the step about it).

The step that `guard1` words ("The guard is there and nothing asks it yet") gets this in place of its first sentence:

> **The guard is asked before every command of every Session the daemon starts with claude**, whatever the role and in yolo too.
> `Ask::guard` holds the words; claude runs them as a `PreToolUse` hook that blocks on every failure. `guard.toml` says what is
> stopped, for all and per Project; without it the shipped rules count. The daemon places the tool (`maykr tool upgrade dcg`) and,
> before every start, tries the very words of the hook on the Arena: `git status` must go and `git reset --hard` must not, or nothing
> starts. A seat taken by hand has no guard. That a real claude asks was not seen yet. codex and pi follow. Details:
> `docs/build/guard2.md`, `docs/port/guard.md`.

## Review

A second pair of eyes tried to break the package, on `b23b68e`. Each mend was red before it.

### Broken, and mended

- **A profile could switch every hook off by a variable.** claude runs no hook in bare mode and in safe mode, not even one from
  `--settings`, and `CLAUDE_CODE_SIMPLE` or `CLAUDE_CODE_SAFE_MODE` is enough for that. A profile that names one is refused, and the
  daemon sets both to `0`. Test: `no_variable_switches_the_guard_off`.
- **A slip in a hook of a layer went into the settings file.** claude may leave out a whole file it cannot read, the guard with
  it. Each event must be a list of entries with typed hooks. Test: `hooks_the_program_would_not_read_are_refused`.
- **A claude older than 2.1.295 was started.** It does not know `onFailure`, so a guard that breaks off lets the command run. The trial
  cannot see that. A start asks for the version now, within the time of a command that looks after files.
  Tests: `nothing_starts_on_a_harness_that_goes_on_when_the_guard_fails`, `a_command_that_only_moves_files_there_gets_little_time`.
- **A `guard.toml` that is a link to nowhere counted as none**, and the shipped rules were taken without a word. It is an
  error. Test: `a_file_that_cannot_be_read_is_an_error_and_not_the_shipped_rules`.
- **What lay in the `guard` directory of a Session from before stayed there.** It is made anew before the rules are written.
  Test: `nothing_from_before_lies_beside_the_rules_of_a_session`.
- **`maykrd check` said "the guard answers" with a `maykr-shim` from before the guard**, and then nothing started. That is what a
  host has after half an upgrade. The check asks that program two questions that need no rules, and names it.
  Tests: `a_program_behind_the_shims_that_is_no_guard_is_named`, a case in `what_is_missing_on_an_arena_gets_one_line_with_what_to_do`,
  `whoever_only_looks_hears_a_go_and_a_no_without_the_tool`.
- **The steps for a host that has the tabs already were missing.** They are in `docs/port/guard.md`, "From the tabs version to the
  guard". In `docs/port/tabs.md`, step 9 named the upgrade of `maykr` on another Arena after that of the tool. It comes first.

### The hook, the trial and the check, as if untested

43 faults were put in, one at a time: 13 in the hook and what a profile may say, 13 in the trial and the rules of a Session, 15 in the
check and where the tool lies, 2 in the files of the daemon crate. Each was noticed by a test about that very thing. Most of the faults in the
builder's own lines were noticed by the builder's own tests. What those tests missed is the list above: they asked whether the hook is there and
answers, and not whether claude would run it, nor what is said about the program behind the shims.

### Tried, and it held

- **The words of the settings are the words of the trial**: one value, made once. A word added after the trial is noticed.
- **Every way to a start goes through the trial**: a Sentinel, a UAC that is opened, a restart, this host and another. No start resumes a
  conversation today. A Session that runs is left alone, and so are its files.
- **Rules**: half-written ones are not possible (written beside and moved, with the count of bytes). A Project's file can add and
  can open single rules, but not empty the shipped ones, and not open the rule the trial needs. An unknown key is an error.
- **A layer** cannot remove the hook, put one before it, or give its event another shape.
- **A worktree that has the home in it** is not named to the guard, and nothing starts there.
- **A seat taken by hand** is given a terminal and a text, and nothing of the guard is asked for it, with the tool there or away
  (`a_seat_taken_by_hand_is_told_what_a_session_of_the_coordinating_role_is_told`, extended). It does not stand against the upgrade of the
  tool either. No other way to a Session goes past `Seats::place`.
- **The stand-in for the tool** stops `git reset --hard` and lets the rest go. A tool that lets all go starts nothing in the tests. The
  rehearsal proves what the note says and no more: the hook is in the settings, blocks on failure, and its words answer. The program
  in the Session asks because it was written to.

### Open

- **A value of a profile that claude does not take**, outside `hooks`, may cost the whole settings file. Only a real claude can say.
- That `0` switches the two modes off is from its documentation. No real claude was asked: `tests/real.rs` was not run.
- Whether a worktree has the home in it is told by the text of the two paths. A link between them is not seen.
- Programs replaced while a Session runs change what that Session asks. With another version of the tool it gets a no for
  everything until it ends. The steps say so.
- A Session from before the guard has none until it ends. Nothing names such a one: the steps have it ended first.
- A start asks claude for its version: one more command.

### The points to confirm

1. Keep. Without it no Session of the Project would start, for a reason nobody understands.
2. Keep. One rule about the key is easier to say than two.
3. Keep. It is what makes a way past the trial fail too.
4. Fine as it is: nothing starts in between, the check names it, and the steps say what to do.

### Checks

On commit `9b5f85a`, with `main` at `a6781ba`, one after the other. After it only this note and one sentence of `docs/port/guard.md`
changed, and `sh scripts/check.sh` was run once more on that.

| Check | Exit | Tests |
|---|---|---|
| `sh scripts/check.sh` | 0 | 3,493 passed, 0 failed, 676 left out |
| `sh scripts/check.sh --full` | 0 | 4,169 passed, 0 failed, none left out; 93 lines "not run", which count as passed |
| `sh scripts/rehearsal.sh` | 0 | 10 passed, `demo.test.sh` ok |
| the same with `MAYKR_TEST_WT` set | 0 | 10 passed, `demo.test.sh` ok |

`MANIFEST.md`: the wording above stands. `PLAN.md`: in the wording above, after "or nothing starts.", add:

> claude must be 2.1.295 or newer for that, and a start asks.
