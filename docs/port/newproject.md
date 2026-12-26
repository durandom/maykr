# Port: a new Project from the browser (`newproject`)

The Slayer decided on 2026-12-26: many repositories will come into maykr, and bringing one in
shall take a path and a few settings in the HUD. The rest happens in an onboarding session the
daemon opens. This text is for the owner. How it was built and tested stands in
`docs/build/newproject.md`, with the wording proposed for `PLAN.md` and `MANIFEST.md`, which
this branch does not touch.

## How it is used

In `maykr-hud`, in any view:

1. `n`. The box "New Project" asks for the path of the checkout on the Arena the daemon
   onboards in. `~` is your home there.
2. Enter. The daemon looks at the path and the box shows what it found and what it proposes.
   Change what is wrong: Up and Down go from line to line, Left and Right take another choice,
   Enter types in a line.
3. `y`. The onboarding session opens, and an app of yours is asked to show it, as with `o`.
4. In the session the agent follows `maykr guide onboard`, with you. When it is done the session
   ends itself.
5. `o` opens the UAC of the new Project.

The same from a shell, as the Slayer and outside any Session:

    maykr onboard open ~/src/widget                      # the look: what would be opened
    maykr onboard open ~/src/widget --key wd --apply     # opens the session
    maykr onboard close wd                               # ends one

`--key`, `--remote`, `--base`, `--arena`, `--harness`, `--yolo on|off` and `--no-old-beads` choose
what the box chooses. The preview ends with the command line that opens exactly what it shows.

## What the box asks

| Line | Proposed | Can be changed to |
|---|---|---|
| path | nothing | any path on the Arena: absolute, or beginning with `~` |
| key | what the ids of the old store begin with; without one, the name of the repository | any key that is free |
| remote | `origin`; the only one when there is one | another remote of the checkout |
| base | what the checkout says its remote's main line is; else what the remote says; else `main` | any branch name |
| arena | the first Arena the daemon may onboard in | another one; the path is looked at again there |
| old beads | bring them, when the checkout has an old store | leave them |
| harness | as for the UAC | another one the role may run with |
| yolo | as for the UAC | on or off |

Nothing else is asked there: no check command, no secrets, no alarms. Those are found in the
session, with you.

What is wrong is said in the box, in words, and nothing opens:

- the path does not begin with `/` or `~`, is not there, or is no git checkout;
- the repository has no remote: a Project needs one, its work lands there;
- it is a bare repository without worktrees: there are no files to work in;
- it lies in a directory maykr keeps for itself, such as the worktree of a seat;
- the address of the remote has a password or a token in it;
- the key is no key, is the key of a Project, or is the key of another onboarding session;
- the checkout is being onboarded already: then `y` goes to that session;
- the Arena does not answer, or the daemon has none it can onboard in.

A box that is left with Esc asked the daemon to look and nothing more. Nothing is kept.

## What the look reads

The daemon looks on the Arena, with `git` and by reading files. It runs no program of the
repository and writes nothing. It reads:

- whether the path is in a git checkout, and which kind: a plain clone, a linked worktree (its
  main checkout is taken), a directory with `.bare` and its worktrees beside it, or a bare
  repository;
- the remotes and their addresses, and from the address the repository on the forge;
- the main line: `origin/HEAD` of the checkout; when the checkout does not say, the remote is
  asked once, for at most five seconds; when it does not answer, `main` is assumed and the box
  says so;
- the files that hint at a check (`Cargo.toml`, `package.json` and the like), as `maykr onboard`
  lists them;
- an old bead store: `.beads` in the checkout, or in `.bare`. From its files, when they say it:
  what its ids begin with and how many beads its last export has. A store of the current tool
  says the first and not the second. Where neither is said, the box says that a store is there
  and that the key proposed is the repository's name. The preview in the session runs the tool,
  counts the beads, and says first when their ids begin with another word than the key: then you
  choose the key there, before anything is written.

`maykr onboard` in a checkout uses the same look, on this device.

## What the session does

It is a tab `onboard` in the mux session that has the key as its name, on the Arena, in the
checkout itself and not in a worktree. It runs the harness you chose, with yolo as you chose, and
with the guard against destructive commands as every session has that the daemon starts. Its
first message names what the box chose and tells it to follow `maykr guide onboard`:

1. the preview of the Project;
2. the check command, proposed from the files and the repository's CI, tried when you named it;
3. the preview again with the check, and with the old beads when you said yes; on your yes the
   one `maykr onboard … --apply` that makes the Project and brings the beads;
4. the repository's own instruction files for agents: where they send an agent to the old tool,
   a short change to `maykr` is proposed, shown as a diff, and committed on a branch of its own
   on your yes. Nothing is pushed without a yes for that push;
5. the status card of the Project;
6. it says that `o` opens the UAC, and ends with `maykr onboard close <key>`.

**It holds no seat.** With yolo off it asks you before every `maykr` command but the guides. Every `maykr` command it runs is yours, exactly as in an agent you opened by
hand in the checkout. There is no trust model for now (the Slayer, 2026-12-26). The guide holds
the agent to "show a preview, and only the Slayer applies a go", and nothing in the daemon
enforces it. When a trust model comes, every step of this session that only the Slayer may do
becomes a confirmation in the HUD: the `--apply` that makes the Project, the adoption of the old
beads, a go.

**The Project comes to be only by that `--apply`.** Until then the daemon keeps one small record
of the session and nothing else. A session that ends before it, by whatever way, leaves nothing
behind: no Project, no file of configuration, no bead.

The session is listed in `S` and by `maykr session list`, Enter goes to it, and `x` ends it after
a `y`. It cannot be opened twice for one checkout or for one key. After the `--apply` it is listed
with its Project. It ends in one of four ways, and each leaves nothing of it:

- the agent's last step, `maykr onboard close <key>`: this is the plain way;
- you quit the agent, or close its tab: the daemon notices it as for other sessions, a closed tab
  after 90 seconds;
- `x` in `S`, or `maykr onboard close <key>` from your shell.

## What stays by hand

- **The check command.** It is never guessed, by the daemon or by the box.
- **Secrets, alarms, limits and the roles of the Project.** The shipped ones are written by the
  `--apply`; what differs is edited in the files, as before (`docs/port/secrets.md`,
  `docs/port/alarms.md`).
- **The yes to every `--apply`, to the commit of the instruction files and to a push.**
- **The login on the device the session runs on.** The session is the Slayer by the login file in
  its home, as an agent opened by hand is. Where the daemon trusts its own host nothing is needed.
  On a far Arena `maykr login` has to be done there once, and `maykr` has to be on the `PATH`.
- **The harness's trust in the directory.** The daemon marks the checkout as trusted for the
  harness of that user, as for every session, and it stays so afterwards. Take it out there if you
  do not want it.
- **The name of the session after another key was chosen in it.** The mux session and the record
  keep the first key. The session is closed by that one.

## Not built

- **A Project is one repository.** A group of repositories under one coordinator is not built:
  each is brought in by itself and gets its own UAC.
- **Hosts a Project may run on, beyond the Arena of each role.** The box chooses the Arena of the
  onboarding session only. Where the roles of the new Project run is what the shipped role files
  and the daemon's Arenas say.
- **Schedules.** Nothing is asked about when work may run.
- **Several repositories in one go**, and a list of repositories to choose from. The path is
  typed.
- **A look that runs the old tool.** The daemon does not, so the beads of a store of the current
  tool are not counted in the box.

## Decided (please confirm)

Listed with their reasons in `docs/build/newproject.md`. The ones an owner will meet:

- The key proposed is the old store's prefix only when a file of the store says it. Otherwise it
  is the repository's name, and the old ids keep their own beginning when they come over.
- With a `.bare` layout the session works in the directory around the worktrees, not in one of
  them.
- With yolo off the session may read without asking and asks for everything else, also before
  every `maykr` command but the guides.
- The guard is as strict in your own checkout as in a Sentinel's worktree.
- `n` is the key, in every view. It is named on the key lines of Projects and Briefing only: the
  others are full on 80 columns.

## Needs the real world

- A real harness was never started in an onboarding session: the rehearsal uses the stand-in.
  Whether a real agent keeps to the guide, and how the harness's own question about the directory
  looks in the tab, only a first real run shows.
- An onboarding on a second, far Arena was not run against a second host.
- A real repository of the owner's was never looked at. The layouts are made-up ones.
