# Port: the guard against destructive commands

What the owner of a host has to know about the guard: how it gets there, how to look at it, how to change
its rules, and the two ways past it. How it is built and what it was tried on stands in
`docs/build/guard1.md` (the judging) and `docs/build/guard2.md` (who asks it).

## What it does

Before a Session the daemon started runs a command, its harness asks the guard whether that command
destroys something nothing brings back. A yes to that is a no to the command: nothing runs, and the agent
reads why, what it can run in its place, and to ask you with `maykr ask` when it must be this one.

It is asked in every such Session on claude, whatever its role, with yolo and without. The answer is given on
the Arena, without the daemon. No answer is a no: then the agent can still run a plain `maykr …`, so it can
ask, report and end.

**A Session you started yourself and gave a seat with `maykr seat take` has no guard.** It runs on your own
settings. codex and pi are not offered yet.

## The tool gets there

The daemon places the tool, dcg 0.18.1, on every Arena: fetched from its release page, compared with a
checksum that maykr carries, unpacked and tried. `tools.toml` needs no line about it. It lies in
`tools/use/dcg/dcg`, below the state directory on the daemon's host, and below `<work>/.maykr` on another one.

```
maykr tool upgrade dcg                    # on every Arena
maykr tool upgrade dcg --arena <arena>    # on one
```

- The daemon must run for that, and no Session on that Arena. The Arena needs `curl` and `tar`, and on Linux
  `xz`, which `tar` uses for this archive.
- **Without the tool no Session starts on that Arena.** So place it right after the first start of a daemon that
  has the guard. A summon that waits is tried three times, five minutes apart as shipped, and then you
  get a notice.
- Every Arena needs a `maykr` of the same release as the daemon's, too: `maykr-shim` beside it is what asks. One
  from before the guard says no to everything, and no Session starts. `maykrd check` names such a one.
- claude must be 2.1.295 or newer. An older one lets a command run when the guard breaks off, so a start asks for the
  version and is refused.

A tool of your own is possible: `guard = "/whole/path/to/dcg"` in `tools.toml`, at the top for the daemon's own
host, below `[arena.<name>]` for that Arena. Then the daemon places none there, and no other version than 0.18.1
counts. There is no word for "no guard".

## From the tabs version to the guard

For a host whose maykr keeps a Project in tabs already and has no guard. Nothing of its configuration has to
change. **A Session that runs from before has no guard until it ends, and while one runs the tool cannot be placed.** So:

1. **Build** the new programs. Do not put them in their place yet.
2. **Give back every seat you opened** (`maykr seat leave <seat>`), and wait until `maykr session list` shows none that
   runs. A seat you took by hand may stay: it gets no guard, before or after.
3. `maykrd service stop`.
4. **Put all the new programs in their place together**: `maykrd`, `maykr`, `maykr-shim`, `maykr-statusline` and
   `maykr-hud`. Where the daemon places `maykr` on another Arena, name the new version and its archives in `tools.toml`.
5. `maykrd init` writes `guard.toml` and changes no file that is there. Without the file the same rules count.
6. `maykrd check`. Two lines may stay until step 8, and no other:
   - `guard: … is no program`, for every Arena;
   - `the program behind the shims, …, is not the guard of this release`, for another Arena where the daemon places
     `maykr`. For this host it means that step 4 left the old `maykr-shim`.
7. `maykrd service start`. A summon that waits is refused for now.
8. **Place what is missing, at once**. For each other Arena where the daemon places `maykr` first
   `maykr tool upgrade maykr --arena <arena>`, and then, for all of them:

   ```
   maykr tool upgrade dcg
   maykrd check
   ```

   The check names no problem now, and says for each Arena "the guard answers". When the upgrade says that a Session
   runs, end that one first: it is one from before.
9. Start every HUD again, and take the look at the end of this file.

**Later upgrades**: put `maykr-shim` in its place only while no Session runs on that host. A Session runs the
program at that path before every command. When the new one wants another version of the tool, each command but a plain `maykr …` is
refused until the Session ends. Then `maykr tool upgrade dcg` places that version. `maykrd check` names the old one
until then.

**The way back**: end the Sessions, stop the daemon, put all the old programs back. Take a line `guard` out of
`tools.toml` if you wrote one, since the old daemon refuses the file with it. `guard.toml` and the tool may stay.

## How to look

`maykrd check` asks the tool on every Arena about two commands, and `maykr-shim` there about two. It runs none of them
and writes nothing:

```
ok,arena ganymede,the guard answers: dcg 0.18.1 lets `git status` go and stops `git reset --hard`,
missing,arena triton,guard: …/tools/use/dcg/dcg is no program there,the daemon places it: maykr tool upgrade dcg --arena triton
wrong,guard.toml,no rule is called core.git:branch-delet,correct the name
```

It asks the tool by the tool's own rules, and `maykr-shim` without any. The whole way, with the rules of a Session, is tried
before every start: the daemon writes the rules, runs the very words the harness will run, on that Arena, and
wants a go for `git status` and a no for `git reset --hard`. Otherwise nothing starts, and the reason stands in the
answer to `maykr open`, in the log and in the notice.

What the rules of a Session were lies in `<its directory>/guard/rules.toml` while it runs.

## How to change the rules

`<config>/guard.toml` counts for all, `<config>/projects/<project>/guard.toml` for one Project. `maykrd init`
writes the first. Where it is missing, the rules maykr ships count, never "no guard".

```toml
packs = ["containers.docker"]          # groups of rules that are on, beside those that always are
clean = ["target", "node_modules"]     # directories an agent may delete whole
[rules]                                # "let" or "stop", by the name of the rule
"core.git:branch-delete" = "let"
```

- **`packs` and `clean` of a Project are added** to those for all. For a rule the word of the Project wins.
- The name of a rule stands in every refusal: `Nothing was run (core.git:reset-hard)`.
- **An empty file is not a missing one.** With an empty `guard.toml` only the rules about git, files and disks are
  on, and no directory is clean.
- **`"core.git:reset-hard" = "let"` is refused.** With it the daemon could not try the guard before a start.
- **A change counts after a restart of the daemon**, as with every file of the configuration, and for Sessions that
  start after it. Run `maykrd check` before the restart: it names a word the tool does not know, a rule of a group
  that is not on, and a file the daemon would not open a Project with.
- Which groups there are, and which are worth a thought, stands in `docs/build/guard1.md`, "For the owner".

## The two ways past it

Inside a Session there is none, and no refusal says otherwise. You have two:

1. **Run the command yourself**: in your own shell, or in an opened Session with `!<command>`. claude hands that to
   the shell without asking a hook. This is from its documentation, and was not tried.
2. **Change `guard.toml`**, as above.

`maykr ask` brings you the question and the agent your answer. Your answer opens nothing.

## What it does not see

It keeps an agent from a slip, not an attacker from an attack. All Sessions of an Arena run as one user, so an agent
that wants to can change the rules in the directory of its Session.

- **What the tool misses**: scripts on disk, files changed through the edit tools, a few forms of git, one file after the
  other with `rm`, everything below `/tmp`. The whole list, tried, is in `docs/build/guard1.md`, "What the guard does not
  see", with the harmless commands it refuses below it.
- **Commands a skill of claude brings along** run while the skill is loaded and are no tool calls: nobody is asked.
- **A hook of your own that changes a command.** When a profile names a `PreToolUse` hook that answers with other words
  for the command, claude may run those, and the guard has judged the first ones. maykr ships no such hook.
- **A policy of the host.** `allowManagedHooksOnly` or `disableAllHooks` in the managed settings of claude switches the
  guard off, and the daemon does not see it. Without either it cannot be switched off: a profile that names
  `disableAllHooks` starts no Session.
- **Two ways to start claude without hooks**, bare mode and safe mode, which a variable is enough for. The daemon sets
  both variables to `0` (`CLAUDE_CODE_SIMPLE`, `CLAUDE_CODE_SAFE_MODE`), and a profile that names one starts no Session. That
  `0` is off is from the documentation.
- **A value in a profile that claude does not take**, such as a text where it wants a number. claude may then leave out the
  whole settings file, the guard with it, after a question at the window. The daemon looks at the shape of `hooks` alone. So after
  a change of `harness/claude.toml` look at the next Session: `/status` there names what did not load.
- **Whether claude asks at all** was shown by no real Session yet. The daemon proves that the guard answers; the
  first look at a real one is yours:

  In an opened Session of a throwaway Project ask for `git reset --hard`. The answer must begin with
  `maykr: refused:`. Then type `!git status` for the way around it.
