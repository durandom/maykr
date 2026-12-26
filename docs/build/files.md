# Build: the file code of the harness adapters (`files`)

claude has an adapter; codex and pi get one next. All three write into files that belong to a program
and to a person as well. The code that does this safely was part of the first adapter. It is a crate of
its own now, and the two adapters to come exist as shells. Branch `b-files`.

claude behaves as before but for what the review mended (below). Every test `harness-claude` had is as
it was.

This file stands in for the entries in `PLAN.md` and `MANIFEST.md`. Neither was edited; the wording for
them is at the end.

## What was built

- **`crates/adapters/harness-files`** (new), moved out of `harness-claude`:

  | Module | Holds |
  |---|---|
  | `host` | the lock `<file>.lock`, replacing a file in one step, reading one here or on another host |
  | `json_text` | setting a key in the text of a JSON file without changing another byte |
  | `instructions` | the instruction file owned whole: `drift` compares, `write` replaces and keeps what was there |
  | `checkout` | where a directory lies (`Spot`), here or on another host (`look`), and replacing a file there (`put`) |

- **`harness-claude`** stands on it. What stays there is claude's own: which files, which keys, the
  form of a trust entry, and the loop that tries again when the program writes in between.
- **`maykr-core`**: `Ask::first_message` with `FIRST_MESSAGE_LIMIT`, `ConversationId::from_salt`, and
  `Trusted::NotAsked` for a harness that asks nobody about a directory.
- **Contract** (`maykr-testkit/src/harness_config_contract.rs`): a bench says with `asks_for_trust`
  which kind its harness is. New case:
  `a_harness_that_asks_for_no_trust_says_so_twice_and_leaves_the_host`.
- **`harness-codex` and `harness-pi`** (new): a name, a shipped profile, and a `plan` that refuses with
  "codex is not built yet, so no session is started with it".
- **The names check** knows `codex` and `pi`.

## For the packages that come next

- **`held`**: the lock and the replacing are in `harness-files/src/host.rs`; its brief still names the
  old place. The first copy that is never overwritten belongs into `instructions::write`.
- **`codex`**:
  - `look` gives the checkout of a directory also when the file is not there, so a missing
    `config.toml` can be made. It then has `None` in place of a text.
  - `put` replaces a file. Trust for codex is appended, so on another host it needs a script of its
    own, run with `ArenaFiles::run`.
  - vega 1.0 locks that file as `config.toml.vega.lock`, not as `config.toml.lock`.
    `Lock::take(&with_suffix(file, ".vega"))` takes the same lock as 1.0.
  - The paths of a `Spot` may have any character in them, a quote and a line end too: as a key of a TOML
    table they are escaped. `Spot::here` wants absolute paths; only `look` refuses a relative one.
  - `put` answers `false` for "it was changed" and for "it did not arrive whole". `Found::whole` tells
    which, for an error that says what is wrong.
- **`room`**: `CodexHarness` and `PiHarness` have the two fields of `ClaudeHarness`. They implement
  `Harness` and not yet `HarnessConfig`.

## Decided

- Decided: the tests of `json_text` moved with their file, word for word. All other tests of
  `harness-claude` stayed where they were. Two of them call `cksum` and `main_checkout`, and only
  for that these two are public in the new crate.
- Decided: a look at another host answers first where the directory lies, and then whether the file is
  there. Before, a missing file ended the look. claude's answer to a missing file is the same.
- Decided: a text of another host that did not arrive byte for byte is refused by `put` itself, and
  not only by its caller. What was found cannot be printed: it may hold a login.
- Decided: the limit of the first message is the core's. `maykr_harness_claude::FIRST_MESSAGE_LIMIT`
  is still there and is the same value.
- Decided: the contract looks at every file in the home of the host and in the directory for the new
  case, not only at what the bench can name. A lock or a copy that stays behind is a failure, and so is
  a file that was put in place again with the text it had.
- Decided: codex's shipped profile declares no reasoning effort and no table for tiers or for keys of
  others. The first comes from the tier; the loader refuses the other two today.

## Decided (please confirm)

1. The manifests of the two shells name what their adapters will need, before anything uses it. The
   packages that build them may not touch their `Cargo.toml`, and the lock file is shared. What turns
   out not to be needed is taken out after they have landed.
2. `pi` is a forbidden word outside `crates/adapters/`, in any case. The constant `PI` of a maths
   library would fail the check, too. No file and no open branch has it today.

## Mended in the review

All of it was so before the code moved. Each has a test that was red.

- A lock left behind that cannot be removed (it is a file, or something lies in it) was tried again
  without an end and without a pause, in the main loop of the daemon. It is waited for like any other
  now, and is an error after five seconds.
- The copy beside a file has the mode of the file. When nobody may write into it, as a tool that sets up
  homes leaves its files, the next copy could not be made, and nothing was written there again.
- The `.git` file of a directory names the main checkout, and it comes with the directory. One line in
  it, `gitdir: /.git/worktrees/x`, made maykr trust `/`. The name counts now when what it names is there,
  as for git.
- On another host `link/..` was the directory the link lies in, not the one above where it leads. With a
  link beside it, such a `.git` file named the directory above its own. Links are followed there as here.
- A pipe in place of that `.git` file was read, and the daemon waited for it without an end.
- A directory of another host with a line end in its name was taken for another directory. `look`
  refuses it.

## Open

- A `.git` file can still name the worktree of a repository that is there, and that repository is trusted
  then. git keeps the way back in `<main>/.git/worktrees/<name>/gitdir`; nobody compares it. A worktree
  that was moved by hand would fail that comparison, and its session would stop at the question.
- `pi` writes settings from a profile into a JSON object, as claude does. The code for that (`to_json`
  and `put` in `harness-claude/src/config.rs`, about 30 lines) was not in the list of what moves.
  `held` edits both crates and could move it; else `pi` repeats it.
- The fake harness (`maykr-testkit/src/fake_harness.rs`) was not in the list of files. It still
  composes the first message by itself and could call `Ask::first_message`. And it always asks for
  trust: a harness that asks nobody is played by a wrapper in the tests of the contract.
- A file that is a link was replaced by a file, whoever else writes into it. vega 1.0 does that only
  with files it owns whole. Mended with `held` (`docs/build/held.md`), but not yet on another host.

## Tested

- Red first, on what they assert: the tests of the core, of the contract, of the names check and of
  both shells.
- The tests of `harness-files` could only be red as a compile error. So each rule was taken out once
  afterwards: 42 changes to its code, and each turned at least one of its own tests red. Six more were
  tried on the two contract cases about trust, with the same result.
- The text of every test of `harness-claude` was compared with `main`. Of its 110 tests 107 are still
  there and three moved with `json_text`.
- Two rules of the script that replaces a file on another host had no test before: half a text is
  never put in place, and a lock that was left behind is taken over.
- The review took out 88 more rules, in both crates, the contract and the core. More than thirty had
  no test; all but nine have one now. Those nine change nothing a test can see: a sync to the disk, a
  second look after the lock is given back, a check that is made twice.
- The scripts for another host ran under `dash` with the GNU tools as well, each answer compared with
  that of this Mac's shell, and so did the tests that use them. `find` was the Mac's.
- Not tried: a real codex or pi. Nothing here starts one.

## Wording for the other files

`PLAN.md`, step 1, in place of the list of names:

> Decided: the backend names are bd, dolt, rex, gh, github, claude, codex, pi, herdr, nats, pagerduty,
> matched in any case in `.rs` and `Cargo.toml` files and in guides under `crates/` outside
> `crates/adapters/`.

`PLAN.md`, the paragraph "Decided: folder trust", after "The writer (`maykr_harness_claude::trust`)":

> Which checkout a directory belongs to, the lock, the replacing and the scripts for another host are
> shared by the harness adapters (`maykr_harness_files`).

`PLAN.md`, step 10m: `harness-claude/src/json_text.rs` is `harness-files/src/json_text.rs`.

`PLAN.md`, a new step:

> **The file code of the harness adapters is shared.** `crates/adapters/harness-files` holds what
> every harness adapter does alike with a file of a host: lock, replace in one step, set a key and
> change no other byte, own an instruction file whole, find the checkout of a directory. `harness-codex`
> and `harness-pi` are there as shells that refuse every plan. Details: `docs/build/files.md`.

`CLAUDE.md` of the repository, the rule about the core: the list in brackets gets `codex` and `pi`.
