# Build: pieces

Old beads come over from a store of any size. The command line cuts them into pieces and sends one after the
other. The store is cleaned after each import. And the Slayer needs one command, not two: the command line can
have the old tool make the file. Branch `b-pieces`, on `main` (`a6781ba`).

What a person reads is `docs/port/adopt.md`. This file stands in for the entries in `PLAN.md` and `MANIFEST.md`.
Neither was edited.

## What was built

- **The cut** (`maykr-core/src/pieces.rs`), a pure function. A bead comes in the same piece as its parent and
  what it waits for, or in a later one. The link that closes a ring does not count for the order, but it stays on the
  bead, so the daemon names it as it does today. A piece ends at an amount of work (3 s, some 350 beads) or at half
  a request. The work was measured: 2.4 ms for a bead, 2.3 ms for a link, 1.3 ms for a comment. A single bead that no
  request holds is refused by its id before anything is sent.
- **The request** has a field `part`: all of it, a piece, or the last one. There is no new verb, and the daemon keeps
  nothing between two requests. The last request has no beads. It carries the sums, and the tracker gets its
  one comment from it.
- **The command line** (`maykr-cli/src/pieces.rs`) says in the preview how many pieces there will be, tells on
  standard error after each how far it is, and gives the same sums at the end as one request would. `onboard` adds the
  Project with the first piece. An error says which piece failed, how many beads came over, that the
  Project is there, and which command brings the rest.
- **The guard** judges every piece. When a go came to lie above old beads between two pieces, the next one is
  refused, and the error says to put a hold above first.
- **The clean** (`bd gc --skip-decay --force`) runs in the store adapter after each import that brought
  something, and not on the copy of the rehearsal. When it fails the beads are there, and the answer names it. The check
  of a new version of the tool has a case for it.
- **From a directory**: `maykr project adopt <project> --from-store <directory>`, `maykr onboard --adopt-from
  <directory>`, and `--old-tool <path>` with either. The command line runs the export that `docs/port/adopt.md`
  names, with the caller's rights, into a new directory only the caller may enter. The file is gone before anything
  is sent. A watcher, started before the tool, ends the tool and removes the directory when the command is
  interrupted or killed.

## Decided

- The daemon opens no old store and runs no old tool, as before. A file's content is the only thing that reaches it.
- A session is refused (`not_slayer`, exit 1) before the tool runs. A failing, missing or empty export is a wrong
  command line (exit 2) with the tool's own words and the way by hand.
- `BEADS_DIR` and its like are taken from the tool's environment: the directory named is the one that counts.
- `--skip-decay` is needed. Without it the tool deletes beads that were closed more than 90 days ago.
- The clean does not shorten the history of the store, whatever the help of the tool says. A store with 189
  commits had 189 afterwards, and its journal, its export and its backup were the same.
- The interrupted clean loses nothing: it was killed at 25 moments between 0.05 and 0.8 s. The journal and the export
  were the same each time, and of the 13 stores that were cleaned again all became small.

## Decided (please confirm)

1. **The CLI may run the old tool** for the Slayer, when a command line names the directory. This replaces point 8 of
   `docs/port/adopt.md`, which said that a file is the only way in.
2. **The names**: `--from-store` and `--adopt-from`. Plain `--from` was asked for, and a test forbids it: no command has
   a flag that could say who is calling, and `from` is on its list.
3. **A piece is three seconds of import**, so five to twelve seconds on the build machine, for it is done
   twice. In that time the daemon answers nobody.
4. **The tracker is told once**, at the end. After a stop nothing stands there until the command is run again.
5. **A failed clean does not fail the adoption.** The answer names it.
6. **A wrong bead in a later piece** (blank title, dash in front of its id) stops midway. In one request it
   refused all. The pieces before it stay.

## Open

- A ring that lies over parents and dependencies, and over two pieces, may lose another of its links than in one
  request. No parent and no bead is lost by it, and each link is named. The same when an id of the ring is in use here.
- One bead with some 40,000 comments may outlast the 45 s of a call. Its rehearsal fails then, and nothing of its
  piece is written.
- Each run from a directory exports anew. Whoever works in the old store between the preview and `--apply`
  gets what is there then.
- When the watcher itself is killed together with the command, the file stays, in a directory only the caller may enter,
  until the next export from a directory. (Until the review: for good.)
- The clean runs after an adoption only. A store that grows by daily work is not cleaned.
- An export by an older version of the tool (1.3.4) was not tried, and neither was a real old store. Linux was not tried.

## Measured

Made-up beads of about 1.5 KB with a parent, two comments and some dependencies. An unoptimized build, the store in
memory, two or more builds on the machine (load 4 to 10): a quiet host is faster.

| Beads | Pieces | One piece | All | Store at the end |
|---|---|---|---|---|
| 2,500 | 7 | 5.7 to 9.8 s | about 55 s | 19 MB |
| 4,000 | 12 | 6.1 to 11.9 s | about 111 s | 41 MB |

- "All" adds the two runs of the test, before and after its stop. The last request, which tells the tracker, takes 5 s of it.
- With 4,000 beads the store was 56 to 143 MB before each clean and 2 to 40 MB after it. A clean took a second or less.
- 2,000 beads in one import, without a clean between: 394 MB before and 11 MB after.
- A piece that is there already takes 0.1 to 0.8 s when the command is run again.

## Tested

On commit `f2e500a`, one after the other, judged by the exit code, while others built on the machine. What came
after changes this file only.

| Check | Exit | Result | Time |
|---|---|---|---|
| `sh scripts/check.sh` | 0 | 3508 passed, 0 failed | under 3 min |
| `sh scripts/check.sh --full` | 0 | 4184 passed, 0 failed | about 12 min |
| `sh scripts/rehearsal.sh` | 0 | 9 passed, 0 failed, scenes 741 s, `demo.test: ok` | about 15 min |

The first one ran just before that commit, on the same tree but for a line of this file. The full check names 92 tests it
did not run, for want of a second host and the like. None of them is of this package.

**The whole way** (`crates/adapters/maykrd/tests/adopt.rs`, full check): an old store of 2,500 made-up beads made with
the real tool and exported as the CLI says, with one ring. It goes over the socket to a daemon in a throwaway home. The
daemon is killed before the third piece, and the same command brings the rest. Every bead is compared with the export:
text, state, labels, comments, parent and links. One link is not there, the one a single request would leave out. A second
test compares 60 heavy beads, brought from the directory in pieces, with the same beads brought in one request.

**Seen red.** 44 faults were planted one at a time and taken out at once. 43 were noticed at the first try. One was not:
the tool saw a variable that names another store. A test was added, and it notices it. Two of the 44 had to be written anew,
because the first form did not build or hung by itself.

| Where | Faults |
|---|---|
| the cut: order, rings, weight, a bead too large, doubles | 9 |
| the requests and what is said: sums, stop, progress, the last request, the next command | 10 |
| what the daemon tells the tracker and sums up | 4 |
| from a directory: who may, which tool, the private file, the watcher, failures | 15 |
| the clean: whether, where, with which flags, when it fails, the check of a version | 6 |

## Review

By a second pair of eyes, on `8cef540c`. Each mend has a test that was red before it.

### Broken and mended

- **The old tool could still be led to another store** (`efd3bd5`, `export.rs`). In a worktree the real tool asks
  git where the store is: with `GIT_COMMON_DIR` set it exported another store and said nothing. A database on a server
  is named by a variable too. Of `BEADS_*` and `BD_*` only the ones that say who asks are left now, and the three of git
  are gone. Tests: `no_variable_leads_the_tool_to_another_store`,
  `only_a_variable_that_says_who_asks_reaches_the_tool`.
- **The old beads stayed in the directory for temporary files** when the watcher was killed with the command
  (`efd3bd5`). The next export removes such directories: by our name, of the same owner, of a process that has ended, and
  nothing behind a link. Test: `what_an_ended_run_left_behind_goes_with_the_next_run`.
- **A bead the store does not take stopped the adoption half way** (`58afc74`, `mapping.rs`): a dash in front of its id, a
  title over 500 bytes, an id or a label over 255 characters. The reader refuses it before anything is sent.
  Tests: `a_line_that_cannot_be_read_is_named_and_nothing_comes_over`, `what_the_store_here_just_holds_comes_over`.
- **An export of a store maykr keeps came over as an old one** (`58afc74`), its tracker as a task. It is refused.
  Test: `an_export_of_a_store_maykr_keeps_is_refused`. `--from-store` on the directory of such a store ends before
  that: the tool finds no store there.
- **After a stop, links that were not made before it were named nowhere** (`old_bead.rs`): their beads were there, and
  the next run said nothing of them, on the tracker neither.
  Test: `after_a_stop_the_next_run_names_the_links_that_were_lost_before_it`.
- **An import runs on when its daemon dies, and the next daemon did not reckon with it** (`bead-bd/src/lib.rs`,
  `adopt.rs`). The full check found it. The store could not be opened when a bead came between the look into the journal and
  the count, and the Project was "not available". And an adoption asked for again too soon made a bead a second time, which
  cost it a link. The journal is read again now before the store is given up, and right before the import in earnest:
  when something came, nothing is written and the error says to run the same command again. Tests:
  `a_store_an_earlier_import_still_writes_to_can_be_opened`, `beads_an_earlier_import_brings_meanwhile_are_not_made_twice`.
- **A file that names a bead twice passed for a whole one** (`mapping.rs`). It has as many lines as the store has beads, and
  another bead is missing. It is refused now, with both lines named. See the first point under "Open".
  Test: `a_file_that_names_a_bead_twice_is_refused`.
- **The test of an interrupt hung for ten minutes** where the check runs in the background of a shell: there an interrupt
  is ignored, and by everything the shell starts. It says "not run" for that one signal now.
- **Texts for a directory** (`adopt.rs`, `render.rs`). The preview did not say that `--apply` exports anew. And whoever
  named a directory was told to take a line out of a file there is not.
  Tests: `from_a_directory_the_beads_come_as_from_a_file`, `an_export_that_fails_is_a_wrong_command_line_and_nothing_is_sent`.

### Attacked, and it held

- **A kill in the middle of a piece**, at seven moments, with the import of the tool going on without its daemon: every
  bead, link and comment as exported, none twice (`a_daemon_killed_in_the_middle_of_a_piece_loses_nothing_and_doubles_nothing`).
- **Two adoptions at once**, of the same file and of another one with some of the same ids, begun before each request
  (`two_adoptions_at_once_bring_every_bead_once`). Each command writes its comment on the tracker.
- **Rings, with the real tool.** One ring of three over a parent and two dependencies, in all six orders of the file:
  the same link is lost in one request and in pieces, and the same again in a second run. Of 40 random tangles of
  nine beads 39 came out the same in one request and in two ways of cutting. In the other one, with two rings in each other,
  the single request lost one link more than the pieces. A bead that is there is not touched, so a later run
  makes no second choice. By hand, not kept as a test.
- **The weight.** 60 KB of text with 2,300 comments, 50 labels a bead and 40 links a bead took 0.7 to 1.2 times
  what the cut reckons, and 600 KB with 2,300 comments 1.6 times. The worst was 1.8 MB with 1,000 comments: 4.3 s where 1.3
  were reckoned. With 30 busy processes (load 32 to 38) a full piece was imported in 8.0 to 8.8 s. The limit is 45 s.
- **The wait of others.** While 1,100 beads came over, a second client asked for a list all the time: it waited 5.6
  to 6.4 s, one piece and never two (load 5). The command line and the HUD wait 110 s, so neither reports the daemon gone.
- **The clean.** Killed at 18 moments: export and journal were the same each time, and cleaning again made the store
  small. The long history has assignments, renewals and removed links now too. One that hangs is given up
  after the 45 s of a call and named (`a_clean_that_hangs_is_given_up_and_the_beads_are_there`).
- **What the clean removes.** The builder is right: the tool only counts the commits (94 before, 94 after) and hints at
  another command that squashes them. What goes is what no commit and no table refers to: the states between two commits
  that every single write of an import leaves.
- **The names.** The test that forbids `--from` is `identity.rs` of the CLI, and its reason holds. Help, hints and
  `docs/port/adopt.md` use the real names.
- **The product's own shim for the tool** passes the call on outside a session. In one nothing is run at all.

### Open, for the owner

- **One thing seen and not explained.** Two of the first six runs of the kill test under load ended with 699 of 700 old
  beads there and one counted as taken, or with a first piece of 371 where it is always 372. An export with one bead twice and
  another missing would explain every number, and nothing else found does. But the files were gone, and some 130 exports
  of fresh stores under load were all right, and so were 22 more runs of the kill test. If it is that, the reader
  stops it now. If it is not, the kill test will be red again: it compares every bead.
- **The rehearsal of a daemon that died** may still write to its copy when the next one makes its own in the same
  place. The next rehearsal fails then ("no old bead was written", with the tool's words on a conflict). Nothing is lost, and
  the same command works a moment later. Seen in 2 of 28 runs.
- **A commit in a session** asks the daemon for ten seconds at most, and goes through unasked with one line after that. A
  piece that takes longer (the builder saw 11.9 s) opens that gap. It is the rule for a daemon that is away, and the daemon
  checks the report later. Cheap, if it matters: `PIECE.work` at two seconds instead of three. That makes half as many
  pieces again, each a third shorter.
- **The tracker is told once by each command that goes through**, also by one that finds everything there. So was it before
  this package, and a test asks for it. Whoever runs a finished adoption again reads two comments.
- **An adoption killed between its last import and the clean** leaves the store large until the next adoption.
- **Between that last look and the import** a bead of the earlier import may still come: a few hundredths of a second. To
  close it the daemon would have to wait for the end of a tool it did not start.
- **A stop without an answer** says how many beads are known to be there. The piece in hand may have come too. The help
  line says that it is not known.
- **A title over 500 bytes** in an old store refuses the file, and the error names the line. No export of a real store
  was looked at for it.

### The points to confirm

1. The CLI runs the old tool: yes. A session is refused before, and the environment is closed now.
2. The names: yes.
3. Three seconds: yes for the limit of a call. Two would be kinder to sessions, see above.
4. The tracker at the end: yes. The links lost before a stop are in it now.
5. A failed clean does not fail the adoption: yes.
6. A wrong bead in a later piece: hardly left. What the store is known to refuse is refused before anything is sent.

### Checks of the review

On `e5c84bc`, one after the other, `main` still at `a6781ba`. After it only this table was written.

| Check | Exit | Result | Load at the start |
|---|---|---|---|
| `sh scripts/check.sh` | 0 | 3516 passed, 0 failed | 22 |
| `sh scripts/check.sh --full` | 0 | 4196 passed, 0 failed | 8 |
| `sh scripts/rehearsal.sh` | 0 | 9 passed, `demo.test: ok` | 3 |
| the same with `MAYKR_TEST_WT` | 0 | 9 passed, `demo.test: ok` | 5 |

Before that the full check had ended with 101 once, on `ed083f2`: the import that outlives its daemon, see above.

## Outside the file list

- `maykr-client`: `Env` hands over a function that exports, and has a place for progress.
- `maykr-api/src/bounds.rs`: the comment on the bound of one store call.

## Wording for PLAN.md

      Done, package `pieces`: old beads come over from a store of any size, in ordered pieces, and the store is
      cleaned after each import. `--from-store` and `--adopt-from` have the old tool make the file. Notes:
      `docs/build/pieces.md`.
      Decided: the daemon keeps nothing between two pieces. A stop leaves whole pieces, and the same command brings
      the rest.
      Decided: the CLI may run the old tool for the Slayer. The daemon never does, and a session may not have it done.
      Decided: what the store cannot take, and an export of a store maykr keeps, is refused before anything is sent.
      Open: the first adoption of a real store. Whether a piece is two seconds instead of three.

`MANIFEST.md`, in place of "from a file the old tool exported" in the sentence on old beads: "from an export of the old
tool, which the command line may have made".
