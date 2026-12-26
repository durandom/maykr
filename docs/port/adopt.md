# Port: the beads of an old store (`adopt`)

The Slayer decided on 2026-12-24: nothing has to be migrated, but there is a way when it is
wanted. All regular beads of a project, open and closed, are copied once from its old store into
the store the daemon keeps for the Project. This text is for PLAN.md and MANIFEST.md, which this
branch does not touch. The wording proposed for both stands at the end.

## How it is used

As the Slayer, on the host where the old store is, and in its checkout:

    maykr onboard --adopt-from .                               # preview, with the old beads
    maykr onboard --check "<command>" --adopt-from . --apply   # the Project and its old beads
    maykr project adopt <project> --from-store <directory>     # a Project that is there: preview
    maykr project adopt <project> --from-store <directory> --apply

The CLI has the tool of the old store make a file with the beads, reads it and removes it. The tool
is the `bd` on your `PATH`; `--old-tool <path>` names another one. Or in two steps, with a file
made by hand:

    bd --readonly export --include-infra -o <file>
    maykr onboard --check "<command>" --adopt <file> --apply
    maykr project adopt <project> <file> --apply

- A preview asks the daemon nothing. It shows how many beads there are, the open ones with their
  titles, what stays behind, and in how many pieces they would go. From a directory `--apply` has
  the store exported anew, so what was written there after the preview comes over too. The preview
  says so.
- `--apply` sends the beads in pieces of some 350, one after the other, and says after each how far
  it is. Each takes five to ten seconds, and in between the daemon answers others. The answer says
  how many came over and names every bead and every link that did not. The tracker of the Project
  gets the same as one comment at the end, with at most twenty names of a sort.
- The same command may be run again. A bead that came over before is not touched, and none comes
  twice.
- After a stop, whatever stopped it, whole pieces are there. The error says how many beads came
  over and which command brings the rest. When it stopped at a go, put a hold above first.
- `maykr onboard` says so when the checkout has an old store, and names both ways. So does
  `maykr project adopt` without old beads.
- `maykr list --label adopted --state open` shows what could be work. Nothing starts without a go.

Keep a file made by hand outside the checkout, and remove it afterwards. It holds every old bead.

## Done

- `BeadStore::adopt`, a verb of the Bead facade. It takes no actor: the changes are the daemon's.
  Which beads come over and which links are made is one pure function, `Adoption::of`
  (`maykr-core/src/old_bead.rs`). The fake, the guard and the store adapter all use it. The
  contract has eleven cases for the verb, which both fakes and the real tool pass.
- The write guard refuses the whole adoption for a label of the steering namespace, and for an old
  bead that would come to lie where a go lets work begin.
- The store adapter does one import of the tool (`bead-bd/src/adopt.rs`). It does it on a copy of
  the store first, and opens the copy as a daemon that starts opens a store. Only then it does it
  in earnest. Nothing of the copy stays, whatever came of it.
- The check of a new version of the tool has a case for it. A version that takes no old beads is
  not taken into use.
- A new crate, `adapters/old-store`, reads the file. It knows what an export looks like and what
  becomes of an old bead. It does not open the old store. For the CLI it can have the old tool
  export one.
- The API has the verb `project_adopt`, and `project_declare` may carry old beads. Both are the
  Slayer's.
- The CLI has the commands above. Only its `main.rs` uses the reader. The library gets it as a
  function, and its tests use a made-up one.
- One test goes the whole way with the real tool: an old store made with it, the export as the
  CLI says it, the reader, and the request that adds the Project and brings its beads.

Later came the pieces, the clean after an import and the way from a directory: see
`docs/build/pieces.md`.

No dependency came in from outside, and no configuration.

## What becomes of an old bead

| There | Here |
|---|---|
| its id | the same id |
| epic, bug, idea, a closed decision | the same kind |
| an open decision, and every other kind of work | task |
| closed | closed, also above a bead that is open |
| in progress, blocked, deferred, any other state | open |
| title, description, acceptance criteria | the same |
| labels | the same, and `adopted`; without `steer:*` in any case, and without `inbox` |
| the first parent, dependencies that block | the same links |
| comments | the same text and time, the name of the author in front |
| design, notes, close reason | a comment each, at the last change or at the closing |
| kind, state, priority, dates, other links, external reference | words in the entry `adopted` |
| the board of the old coordinator (`uac-tracker`) | the same, but closed |
| owners, assignees, metadata entries, steering labels | not here, and counted |
| agent, mail, event and other infrastructure beads, deleted ones | not here, and counted |
| a short-lived bead of the tool (`ephemeral`), whatever its kind | not here, and counted |

## Decided

- Every change of an adoption has the time of the adoption. Only a comment keeps its own.
- The mark of an adopted bead is the metadata entry `adopted`. The label of the same name is for
  finding such beads. Neither is reserved: whoever takes the entry off makes the bead one that a
  later adoption takes for another bead with that id. It is left alone and named then.
- A second old bead with the id of a first counts as one whose id is taken. The reader gives none.
- A link is not made when its other end did not come over, when a bead would lie below itself, or
  when it would wait for itself. It is named with both ids, not with its sort.
- What the tool leaves out on its own is named the same way. It takes a ring over a parent and a
  dependency for a ring, and the facade does not.
- A tracker among old beads refuses all of them. The reader never gives one.
- The guard looks at the parent that is here, whether the old bead is open or closed, and also
  when the go on that parent is a narrow one. That refuses more than it has to.
- A blank title, an empty label or one with a blank at an end is refused, and the bead is named.
  The tool's import would take what its other commands refuse.
- An id with a dash in front is refused the same way. The tool reads it as an option in every
  later call. On a bead with the id `-h` a comment, a label and a closing all came back as done,
  and nothing was written.
- Every error before the import in earnest says that no old bead was written. One after it says
  how many came over and that the same command brings the rest.
- When a Project was added and its old beads fail, the Project stays, and the error says both.
- The comment on the tracker is written after every adoption that went well, also when nothing
  new came. Pieces are one adoption: the last request has it written. When it cannot be written,
  the error says that the beads are there.
- A piece ends where its import would take more than about three seconds, or at half a request. A
  bead comes in the same piece as its parent and what it waits for, or in a later one.
- Of the 4 MiB of a request, 64 KiB are kept for the rest of it. A single bead that needs more is
  refused by its id, in the preview already.
- A file that is missing or wrong, a bead that is too large and an export that fails or is empty
  are a wrong command line: nothing is sent, and the command ends with 2.
- After every import the store is cleaned. When that fails the beads are there all the same, and
  the answer says that the store takes more room than it needs.
- The preview shows a hundred open beads and counts the rest. `--json` has all of them.
- An id that begins with a dash, a title of more than 500 bytes and an id or a label of more than
  255 characters are refused while the file is read, before anything is sent. The daemon would
  refuse them only at their piece.
- A file that names a bead twice is refused: an old store holds each once, so another may be missing.
- An export of a store maykr keeps for a Project is refused: it is no old store. It is known by the
  names of the writers and by the mark `adopted`.
- The old tool gets none of its own variables (`BEADS_*`, `BD_*`) but the ones that say who asks,
  and no `GIT_DIR`, `GIT_COMMON_DIR` or `GIT_WORK_TREE`: the directory named is the one that counts.
- When the same command brings the rest after a stop, it also names the links that were not made
  before the stop.
- In the file, a line that is no bead is left out and counted. A line that cannot be read stops
  all of it. The error names the line by its number and does not repeat it.
- The entry `adopted` names no owner, no assignee and no author. The names of old authors stand
  in the text of the comments.

## Decided (please confirm)

1. Old ids stay. One that is in use here is left out and named. A new bead below an adopted one
   gets its id from it, not from the key of the Project.
2. Kinds maykr does not have become tasks. So does an open decision: here that is a question in
   the Inbox with a seat that waits for the answer.
3. The old tracker comes over closed, for the Project has one of its own.
4. The changes are the daemon's, not the Slayer's. No rule takes an old bead for something the
   Slayer said.
5. Design, notes and close reason become comments. Old metadata stays out.
6. There is no backup before an adoption, but a rehearsal on a copy. There is no undo.
7. A later adoption that would put a bead below a go is refused until a hold is above it. The go
   would cover beads the Slayer has not seen here.
8. A file is the only thing that reaches the daemon, and the daemon runs no old tool and opens no
   old store. The CLI may have the old tool make the file, for the caller and with the caller's
   rights, when a command line names the directory. A session may not.
9. The released CLI has an adapter crate in it now, the first one.

## Open

- The limits that are left are those of a single bead: 4,032 KiB, and what the tool imports in 45 s,
  which is some 40,000 comments. The first is refused before anything is sent. The second fails in
  the rehearsal of its piece, and the pieces before it are there.
- Do not split a file by hand: a link to a bead of another part may be lost. The CLI cuts it so that
  none is.
- Of beads in several rings over parents and dependencies, one request may lose a link that pieces
  keep. Every link that is not made is named.
- A bead that the store refuses for a reason nobody knows yet stops the adoption at its piece. The
  ones before it have come over.
- Which other projects come over, and when.

## What the tool showed

All with version 1.4.2, in throwaway directories, with made-up beads.

- `--include-infra` does not give agent and mail beads. They are short-lived beads for the tool,
  and only `--all` gives those. So they stay out, but the count of what stays behind can be too
  low. `--all` is not what the CLI asks for: it would put the remembered notes into the file.
- A file made with `--all` has the short-lived beads too, with the key `ephemeral`. Such a bead
  may have the kind task. The reader leaves every such line out and counts it.
- `external_ref` is a key of the export.
- An import that was cut after the first of three pieces left 250 beads, none of them without a
  link or a comment. The next adoption brings the rest: a test with a stand-in says so.
- The same holds when a bead waits for one that stands later in the file, or lies below one. Of
  900 such beads an import was killed after one piece and after two. Every bead that was there had
  all its links, and after the next adoption nothing was missing.
- A child of an adopted bead needs `--force` when it is made, for its id has another prefix than
  the store. The adapter gives it for every bead with a parent.
- An import says on one stream how far it is and on the other why it failed. The adapter took the
  first line of the wrong one, and says the reason now.
- An id may be 255 characters long. A longer one fails in the rehearsal, and nothing is written.
- Two ids that differ only in upper and lower case are two beads.
- A bead whose id has dots comes over without a parent when its line names none, whether the bead
  above is there or not.
- A bead whose id is the word `list` or `add` takes no comment afterwards, and one with a `=` in
  its id no label and no closing. The call fails and says so. Such an id is not refused: the tool
  makes none.

How long an adoption in one request took, before there were pieces, from the command to its answer: the CLI over a real socket, the API
and the store adapter, with made-up beads of about 1.5 KB. Several builds ran on the machine, so a
quiet one is faster. (The design measured 7.5 s for one import of 1,000 beads and 25 s for 3,000;
here one of 1,000 took 17 to 19 s.)

| Beads | File | The first adoption | The same again |
|---|---|---|---|
| 200 | 0.3 MiB | 12 s | 1 s |
| 1,000 | 1.5 MiB | 38 s | 1 s |
| 1,600 | 2.4 MiB | 61 s | 1 s |
| 2,700 | 4.1 MiB | refused after 46 s, nothing written | |

In pieces 2,500 came over in under a minute, see `docs/build/pieces.md`.

The last one met the limit of one call in four tries out of four, also when the machine had less
to do. Its request of 3.6 MiB got over the socket whole. Nothing of the copy stayed.

## Needs the real world

- The first adoption, by the Slayer, with a look at the result.
- An export of a real store, by the older tool those stores have (1.3.4), through the shim of vega
  1.0, or on a host with a central server.
- The browser with a thousand beads. (`maykr list` answered in 0.4 s with 1,600 in the store. It
  shows a hundred.)

## Not checked

- An export by 1.3.4 in a test. The design names its keys, and the reader knows them. By hand,
  the one real export the design had was read and adopted into a throwaway store: all of its
  beads came, with their comments and without an owner. The design says that 1.3.4 wrote it.
- A Project with rules of its own that ask for no go. The adoption records that beads became
  ready, and such a rule may react to it. The shipped rules do not: a test of the engine says so.
- The dress rehearsal with old beads. It adds its Project without them. As it is, it was run on
  this branch and passed.
- Linux.

## For the Slayer

- Every adopted bead shows the time of its adoption. When it was made and closed over there stands
  in the entry `adopted`.
- The daemon answers nobody while it adopts a piece, five to ten seconds. Between two pieces it
  does.

## For whoever merges this

- `ProjectDeclare` has the field `backlog`, and the answer to it has `adopted` and `left_out`.
  Whoever builds one of them by its fields has to name them.
- The client's `Env` is no longer comparable (`PartialEq`), for it carries the reader as a
  function. Nothing compared it.
- `Plan` moved from `onboard.rs` to `lib.rs` of the CLI, and `shell` from there to `adopt.rs`.
- `Write` has the variant `Adopt`, `Refusal` has `OldBeadBelowGo`, and `BeadError` has
  `SecondTracker`. Every store of the facade needs `adopt`: the trait has no default for it.

## Wording for the other files

MANIFEST.md, in place of "2.0 is a new, separate operation with few Projects. No migration.":

> 2.0 is a new, separate operation with few Projects. No migration is forced. The Slayer can have
> the old beads of a project copied once into its Project, from a file the old tool exported,
> without owners, steering and infrastructure beads. maykr does not open the old store.

PLAN.md: a block of its own after 12f, with "Done", "Decided" and "Open" from above.

The guide on onboarding: "When the preview says that the checkout has an old store, ask the Slayer
whether its beads come along."
