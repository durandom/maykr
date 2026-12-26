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
| The adapter: the shipped rules, the rules file of a Session, what the tool is asked in the place of a command, reading the answer, the words of a refusal, looking at a tool on an Arena, and the tool as one the daemon places | `adapters/guard-dcg` |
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

`crates/adapters/guard-dcg/tests/table.txt` holds 814 commands: 491 are refused, by 90 rules, and 323
go. The tool judged each as written there, with the rules maykr ships, for a Session whose worktree is
`/home/x/.trees/p1`. Asking runs none of them.

```sh
MAYKR_TEST_DCG=<path of the tool> cargo test -p maykr-guard-dcg -p maykr-shims -- --include-ignored
```

16 tests ask the tool itself, and three wait for seconds of real time. They run in the full check only, and
fail there when `MAYKR_TEST_DCG` is unset, as the tests of the other adapters do without their tools. `skip`
leaves them out. So `scripts/gate.sh` and `scripts/check.sh --full` need the variable now, as they need
`MAYKR_TEST_BD`.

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

A question takes 16 ms here in the median, and 13 of them are the tool. Each further text costs another
question: 30 ms with a comment in the middle, 33 for a commit with its message by `<<`. The shim starts as
fast as before, in 2 ms. As a release it grew from 622 to 1,165 KB.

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

   So the adapter asks about up to four texts where they differ (`src/reading.rs`), and all must be a
   go: the command with its lines joined; what a shell takes from it, without comments; the command taken
   apart, see 10; and that once more with each text by `<<` where the tool looks for it. Then none of the
   4,000 goes. Most commands need one or two questions.
2. **It needs the real home.** Whether `> ~/notes.txt` writes over something depends on the file being
   there, and it refuses every `psql` where it cannot look for `~/.psqlrc`. So `HOME` goes through.
   `XDG_CONFIG_HOME` is the directory of the rules, `DCG_ALLOWLIST_SYSTEM_PATH` is empty, and nothing
   else of the environment reaches it.
3. **It takes unknown names in silence**: a group, a rule, a key of its file. A slip in `guard.toml`
   protects nothing. `unknown` looks the names up.
4. **It lets everything go behind a program it does not know**, `maykr secret run` among them. The shim
   asks a second time about what that starts, and the adapter about what stands behind a `--`, and about
   `rm` and the commands of git that can lose something wherever they stand (not behind `echo`).
5. It thinks for 200 ms and reads 64 KB unless told otherwise. Now it is 3 s and 2 MB.
6. `rm --recursive --force target` cannot be opened: the tool's own list of rules with exceptions
   misspells that one. `rm -rf target` and `rm -r target` go.
7. "Right below the home" includes the directories of the system, such as `/srv/work`.
8. Its reasons name the tool and ways past it. 57 rules have words of maykr's own; from the reasons of
   the others such sentences are cut.
9. All 52 cases of vega 1.0 are in the table, and nine end otherwise: `git branch --merged -D x` and its
   kin go. 1.0 refused them by a pattern of its own. git takes the word behind `--merged` for a commit
   and deletes nothing.
10. **It misses some commands where they stand, and stops them by themselves.** Each of these went:

    | Command | Why |
    |---|---|
    | `git checkout src/a.rs`, `git checkout HEAD~1 src/a.rs`, `git checkout "*"` | it takes the file for a branch, unless there is a `--` |
    | `F=src/a.rs; cargo test; git checkout $F`, `git checkout $(git diff --name-only)` | the same |
    | `A=$(date) git reset --hard` | a command in a value hides the git behind it |
    | `cat > a.md <<'A' && cat > b.md <<'B'`, `cat > a.md <<'E' \|\| {`, and any command behind the texts | it looks for these texts behind the whole statement, and takes the commands there for one |
    | `cleanup() { pkill -f x; }; trap cleanup EXIT`, `a=("it's"); pkill x`, and `pkill x` in a `case` of several lines | `pkill` and its like it knows only at the beginning of a command |
    | `if rm -r src; then`, `! rm -r src`, `time eval '…'`, `2> a.log eval '…'` | words of the shell and a redirection hide `rm -r` and `eval` |
    | `(cd src && git branch topic -D)` | the bracket hides the last flag |
    | `op run -- git reset --hard`, `npx foo rm -r src`, `tmux new -d git clean -fd`, `kubectl exec p -- pkill x` | see 4 |
    | `run() { "$@"; }; run pkill x`, `G=/usr/bin/git; $G checkout src/a.rs`, `echo 'git reset --hard' \| $SHELL` | it follows no function that runs its words, and no program that a variable names |
    | `grm -rf src`, `gtimeout 5 git reset --hard`, `gfind src -delete` | the names the GNU tools have on a Mac |
    | `git ls-files \| xargs git checkout --` | it finds no file there |
    | `tmux send-keys -t x 'git reset --hard' Enter` | it takes that for text |
    | `eval "# it's⏎git reset --hard"`, `cat <<'E' \| bash` with an apostrophe in a comment | an odd quote inside a text for a shell |
    | `echo 'git reset --hard' \| (cd src && bash)`, `f() { bash; }; echo '…' \| f` | it follows no pipe into a bracket |
    | `bash <<E`, or `cat > x.sh <<E` and `bash x.sh`, with `"\$(git reset --hard)"` in it | it does not take the backslash away |
    | `printf 'git reset --hard' > x.sh && bash x.sh` | it follows a script from its file to the shell where `<<` writes it, and by nothing else |
    | `cat > x.sh <<'E'` and `bash x.sh` in a `$(…)`, in quotes for `ssh`, or behind `read -r a <<< "$(ls)"` | nor there |
    | `git commit -m "$(cat <<-'E' …)"` with a tab before the last `E`, and then `x=$(⏎git reset --hard⏎)` | it does not find the end of the text |
    | `cat > a.md <<'E'; ls` or `(cat <<'E') > a.md`, and `curl … \| sh` behind the text | its grammar does not know such a line, and leaves this rule out for all of the command |
    | `x=$(cat <<'E')`, and a command in the next line | it waits for a text there, and most shells do not |
    | `cat > x.sh <<'E'` with `git checkout src/a.rs` in it, and then `bash x.sh` | it follows the file, and misreads in it what it misreads anywhere |

    The third text holds each such command on a line of its own, in words the tool knows
    (`src/apart.rs`): `git checkout -- src/a.rs`. Which words name files `src/checkout.rs` finds out, by the
    disk, the name, and what the script says before. Where something before a command hides it, a `true;`
    goes between them. What a shell is handed, in quotes, by `<<` or through a pipe, is read the same way. In
    a text that goes elsewhere by `<<` those commands stand right before it, if anything in the command can
    run a text at all. The tool then knows whether that one is run, or only names them. What a command
    writes to a file, by `<<`, `echo` or `printf`, stands there by itself where another command names that
    file and can run it. The third and the fourth text never stand alone either, so they can only stop more.
11. **It says its version in every answer.** Only an answer of 0.18.1 counts.
12. A `let` or a `stop` counts for the one rule it names, exactly: no pattern and no name of a group. Each
    rule of the table was tried. The one exception is in the tool: a `let` for
    `core.git:branch-force-delete` counts for `core.git:branch-delete` too, and maykr ships that one open.

## For the packages that come next

### What a harness runs

`<maykr-shim> guard <tool> <directory>`, all whole paths, without a shell. One JSON object on standard
input: `cwd` and `tool_input.command`, both texts. Of `tool_name` only two values matter: `PowerShell`
is refused, and `Monitor` with a `ws` and no command is a go. More keys do no harm. The object is taken
as soon as it is whole: the input need not end, and nothing may stand behind it.

The home is taken from `HOME`. The guard looks at the disk below `cwd` and the home, to tell whether a
word of `git checkout` names a file.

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
  `clean` that is no plain name. As `worktree` never name the home or a directory above it: `> ~/x` and
  `rm -rf ~/target` would go. Where a Session has no worktree, name none.
- **The configuration**: `GuardRules::parse` reads a `guard.toml`; `shipped()` counts without one and
  `SHIPPED` is its text for `maykrd init`. To lay a Project's file over it, `extend` each of the three
  fields. An empty `guard.toml` is a valid one: then only the rules about git, files and disks are on, and
  no directory is clean.
- **The words**: `maykr_shims::guard::call(shim, tool, dir)` is the `GuardCall`.
- **Before a start**: run these words on the Arena for each of `maykr_guard_dcg::TRIAL`, with
  `maykr_shims::guard::question(..)` on standard input. Exit 0 for the first, 2 for the second. A
  `maykr-shim` from before this package ends with 2 for both, so nothing starts there.
- **`maykrd check`**: `judges(tool, run)` asks the same two by the tool's own rules and writes nothing.
  `unknown(&rules, tool, run)` gives one sentence for each name the tool does not have, and for each rule
  of a group that is not on: such a rule stops nothing. Ask it about the rules with those of the Project
  laid over, or it takes a group that is on for all for one that is not.
- **The tool on an Arena**: `provision::dcg_tool(site)`. A version is taken into use when it is 0.18.1
  and answers the two questions. A newer one is not.
- **maykr and the tool go up together.** The shim takes answers of the one version it was built with. A
  Session whose hook names a tool of another version gets a no to every command but `maykr` itself. So
  keep the tool a running Session names, and place the new one beside it, before `maykr-shim` changes.
- **A stand-in for the tool**, for tests that start Sessions. It echoes the command as it is, so it is
  good for commands without quotes and backslashes:

  ```sh
  #!/bin/sh
  if [ "$1" = --version ]; then echo 0.18.1; exit 0; fi
  command=$(cat)
  printf '{"schema_version":1,"dcg_version":"0.18.1","command":"%s",' "$command"
  case $command in
  *'git reset --hard'*)
      printf '"decision":"deny","rule_id":"core.git:reset-hard","reason":"It is gone."}\n'
      exit 1 ;;
  *) printf '"decision":"allow"}\n' ;;
  esac
  ```

### `guard3` and `pi`

codex sends the same object. pi's extension builds it. For both: exit 0 is the only go.

Not tried with codex itself: whether the command comes as the agent wrote it, or inside of `bash -lc '…'`.
The guard stops a destructive one in both. But inside of it `rm -rf target` is always refused, since the
tool knows no clean directory in a text for another shell.

### A newer version of the tool

Change the version and the checksums in `guard-dcg/src/provision.rs` and in the workflow; a test holds
the two together. Then run the table, and look at every line that changed. The lists `UNLISTED` and
`SCRIPTS` (`src/there.rs`) name what the tool answers with and does not list; look whether they still hold.

## Decided

- Decided: `Verdict::No` carries a list of commands in place of one text, so the contract can ask the
  guard about each command a refusal names.
- Decided: only an answer in the form the adapter knows, of version 0.18.1, about this very command, with
  the exit code that goes with it, is an answer. A go that a list of the tool gave is none: maykr writes
  no list.
- Decided: only the first text ever stands alone. Alone the second would refuse 3 of 4,000 harmless
  scripts in place of 33. But a slip of ours in reading could then open something the tool stops. The
  review tried the fourth in the place of the third: that opened 1,728 scripts.
- Decided: a shell that is handed nothing where it stands gets every text of its script, since a bracket or
  a function around it may be handed one. That holds where it is started. `which bash` only names one, and
  `git commit -m 'Refuse git reset --hard'` beside it goes.
- Decided: a word of `git checkout` is taken for a file when it is there, when no branch can be called so
  (`src/`, `*.rs`), and when it ends like one (`a.rs`), wherever it is: behind `ssh` nobody can look. A
  branch that is called like a file is then refused too, although git would only switch. The refusal names
  `git switch <branch>`, which has one meaning. It is rare: of 3,780 branches in 58 repositories one is
  called like a directory at the top of its own, and none ends like a file.
- Decided: the question is taken as soon as it is whole. On macOS another program that the harness starts
  in the same instant can hold the pipe open: see the trap below. Reading to its end, the shim then said no
  after five seconds.
- Decided: without the tool the tests that need it fail. They passed in no time, and `cargo test` keeps to
  itself what a test says that passes.
- Decided: the judging runs beside a clock of 5 s, and one place waits for both. The tool gets 4.5 s of
  it, so that there is time to end it.
- Decided: the version stands in the adapter and in no configuration, since the table was looked at for
  this version.
- Decided: `nothing_left_by_1_0_opens_a_rule` needs the tool itself and lies in `tests/real.rs`.
- Decided: `clean` takes plain names of directories. A worktree whose path a pattern would read
  otherwise opens nothing.

## Decided (please confirm)

The review looked at each and would keep it.

1. A file inside the worktree may be written over by its whole path, as by a short one
   (`> /home/x/.trees/p1/out.txt`). The design had an exception for deleting only. A `..` in the path, the
   worktree beside it and `.git` stay refused. A link in the worktree that leads out of it is not seen, by its
   whole path (`> /home/x/.trees/p1/link/a`) as little as by a short one (`> link/a`).
2. What stands behind `maykr secret run … --` is judged by itself too.
3. PowerShell is refused, since the tool is asked about POSIX shells. It lets `Remove-Item -Recurse`
   go.
4. "Plain" is strict: `maykr --json status` and `maykr "status"` are asked about like any command. They
   go, unless the guard does not answer.

## Open

### For the owner

- **One rule makes most of the false alarms.** Of 30 command lines an agent typically writes, 8 were
  refused, 5 of them by `core.filesystem:redirect-truncate-dynamic-path`: it stops `cargo test > "$LOG"`,
  while `>>` and `tee` go. Recommended by the builder and by the review:
  `"core.filesystem:redirect-truncate-dynamic-path" = "let"` in the shipped file. It is not done, because
  opening a rule is the Slayer's word.
  - What it opens: writing over a file that only a variable names, such as `X=~/notes.txt; echo > "$X"`,
    `echo > "$DIR/.env"` or `for f in src/*.rs; do echo > "$f"; done`.
  - What stays closed: `> ~/notes.txt`, `> "$HOME/notes.txt"`, the start files of a shell, keys, and
    whatever lies in `.git`.
  - Why it costs little: `> src/a.rs` goes today, by the tool's own rules.
  - The 38 shell scripts of this repository and of vega 1.0, each written by `<<` and then run: 19 are
    refused, 13 of them by this rule.
- **Groups that are off.** The tool has 104 groups of rules. Three are always on, and maykr turns on five
  more. What others would stop goes today:

  | Command | Group |
  |---|---|
  | `git push --mirror`, `git push origin --delete x`, `git worktree remove --force x`, `git gc --prune=now` | `strict_git` (it stops `git rebase`, `git commit --amend` and `git add .` too; each can be let by its name) |
  | `docker compose down -v` | `containers.compose` |
  | `sqlite3 x.db 'DROP TABLE y'`, `mysql -e 'DROP DATABASE x'`, `redis-cli flushall`, `mongosh --eval 'db.dropDatabase()'`, `supabase db reset` | `database.sqlite`, `database.mysql`, `database.redis`, `database.mongodb`, `database.supabase` |
  | `kubectl delete ns x`, `helm uninstall x`, `terraform destroy` | `kubernetes.kubectl`, `kubernetes.helm`, `infrastructure.terraform` |
  | `gcloud projects delete x`, `aws s3 rb s3://x --force` | `cloud.gcp`, `storage.s3`, and `cloud.aws`, `cloud.azure` |
  | `gh repo delete x` | `platform.github` |
  | `rsync -a --delete a/ src/` | `remote.rsync` |
  | `chmod -R 777 .` | `system.permissions` |
  | `sudo reboot`, `sudo systemctl disable x` | `system.services` |
  | `npm unpublish x` | `package_managers` (it stops `npm publish` and `brew uninstall x` too) |

  Apart from `strict_git` and `package_managers` each let its harmless neighbours go when it was tried
  (`docker compose down`, `kubectl get pods`, `gh pr create`, `rsync -a a/ src/`, `aws s3 cp a s3://x/`), so
  they cost little.

### What the guard does not see

Every command here goes: tried. Those marked with a star are lines of the table, so a version of the tool
that sees one is noticed.

- **A script on disk**: `bash scripts/x.sh a b`\*, `make reset`, `npm run clean`,
  `curl -o x.sh … && sh x.sh`\*, `crontab x.txt`. One that the same command writes and then runs is seen.
  Not so in these cases:
  - It runs without a shell or a path: a `Makefile` by `<<` and then `make x`; `echo '…' > x; PATH=.:$PATH x`.
  - A variable names it for the writing alone: `S=x.sh; echo '…' > "$S"; bash x.sh`. Or for the run alone,
    and it is called like a document: `echo '…' > x.txt; for f in *; do sh "$f"; done`.
  - It is written in the text for another shell and runs outside of that, `sh -c "echo '…' > x.sh"; sh x.sh`\*
    and the same with `ssh h`; or it runs in one by `<<`, `bash <<E` with `sh x.sh` in it\*.
  - A program makes it up: `python3 -c 'open("x.sh", "w").write("…")'; sh x.sh`.
  - `(crontab -l; echo '0 1 * * * git reset --hard') | crontab -`.
- **A download that is run, behind words the tool cannot parse.** `curl … | sh` is stopped, but not in a
  command with `[ "$a" \< "$b" ]`\*, `exec 3<>x`, two texts for one command (`cat <<A <<B`), a bracket that
  closes on the line of its text (`x=$(cat <<'E')`), or what only zsh knows, such as `ls *(.)`.
- **No rule of the tool is about it**:
  - git: `git checkout -B x origin/main`\*, `git switch -C x`\*, `git update-ref refs/heads/main HEAD~5`\*,
    `git reflog delete HEAD@{1}`, `git mv -f a.rs src/a.rs`\*, `git diff | git apply -R`\*,
    `git stash drop` (the tool only warns; `"core.git:stash-drop" = "stop"` closes it).
  - Files, one by one or by a short path: `rm -f src/*`\*, `rm $(git ls-files)`\*,
    `for f in *; do rm "$f"; done`\*, `> src/a.rs`\*, `cp /dev/null src/a.rs`\*.
  - Processes: `kill 0`\*, `fuser -k 3000/tcp`, `npx kill-port 3000`, `launchctl bootout gui/501/x`.
  - The tools of a framework: `npx prisma migrate reset --force`\*, `rails db:drop`.
- **A command behind a program the tool does not know**, when it stands in quotes there
  (`npx concurrently 'git reset --hard'`\*, `wt switch x -x 'git reset --hard'`\*,
  `vim -c ':!git reset --hard'`), when that program adds the file (`fd -e rs -x git checkout --`\*), or when
  it is neither git nor `rm` and there is no `--` before it (`docker exec x pkill node`\*).
- **`git checkout src/a.rs` in a text that the tool reads itself**: for `awk`, `perl -e`, `node -e`,
  `python3 -c`, `git submodule foreach '…'`\*, `git rebase -x '…'`. Other commands of git are stopped there.
- **Words that come from elsewhere**: `echo git reset --hard | xargs`\*,
  `while read -r f; do git checkout "$f"; done < a.txt`\*, `git checkout "$1"` in a function, a list
  (`args=(--hard); git reset "${args[@]}"`\*), a later word of a loop
  (`for c in ls 'git reset --hard'; do $c; done`\*), `alias x='git checkout src/a.rs'; x`, flags of `rm`
  (`rm $FLAGS src`), and what is typed from a file (`tmux send-keys -t x "$(cat a.sh)" Enter`). A variable
  that the same command sets is seen, and so is a function that runs its words.
- **A command in a variable of another language**: `cmd = 'git reset --hard'` and then
  `subprocess.run(cmd, shell=True)` in a script for Python\*. Written into the call it is stopped.
- **Quotes three deep, and odd forms**: `=git reset --hard`, which only zsh reads; `git reset '--hard' &`;
  `eval -- 'git reset --hard'`; `. <(echo 'git checkout src/a.rs')`\*; `trap '…' EXIT` in a `<(…)`.
- **Below `/tmp`** the tool lets everything be deleted and written over: `rm -rf /tmp/*`\*.

### False alarms that stay

- A git command git does not bring itself, an alias such as `git co` included; deleting one file from Python
  (`os.remove`); `rm -rf target/debug` and `rm -rf target/*`; `rm -rf target` in the text for another shell
  (`bash -c`, `ssh`).
- `git checkout docs` where `docs` is a branch and a directory, and a branch that ends like a file,
  `feature/a.rs`\*.
- Prose that is typed in another terminal and reads like a command: `tmux send-keys -t x 'Do not rm -rf src;
  move it' Enter`.
- A directory of `mktemp -d` that a function deletes, `cleanup() { rm -rf "$T"; }`\*, or whose deletion an
  `if` asks about, `if ! rm -rf "$T"; then`\*. In a script without either it goes.
- A document by `<<` with a line that begins with a destructive command, where another one stands on its line
  (`cat > a.md <<'A' && cat > b.md <<'B'`\*), or beside `[[ … ]]`, `[ … ]`, `eval`, a program that a variable
  names (`"$BIN" run`) or words for a shell (`sh -c 'ls *.rs'`). The same line in a message
  (`git commit -m "$(cat <<'A' …)"`) beside `xargs`. This file is another one: it is full of odd quotes.
- What is too long for the tool: a script of 14 KB in the words of `python3 -c` or `node -e`, a document of
  12 KB beside `"$BIN" run`, and a command of git from 64 KB on, its text by `<<` included. The way out is a
  file: written by `<<` in a call of its own, and then `python3 x.py` or `git commit -F a.md`.

### More

- **Linux**: the table ran with the macOS build only. CI is the first to ask the Linux one. An Arena on
  Linux needs `xz` to unpack the archive.
- **A trap for tests on macOS.** A program that another thread starts at the same moment can get hold of
  the pipe that is the input of this one. This one then waits for the end of its input as long as the
  other lives. In an experiment 7 of 69,000 starts did, and none of 86,000 with a lock around the start.
  A harness that starts several programs at once can do that to the shim, so the shim does not wait for the
  end of its input any more. It starts its tool from one thread, and so does the daemon. `maykr-bounded`
  has no lock, so tests of other adapters can stumble over it.
- An administrator's `/etc/dcg/config.toml` is read below the rules of maykr. That is from its source; it
  was not tried.
- The daemon's words for a wrong checksum say "the one named in tools.toml" (`tools/release.rs`). For
  this tool the checksum stands in the adapter.
- The makers of the tool do not know of 1, 6 and 10 above. Nothing was sent. Whoever runs the tool as the
  hook itself has the holes of 1 and 10.

## Tested

- **Red first**, on what they assert. What a stub passes was held against changes to the code: 116 by the
  builder and some 600 by the review, one at a time. Those that no test noticed have one now, or the code
  they changed was of no use and is gone. One is left: it only makes the reading slower.
- **Scripts as agents write them**: files and commits by `<<`, loops, comments, then one command. Of 8,000
  with a destructive one none goes (the tool alone lets 1,442 go). Of 8,000 with a harmless one 64 are refused
  (the tool alone refuses 393).
- **Surroundings**: 186 chains, loops, functions and texts for another shell. With 12 destructive commands
  in each, 2 of 2,232 go: both run in a container. With 20 harmless ones 36 of 3,720 are refused, 24 of them
  `rm -rf target`.
- **Real texts**: the commit messages, documents and scripts of this repository and of vega 1.0, as an agent
  commits and writes them, 7,025 commands. 63 are refused, and none that the tool alone lets go. It refuses
  104.
- **The shells as judges.** Random scripts with a harmless marker in them. Where bash or zsh ran the marker,
  the guard was asked about the same text with a destructive command in its place. Of 20,337 texts 42 go. 30
  of them hold ``"`echo it\\'s`"``, and in the others quotes stand three deep, or a text by `<<` holds one that
  ends with the same word.
- **A `let` opens one rule**: each of the 90 rules of the table was set to `let` once, and all 491 refused
  commands were asked again. In 44,190 answers none is opened by the `let` of another rule. With that of its
  own 460 go, and a second rule stops the other 31.
- The daemon's own steps fetched, compared, unpacked, checked and took into use the real release once, in
  a scratch directory. That test is not in the repository: it needs the network. A wrong checksum places
  nothing: that one is.
- Not tried: a real harness; the tool on Linux. No destructive command was run anywhere.

## Review

A second pair of eyes tried to break the package, on `f2a0a1e`. Each mend has a commit and a test that was red
before it.

### Broken, and mended

- **Commands went past the guard**: every one in the table under 10 above, and 15 of the 4,000 scripts. The
  adapter asked about two texts, and of what the tool misses by itself it knew nothing. Now there are up to
  four (`src/reading.rs`, `src/apart.rs`, `src/checkout.rs`), and nothing that the tool stops is opened by
  that: they are all asked, and all must be a go.
- **An answer of another version of the tool counted** (`d6f32fd`, `src/lib.rs`). Another one lets other
  commands go, and nobody has looked at them.
- **A harmless command could get a no after 5 s** (`56b7178`, `shims/src/guard.rs`): where another program
  held the pipe of the question open. See the trap for tests on macOS.
- **A stance that counts for nothing was taken without a word** (`9f8c00d`, `src/there.rs`): one for a rule
  whose group is not on, and a slip in the name of a group about scripts (`heredoc.*`).
- **Without the tool its tests passed**, but on the runner of the forge (`6dd8a22`, `tests/support/mod.rs`).
  They fail now, as the design has it.
- **The test of the exception for the worktree lay below a temporary directory**, where the tool lets every
  whole path go (`ae37897`, `f57bab8`). It passed without the exception.
- After the time limit the refusal named 4 s in place of 4.5 (`4140310`).

### Tried, and it held

- **"A plain `maykr <verb>`"**: 62 texts, with line ends, tabs, backticks, `$(…)`, redirections, a second
  command, `./maykr`, a `maykr` in another directory. None goes without the tool that runs something else.
- **`maykr secret run … --`**: it is the one verb that starts a program it is given (`src/secret.rs` of the
  command line). No way of writing it hides what stands behind the `--`.
- **A tool that fails**: missing, a directory, hanging, killed, garbage, nothing, an unknown exit code, an
  answer about another command, one after 4.6 s, a child of it that holds the pipe open. Each is a no with a
  reason, after 4.7 s at most, and with 2 MB of brackets after 5.03 s. An answer after 4.4 s counts.
- **A question nobody can read**: no UTF-8, a NUL, no JSON, two objects, more than 2 MB. Each is a no.
- **The exception for the worktree**: `..`, blanks, quotes, `*`, `~`, an empty or a relative directory, `/`.
- **The rules of a Session**: a wrong name is found, a `let` opens the one rule, a hostile text opens nothing.
- **The install**: the four checksums are the same in the code, in this note, in the archives and in the list
  of the maker. They are compared before anything is unpacked. No test fetches anything.

### Open

What still goes stands in "What the guard does not see". Nobody has run the tool on Linux or behind a real
harness: see "More" and "`guard3` and `pi`".

### Checks

On commit `84ff078`, with `main` at `5b3d4b7`, one after the other. After it only this note changed. `main`
was merged twice, both times without a conflict.

| Check | Exit | Tests |
|---|---|---|
| `sh scripts/check.sh`, first run | 1 | 3,470 passed, 0 failed, 668 left out. Red for loose objects in `target/debug/deps`. They came from builds of this branch before `main` brought the profile that keeps them out. The build directory was cleared once, as the check says |
| `sh scripts/check.sh`, second run | 0 | 3,470 passed, 0 failed, 668 left out |
| `sh scripts/check.sh --full` | 0 | 4,138 passed, 0 failed, none left out; 92 lines "not run" for want of a second host, another tool or a switch, and these count as passed |
| `sh scripts/rehearsal.sh` | 0 | 9 passed, `demo.test.sh` ok |

16 tests of the full check asked dcg 0.18.1 itself.

## Wording for the other files

`PLAN.md`, step 1, the list of backend names: add `dcg`. The same in the rule about the core in
`CLAUDE.md`.

`PLAN.md`, a new step:

> **The guard is there and nothing asks it yet.** `Guard` (`maykr-core/src/guard.rs`) judges a command
> before it runs: a go, a no with another way, or no answer, which is a no. `crates/adapters/guard-dcg`
> asks dcg 0.18.1 by the rules in its `guard.toml`; the daemon places the tool by checksum. A harness
> runs `maykr-shim guard <tool> <directory>`; exit 0 is the only go. 814 commands were asked of the real
> tool (`MAYKR_TEST_DCG`). Details, and what it does not see: `docs/build/guard1.md`.
