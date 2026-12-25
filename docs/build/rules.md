# Build: putting the harness files of a host right (`rules`)

`maykrd drift` shows how the harness files of a host differ from what is declared. The new `maykrd apply` writes
exactly that and nothing else, and a person starts it. The instruction file of every harness is now one plain
text of the configuration. Branch `b-rules`, on top of `core` and `held`. A review broke it and mended what it
broke: "Mended in the review" below.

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
  maykrd in any case, also as a part of a longer name: `VEGA_HOME`, `vega2`, `vegaMux`. So is a text that says
  nothing, one that cannot be read, what is no file, and a link that leads nowhere. Then nothing is written at
  all, for no harness and on no host.

## How it is used

The home is made up, and so is every value in it. Other programs write there too: one has a hook, and vega 1.0
has its status line. `claude.toml` is older than the table `[held]`.

**1. What the check says of the files.** The other lines of `maykrd check` are left out here.

```
$ maykrd check
  note,instructions claude@orchard,no text is declared; ~/.claude/CLAUDE.md (2 lines) is left alone,cp /home/agent/.claude/CLAUDE.md /home/agent/.config/maykr/instructions.md
  note,instructions codex@orchard,no text is declared; ~/.codex/AGENTS.md (1 line) is left alone,cp /home/agent/.codex/AGENTS.md /home/agent/.config/maykr/harness/codex.md
  note,instructions pi@orchard,no text is declared; ~/.pi/agent/AGENTS.md (2 lines) is left alone,it is the text of `instructions claude@orchard`: the command there does
```

**2. The profile without the table.** Nothing of the settings is written, and the output has what to add.

```
$ maykrd drift
drift[0]{arena,file,key,how,declared,found}:
held[0]{harness,key,owner}:
undeclared[3]{arena,file,key}:
  orchard,/home/agent/.claude/settings.json,enabledPlugins
  orchard,/home/agent/.claude/settings.json,env.EDITOR
  orchard,/home/agent/.claude/settings.json,model
left[4]{arena,file,key,how,why}:
  orchard,/home/agent/.claude/settings.json,env.DISABLE_AUTOUPDATER,missing,the profile has no [held]
  orchard,/home/agent/.claude/settings.json,hooks,changed,the profile has no [held]
  orchard,/home/agent/.claude/settings.json,statusLine,changed,the profile has no [held]
  orchard,/home/agent/.claude/settings.json,theme,default,the profile has no [held]
/home/agent/.config/maykr/harness/claude.toml has no table [held]: nobody has said who else writes the settings of a host, so none is written. Add the table at the end of that file, and run `maykrd drift` again before `maykrd apply`: an empty one says that nobody else writes them, and then all that stands under a declared key goes. This is the one maykr ships:
  [held]
  "vega 1.0" = [
      "statusLine",
      ...
  # One table with entries of several programs. Without this line `hooks = {}`
  # goes over it, and no hook of the host stays.
  "others" = ["hooks"]
nothing was written, and `maykrd apply` would write nothing
```

**3. The person** puts that table at the end of `claude.toml`, runs the two `cp` commands of the check, and adds a
line to the text of codex.

```
$ maykrd check
  ok,instructions claude@orchard,~/.claude/CLAUDE.md is instructions.md,
  wrong,instructions codex@orchard,"~/.codex/AGENTS.md is not harness/codex.md: 0 lines more, 1 less","maykrd apply; or, to keep the change, copy the file over the source: cp /home/agent/.codex/AGENTS.md /home/agent/.config/maykr/harness/codex.md"
  ok,instructions pi@orchard,~/.pi/agent/AGENTS.md is instructions.md,
```

**4. The look, and the write.**

```
$ maykrd drift
drift[2]{arena,file,key,how,declared,found}:
  orchard,/home/agent/.claude/settings.json,env.DISABLE_AUTOUPDATER,missing,"'1'",""
  orchard,/home/agent/.codex/AGENTS.md,instructions,changed,a text of 2 lines,a text of 1 lines
held[9]{harness,key,owner}:
  claude,autoCompactEnabled,vega 1.0
  ...
  claude,hooks,others
  ...
undeclared[3]{arena,file,key}:
  orchard,/home/agent/.claude/settings.json,enabledPlugins.mine@home
  orchard,/home/agent/.claude/settings.json,env.EDITOR
  orchard,/home/agent/.claude/settings.json,model
nothing was written: `maykrd apply` writes the rows of `drift`, and no other key

$ maykrd apply
written[2]{arena,harness,file}:
  orchard,claude,/home/agent/.claude/settings.json
  orchard,codex,/home/agent/.codex/AGENTS.md
keys[1]{arena,harness,key,how,found}:
  orchard,claude,env.DISABLE_AUTOUPDATER,set,""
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

**6. A row that takes much away, and files that are links.** Here nobody holds `hooks` any more, and two files lead
into a directory of the person's own. All the hooks are one row, which says how many entries go. `apply` says it
again. The tables that are as before are left out.

```
$ maykrd drift
drift[2]{arena,file,key,how,declared,found}:
  orchard,/home/agent/.claude/settings.json,hooks,changed,a table of 0,a table of 2 with 4 entries: none stays
  orchard,/home/agent/.codex/AGENTS.md,instructions,changed,a text of 2 lines,a text of 1 lines
links[2]{arena,file,leads_to,then}:
  orchard,/home/agent/.claude/settings.json,/home/agent/dotfiles/claude.json,"the link stays, and the file it leads to is written"
  orchard,/home/agent/.codex/AGENTS.md,/home/agent/dotfiles/agents.md,"a file takes the place of the link, and what it leads to stays as it is"

$ maykrd apply
written[2]{arena,harness,file}:
  orchard,claude,/home/agent/.claude/settings.json
  orchard,codex,/home/agent/.codex/AGENTS.md
links[2]{arena,file,leads_to,then}:
  (the two rows of above)
keys[1]{arena,harness,key,how,found}:
  orchard,claude,hooks,set,a table of 2 with 4 entries: none stays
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
| `drift` | What `apply` writes. `how` is `changed`, `missing`, or `default` for a key that is set once and is then the person's. `found` says how much of a table or a list goes, and has numbers, yes and no as they are. Any other text there is `another text`, since it may be a login |
| `links` | The files of `drift` that are links, where each one leads, and what becomes of it |
| `held` | The keys that somebody else writes, and who. From the profile, not from a host |
| `undeclared` | The keys of a host that nobody declared and nobody is said to hold. Names only: a value may be a login. What a profile lists under `secret` is declared: it is never written, and it stands in no table |
| `left` | What differs too and is not written, and why: the profile has no table `[held]`, or the Arena is another host |
| `not_set_up` | A harness that nobody has set up for the user of that host. Nothing is made up for it |
| `not_looked_at` | What could not be compared, and why |
| `written`, `keys`, `failed` | What `apply` did. `keys` has in `found` what stood there before, in the words of `drift` |

`drift`, `held`, `undeclared`, `written` and `keys` stand there with 0 rows too. The others only when there is
something to say.

A table is counted by its keys, and where they hold more tables also by the entries in them. An entry of `hooks` is
one command: `a table of 2 with 4 entries` are four commands for two events.

## What was built

- **`maykr-daemon`** (`profiles.rs`):
  - `for_hosts(home, harness)` reads what is declared for the hosts: the global layer with the text in it,
    whether that layer has a file, and which file the text is from. It takes the place of `profiles::global`.
  - `common_text` and `own_text` name the two files. `names_ours` finds the lines that a text may not have.
  - `[held]` in a file of a Project or a Role is refused with the name of that file. The answer named the
    directory before.
  - A layer that is a link leading nowhere is refused, for a Session too. It was taken for no file.
- **`maykr-harness-files`**, which every adapter writes with:
  - `host.rs`: a write leaves the mode of a file as it is and is refused where another user owns the file
    (`of_one_owner`). What is no file is not read, such as a pipe. `From::lacks` tells a directory that is not
    there from one that cannot be used.
  - `shown.rs`, new: what is said of a table or a list that is written over, `a table of 3 with 6 entries: 2 stay`.
- **`maykrd drift`** (`drift.rs`) looks at claude, codex and pi, and has the tables above. What is declared is
  read first, for all three: one refused file ends it, and every refused file is named. `without_text` keeps every
  text that was found out of a row. `Link::among` says of a link what becomes of it.
- **`maykrd apply`** (`apply.rs`, new) looks, has the adapter write each harness that has a row in `drift`, and
  looks again. The answer is what was written and what the second look found. One harness that fails stops no
  other. Of a link it says what became of it, after a look, and not what `drift` had expected.
- **`maykrd check`** (`check_texts.rs`, new) has one line for every instruction file of a host, and one for every
  file of the configuration that is refused.
- `maykrd apply` is refused inside a Session, as `maykrd service` is.

## For the packages that come next

**Whoever merges `rules` and `codex`**

The merge was tried with `b-codex` at da8017b, in a throwaway directory, and every line here was seen there.

- git merges the two without a conflict, but `drift.rs` does not compile. `DIR` and `instructions_file` of
  `harness-codex` lie in its module `config` now: put `config::` into the two paths.
- That is all this host needs. The tests `apply` and `check` of `maykrd` hold, and on a made-up home `apply` wrote
  `check_for_update_on_startup` into `config.toml` and left the rest of the file as it was.
- Another host needs a second step. codex's adapter can look there now, and `Kind::drift` does not ask it to: a
  profile with a setting for a host gives a row in `not_looked_at` for each other host, and `drift` ends with 1.
  - `Kind::on`: an arm for codex with `files`, by `maykr_harness_codex::ArenaHarness::on`, as claude has one.
  - `Kind::drift`: the way around the adapter stays for pi alone, and the refusal goes, with its import `refused`.
  - `a_harness_that_cannot_be_compared_on_another_host_is_said`: its first half now finds that setting in `left`.
    It is the only test that fails.
- The shipped profile of codex has a `[held]` now. So a `codex.toml` without one gets the same explanation as
  claude's, with the table of codex. `Kind::shipped_table` takes everything from `[held]` to the end of the file:
  that table has to stay the last one.
- codex's adapter has words of its own for a table that is written over: `shown` in its `src/config.rs`. They say
  `a table of 2` where every entry goes. `maykr_harness_files::shown` says how many, after a value was turned into
  JSON as claude's `to_json` does it. Its test in `tests/host.rs` has the plain sizes (`"a table of 2"`).
- codex's `drift` merges by itself, and its `lay` refuses one thing that this shows: a declared key that stands in
  the file as a table of its own. `drift` promises the row, and `apply` leaves the file as it is and ends with 1.
  claude's had a fault of the same kind. Let `drift` call `lay` there too.
- codex's adapter names an `AGENTS.override.md`, which codex reads in place of our text. `drift` has it under
  `undeclared`, without a profile too. That is not enough: `check` says `ok` and `apply` says "every file is as
  declared now", and the text reaches no session of codex. Never write or delete that file. Say it, when it is
  not blank:
  - `check`, in place of `ok`, so that it ends with 1:
    `wrong,instructions codex@<arena>,"~/.codex/AGENTS.md is <source>, and codex does not read it: it reads
    ~/.codex/AGENTS.override.md in its place","look into that file: put what is still wanted into <source>, and take
    it away by hand"`
  - `apply`, before its last line, with the exit code as it is:
    `codex reads <home>/.codex/AGENTS.override.md in place of the text for it: that text reaches no session until the
    file is gone. It is left alone`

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
- What a write keeps on this host has to be kept there as well: the mode of a file, its owner, and a link in place
  of the settings (`put` and `of_one_owner` in `harness-files/src/host.rs`). And `links` is empty for another host:
  `Link::among` looks on this one.

**`guard2`**

- The call in `check.rs` is one block of three lines, right after the one of `check_there`.
- The hook of the guard is for Sessions, so it does not belong into the global layer. What that layer says of
  `hooks` is what `apply` writes into the Slayer's own settings as soon as nobody holds that key.
- `hooks = {}` stands there today. **On the day the line `"others"` leaves `[held]`, `apply` deletes every hook of
  the host.** `drift` shows it before, as one row that says how many go: `a table of 3 with 6 entries: none stays`.
  `apply` says the same after it. The copy `settings.json.maykr-bak` has them until the next write into that file.

## Mended in the review

Every one of these was seen in the built program over a made-up home, or in a test, before it was mended. Each but the
last has a test that was red.

| What was wrong | Now |
|---|---|
| **Changed or deleted, and `drift` did not say so** | |
| `hooks = {}` took every hook of a host. `drift` showed `a table of 4`, which were the events and not the six commands, and `apply` printed `hooks,set` | Both say how many entries go and how many stay |
| Every written file got the mode 0600, and a read-only one was none any more | The mode stays. A read-only file gets the new text and is read-only after it. One that is locked with `chflags uchg` cannot be written |
| A link in place of an instruction file was replaced, and settings were written where a link leads to, without a word | The table `links`, before the write and after it |
| With `sudo`, or for an Arena that has the home of another user, the files belonged to whoever ran `apply`. Their user could not write them any more | Nothing is put where another user owns the file or its directory, and nothing is left there |
| A `cp` command of `check` for a home with a double quote in its name ran what stood behind the quote, once pasted | A path with a double quote, or with characters nobody sees, stands in `$'...'`, byte by byte. bash and zsh know that; another shell copies nothing |
| Settings with a key in one object twice: `drift` promised a row, and `apply` refused the harness | `drift` is worked out as the write is, and refuses it in the same words |
| **Shown, though it may be private** | |
| What stood under a declared key was shown as it is: `env.HTTPS_PROXY` with a login in it | `another text` |
| A file of another host that was read in part was in the error: of settings on one line that is all of them | The error has the exit code of the command |
| The debug form of a profile, which a panic prints, held the whole text for the hosts | It has the number of lines |
| A name of a key could move the cursor or turn the line around | Such characters are written out, as in `\u{1b}` |
| **Called "every file is as declared", with exit 0, though nobody had looked** | |
| No Arena declared. A file or a dead link in place of the directory of a harness. A home nobody may look into, as that of another user | An error for the first one, `not_looked_at` for the others. Both end with 1 |
| **Taken for a text** | |
| A byte order mark or zeros and nothing else: it would have replaced the file of every host | Refused as empty |
| `_vega_`, `MAYKRD_LOG`, `my_vega`, `vega2`, `vegaMux`, and a name with a soft hyphen in it | Refused |
| A pipe in place of a file: `drift`, `apply` and `check` waited without an end, and for a profile the daemon too | "it is no file" |
| **The build** | |
| `cargo build -p maykrd` failed. `drift` printed a TOML value, which only a feature of the crate for the tests can do | It builds. Nothing in the repository would see it again, since every check builds the whole workspace: `cargo check --locked -p maykrd` in `scripts/check.sh` would |

Held up: 600 settings files with odd blanks, line ends, escapes and numbers, of which only the stretch of the
declared key changed. A file of 2 MB. Settings that are broken, empty, a list, or in another encoding: left with every
byte, and named by line and column. A lock that is held longer than the wait: 5 seconds, a plain reason, and the
other harnesses are written. And 120 writes that were killed, spread over the whole run and with 2 MB of settings:
every file was the old one or the new one, and `drift` said rightly which. What a second `apply` does right after such
a kill stands under "Open".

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

- Decided in the review: `found` never has a text, whoever declared the key. Numbers, yes and no, and how much of a
  table goes are said.
- Decided in the review: a read-only file is written all the same. Whoever starts `apply` wants that, and the file
  stays read-only for everybody else.
- Decided in the review: `not_set_up` is said only where nothing at all has the name of the directory. Whatever is in
  the way is a problem.

## Decided (please confirm)

1. `maykrd apply` ends with 1 as long as anything is left, also when it did all it can. So with a second Arena
   that differs it is 1 until `far`. `--arena <this host>` gives 0.
   Review: sound. The code alone says whether the hosts are right.
2. `maykrd apply` is refused inside a Session. As with `maykrd service` that is a rail for a sloppy agent, not a
   proof.
   Review: sound, and no stronger than this. It looks at two variables of its own environment, `MAYKR_TOKEN` and
   `MAYKR_TOKEN_FILE`, and refuses when one is there, be it empty (`crates/maykr-client/src/lib.rs`, line 256).
   `MAYKR_SESSION` alone does not count. `env -u MAYKR_TOKEN_FILE maykrd apply` gets around it, and so does whatever
   an agent has started without them. A seat that a person took by hand is not noticed. Such an agent runs as the
   same user and can write the files without `maykrd` too. `drift` and `check` are not refused, and write nothing.
3. An instruction file that is not its text is `wrong` in `maykrd check`, which then ends with 1. The design has
   that word. It stays so until somebody runs `apply` or copies the file over the text.
   Review: sound. The line names both ways out.
4. A layer of a Project or a Role that is a link leading nowhere refuses the configuration. Nobody asked for
   that. It was passed over without a word, and with it whatever it keeps out of a Session.
   Review: right, and **it has to be known: one stray link stops a whole Project.** At the next start of the daemon
   that Project is unavailable, and none of its Sessions starts, until the link is put right and
   `maykr project add <key>` or another start reads it again. In the global layer it is every Project of that
   harness, and `drift` and `apply` as well. The other Projects go on, and so does a daemon that already runs. A
   layer of a role nobody has is not looked at. Passed over, the layer would lift what it forbids, for one its
   `permissions.deny`. `maykrd check` names the link: run it before the daemon is started anew.

## Open

- **`[held]` counts for every host.** The manifest says that the daemon takes a settings file whole when 1.0 has
  left the host. With one table for all hosts it can do so when 1.0 has left the last one.
- **Of the settings there is only the last copy.** The write after the one that took the hooks takes away the copy
  that has them (`BACKUP`, `harness-files/src/host.rs`, line 30). A first copy for good, as the instruction files
  have it, would also keep every login that a person has taken out since. So a person copies `settings.json` by hand
  before the line `"others"` goes.
- Nobody looks by itself. A text that was changed on a host is found by whoever runs `check` or `drift`.
- A link that leads nowhere is still taken for no file in the rest of the configuration (`read`,
  `crates/maykr-daemon/src/files.rs`, line 228): with `rules.toml` the default rules count, a role file is a role
  that is not there, and nobody says so. The reasons of point 4 above hold there too.
- What is wrong in `daemon.toml`, `arenas.toml`, `limits.toml`, `gate.toml`, `rules.toml` and a role file is
  answered with that line of the file (`listen.rs` 264, `arenas.rs` 158, `files.rs` 313 and 342, `evidence.rs` 122
  in `crates/maykr-daemon/src`, `crates/maykr-core/src/rule/file.rs` 25). No secret belongs into any of them. A
  profile and a text for the hosts are answered with the place alone.
- The names of keys are shown, also one that looks like a login (`crates/adapters/maykrd/src/drift.rs`, line 267).
  A person has to find the key.
- A file that is written is a new one (`put`, `harness-files/src/host.rs`, line 171). Its mode and its owner are
  those of before. Its group, access lists and extended attributes are not, and another hard link to it keeps the
  old text.
- A write that is killed may leave its lock. One counts as left behind after 10 seconds, and `apply` waits for 5
  (`STALE` and `WAIT`, `harness-files/src/host.rs`, lines 34 and 37). So whoever runs `apply` again at once may read
  "another program holds its lock", for that harness alone: 27 times after 120 kills. After 10 seconds it goes
  through. The numbers count for the trust of a Session too, so they were left.
- Such a write may also leave a file `<file>.tmp.maykr.<number>` with what it was about to write, or a copy. Nobody
  takes that away. It has the mode of the file, or is its owner's alone.
- On another host a file or a dead link in place of the directory of a harness counts as nothing (`lacks`,
  `harness-files/src/host.rs`, line 282): it is quietly `not_set_up` there.
- A name of ours passes with letters that only look alike, over a line end, or as an HTML entity. And another
  product with the word vega in its name, such as a library for charts, is refused in a text (`names_ours`,
  `crates/maykr-daemon/src/profiles.rs`, line 135). There is no way to allow one.
- `maykrd check` waits twice for a host that does not answer, 5 seconds each, when a text is declared: once for
  the line of the Arena and once for its files.
- `maykrd check` offers `maykrd apply` for a text that is missing also where the settings of that harness cannot be
  used (`check_texts.rs`, line 239). `apply` then writes nothing of it and says why.
- A refused `tools.toml` stops `apply` as well, though nothing that is written comes from it. It says which
  harness the daemon runs where, and how another host is reached.
- codex reads `~/.codex/AGENTS.override.md` in place of our file when it is there. With the package `codex` it
  shows in `drift`. `check` still says `ok` for our file, and `apply` that every file is as declared. The words for
  both are above, for whoever merges the two.

## Tested

At c51f0f3, the last commit with code; what comes after it changes `docs/` alone.

| Check | Exit | |
|---|---|---|
| `cargo fmt --all --check` | 0 | |
| `cargo clippy --workspace --all-targets --locked -- -D warnings` | 0 | |
| `sh scripts/check-backend-names.sh` | 0 | |
| `cargo check --locked -p maykrd` | 0 | the program built by itself. Before the review: 101 |
| `cargo test --workspace --locked --no-fail-fast` | 0 | 3552 passed, 0 failed, 0 ignored. Before the review: 3531 |

By the build:

- 26 tests are new: 7 in `maykr-daemon/tests/profiles.rs`, 18 in `maykrd/tests/apply.rs`, one in `drift.rs`. The
  nine of the design are among them by name.
- Red first, on what they assert, with functions that did nothing: 23 of them. Three were written after the code
  and seen red with a fault in it.
- Each new rule was broken once, 129 changes in all: `profiles.rs` 28, `drift.rs` 47, `apply.rs` 15,
  `check_texts.rs` with its call 32, `main.rs` 7. A test notices every one.
- At first four were not noticed: the reason of a row in `left`, and three about another host. The home of the
  stand-in for that host lay on this disk under the same path, so whoever read it here found the same. Now it is in
  its place only while a command runs there.

By the review:

- 21 tests are new: 12 in `maykrd`, 6 in `harness-files`, one each in `harness-claude`, `maykr-core` and
  `maykr-daemon`. Others were widened.
- 46 faults were planted in what the review had changed. Two were not noticed at first: a link that is named once
  for every key that differs behind it, and a character of a `cp` command that is written with too few digits. Their
  tests are wider now, and each of the 46 is noticed.
- The built program over made-up homes: 600 settings files with odd bytes, 22 odd names of a home of which each
  printed command was run, and 120 writes that were killed.
- The outputs in this file are of the built program over a made-up home, and each line was compared with it again at
  the end. The script that runs it refuses every other home and every other configuration.
- Merged with `b-codex` at da8017b in a throwaway directory, with the two paths named above put right: `apply` and
  `check` of `maykrd` pass, 29 and 20 tests. git merges this branch without a conflict with `b-iface` (c59c85e),
  `b-guard1` (b0cf978), `b-mux` (9834360) and `b-fast` (ec11215) too. Nothing of those was built.

Not tried: a real home, a real claude, codex or pi, and a run with `sudo`. That nothing is put into the directory of
another user was seen with one of root's. `scripts/check.sh` and `scripts/rehearsal.sh` were not run.

## Not in the list of files

- By the review: `crates/adapters/harness-files/src/shown.rs` with its test, both new. `src/host.rs` there,
  `harness-claude/src/config.rs`, `crates/maykr-core/src/harness_config.rs` and
  `crates/maykr-daemon/src/arena_files.rs`, each with its tests. In `harness-claude/profile.toml` one comment. In
  `maykrd/src/check.rs` the function `cell`, which writes out characters nobody sees, and one test of its own.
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

`PLAN.md`, prerequisites, in place of the sentence that begins with "vega 1.0 keeps running on" and ends with "they
share no name, path or variable.":

> vega 1.0 keeps running beside maykr on the hosts that have it. They share no name and no variable. They share the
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
> Decided: `maykrd check`, `maykrd drift` and `maykrd apply` never show a text of a host, whoever declared its key.
> They count lines and the entries of a table that go.
> Decided: a write leaves the mode of a file as it is, and is refused where another user owns the file.
> Decided: `[held]` stands in the global file alone. In a file of a Project or a Role it is refused, and that file
> is named.
> Decided (please confirm): `maykrd apply` ends with 1 as long as anything is left, and is refused inside a Session.
> Decided (please confirm): a layer that is a link leading nowhere stops every Project that reads it, at the next
> start of the daemon. `maykrd check` names it.
> Open: on another host nothing is written yet (package `far`).
> Open: `[held]` counts for every host, so a settings file is taken whole when vega 1.0 has left the last one.
> Open: when nobody holds `hooks` any more, `maykrd apply` takes every hook of a host. Which of them maykr declares
> then is to be decided before the line `"others"` goes.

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
