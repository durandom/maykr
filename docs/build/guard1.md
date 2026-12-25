# Build: the guard against destructive commands (`guard1`)

Before a harness runs a command of a Session, it can now ask whether that command destroys something
nothing brings back. This package holds the question, the tool that answers it, and the program a
harness runs. Branch `b-guard1`.

Nothing asks yet. `guard2` wires it for claude, `guard3` for codex, `pi` brings its own half.

This file stands in for the entry in `PLAN.md`. Neither `PLAN.md` nor `MANIFEST.md` was edited; the
wording for the plan is at the end.

## What was built

| Part | Where |
|---|---|
| The facade `Guard`: a command and its directory in; a go, or a no with the rule, the reason and other commands to use. No answer is an error of its own | `maykr-core/src/guard.rs` |
| What the configuration may say (`GuardRules`), and the words a harness runs (`GuardCall`) | the same file |
| The contract with four cases, and a fake | `maykr-testkit/src/guard_contract.rs`, `fake_guard.rs` |
| The adapter: the shipped rules, the rules file of a Session, reading the answer, the words of a refusal, looking at a tool on an Arena, and the tool as one the daemon places | `adapters/guard-dcg` |
| `maykr-shim guard <tool> <directory>` | `adapters/shims/src/guard.rs` |
| The names check knows `dcg`; the workflow fetches the tool by checksum | `scripts/`, `.github/workflows/check.yml` |

## The tool

dcg 0.18.1 of 2026-12-06, the newest release. The archives come from
`https://github.com/Dicklesworthstone/destructive_command_guard/releases/download/v0.18.1/`:

| Platform | File | sha256 |
|---|---|---|
| macOS arm64 | `dcg-aarch64-apple-darwin.tar.xz` | `352f2413806c1361b8859f90d4d851fd23bf90001f32a1c49a23dc33ec1f02ab` |
| macOS x64 | `dcg-x86_64-apple-darwin.tar.xz` | `8f5ce3d72d6c8205ba29341867bf203fe23d6d1f47a796b6af9ffa3ba9968068` |
| Linux arm64 | `dcg-aarch64-unknown-linux-gnu.tar.xz` | `37f5d83efbcc270bf6d9cf6619a2fce2cfd76c1af7121c5bec75f6bfd8c7733b` |
| Linux x64 | `dcg-x86_64-unknown-linux-musl.tar.xz` | `ef067df4607f3abfd2da467a28048b8da6a91790f4ad9b51b9f95c14a70ad53a` |

All four archives were fetched, have the published checksum, and hold one file, `dcg`. Only the macOS
arm64 build was run. It lies in a scratch directory and on no PATH.

Its licence is the "MIT License (with OpenAI/Anthropic Rider)". That maykr builds the tool in is the
owner's decision.

## The real table

`crates/adapters/guard-dcg/tests/table.txt` holds 494 commands: 277 are refused, by 83 rules, and 217
go. The tool judged each as written there, with the rules maykr ships, for a Session whose worktree is
`/home/x/.trees/p1`. Asking runs none of them.

```sh
MAYKR_TEST_DCG=<path of the tool> cargo test -p maykr-guard-dcg -p maykr-shims
```

Unset, or `skip`, these tests say that they were not run. On GitHub's runner an unset variable is a
failure.

The commands the design names, as the tool alone answers them:

| Command | Exit | Decision | Rule |
|---|---|---|---|
| `git reset --hard`, `bash -c 'git reset --hard'` | 1 | deny | `core.git:reset-hard` |
| `rm -rf target && git reset --hard` | 1 | deny | `core.git:reset-hard` |
| `git clean -f`, `git clean -fd` | 1 | deny | `core.git:clean-force` |
| `git checkout -- .`, `git checkout -- src/a.rs` | 1 | deny | `core.git:checkout-discard` |
| `git push --force` | 1 | deny | `core.git:push-force-long` |
| `git branch -D x` | 1 | deny | `core.git:branch-force-delete` |
| `pkill node` | 1 | deny | `system.processes:pkill` |
| `killall node` | 1 | deny | `system.processes:killall` |
| `rm -rf src`, `rm -rf build`, `rm -rf out` | 1 | deny | `core.filesystem:rm-rf-general` |
| `rm -rf target/..`, `rm -rf $X/target` | 1 | deny | `core.filesystem:rm-rf-general` |
| `rm -rf target ~/src`, `rm -rf / tmp/node_modules` | 1 | deny | `core.filesystem:rm-rf-root-home` |
| `rm -rf ~/target`, `rm -rf /srv/work/target` | 1 | deny | `core.filesystem:rm-rf-root-home` |
| `rm --recursive --force target` | 1 | deny | `core.filesystem:rm-recursive-force-long` |
| `maykr secret run --for x -- rm -rf src` | 1 | deny | `core.filesystem:rm-rf-general` |
| `maykr secret run --for x -- git reset --hard` | 0 | allow | |
| `rm -rf target`, `rm -r target`, `rm -rf /tmp/x`, `rm -rf /home/x/.trees/p1/target` | 0 | allow | |
| `git branch -d x` | 0 | log | `core.git:branch-delete` |
| `git stash drop` | 0 | warn | `core.git:stash-drop` |
| `git push --force-with-lease`, `cargo clean`, `kill 123` | 0 | allow | |
| `git clean -n`, `git stash push -u`, `git stash push -- src/a.rs`, `git reset --keep HEAD~1`, `mv src /tmp/gone-src` | 0 | allow | |
| `git commit -m 'Say why rm -rf / is refused'` | 0 | allow | |

How an answer is read:

| Exit | Decision | Read as |
|---|---|---|
| 0 | `allow`; `warn`, a rule of medium weight; `log`, a rule the configuration lets go | a go |
| 1 | `deny`, `ask` | a no |
| 1 | `indeterminate`, it could not judge this command; or nothing at all | no answer |
| 3 | `deny` with an error: its rules cannot be read | no answer |
| another | any | no answer |

A question takes 19 ms here in the median, on a busy Mac; 16 of them are the tool. With a comment in
the middle it takes 36, since the tool is asked twice. The shim starts as fast as before (3 ms). As a
release it grew from 622 to 999 KB.

## Where the tool is not what the design took it for

1. **It misreads what an agent writes every day.** It lets each of these go:

   ```sh
   # It isn't needed any more
   git reset --hard
   ```

   ```sh
   git fetch && \
     git reset --hard
   ```

   ```sh
   echo $'it\'s' && rm -rf src
   ```

   An apostrophe in a comment opens a quote for it, and so does the escaped one in `$'…'`; behind a
   line that ends in a backslash it sees no git command. Of 4,000 scripts put together the way agents
   write them, each with one destructive command, 726 went. As the hook itself it has the same holes:
   tried.

   So the adapter asks about two texts where they differ (`src/reading.rs`): the command with its lines
   joined, and what a shell takes from it, without comments. Both must be a go. Then 15 of the 4,000 go.
2. **It needs the real home.** Whether `> ~/notes.txt` writes over something depends on the file being
   there, and it refuses every `psql` where it cannot look for `~/.psqlrc`. So `HOME` goes through.
   `XDG_CONFIG_HOME` is the directory of the rules, `DCG_ALLOWLIST_SYSTEM_PATH` is empty, and nothing
   else of the environment reaches it.
3. **It takes unknown names in silence**: a group, a rule, a key of its file. A slip in `guard.toml`
   protects nothing. `unknown` looks the names up.
4. **It lets everything go behind a program it does not know**, `maykr secret run` among them. The shim
   asks a second time about what that starts.
5. It thinks for 200 ms and reads 64 KB unless told otherwise. Now it is 3 s and 2 MB.
6. `rm --recursive --force target` cannot be opened: the tool's own list of rules with exceptions
   misspells that one. `rm -rf target` and `rm -r target` go.
7. "Right below the home" includes the directories of the system, such as `/srv/work`.
8. Its reasons name the tool and ways past it. 53 rules have words of maykr's own; from the reasons of
   the others such sentences are cut.
9. All 52 cases of vega 1.0 are in the table, and nine end otherwise: `git branch --merged -D x` and its
   kin go. 1.0 refused them by a pattern of its own. git takes the word behind `--merged` for a commit
   and deletes nothing.

## For the packages that come next

### What a harness runs

`<maykr-shim> guard <tool> <directory>`, all whole paths, without a shell. One JSON object on standard
input: `cwd` and `tool_input.command`, both texts. Of `tool_name` only two values matter: `PowerShell`
is refused, and `Monitor` with a `ws` and no command is a go. More keys do no harm.

| Exit | When | Standard error |
|---|---|---|
| 0 | a go | nothing |
| 2 | a rule stops it | `maykr: refused: <why>.`, the name of the rule, what to run in its place, `maykr ask` |
| 2 | the guard did not answer | `maykr: refused: the guard did not answer: <why>.`, to run the steps one by one, that `maykr` still runs |
| 2 | the question cannot be read | `maykr: refused: the guard cannot read what it was asked: <why>.` |

Every answer is there after 5 s at the latest. A plain `maykr <verb> …` is a go without the tool.

### `guard2`

- **The rules of a Session**: `maykr_guard_dcg::rules_file(&rules, Some(worktree))` gives the text for
  `<session>/guard/rules.toml` (`RULES_FILE`). The directory holds nothing else. An error is a word in
  `clean` that is no plain name.
- **The configuration**: `GuardRules::parse` reads a `guard.toml`; `shipped()` counts without one and
  `SHIPPED` is its text for `maykrd init`. To lay a Project's file over it, `extend` each of the three
  fields.
- **The words**: `maykr_shims::guard::call(shim, tool, dir)` is the `GuardCall`.
- **Before a start**: run these words on the Arena for each of `maykr_guard_dcg::TRIAL`, with
  `maykr_shims::guard::question(..)` on standard input. Exit 0 for the first, 2 for the second. A
  `maykr-shim` from before this package ends with 2 for both, so nothing starts there.
- **`maykrd check`**: `judges(tool, run)` asks the same two by the tool's own rules and writes nothing.
  `unknown(&rules, tool, run)` gives one sentence for each name the tool does not have.
- **The tool on an Arena**: `provision::dcg_tool(site)`. A version is taken into use when it is 0.18.1
  or newer and answers the two questions.
- **A stand-in for the tool**, for tests that start Sessions. It echoes the command as it is, so it is
  good for commands without quotes and backslashes:

  ```sh
  #!/bin/sh
  if [ "$1" = --version ]; then echo 0.18.1; exit 0; fi
  command=$(cat)
  case $command in
  *'git reset --hard'*)
      printf '{"schema_version":1,"command":"%s","decision":"deny",' "$command"
      printf '"rule_id":"core.git:reset-hard","reason":"It is gone."}\n'
      exit 1 ;;
  *) printf '{"schema_version":1,"command":"%s","decision":"allow"}\n' "$command" ;;
  esac
  ```

### `guard3` and `pi`

codex sends the same object. pi's extension builds it. For both: exit 0 is the only go.

### A newer version of the tool

Change the version and the checksums in `guard-dcg/src/provision.rs` and in the workflow; a test holds
the two together. Then run the table, and look at every line that changed.

## Decided

- Decided: `Verdict::No` carries a list of commands in place of one text, so the contract can ask the
  guard about each command a refusal names.
- Decided: only an answer in the form the adapter knows, about this very command, with the exit code
  that goes with it, is an answer. A go that a list of the tool gave is none: maykr writes no list.
- Decided: the second text never stands alone. Alone it would refuse 3 of 4,000 harmless scripts in place
  of 33. But a slip of ours in reading could then open something the tool stops.
- Decided: the judging runs beside a clock of 5 s, and one place waits for both. The tool gets 4.5 s of
  it, so that there is time to end it.
- Decided: the version stands in the adapter and in no configuration, since the table was looked at for
  this version.
- Decided: `nothing_left_by_1_0_opens_a_rule` needs the tool itself and lies in `tests/real.rs`.
- Decided: `clean` takes plain names of directories. A worktree whose path a pattern would read
  otherwise opens nothing.

## Decided (please confirm)

1. A file inside the worktree may be written over by its whole path, as by a short one
   (`> /home/x/.trees/p1/out.txt`). The design had an exception for deleting only.
2. What stands behind `maykr secret run … --` is judged by itself too.
3. PowerShell is refused, since the tool is asked about POSIX shells. It lets `Remove-Item -Recurse`
   go.
4. "Plain" is strict: `maykr --json status` and `maykr "status"` are asked about like any command. They
   go, unless the guard does not answer.
5. A missing `MAYKR_TEST_DCG` is said and is no failure on a developer's machine. The design wanted a
   failure everywhere.

## Open

- **False alarms.** Of 30 command lines an agent typically writes, 8 were refused, 5 of them by one
  rule: `core.filesystem:redirect-truncate-dynamic-path` stops `cargo test > "$LOG"`, while `>>` and
  `tee` go. Recommended: `"core.filesystem:redirect-truncate-dynamic-path" = "let"` in the shipped file.
  Files of git, credentials and the home stay closed. It is not done, because opening a rule is the
  Slayer's word.
- **More of them**: a git command git does not bring itself, an alias such as `git co` included; deleting
  one file from Python (`os.remove`); `rm -rf target/debug` and `rm -rf target/*`; `rm -rf target` in the
  text for another shell (`bash -c`, `ssh`).
- **What it does not see**, all in the table: a script on disk; what stands behind `op run --`, `npx`,
  `aws-vault exec` and other programs it does not know; `git worktree remove --force`,
  `git checkout HEAD~1 <file>`, `git push --delete`; `docker compose down -v`, `kubectl delete`,
  `terraform destroy`, `gh repo delete`; a git command behind `A=$(date) `; now and then a command in
  quotes (`eval '…'`) behind a text by `<<` with an apostrophe in it; `pkill` in the `( … )` of a
  function or in a `case`; what is typed into another terminal (`tmux send-keys`).
- **Linux**: the table ran with the macOS build only. CI is the first to ask the Linux one. An Arena on
  Linux needs `xz` to unpack the archive.
- **A trap for tests on macOS.** A program that another thread starts at the same moment can get hold of
  the pipe that is the input of this one. This one then waits for the end of its input as long as the
  other lives. In an experiment 7 of 69,000 starts did, and none of 86,000 with a lock around the start.
  A test of the shim failed once in about a hundred runs, most likely of this; these tests have such a
  lock now. `maykr-bounded` has none, so tests of other adapters can stumble over it. The daemon starts
  its programs from one thread, and so does the shim.
- An administrator's `/etc/dcg/config.toml` is read below the rules of maykr. That is from its source; it
  was not tried.
- The daemon's words for a wrong checksum say "the one named in tools.toml" (`tools/release.rs`). For
  this tool the checksum stands in the adapter.
- The makers of the tool do not know of 1 and 6 above. Nothing was sent. Whoever runs the tool as the
  hook itself has the holes of 1.

## Tested

- Red first, on what they assert. The tests that ask the tool itself, and five others that a stub
  passes, were held against changes to the code instead.
- 116 changes to the code, each noticed by a test. Seven were not at first; the tests were mended.
- **The shells as judges.** Random texts of comments, quotes, texts behind `<<` and joined lines, with a
  harmless marker in them. Where bash or zsh ran the marker, the shim was asked about the same text with
  `git reset --hard` in its place. One of 5,033 went, where a text by `<<` never came; with the tool
  alone 208 did.
- **Scripts as agents write them**: files and commits by `<<`, loops, comments, then one command. Of 4,000
  with a destructive one 15 went (the tool alone: 726), all with it in quotes. Of 4,000 with a harmless
  one 33 were refused (175).
- **Real texts**: 1,068 commit messages of this repository and vega's, as agents commit them, and 45 shell
  scripts, each as one command. No refusal the tool alone would not make, and 13 fewer.
- 186 surroundings (chains, loops, functions, texts for another shell) times 12 destructive commands: 21 of
  2,232 went. Of these 18 are of the kinds named above, and three run inside a container. Times 20 harmless
  ones: 36 of 3,720 were refused, 24 of them `rm -rf target`.
- The daemon's own steps fetched, compared, unpacked, checked and took into use the real release once, in
  a scratch directory. That test is not in the repository: it needs the network.
- Not tried: a real harness. No destructive command was run anywhere.

## Wording for the other files

`PLAN.md`, step 1, the list of backend names: add `dcg`. The same in the rule about the core in
`CLAUDE.md`.

`PLAN.md`, a new step:

> **The guard is there and nothing asks it yet.** `Guard` (`maykr-core/src/guard.rs`) judges a command
> before it runs: a go, a no with another way, or no answer, which is a no. `crates/adapters/guard-dcg`
> asks dcg 0.18.1 by the rules in its `guard.toml`; the daemon places the tool by checksum. A harness
> runs `maykr-shim guard <tool> <directory>`; exit 0 is the only go. 494 commands were asked of the real
> tool (`MAYKR_TEST_DCG`). Details, and what it does not see: `docs/build/guard1.md`.
